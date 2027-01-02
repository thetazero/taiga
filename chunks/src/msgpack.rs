//! Reads MessagePack, as `rmp_serde` writes it with the names of fields. The one in `rmp_serde` is compiled whole for each type
//! that's read, which made up an eighth of the code in this crate. Here, all but a few lines for each are only compiled once:
//! see `Reader::next`.
//!
//! What's read has to say what it is, as derived types do: there's no `deserialize_any`.

use serde::de::value::Error;
use serde::de::{
    DeserializeOwned, DeserializeSeed, Deserializer, EnumAccess, Error as _, MapAccess, SeqAccess, VariantAccess,
    Visitor,
};

pub fn from_slice<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    T::deserialize(&mut Reader { bytes }).map_err(|error| error.to_string())
}

/// What's left to read.
struct Reader<'a> {
    bytes: &'a [u8],
}

/// What comes next. Of lists and maps, that's only how long they are.
#[derive(Clone, Copy, Debug)]
enum Token<'a> {
    Nothing,
    Bool(bool),
    /// 0 or more.
    Whole(u64),
    Negative(i64),
    Single(f32),
    Double(f64),
    Text(&'a str),
    Bytes(&'a [u8]),
    List(u32),
    Map(u32),
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], Error> {
        let (taken, rest) = self.bytes.split_at_checked(count).ok_or_else(|| Error::custom("it ends too early"))?;
        self.bytes = rest;
        Ok(taken)
    }

    /// A number of so many bytes, up to 8.
    fn number(&mut self, size: usize) -> Result<u64, Error> {
        Ok(self.take(size)?.iter().fold(0, |all, byte| all << 8 | u64::from(*byte)))
    }

    fn text(&mut self, len: u64) -> Result<Token<'a>, Error> {
        std::str::from_utf8(self.take(len as usize)?).map(Token::Text).map_err(Error::custom)
    }

    fn next(&mut self) -> Result<Token<'a>, Error> {
        let marker = self.number(1)? as u8;
        // How many bytes a number or a length has goes up by a power of 2 from the first of each kind.
        let size = |first: u8| 1 << (marker - first);
        Ok(match marker {
            0x00..=0x7f => Token::Whole(marker.into()),
            0x80..=0x8f => Token::Map((marker & 0x0f).into()),
            0x90..=0x9f => Token::List((marker & 0x0f).into()),
            0xa0..=0xbf => self.text((marker & 0x1f).into())?,
            0xc0 => Token::Nothing,
            0xc2 | 0xc3 => Token::Bool(marker == 0xc3),
            0xc4..=0xc6 => {
                let len = self.number(size(0xc4))?;
                Token::Bytes(self.take(len as usize)?)
            }
            0xca => Token::Single(f32::from_bits(self.number(4)? as u32)),
            0xcb => Token::Double(f64::from_bits(self.number(8)?)),
            0xcc..=0xcf => Token::Whole(self.number(size(0xcc))?),
            0xd0..=0xd3 => {
                let size = size(0xd0);
                // Its first bit is the sign.
                let unused = 64 - 8 * size as u32;
                let number = (self.number(size)? << unused) as i64 >> unused;
                u64::try_from(number).map_or(Token::Negative(number), Token::Whole)
            }
            0xd9..=0xdb => {
                let len = self.number(size(0xd9))?;
                self.text(len)?
            }
            0xdc | 0xdd => Token::List(self.number(2 * size(0xdc))? as u32),
            0xde | 0xdf => Token::Map(self.number(2 * size(0xde))? as u32),
            0xe0..=0xff => Token::Negative((marker as i8).into()),
            // `rmp_serde` never writes these.
            0xc1 | 0xc7..=0xc9 | 0xd4..=0xd8 => return Err(Error::custom("there's something unknown")),
        })
    }

    /// Go past the next, with all that's in it.
    fn skip(&mut self) -> Result<(), Error> {
        let mut left = 1u64;
        while left > 0 {
            left -= 1;
            left += match self.next()? {
                Token::List(len) => len.into(),
                Token::Map(len) => 2 * u64::from(len),
                _ => 0,
            };
        }
        Ok(())
    }

    /// Which 16 bytes, or a small number.
    fn big(&mut self) -> Result<u128, Error> {
        match self.next()? {
            Token::Whole(number) => Ok(number.into()),
            Token::Bytes(bytes) => {
                bytes.try_into().map(u128::from_be_bytes).map_err(|_| Error::custom("it isn't 16 bytes"))
            }
            other => Err(unexpected(other)),
        }
    }
}

#[cold]
fn unexpected(token: Token) -> Error {
    Error::custom(format_args!("{token:?} is where something else should be"))
}

