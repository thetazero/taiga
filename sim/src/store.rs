//! The file that a saved world is in. It's a database, so that a save is all or nothing: whatever happens while it's
//! written, what's in the file is all from that save, or all from the one before.

use crate::hash::HashSet;
use crate::save::{Chunk, Far, Squares, State, Summary, check_version, from_bytes, to_bytes};
use crate::skies;
use crate::torus::settle_chunk;
use crate::worlds::RELEASE;
use crate::{ChunkPos, Save, Snapshot, day};
use redb::{
    Database, DatabaseError, ReadOnlyDatabase, ReadTransaction, ReadableDatabase, ReadableTable, StorageError,
    TableDefinition, TableError,
};
use std::io::ErrorKind;
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

type Table<K> = TableDefinition<'static, K, &'static [u8]>;

const WORLD: Table<&str> = TableDefinition::new("world");
type Chunks = Table<(i32, i32)>;
const CHUNKS: Chunks = TableDefinition::new("chunks");
/// What each looks like from afar. They're written together.
const FAR: Chunks = TableDefinition::new("far");
/// By the step, counted around: each takes the place of the oldest.
const AIR: Table<u32> = TableDefinition::new("air");
/// The squares that regions are in, by their number.
const SQUARES: Table<u32> = TableDefinition::new("squares");
/// In `WORLD`.
const STATE: &str = "state";
const WEATHER: &str = "weather";
const COVER: &str = "cover";
const SUMMARY: &str = "summary";
/// How much of the file is kept in memory, in bytes. With too little, big worlds take seconds to save.
const CACHE: usize = 64 << 20;

/// How often reading a chunk is tried, and how long to wait in between.
const TRIES: usize = 5;
const TRY_AGAIN: Duration = Duration::from_millis(200);

/// Writes a world's file. While there's one, nobody else can write to it.
pub struct Store(Arc<Shelf>);

/// The chunks in a world's file, for the world that they're of: it only has those in memory that someone is near. It has
/// them as of the last save.
pub(crate) struct Shelf {
    path: PathBuf,
    file: RwLock<File>,
    /// What's no longer in the game, and was said to be left out.
    left_out: Mutex<HashSet<String>>,
}

enum File {
    Written(Database),
    /// Only for tools that look at a world, or copy it.
    Read(ReadOnlyDatabase),
    /// Something went wrong with it, so it's to be opened again.
    Failed,
    /// Nobody writes to it any more, so that others can. It's as if there were nothing in it.
    Closed,
}

impl Shelf {
    fn new(path: &Path, file: File) -> Arc<Self> {
        Arc::new(Self { path: path.into(), file: RwLock::new(file), left_out: Mutex::default() })
    }

    /// The file of a world that's only read. Until this is dropped, nobody can write to it.
    pub fn read_only(path: &Path) -> Result<Arc<Self>, String> {
        let file = match ReadOnlyDatabase::open(path) {
            Ok(file) => File::Read(file),
            // It wasn't closed.
            Err(_) => File::Written(open(path)?),
        };
        Ok(Self::new(path, file))
    }

    /// After an error, a file has to be opened again before anything else can be done with it.
    fn open_again(&self) -> Result<(), String> {
        // Others may be reading, or a save may be going on. Only wait for them if it has to be opened.
        if !matches!(*self.file.read().unwrap(), File::Failed) {
            return Ok(());
        }
        let mut file = self.file.write().unwrap();
        if matches!(*file, File::Failed) {
            *file = File::Written(open(&self.path)?);
        }
        Ok(())
    }

    fn fail(&self) {
        let mut file = self.file.write().unwrap();
        if matches!(*file, File::Written(_)) {
            *file = File::Failed;
        }
    }

    fn close(&self) {
        *self.file.write().unwrap() = File::Closed;
    }

    fn is_closed(&self) -> bool {
        matches!(*self.file.read().unwrap(), File::Closed)
    }

    /// `None` if it was closed.
    fn read<T>(&self, read: impl Fn(&ReadTransaction) -> Result<T, String>) -> Result<Option<T>, String> {
        let once = || {
            self.open_again()?;
            let file = self.file.read().unwrap();
            let file = match &*file {
                File::Written(file) => file.begin_read(),
                File::Read(file) => file.begin_read(),
                File::Failed => return Err("it can't be opened".into()),
                File::Closed => return Ok(None),
            };
            read(&file.map_err(text)?).map(Some)
        };
        let mut tried = once();
        for _ in 1..TRIES {
            if tried.is_ok() {
                break;
            }
            self.fail();
            std::thread::sleep(TRY_AGAIN);
            tried = once();
        }
        tried.map_err(|error| format!("couldn't read {}: {error}", self.path.display()))
    }

    /// What's in a table of a chunk, unless there's nothing.
    fn bytes(&self, table: Chunks, pos: ChunkPos) -> Result<Option<Vec<u8>>, String> {
        let pos = settle_chunk(pos);
        let read = self.read(|file| {
            let Some(chunks) = open_table(file, table)? else { return Ok(None) };
            Ok(chunks.get((pos.x, pos.z)).map_err(text)?.map(|bytes| bytes.value().to_vec()))
        });
        Ok(read?.flatten())
    }

