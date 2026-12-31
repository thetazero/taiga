//! How a chunk is saved. See the top of `save` in `taiga-sim` before changing anything here: it has the rest of a save.

use crate::chunk::{ChunkPos, SIZE, in_chunk};
use crate::chunk_manager::{Packed, Stored};
use crate::{Block, msgpack};
use glam::IVec3;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::Arc;

/// Of a block, an item, a kind of animal and so on.
pub type Name = Cow<'static, str>;

/// How hard to compress it. More hardly makes it any smaller.
const LEVEL: i32 = 3;

pub fn to_bytes(saved: &impl Serialize) -> Result<Vec<u8>, String> {
    let bytes = rmp_serde::to_vec_named(saved).map_err(|error| error.to_string())?;
    zstd::encode_all(&bytes[..], LEVEL).map_err(|error| error.to_string())
}

pub fn from_bytes<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    let bytes = zstd::decode_all(bytes).map_err(|error| error.to_string())?;
    msgpack::from_slice(&bytes)
}

/// Many bytes take as little room as they do, unlike a list of numbers.
pub mod bytes {
    use serde::de::{Deserializer, Error, Visitor};

    pub fn serialize<S: serde::Serializer>(bytes: &[u8], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_bytes(bytes)
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<Vec<u8>, D::Error> {
        struct Bytes;
        impl Visitor<'_> for Bytes {
            type Value = Vec<u8>;

            fn expecting(&self, to: &mut std::fmt::Formatter) -> std::fmt::Result {
                to.write_str("bytes")
            }

            fn visit_bytes<E: Error>(self, bytes: &[u8]) -> Result<Vec<u8>, E> {
                Ok(bytes.into())
            }

            fn visit_byte_buf<E: Error>(self, bytes: Vec<u8>) -> Result<Vec<u8>, E> {
                Ok(bytes)
            }
        }
        from.deserialize_byte_buf(Bytes)
    }
}

/// Structs that are saved, by the names of their fields.
#[macro_export]
macro_rules! saved {
    ($($(#[$about:meta])* $name:ident { $($(#[$field_about:meta])* $field:ident: $kind:ty,)* })*) => {$(
        $(#[$about])*
        #[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
        // What an older save doesn't have.
        #[serde(default)]
        pub struct $name {
            $($(#[$field_about])* pub $field: $kind,)*
        }
    )*};
}

saved! {
    /// A chunk. Places in it are by `within`. Numbers are saved the same however big their type is, so that one can be made
    /// bigger.
    Chunk {
        /// All of its blocks, with their names, and the levels of its water: as `land::pack`, compressed. It's the same in
        /// memory, so it needn't be unpacked to be saved, or packed after it's read.
        #[serde(with = "bytes")]
        blocks: Vec<u8>,
        /// The columns of big lakes.
        lakes: Vec<u16>,
        /// When it last had the snow it should have, unless it's in `State::caught_up`.
        snowed: Option<f64>,
        waters: Vec<Water>,
        buried: Vec<(u32, u8)>,
        /// See `water::kept`: how full it is, and what's around the block there.
        fills: Vec<(u32, u8)>,
        /// Whether water is around blocks in it. It wasn't in older versions of the game.
        soaks: bool,
        /// Where water goes over its borders.
        borders: Vec<Crossing>,
        /// As `currents::Within`.
        currents: Vec<(u8, [i8; 2])>,
        /// Trees without bark.
        stripped: Vec<u32>,
        /// All trees, and saplings.
        growing: Vec<Growing>,
        /// When its trees were last brought up to date, in steps of half a day.
        trees_at: Option<i64>,
        /// The ways into caves with their mouth in it.
        dens: Vec<Vec<IVec3>>,
    }

    /// What a chunk looks like from afar, as `land::Surveyed`: it's made from the chunk, and read without it.
    Far {
        names: Vec<Name>,
        /// By column, as `land::Column`. Blocks are by their number in `names`.
        ys: Vec<u16>,
        tops: Vec<u16>,
        grounds: Vec<u16>,
        levels: Vec<u16>,
        trees: Vec<FarTree>,
        springs: Vec<(u32, u16)>,
        rock: Vec<Vec<(u16, u16)>>,
        dens: Vec<Vec<IVec3>>,
    }
    FarTree { ground: u32, species: Name, height: i32, }

    /// For so many columns in a row.
    Water { columns: u16, top: f32, bottom: f32, ice: f32, warm: f32, holds: f32, }
    /// Over a border, by its number, how far along that, at what y, and how much comes in.
    Crossing { side: u8, along: u8, y: i32, flow: f32, }
    Growing { ground: u32, species: Name, stage: u8, age: f64, height: i32, most: i32, }
}

/// Where a block is in its chunk, as one number. Those up to a height of 256 are as they were when the world was that high.
pub fn within(p: IVec3) -> u32 {
    let (x, z) = in_chunk(p.x, p.z);
    ((p.y >> 8 << 16) | (x << 12) | (z << 8) | (p.y & 255)) as u32
}

/// The block that `within` is about.
pub fn out_of(pos: ChunkPos, at: u32) -> IVec3 {
    let at = at as i32;
    IVec3::new(pos.x * SIZE + (at >> 12 & 15), (at >> 16 << 8) | (at & 255), pos.z * SIZE + (at >> 8 & 15))
}

impl Chunk {
    /// Its blocks, if it's whole.
    pub fn unpacked(&self) -> Option<Arc<crate::chunk::Chunk>> {
        Some(Stored::Packed(Arc::new(Packed::of_saved(&self.blocks, &self.lakes, |_| {})?)).chunk())
    }

    /// The name of the block that's somewhere, if it's saved.
    pub fn block(&self, p: IVec3) -> Option<&'static str> {
        Some(self.unpacked()?.at(p).name())
    }

    pub fn set_block(&mut self, p: IVec3, name: &'static str) {
        let mut blocks = self.unpacked().expect("it has blocks");
        let (x, z) = in_chunk(p.x, p.z);
        Arc::make_mut(&mut blocks).set(x, p.y, z, Block::named(name).expect("there's such a block"));
        (self.blocks, self.lakes) = Stored::Whole(blocks).to_saved();
    }
}