/// The rest of a list or a map: how many are left.
struct Rest<'r, 'a> {
    from: &'r mut Reader<'a>,
    left: u32,
}

impl Rest<'_, '_> {
    /// Whether there's another.
    fn goes_on(&mut self) -> bool {
        let more = self.left > 0;
        self.left -= u32::from(more);
        more
    }

    fn finish(self) -> Result<(), Error> {
        if self.left == 0 { Ok(()) } else { Err(Error::custom("there's more in it than should be")) }
    }
}

impl<'de> SeqAccess<'de> for Rest<'_, '_> {
    type Error = Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<Option<T::Value>, Error> {
        if self.goes_on() { seed.deserialize(&mut *self.from).map(Some) } else { Ok(None) }
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.left as usize)
    }
}

impl<'de> MapAccess<'de> for Rest<'_, '_> {
    type Error = Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, Error> {
        self.next_element_seed(seed)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Error> {
        seed.deserialize(&mut *self.from)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.left as usize)
    }
}

/// One of an enum: its name, or a map from that to what's in it.
struct Variant<'r, 'a> {
    from: &'r mut Reader<'a>,
    is_full: bool,
}

impl<'r, 'a> Variant<'r, 'a> {
    fn empty(self) -> Result<(), Error> {
        if self.is_full { Err(Error::custom("there's more in it than should be")) } else { Ok(()) }
    }

    fn full(self) -> Result<&'r mut Reader<'a>, Error> {
        if self.is_full { Ok(self.from) } else { Err(Error::custom("there's nothing in it")) }
    }
}

impl<'de> EnumAccess<'de> for Variant<'_, '_> {
    type Error = Error;
    type Variant = Self;

    fn variant_seed<V: DeserializeSeed<'de>>(self, seed: V) -> Result<(V::Value, Self), Error> {
        let which = seed.deserialize(&mut *self.from)?;
        Ok((which, self))
    }
}

impl<'de> VariantAccess<'de> for Variant<'_, '_> {
    type Error = Error;

    fn unit_variant(self) -> Result<(), Error> {
        self.empty()
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Error> {
        seed.deserialize(self.full()?)
    }

    fn tuple_variant<V: Visitor<'de>>(self, _: usize, visitor: V) -> Result<V::Value, Error> {
        self.full()?.deserialize_seq(visitor)
    }

    fn struct_variant<V: Visitor<'de>>(self, _: &[&str], visitor: V) -> Result<V::Value, Error> {
        self.full()?.deserialize_map(visitor)
    }
}

/// Those that are read like another one.
macro_rules! like {
    ($to:ident: $($from:ident)*) => {$(
        fn $from<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
            self.$to(visitor)
        }
    )*};
}