    pub fn chunk(&self, pos: ChunkPos) -> Result<Option<Chunk>, String> {
        self.bytes(CHUNKS, pos)?.map(|bytes| from_bytes(&bytes)).transpose()
    }

    /// What it looks like from afar, if that was saved: see `far`.
    pub(crate) fn saved_far(&self, pos: ChunkPos) -> Result<Option<Far>, String> {
        self.bytes(FAR, pos)?.map(|bytes| from_bytes(&bytes)).transpose()
    }

    /// Whether it's there, which is quicker to tell than what's in it.
    pub fn has(&self, pos: ChunkPos) -> Result<bool, String> {
        let pos = settle_chunk(pos);
        let has = self.read(|file| {
            let Some(chunks) = open_table(file, CHUNKS)? else { return Ok(false) };
            Ok(chunks.get((pos.x, pos.z)).map_err(text)?.is_some())
        });
        Ok(has?.unwrap_or(false))
    }

    /// Which chunks are in the file.
    pub fn places(&self) -> Result<Vec<ChunkPos>, String> {
        let places = self.read(|file| {
            let Some(chunks) = open_table(file, CHUNKS)? else { return Ok(Vec::new()) };
            let all = chunks.range::<(i32, i32)>(..).map_err(text)?;
            all.map(|entry| entry.map(|(pos, _)| pos.value()).map_err(text)).collect::<Result<Vec<_>, _>>()
        });
        Ok(places?.unwrap_or_default().into_iter().map(|(x, z)| ChunkPos::new(x, z)).collect())
    }

    /// The next few chunks after one, or the first, as they're in the file. They're in order by x, and then by z. However
    /// many there are, all can be gone through like that without having them all in memory.
    pub fn next(&self, after: Option<(i32, i32)>, count: usize) -> Result<Vec<((i32, i32), Vec<u8>)>, String> {
        self.next_in(CHUNKS, after, count)
    }

    fn next_in(
        &self,
        table: Chunks,
        after: Option<(i32, i32)>,
        count: usize,
    ) -> Result<Vec<((i32, i32), Vec<u8>)>, String> {
        let next = self.read(|file| {
            let Some(chunks) = open_table(file, table)? else { return Ok(Vec::new()) };
            let from = after.map_or(Bound::Unbounded, Bound::Excluded);
            let next = chunks.range::<(i32, i32)>((from, Bound::Unbounded)).map_err(text)?.take(count);
            next.map(|entry| {
                let (pos, bytes) = entry.map_err(text)?;
                Ok((pos.value(), bytes.value().to_vec()))
            })
            .collect()
        });
        Ok(next?.unwrap_or_default())
    }

    /// All squares in the file. There are none in older ones.
    pub fn squares(&self) -> Result<Squares, String> {
        let squares = self.read(|file| {
            let squares = match file.open_table(SQUARES) {
                Err(TableError::TableDoesNotExist(_)) => return Ok(Squares::default()),
                squares => squares.map_err(text)?,
            };
            let all = squares.iter().map_err(text)?.map(|entry| {
                let (number, bytes) = entry.map_err(text)?;
                Ok((number.value(), bytes.value().into()))
            });
            all.collect()
        });
        Ok(squares?.unwrap_or_default())
    }

    /// Say what's left out of the world, as it's no longer in the game. Each only once.
    pub fn leave_out(&self, what: Vec<String>) {
        if what.is_empty() {
            return;
        }
        let mut before = self.left_out.lock().unwrap();
        what.into_iter().filter(|what| before.insert(what.clone())).for_each(|what| tell_left_out(&what));
    }
}

/// Say that something in a save is no longer in the game.
pub(crate) fn tell_left_out(what: &str) {
    eprintln!("left out of the save, as it isn't in the game any more: {what}");
}

/// A world that has no chunks yet may not have the table, and older ones have no `FAR`.
fn open_table(
    file: &ReadTransaction,
    table: Chunks,
) -> Result<Option<redb::ReadOnlyTable<(i32, i32), &'static [u8]>>, String> {
    match file.open_table(table) {
        Err(TableError::TableDoesNotExist(_)) => Ok(None),
        chunks => chunks.map(Some).map_err(text),
    }
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn open(path: &Path) -> Result<Database, String> {
    Database::builder().set_cache_size(CACHE).open(path).map_err(|error| match error {
        DatabaseError::Storage(StorageError::Io(error)) if error.kind() == ErrorKind::InvalidData => {
            "it isn't a world that this version of the game can open".into()
        }
        error => text(error),
    })
}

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
        Ok(Self(Shelf::new(path, File::Written(open(path)?))))
    }

    pub(crate) fn shelf(&self) -> &Arc<Shelf> {
        &self.0
    }

    /// Returns once it's on the disk, and would be there even after a power cut.
    pub fn write(&mut self, snapshot: &Snapshot) -> Result<(), String> {
        let written = self.0.open_again().and_then(|()| match &*self.0.file.read().unwrap() {
            File::Written(file) => write(file, snapshot),
            _ => Err("it isn't open".into()),
        });
        if written.is_err() {
            self.0.fail();
        }
        written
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
    let summary = Summary { day: day(snapshot.state.time), saved_at, release: RELEASE.into() };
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
        for (pos, looks) in &snapshot.far {
            far.insert((pos.x, pos.z), &to_bytes(looks)?[..]).map_err(text)?;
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
