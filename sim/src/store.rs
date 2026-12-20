//! The file that a saved world is in. It's a database, so that a save is all or nothing: whatever happens while it's
//! written, what's in the file is all from that save, or all from the one before.

use crate::save::{Chunk, SavedLand, State, Summary, from_bytes, to_bytes};
use crate::skies;
use crate::worlds::RELEASE;
use crate::{ChunkPos, Land, Save, Snapshot, day};
use redb::{Database, ReadOnlyDatabase, ReadTransaction, ReadableDatabase, ReadableTable, TableDefinition, TableError};
use std::path::Path;
use std::time::SystemTime;

type Table<K> = TableDefinition<'static, K, &'static [u8]>;

const WORLD: Table<&str> = TableDefinition::new("world");
const CHUNKS: Table<(i32, i32)> = TableDefinition::new("chunks");
const LAND: Table<(i32, i32)> = TableDefinition::new("land");
/// By the step, counted around: each takes the place of the oldest.
const AIR: Table<u32> = TableDefinition::new("air");
/// In `WORLD`.
const STATE: &str = "state";
const WEATHER: &str = "weather";
const COVER: &str = "cover";
const SUMMARY: &str = "summary";
/// How much of the file is kept in memory, in bytes. With too little, big worlds take seconds to save.
const CACHE: usize = 64 << 20;

pub struct Store(Database);

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl Store {
    /// A new file, with everything that's in a snapshot. There's none until it's complete.
    pub fn create(path: &Path, snapshot: &Snapshot) -> Result<Self, String> {
        let unfinished = path.with_extension("unfinished");
        match std::fs::remove_file(&unfinished) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(text(error)),
            _ => {}
        }
        Self(Database::create(&unfinished).map_err(text)?).write(snapshot)?;
        std::fs::rename(unfinished, path).map_err(text)?;
        Self::open(path)
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        Ok(Self(Database::builder().set_cache_size(CACHE).open(path).map_err(text)?))
    }

    /// Returns once it's on the disk, and would be there even after a power cut.
    pub fn write(&self, snapshot: &Snapshot) -> Result<(), String> {
        let saved_at = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| t.as_secs());
        let summary = Summary { day: day(snapshot.state.time), saved_at, release: RELEASE.into() };
        let write = self.0.begin_write().map_err(text)?;
        {
            let mut world = write.open_table(WORLD).map_err(text)?;
            world.insert(STATE, &to_bytes(&snapshot.state)?[..]).map_err(text)?;
            world.insert(SUMMARY, &to_bytes(&summary)?[..]).map_err(text)?;
            world.insert(WEATHER, &to_bytes(&snapshot.weather)?[..]).map_err(text)?;
            if snapshot.everything {
                write.delete_table(CHUNKS).map_err(text)?;
                write.delete_table(AIR).map_err(text)?;
                world.remove(COVER).map_err(text)?;
            }
            if let Some(cover) = &snapshot.cover {
                world.insert(COVER, &to_bytes(cover)?[..]).map_err(text)?;
            }
            let mut air = write.open_table(AIR).map_err(text)?;
            for saved in snapshot.air() {
                let slot = saved.step.rem_euclid(skies::KEPT as i64) as u32;
                air.insert(slot, &to_bytes(&saved)?[..]).map_err(text)?;
            }
            let mut chunks = write.open_table(CHUNKS).map_err(text)?;
            for (pos, chunk) in snapshot.chunks() {
                match chunk {
                    Some(chunk) => chunks.insert(pos, &to_bytes(&chunk)?[..]).map_err(text)?,
                    None => chunks.remove(pos).map_err(text)?,
                };
            }
            let mut land = write.open_table(LAND).map_err(text)?;
            for (pos, packed) in &snapshot.land {
                let saved = SavedLand { packed: packed.to_vec() };
                land.insert((pos.x, pos.z), &to_bytes(&saved)?[..]).map_err(text)?;
            }
        }
        write.commit().map_err(text)
    }

    /// Read what's in a file, without changing it, unless it wasn't closed.
    fn read<T>(path: &Path, read: impl FnOnce(&ReadTransaction) -> Result<T, String>) -> Result<T, String> {
        if let Ok(file) = ReadOnlyDatabase::open(path) {
            return read(&file.begin_read().map_err(text)?);
        }
        read(&Self::open(path)?.0.begin_read().map_err(text)?)
    }

    fn get<T: serde::de::DeserializeOwned>(file: &ReadTransaction, key: &str) -> Result<T, String> {
        let table = file.open_table(WORLD).map_err(text)?;
        from_bytes(table.get(key).map_err(text)?.ok_or("it's incomplete")?.value())
    }

    /// The same, but it may not be there.
    fn get_any<T: serde::de::DeserializeOwned + Default>(file: &ReadTransaction, key: &str) -> Result<T, String> {
        let table = file.open_table(WORLD).map_err(text)?;
        table.get(key).map_err(text)?.map_or(Ok(T::default()), |saved| from_bytes(saved.value()))
    }

    pub fn summary(path: &Path) -> Result<Summary, String> {
        Self::read(path, |file| Self::get(file, SUMMARY))
    }

    pub fn seed(path: &Path) -> Result<u32, String> {
        Self::read(path, |file| Self::get::<State>(file, STATE)).map(|state| state.seed)
    }

    /// Copy a file while nobody can write to it.
    pub fn copy(from: &Path, to: &Path) -> Result<(), String> {
        Self::read(from, |_| std::fs::copy(from, to).map(drop).map_err(text))
    }

    pub fn load(path: &Path) -> Result<(Save, Land), String> {
        fn all<T: serde::de::DeserializeOwned>(
            file: &ReadTransaction,
            table: Table<(i32, i32)>,
        ) -> Result<Vec<((i32, i32), T)>, String> {
            let table = file.open_table(table).map_err(text)?;
            let each = table.iter().map_err(text)?.map(|entry| {
                let (pos, bytes) = entry.map_err(text)?;
                Ok((pos.value(), from_bytes(bytes.value())?))
            });
            each.collect()
        }
        Self::read(path, |file| {
            let state: State = Self::get(file, STATE)?;
            let land = all::<SavedLand>(file, LAND)?.into_iter().map(|((x, z), l)| (ChunkPos::new(x, z), l.packed));
            let land = Land::saved(state.seed, land)?;
            let chunks = all::<Chunk>(file, CHUNKS)?.into_iter().collect();
            // Older saves have none of this.
            let air = match file.open_table(AIR) {
                Ok(table) => {
                    let each = table.iter().map_err(text)?.map(|entry| from_bytes(entry.map_err(text)?.1.value()));
                    each.collect::<Result<_, String>>()?
                }
                Err(TableError::TableDoesNotExist(_)) => Vec::new(),
                Err(error) => return Err(text(error)),
            };
            let (weather, cover) = (Self::get_any(file, WEATHER)?, Self::get_any(file, COVER)?);
            Ok((Save { state, chunks, air, weather, cover }, land))
        })
    }
}
