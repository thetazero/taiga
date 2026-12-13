//! How what serde can't do by itself is turned into bytes, for `news`.

use crate::vitals;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Arrays of any length.
pub(crate) mod array {
    use super::*;
    use serde::de::{DeserializeOwned, Error};

    pub fn serialize<T: Serialize, S: Serializer, const N: usize>(all: &[T; N], to: S) -> Result<S::Ok, S::Error> {
        all[..].serialize(to)
    }

    pub fn deserialize<'de, T: DeserializeOwned, D: Deserializer<'de>, const N: usize>(
        from: D,
    ) -> Result<[T; N], D::Error> {
        let all = Vec::<T>::deserialize(from)?;
        all.try_into().map_err(|all: Vec<T>| D::Error::invalid_length(all.len(), &"another length"))
    }
}

/// What the player died of, if that's news.
pub(crate) mod death {
    use super::*;

    type Death = Option<(Option<&'static str>,)>;

    pub fn serialize<S: Serializer>(death: &Death, to: S) -> Result<S::Ok, S::Error> {
        death.serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Death, D::Error> {
        let death = Option::<(Option<String>,)>::deserialize(from)?;
        Ok(death.map(|(death,)| (death.map(|death| vitals::death_named(&death)),)))
    }
}
