//! The file that a saved world is in. It's a database, so that a save is all or nothing: whatever happens while it's
//! written, what's in the file is all from that save, or all from the one before.

use crate::save::{Save, Snapshot, State, Summary, check_version, from_bytes, to_bytes};
use crate::skies;
use crate::worlds::RELEASE;
use redb::{Database, ReadOnlyDatabase, ReadTransaction, ReadableDatabase, ReadableTable, TableDefinition};
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;
use taiga_chunks::shelf::{CACHE, CHUNKS, FAR, SQUARES, Table, open, text};
pub(crate) use taiga_chunks::shelf::{Shelf, tell_left_out};

const WORLD: Table<&str> = TableDefinition::new("world");
/// By the step, counted around: each takes the place of the oldest.
const AIR: Table<u32> = TableDefinition::new("air");
/// In `WORLD`.
const STATE: &str = "state";
const WEATHER: &str = "weather";
const COVER: &str = "cover";
const SUMMARY: &str = "summary";

/// Writes a world's file. While there's one, nobody else can write to it.
pub struct Store(Arc<Shelf>);

impl Drop for Store {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl Store {
    /// A new file, with everything that's in a snapshot. There's none until it's complete.
    pub fn create(path: &Path, snapshot: &Snapshot) -> Result<Self, String> {
        let unfinished = path.with_extension("unfinished");
        match std::fs::remove_file(&unfinished) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(text(error)),
            _ => {}
        }
        let new = Database::builder().set_cache_size(CACHE).create(&unfinished).map_err(text)?;
        write(&new, snapshot)?;
        drop(new);
        std::fs::rename(unfinished, path).map_err(text)?;
        Self::open(path)
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        Ok(Self(Shelf::open(path)?))
    }

    pub(crate) fn shelf(&self) -> &Arc<Shelf> {
        &self.0
    }

    /// Returns once it's on the disk, and would be there even after a power cut.
    pub fn write(&mut self, snapshot: &Snapshot) -> Result<(), String> {
        self.0.write(|file| write(file, snapshot))
    }

    /// Read what's in a file, without changing it, unless it wasn't closed.
    fn read<T>(path: &Path, read: impl FnOnce(&ReadTransaction) -> Result<T, String>) -> Result<T, String> {
        if let Ok(file) = ReadOnlyDatabase::open(path) {
            return read(&file.begin_read().map_err(text)?);
        }
        read(&open(path)?.begin_read().map_err(text)?)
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

    /// Whether this version of the game can load it.
    pub fn check(path: &Path) -> Result<(), String> {
        Self::read(path, |file| check_version(Self::get::<State>(file, STATE)?.version))
    }

    /// Copy a file while nobody can write to it.
    pub fn copy(from: &Path, to: &Path) -> Result<(), String> {
        Self::read(from, |_| std::fs::copy(from, to).map(drop).map_err(text))
    }

    /// All of a world. That's a lot for a big one.
    pub fn load(path: &Path) -> Result<Save, String> {
        let mut save = Self::load_but_chunks(path)?;
        let shelf = Shelf::read_only(path)?;
        (save.chunks, save.squares) = (shelf.all()?, shelf.squares()?);
        Ok(save)
    }

    /// The same, but the chunks and squares stay in the file until they're needed.
    pub(crate) fn load_but_chunks(path: &Path) -> Result<Save, String> {
        Self::read(path, |file| {
            let state: State = Self::get(file, STATE)?;
            // The rest may not even be there.
            check_version(state.version)?;
            let air = file.open_table(AIR).map_err(text)?;
            let air = air.iter().map_err(text)?.map(|entry| from_bytes(entry.map_err(text)?.1.value()));
            let air = air.collect::<Result<_, String>>()?;
            let (weather, cover) = (Self::get_any(file, WEATHER)?, Self::get_any(file, COVER)?);
            Ok(Save { state, air, weather, cover, ..Save::default() })
        })
    }
}

/// How many chunks are copied from another file at a time.
const COPIED: usize = 256;

fn write(file: &Database, snapshot: &Snapshot) -> Result<(), String> {
    let saved_at = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| t.as_secs());
    let summary = Summary { day: crate::climate::day(snapshot.state.time), saved_at, release: RELEASE.into() };
    let write = file.begin_write().map_err(text)?;
    {
        let mut world = write.open_table(WORLD).map_err(text)?;
        world.insert(STATE, &to_bytes(&snapshot.state)?[..]).map_err(text)?;
        world.insert(SUMMARY, &to_bytes(&summary)?[..]).map_err(text)?;
        world.insert(WEATHER, &to_bytes(&snapshot.weather)?[..]).map_err(text)?;
        if snapshot.anew {
            write.delete_table(CHUNKS).map_err(text)?;
            write.delete_table(FAR).map_err(text)?;
            write.delete_table(AIR).map_err(text)?;
            write.delete_table(SQUARES).map_err(text)?;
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
        let mut far = write.open_table(FAR).map_err(text)?;
        if snapshot.rest.as_ref().is_some_and(|shelf| shelf.is_closed()) {
            return Err("the file with the rest of this world was closed".into());
        }
        for (from, to) in [(CHUNKS, &mut chunks), (FAR, &mut far)] {
            let mut last = None;
            while let Some(shelf) = &snapshot.rest {
                let some = shelf.next_in(from, last, COPIED)?;
                let Some((pos, _)) = some.last() else { break };
                last = Some(*pos);
                for (pos, bytes) in some {
                    to.insert(pos, &bytes[..]).map_err(text)?;
                }
            }
        }
        // They're newer than those.
        for (pos, chunk, looks) in snapshot.chunks() {
            chunks.insert(pos, &to_bytes(&chunk)?[..]).map_err(text)?;
            far.insert(pos, &to_bytes(&looks)?[..]).map_err(text)?;
        }
        let mut squares = write.open_table(SQUARES).map_err(text)?;
        let rest = snapshot.rest.as_ref().map(|shelf| shelf.squares()).transpose()?.unwrap_or_default();
        for (number, bytes) in rest.iter().chain(&snapshot.squares) {
            squares.insert(number, &bytes[..]).map_err(text)?;
        }
    }
    write.commit().map_err(text)
}
