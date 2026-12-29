//! Reads the chunks of a world from its file. That's a database: `store` in `taiga-sim` writes it, and has the rest of it.

use crate::ChunkPos;
use crate::hash::HashSet;
use crate::saved::{Chunk, Far, from_bytes};
use crate::torus::settle_chunk;
use redb::{
    Database, DatabaseError, ReadOnlyDatabase, ReadTransaction, ReadableDatabase, ReadableTable, StorageError,
    TableDefinition, TableError,
};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use taiga_say::say;

pub type Table<K> = TableDefinition<'static, K, &'static [u8]>;

pub type Chunks = Table<(i32, i32)>;
pub const CHUNKS: Chunks = TableDefinition::new("chunks");
/// What each looks like from afar. They're written together.
pub const FAR: Chunks = TableDefinition::new("far");
/// The squares that regions are in, by their number.
pub const SQUARES: Table<u32> = TableDefinition::new("squares");
/// How much of the file is kept in memory, in bytes. With too little, big worlds take seconds to save.
pub const CACHE: usize = 64 << 20;

/// How often reading a chunk is tried, and how long to wait in between.
const TRIES: usize = 5;
const TRY_AGAIN: Duration = Duration::from_millis(200);

/// What's in `SQUARES`.
pub type Squares = BTreeMap<u32, Arc<[u8]>>;

/// The chunks in a world's file, for the world that they're of: it only has those in memory that someone is near. It has
/// them as of the last save.
pub struct Shelf {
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

    /// The file of a world that's written too: see `write`.
    pub fn open(path: &Path) -> Result<Arc<Self>, String> {
        Ok(Self::new(path, File::Written(open(path)?)))
    }

    /// Write to it. If that fails, it's opened again before anything else is done with it.
    pub fn write(&self, write: impl FnOnce(&Database) -> Result<(), String>) -> Result<(), String> {
        let written = self.open_again().and_then(|()| match &*self.file.read().unwrap() {
            File::Written(file) => write(file),
            _ => Err("it isn't open".into()),
        });
        if written.is_err() {
            self.fail();
        }
        written
    }

    /// The file of a world that's only read. Until this is dropped, nobody can write to it.
    pub fn read_only(path: &Path) -> Result<Arc<Self>, String> {
        let file = match ReadOnlyDatabase::open(path) {
            Ok(file) => File::Read(file),
            // It wasn't closed.
            Err(why) => File::Written(open(path).map_err(|error| format!("{error} (and to read it: {why})"))?),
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

    /// Nobody writes to it any more.
    pub fn close(&self) {
        *self.file.write().unwrap() = File::Closed;
    }

    pub fn is_closed(&self) -> bool {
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

    /// The same, in either table of chunks.
    pub fn next_in(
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
    pub(crate) fn leave_out(&self, what: Vec<String>) {
        if what.is_empty() {
            return;
        }
        let mut before = self.left_out.lock().unwrap();
        what.into_iter().filter(|what| before.insert(what.clone())).for_each(|what| tell_left_out(&what));
    }
}

/// Say that something in a save is no longer in the game.
pub fn tell_left_out(what: &str) {
    say!("left out of the save, as it isn't in the game any more: {what}");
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

pub fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Open the file of a world, to write to it.
pub fn open(path: &Path) -> Result<Database, String> {
    Database::builder().set_cache_size(CACHE).open(path).map_err(|error| match error {
        DatabaseError::Storage(StorageError::Io(error)) if error.kind() == ErrorKind::InvalidData => {
            "it isn't a world that this version of the game can open".into()
        }
        error => text(error),
    })
}