impl<'de> Deserializer<'de> for &mut Reader<'_> {
    type Error = Error;

    fn is_human_readable(&self) -> bool {
        false
    }

    fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Error> {
        Err(Error::custom("it doesn't say what it is"))
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.next()? {
            Token::Bool(is) => visitor.visit_bool(is),
            other => Err(unexpected(other)),
        }
    }

    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.next()? {
            Token::Whole(number) => visitor.visit_u64(number),
            Token::Negative(number) => visitor.visit_i64(number),
            other => Err(unexpected(other)),
        }
    }

    fn deserialize_u128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_u128(self.big()?)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.next()? {
            Token::Single(number) => visitor.visit_f32(number),
            Token::Double(number) => visitor.visit_f64(number),
            Token::Whole(number) => visitor.visit_u64(number),
            Token::Negative(number) => visitor.visit_i64(number),
            other => Err(unexpected(other)),
        }
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.next()? {
            Token::Text(text) => visitor.visit_str(text),
            other => Err(unexpected(other)),
        }
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.next()? {
            Token::Bytes(bytes) => visitor.visit_bytes(bytes),
            other => Err(unexpected(other)),
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let here = self.bytes;
        if matches!(self.next()?, Token::Nothing) {
            return visitor.visit_none();
        }
        self.bytes = here;
        visitor.visit_some(self)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let Token::List(left) = self.next()? else { return Err(Error::custom("there's no list")) };
        let mut rest = Rest { from: self, left };
        let read = visitor.visit_seq(&mut rest)?;
        rest.finish().map(|()| read)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let Token::Map(left) = self.next()? else { return Err(Error::custom("there's no map")) };
        let mut rest = Rest { from: self, left };
        let read = visitor.visit_map(&mut rest)?;
        rest.finish().map(|()| read)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.skip()?;
        visitor.visit_unit()
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(self, _: &'static str, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_tuple<V: Visitor<'de>>(self, _: usize, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(self, _: &str, _: usize, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(self, _: &str, _: &[&str], visitor: V) -> Result<V::Value, Error> {
        self.deserialize_map(visitor)
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(self, _: &str, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_any(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(self, _: &str, _: &[&str], visitor: V) -> Result<V::Value, Error> {
        let here = self.bytes;
        let is_full = match self.next()? {
            Token::Map(1) => true,
            // That's its name, which is read again.
            Token::Text(_) => {
                self.bytes = here;
                false
            }
            other => return Err(unexpected(other)),
        };
        visitor.visit_enum(Variant { from: self, is_full })
    }

    like! { deserialize_i64: deserialize_i8 deserialize_i16 deserialize_i32 deserialize_u8 deserialize_u16 deserialize_u32 deserialize_u64 }
    like! { deserialize_f64: deserialize_f32 }
    like! { deserialize_str: deserialize_string deserialize_identifier }
    like! { deserialize_bytes: deserialize_byte_buf }
    like! { deserialize_any: deserialize_char deserialize_unit }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
    #[serde(default)]
    struct All {
        yes: bool,
        whole: Vec<u64>,
        signed: Vec<i64>,
        small: (u8, i8, u16, i16, u32, i32),
        floats: (f32, f64),
        texts: Vec<String>,
        #[serde(with = "crate::saved::bytes")]
        bytes: Vec<u8>,
        some: Vec<Option<u32>>,
        within: Option<Option<Box<All>>>,
        long: Vec<u8>,
        big: u128,
    }

    fn all() -> All {
        let edges = [0, 0x7f, 0x80, 0xff, 0x100, 0xffff, 0x10000, 0xffff_ffff, 0x1_0000_0000, u64::MAX];
        let signed = [0, -1, -32, -33, -128, -129, -32768, -32769, i32::MIN.into(), i64::from(i32::MIN) - 1, i64::MIN];
        All {
            yes: true,
            whole: edges.into(),
            signed: signed.into_iter().chain([127, 128, i64::MAX]).collect(),
            small: (255, -128, 65535, -32768, u32::MAX, i32::MIN),
            floats: (0.1, -1e300),
            texts: [0, 31, 32, 255, 256, 65536].map(|len| "ы".repeat(len / 2)).into(),
            bytes: vec![7; 300],
            some: vec![None, Some(3)],
            within: None,
            long: vec![200; 70_000],
            big: u128::MAX - 5,
        }
    }

    #[test]
    fn it_reads_all_that_is_written() {
        let all = All { within: Some(Some(Box::new(all()))), ..all() };
        let bytes = rmp_serde::to_vec_named(&all).unwrap();
        assert!(from_slice::<All>(&bytes).unwrap() == all);
    }

    #[test]
    fn it_reads_enums() {
        #[derive(PartialEq, Debug, Serialize, Deserialize)]
        enum Any {
            Empty,
            One(Option<Box<Any>>),
            Two(u8, String),
            Named { yes: bool },
        }
        let all = [Any::Empty, Any::One(Some(Box::new(Any::Empty))), Any::Two(3, "a".into()), Any::Named { yes: true }];
        let bytes = rmp_serde::to_vec_named(&all).unwrap();
        assert_eq!(from_slice::<[Any; 4]>(&bytes).unwrap(), all);
        for wrong in ["Other", "One"] {
            assert!(from_slice::<Any>(&rmp_serde::to_vec(wrong).unwrap()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn it_goes_past_what_it_does_not_know_and_leaves_out_what_is_missing() {
        #[derive(Serialize)]
        struct Newer {
            unknown: All,
            yes: bool,
            other: Vec<(String, Option<f32>)>,
        }
        let newer = Newer { unknown: all(), yes: true, other: vec![("a".into(), None), ("b".into(), Some(1.0))] };
        let read: All = from_slice(&rmp_serde::to_vec_named(&newer).unwrap()).unwrap();
        assert_eq!(read, All { yes: true, ..All::default() });
    }

    #[test]
    fn what_is_broken_is_an_error() {
        let bytes = rmp_serde::to_vec_named(&All { long: Vec::new(), ..all() }).unwrap();
        for end in (0..bytes.len()).step_by(97) {
            assert!(from_slice::<All>(&bytes[..end]).is_err(), "it ends at {end}");
        }
        let text = rmp_serde::to_vec_named("not a map").unwrap();
        assert!(from_slice::<All>(&text).is_err());
        assert!(from_slice::<u8>(&rmp_serde::to_vec(&300).unwrap()).is_err(), "it's too big");
        assert!(from_slice::<(u8, u8)>(&rmp_serde::to_vec(&(1, 2, 3)).unwrap()).is_err(), "there are more");
    }
}
