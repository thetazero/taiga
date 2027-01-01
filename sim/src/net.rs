//! How clients elsewhere reach a server: over TCP, with each way one long compressed stream of messages.

use crate::client::Wait;
use crate::hardcore::Outs;
use crate::key::{Key, Me, Signed};
use crate::lists::{Kind, List};
use crate::nearby::Teller;
use crate::news::News;
use crate::opening::{self, Crowd, Lobby};
use crate::overview::Progress;
use crate::players::PlayerId;
use crate::seats::Seats;
use crate::server::{GIVEN_UP, Heard, Request};
use crate::wire::{self, In, Out};
use hmac::{Hmac, KeyInit, Mac};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// Where a server listens, unless another port is given.
pub const PORT: u16 = 24_543;
/// Players can only play together with the same version of the game.
const VERSION: &str = env!("TAIGA_VERSION");
/// What players know it by, like 0.3.0.
const VERSION_NAME: &str = env!("TAIGA_VERSION_NAME");
/// How long to wait for someone to say something at first, and later. They say nothing now and then so that it's known
/// that they're still there.
const GREETING: Duration = Duration::from_secs(6);
const SILENCE: Duration = Duration::from_secs(20);
const STILL_HERE: Duration = Duration::from_secs(4);
/// How long someone who has to go gets to hear the last of the news, and hang up.
const HANGS_UP: Duration = Duration::from_secs(3);
/// How often to look whether anyone wants to come in. It goes on as long as the world is open, also when nobody is in it.
const LOOKS: Duration = Duration::from_millis(100);
/// How often to look whether the whitelist, the ops or the bans have changed.
const READS: Duration = Duration::from_secs(1);
/// The most bytes in a message.
const MOST_ASKED: u32 = 1 << 20;
const MOST_TOLD: u32 = 1 << 28;
const LEVEL: i32 = 6;
/// How far back it looks for what's the same, as a power of two. Chunks are told of again when anything in them changes.
const WINDOW: u32 = 22;

#[derive(Serialize, Deserialize)]
struct Hello {
    /// From `told_version`. Other versions of the game have to understand this, so it stays one text.
    version: String,
    /// What they were known by before there were keys: see `Sim::claim`. Older versions have it here too.
    was: u64,
}

/// What a client says to `Welcome::Prove`.
#[derive(Serialize, Deserialize)]
struct Proof {
    player: Signed,
    /// Of the password, if it has one.
    password: Option<[u8; 32]>,
    /// What they're called, to tell those who wait with them.
    name: String,
}

/// What a server says to that. Other versions of the game have to understand the first two.
#[derive(Serialize, Deserialize)]
enum Welcome {
    /// How far around players its world is loaded.
    In(i32),
    Refused(String),
    /// It wants a `Proof` with this, which is never the same.
    Prove {
        with: [u8; 32],
        has_password: bool,
    },
    /// That wasn't the password.
    Wrong,
    /// They'll be let in, but it only opens after this long, and these wait too. It says so again and again until then.
    Opens(Duration, Crowd),
    /// They'd be let in, but its world is only this far with getting ready, of 100.
    Starting(u8),
    /// They died, and can only come in after this long. It says so again and again until then.
    Out(Duration),
}

/// Why someone can't join a world.
#[derive(Clone, PartialEq, Debug)]
pub enum Refusal {
    /// It has a password, and there was none, or another.
    Password {
        is_wrong: bool,
    },
    /// It can't be reached, or no longer, or it isn't ready yet. It may be later.
    Gone(String),
    Other(String),
}

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Self::Other(why)
    }
}

/// The version of the game, and what it's called.
fn told_version(version: &str, name: &str) -> String {
    format!("{version} {name}")
}

/// Why someone who said this can't join a world of the version `needed`, which is called `name`. None if they can.
fn wrong_version(said: &str, needed: &str, name: &str) -> Option<String> {
    // The first releases didn't say what they're called.
    let (version, theirs) = said.split_once(' ').unwrap_or((said, "an older one"));
    (version != needed).then(|| format!("it needs version {name}, and you have {theirs}"))
}

/// Who a server lets in. By default, that's anyone.
#[derive(Default)]
pub struct Guard {
    /// Those who know this.
    pub password: Option<String>,
    /// Those whose ID is in this file. See `lists`.
    pub whitelist: Option<PathBuf>,
    /// The same of those who have cheats, and can kick and ban others, and of those who can't join. These files are made if
    /// they aren't there.
    pub ops: Option<PathBuf>,
    pub banned: Option<PathBuf>,
    /// Only so many at once.
    pub most: Option<NonZeroUsize>,
    /// Nobody before this. They can wait for it.
    pub opens: Option<SystemTime>,
}

/// What those hear who aren't on a whitelist.
pub const NOT_LISTED: &str = "you aren't on its whitelist. Send its owner your ID";

/// What those hear who are banned.
const BANNED: &str = "you're banned from it";

/// How many letters a password can have.
pub const LONGEST_PASSWORD: usize = 100;

/// Whether a server can have this password: it has to be something, and something that can be typed in the game.
pub fn fits_password(password: &str) -> bool {
    (1..=LONGEST_PASSWORD).contains(&password.chars().count()) && !password.contains(char::is_control)
}

fn proving(password: &str, with: &[u8; 32]) -> Hmac<Sha256> {
    Hmac::<Sha256>::new_from_slice(password.as_bytes()).expect("a key can have any length").chain_update(with)
}

/// What shows that someone knows the password. Nothing is encrypted, so it's never sent itself.
fn proof(password: &str, with: &[u8; 32]) -> [u8; 32] {
    proving(password, with).finalize().into_bytes().into()
}

fn is_proof(proof: &[u8; 32], password: &str, with: &[u8; 32]) -> bool {
    // This takes as long however much of it is right.
    proving(password, with).verify_slice(proof).is_ok()
}

/// What's sent again and again: only as how it differs from the last ones. Both sides keep what they need of those.
pub(crate) trait Message: Sized {
    type Told: Default;

    fn write(&self, told: &mut Self::Told) -> Vec<u8>;
    /// None if it's broken.
    fn read(bytes: &[u8], told: &mut Self::Told) -> Option<Self>;
}

impl Message for Vec<Request> {
    type Told = Vec<u8>;

    fn write(&self, told: &mut Vec<u8>) -> Vec<u8> {
        let mut out = Out::default();
        out.news(self, told);
        out.0
    }

    fn read(bytes: &[u8], told: &mut Vec<u8>) -> Option<Self> {
        In(bytes).news(told)
    }
}

/// Writes messages to the other side.
pub(crate) struct Writer<W: Write> {
    to: zstd::Encoder<'static, BufWriter<W>>,
}

impl<W: Write> Writer<W> {
    pub fn new(stream: W) -> io::Result<Self> {
        let mut to = zstd::Encoder::new(BufWriter::new(stream), LEVEL)?;
        to.window_log(WINDOW)?;
        Ok(Self { to })
    }

    /// An empty message only says that this side is still there.
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.to.write_all(&(bytes.len() as u32).to_le_bytes())?;
        self.to.write_all(bytes)?;
        self.to.flush()
    }

    fn send(&mut self, message: &impl Serialize) -> io::Result<()> {
        self.write(&wire::to_bytes(message))
    }
}

impl Writer<TcpStream> {
    /// Send all there is until there's no more, and then hang up.
    fn run<T: Message>(mut self, all: &Receiver<T>) {
        let mut told = T::Told::default();
        loop {
            let sent = match all.recv_timeout(STILL_HERE) {
                Ok(message) => self.write(&message.write(&mut told)),
                Err(RecvTimeoutError::Timeout) => self.write(&[]),
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if sent.is_err() {
                break;
            }
        }
        // The other side hears the rest first.
        let _ = self.to.get_ref().get_ref().shutdown(Shutdown::Write);
    }
}

pub(crate) struct Reader<R: Read> {
    from: zstd::Decoder<'static, BufReader<R>>,
    most: u32,
}

impl<R: Read> Reader<R> {
    pub fn new(stream: R, most: u32) -> io::Result<Self> {
        Ok(Self { from: zstd::Decoder::new(stream)?, most })
    }

    /// The next message that isn't empty.
    pub fn read(&mut self) -> io::Result<Vec<u8>> {
        loop {
            let mut length = [0; 4];
            self.from.read_exact(&mut length)?;
            let length = u32::from_le_bytes(length);
            if length > self.most {
                return Err(io::Error::other("a message is too long"));
            }
            if length > 0 {
                let mut bytes = vec![0; length as usize];
                self.from.read_exact(&mut bytes)?;
                return Ok(bytes);
            }
        }
    }

    fn receive<T: DeserializeOwned>(&mut self) -> io::Result<T> {
        In(&self.read()?).get().ok_or_else(broken)
    }

    /// Pass on all that comes, until there's no more, or nobody's there for it.
    fn run<T: Message>(mut self, mut to: impl FnMut(T) -> bool) -> io::Result<()> {
        let mut told = T::Told::default();
        while to(T::read(&self.read()?, &mut told).ok_or_else(broken)?) {}
        Ok(())
    }
}

fn broken() -> io::Error {
    io::Error::other("a message is broken")
}

fn prepare(stream: &TcpStream) -> io::Result<()> {
    // Those that a listener that doesn't block lets in may not block either.
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(GREETING))?;
    stream.set_write_timeout(Some(SILENCE))
}

/// Lets friends in, until it's dropped.
pub(crate) struct Door {
    /// What they can reach it by.
    pub address: String,
    /// Who may be in the world, if only some may.
    pub listed: Option<List>,
    /// Its ops, and who's banned, if it has any.
    pub ops: Option<List>,
    pub banned: Option<List>,
    /// Who's out for a while. The server says so.
    pub outs: Outs,
    /// Whether the world is ready.
    ready: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Door {
    /// For a world that's called this, and loaded this far around players. `inside` is who's in it by the
    /// game it's part of. Whoever's taken off the whitelist, or banned, has to be kicked by the server, which is told of it.
    /// `starting` is how far the world is with getting ready: until `let_in`, whoever comes is only told that.
    pub fn open(
        port: u16,
        name: &str,
        load_radius: i32,
        inside: Option<PlayerId>,
        guard: Guard,
        starting: Arc<Progress>,
        heard: Sender<Heard>,
    ) -> Result<Self, String> {
        let open = |file: Option<PathBuf>, kind| file.map(|file| List::open(file, kind)).transpose();
        let listed = open(guard.whitelist, Kind::Whitelist)?;
        let (ops, banned) = (open(guard.ops, Kind::Ops)?, open(guard.banned, Kind::Banned)?);
        let lists: Vec<_> = [&listed, &ops, &banned].into_iter().flatten().cloned().collect();
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).map_err(|error| error.to_string())?;
        listener.set_nonblocking(true).map_err(|error| error.to_string())?;
        let port = listener.local_addr().map_or(port, |a| a.port());
        let address = address(here(), port);
        // Without it, they can still type the address.
        let mut teller = Teller::new(name, port).ok();
        let closed = Arc::new(AtomicBool::new(false));
        let is_closed = closed.clone();
        let ready = Arc::new(AtomicBool::new(false));
        let outs = Outs::default();
        let check = Arc::new(Check {
            load_radius,
            inside,
            password: guard.password,
            listed: listed.clone(),
            banned: banned.clone(),
            seats: Seats::new(guard.most),
            progress: starting,
            ready: ready.clone(),
            outs: outs.clone(),
            opens: guard.opens,
            lobby: Lobby::default(),
            closed: closed.clone(),
        });
        let run = move || {
            let mut last_read = Instant::now();
            while !is_closed.load(Ordering::Relaxed) {
                if let Some(teller) = &mut teller {
                    teller.pass();
                }
                if last_read.elapsed() > READS {
                    last_read = Instant::now();
                    // All of them, also if the first has changed.
                    if lists.iter().filter(|list| list.look()).count() > 0 {
                        let _ = heard.send(Heard::Listed);
                    }
                }
                match listener.accept() {
                    Ok((stream, _)) => {
                        let (heard, check) = (heard.clone(), check.clone());
                        // It's fine if they leave again at once.
                        let _ = spawn("friend", move || drop(let_in(stream, &check, &heard)));
                    }
                    Err(_) => std::thread::sleep(LOOKS),
                }
            }
        };
        let thread = Some(spawn("door", run).map_err(|error| error.to_string())?);
        Ok(Self { address, listed, ops, banned, outs, ready, closed, thread })
    }

    /// The world is ready.
    pub fn let_in(&self) {
        self.ready.store(true, Ordering::Relaxed);
    }
}

impl Drop for Door {
    /// Waits, so that it can be opened again.
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn spawn(name: &str, run: impl FnOnce() + Send + 'static) -> io::Result<JoinHandle<()>> {
    std::thread::Builder::new().name(name.into()).spawn(run)
}

/// What to join a world by.
pub(crate) fn address(at: Ipv4Addr, port: u16) -> String {
    if port == PORT { at.to_string() } else { format!("{at}:{port}") }
}

/// The address of this computer where it's connected to others.
fn here() -> Ipv4Addr {
    // This sends nothing. It only finds out which way it would go.
    let address = || {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
        match socket.local_addr().ok()? {
            SocketAddr::V4(address) => Some(*address.ip()),
            SocketAddr::V6(_) => None,
        }
    };
    address().unwrap_or(Ipv4Addr::LOCALHOST)
}

/// What whoever wants in is told and has to pass.
struct Check {
    load_radius: i32,
    inside: Option<PlayerId>,
    password: Option<String>,
    listed: Option<List>,
    banned: Option<List>,
    seats: Seats,
    /// How far the world is with getting ready, until it is.
    progress: Arc<Progress>,
    ready: Arc<AtomicBool>,
    outs: Outs,
    opens: Option<SystemTime>,
    lobby: Lobby,
    /// Whether the door is.
    closed: Arc<AtomicBool>,
}

impl Check {
    /// Why someone who has shown who they are can't come in. None if they can.
    fn refuses(&self, id: PlayerId) -> Option<String> {
        if self.listed.as_ref().is_some_and(|listed| !listed.has(id)) {
            Some(NOT_LISTED.into())
        } else if self.banned.as_ref().is_some_and(|banned| banned.has(id)) {
            Some(BANNED.into())
        } else if Some(id) == self.inside {
            Some("you're in that world already".into())
        } else {
            None
        }
    }

    /// What to tell them while the world isn't ready.
    fn starting(&self) -> Option<Welcome> {
        let is_ready = self.ready.load(Ordering::Relaxed);
        (!is_ready).then(|| Welcome::Starting(self.progress.percent()))
    }

    /// Have them wait until it opens, if it hasn't. Returns whether it has: the door may be closed before that.
    fn wait(&self, id: PlayerId, name: &str, writer: &mut Writer<TcpStream>) -> io::Result<bool> {
        let place = self.lobby.enter(id, name);
        let says = |left| Welcome::Opens(left, place.crowd());
        self.wait_for(writer, says, || self.opens.and_then(|at| opening::left(at, SystemTime::now())))
    }

    /// The same until they're no longer out.
    fn wait_out(&self, id: PlayerId, writer: &mut Writer<TcpStream>) -> io::Result<bool> {
        self.wait_for(writer, Welcome::Out, || self.outs.left(id))
    }

    fn wait_for(
        &self,
        writer: &mut Writer<TcpStream>,
        says: impl Fn(Duration) -> Welcome,
        left: impl Fn() -> Option<Duration>,
    ) -> io::Result<bool> {
        while let Some(left) = left() {
            if self.closed.load(Ordering::Relaxed) {
                return Ok(false);
            }
            writer.send(&says(left))?;
            std::thread::sleep(opening::pause(left));
        }
        Ok(!self.closed.load(Ordering::Relaxed))
    }
}

/// Pass on what a client says to the server, until it's gone.
fn let_in(stream: TcpStream, check: &Check, heard: &Sender<Heard>) -> io::Result<()> {
    static CLIENTS: AtomicU64 = AtomicU64::new(1);
    prepare(&stream)?;
    let mut writer = Writer::new(stream.try_clone()?)?;
    let mut reader = Reader::new(stream.try_clone()?, MOST_ASKED)?;
    let hello: Hello = reader.receive()?;
    if let Some(why) = wrong_version(&hello.version, VERSION, VERSION_NAME) {
        return writer.send(&Welcome::Refused(why));
    }
    // Before anything else is told of the world.
    let mut with = [0; 32];
    getrandom::fill(&mut with).map_err(io::Error::other)?;
    let password = check.password.as_deref();
    writer.send(&Welcome::Prove { with, has_password: password.is_some() })?;
    // Those who don't know that there's a password leave here, and come back with it.
    let proof: Proof = reader.receive()?;
    let Some(id) = proof.player.by(&with) else {
        return writer.send(&Welcome::Refused("you couldn't show who you are".into()));
    };
    if password.is_some_and(|password| !proof.password.is_some_and(|proof| is_proof(&proof, password, &with))) {
        return writer.send(&Welcome::Wrong);
    }
    // Better to know now than once it opens.
    if let Some(why) = check.refuses(id) {
        return writer.send(&Welcome::Refused(why));
    }
    // It's theirs until the server has been told that they're gone, also while they wait.
    let _seat = match check.seats.take(id) {
        Ok(seat) => seat,
        Err(why) => return writer.send(&Welcome::Refused(why)),
    };
    if !check.wait(id, &proof.name, &mut writer)? {
        return Ok(());
    }
    // They may have been taken off the whitelist or banned meanwhile. The world only has to be ready now, not while they wait.
    if let Some(why) = check.refuses(id).map(Welcome::Refused).or_else(|| check.starting()) {
        return writer.send(&why);
    }
    // That's only known once the world is ready.
    if !check.wait_out(id, &mut writer)? {
        return Ok(());
    }
    if let Some(why) = check.refuses(id) {
        return writer.send(&Welcome::Refused(why));
    }
    writer.send(&Welcome::In(check.load_radius))?;
    stream.set_read_timeout(Some(SILENCE))?;
    let client = CLIENTS.fetch_add(1, Ordering::Relaxed);
    let (news, told) = std::sync::mpsc::channel::<News>();
    // Dropped once they're gone.
    let (_here, is_here) = std::sync::mpsc::channel::<()>();
    spawn("friend's news", move || {
        writer.run(&told);
        // Nothing they say counts any more. But if it weren't read, that would throw away what's still on its way to them, like
        // what they died of.
        let _ = stream.shutdown(Shutdown::Write);
        let _ = is_here.recv_timeout(HANGS_UP);
        let _ = stream.shutdown(Shutdown::Both);
    })?;
    let player = Me { id, was: PlayerId(hello.was.into()) };
    if heard.send(Heard::Joined { client, player, news }).is_ok() {
        let _ = reader
            .run(|all: Vec<Request>| all.into_iter().all(|request| heard.send(Heard::Said(client, request)).is_ok()));
    }
    let _ = heard.send(Heard::Gone(client));
    Ok(())
}

/// A connection to a server somewhere else.
pub(crate) struct Joined {
    pub load_radius: i32,
    /// What's sent at once goes together. Once it's dropped, the server is told the rest, and then that this client is gone.
    pub requests: Sender<Vec<Request>>,
    pub news: Receiver<News>,
    pub thread: JoinHandle<()>,
}

/// Connect to a server at an address, which may be a name, and have a port. `was` is what the player was known by before
/// there were keys. If it isn't open yet, or they're out, this waits until they're let in. Others who wait for it to open are
/// told their `name`. `tell` is told what they wait for, and returns whether to go on.
pub(crate) fn join(
    address: &str,
    key: &Key,
    was: PlayerId,
    password: Option<&str>,
    name: &str,
    mut tell: impl FnMut(Wait) -> bool,
) -> Result<Joined, Refusal> {
    let address = address.trim();
    let found = address.to_socket_addrs().or_else(|_| (address, PORT).to_socket_addrs());
    let found: Vec<_> = found.map_err(|_| Refusal::Gone("there's no such address".into()))?.collect();
    let mut connected = Err(Refusal::Gone("there's no such address".into()));
    for at in found {
        connected = TcpStream::connect_timeout(&at, GREETING).map_err(|_| Refusal::Gone("nobody's there".into()));
        if connected.is_ok() {
            break;
        }
    }
    let stream = connected?;
    let greet = || -> io::Result<_> {
        prepare(&stream)?;
        let mut writer = Writer::new(stream.try_clone()?)?;
        writer.send(&Hello { version: told_version(VERSION, VERSION_NAME), was: was.0.try_into().unwrap_or(0) })?;
        let mut reader = Reader::new(stream.try_clone()?, MOST_TOLD)?;
        let mut welcome: Welcome = reader.receive()?;
        if let Welcome::Prove { with, has_password } = welcome
            && (password.is_some() || !has_password)
        {
            let password = password.filter(|_| has_password).map(|password| proof(password, &with));
            writer.send(&Proof { player: key.sign(&with), password, name: name.into() })?;
            welcome = reader.receive()?;
        }
        stream.set_read_timeout(Some(SILENCE))?;
        Ok((writer, reader, welcome))
    };
    let (writer, mut reader, mut welcome) = greet().map_err(|_| Refusal::Gone("there's no world there".into()))?;
    loop {
        let wait = match welcome {
            Welcome::Opens(left, crowd) => Wait::Opens(left, crowd),
            Welcome::Out(left) => Wait::Out(left),
            _ => break,
        };
        if !tell(wait) {
            return Err(GIVEN_UP.to_string().into());
        }
        welcome = reader.receive().map_err(|_| Refusal::Gone("the server stopped before it let you in".into()))?;
    }
    let load_radius = match welcome {
        Welcome::In(load_radius) => load_radius,
        Welcome::Refused(why) => return Err(Refusal::Other(why)),
        Welcome::Starting(part) => {
            return Err(Refusal::Gone(format!("it's still starting up ({part}%). Try again soon")));
        }
        Welcome::Prove { .. } => return Err(Refusal::Password { is_wrong: false }),
        Welcome::Wrong => return Err(Refusal::Password { is_wrong: true }),
        Welcome::Opens(..) | Welcome::Out(_) => unreachable!("it was waited for"),
    };
    let (requests, asked) = std::sync::mpsc::channel();
    let (told, news) = std::sync::mpsc::channel();
    let thread = spawn("requests", move || writer.run(&asked)).map_err(|error| error.to_string())?;
    let listen = move || drop(reader.run(|news: News| told.send(news).is_ok()));
    spawn("news", listen).map_err(|error| error.to_string())?;
    Ok(Joined { load_radius, requests, news, thread })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_password_proves_it() {
        let (with, other) = ([1; 32], [2; 32]);
        assert!(is_proof(&proof("Snow é 1", &with), "Snow é 1", &with));
        assert!(["", "snow é 1", "Snow é 1 "].iter().all(|wrong| !is_proof(&proof(wrong, &with), "Snow é 1", &with)));
        // Whoever overheard it can't use it again.
        assert!(!is_proof(&proof("Snow é 1", &with), "Snow é 1", &other));
    }

    #[test]
    fn those_on_another_version_are_told_which_they_need() {
        let why = |said: &str| wrong_version(said, "12", "0.4.0");
        assert_eq!(why(&told_version("11", "0.3.0")).unwrap(), "it needs version 0.4.0, and you have 0.3.0");
        assert_eq!(why("11").unwrap(), "it needs version 0.4.0, and you have an older one");
        // Only what's in it counts, not what it's called.
        assert!(why(&told_version("12", "dev-1a2b3c4d")).is_none());
    }

    #[test]
    fn a_world_that_is_not_ready_only_says_how_far_it_is() {
        let progress = Arc::new(Progress::default());
        progress.reach(0.4);
        let (heard, _server) = std::sync::mpsc::channel();
        let guard = Guard { password: Some("owl".into()), ..Guard::default() };
        let door = Door::open(0, "", 1, None, guard, progress, heard).unwrap();
        let address = format!("127.0.0.1:{}", door.address.rsplit_once(':').unwrap().1);
        let why = |password| join(&address, &Key::from_secret([41; 32]), PlayerId(0), password, "", |_| true).err();
        // Those who can't come in anyway hear that first.
        assert_eq!(why(None), Some(Refusal::Password { is_wrong: false }));
        assert_eq!(why(Some("elk")), Some(Refusal::Password { is_wrong: true }));
        assert_eq!(why(Some("owl")), Some(Refusal::Gone("it's still starting up (40%). Try again soon".into())));
        door.let_in();
        assert_eq!(why(Some("owl")), None);
    }

    #[test]
    fn those_who_wait_for_the_opening_need_the_world_to_be_ready_only_then() {
        let (heard, _server) = std::sync::mpsc::channel();
        let guard = Guard { opens: Some(SystemTime::now() + Duration::from_millis(500)), ..Guard::default() };
        let door = Door::open(0, "", 1, None, guard, Arc::default(), heard).unwrap();
        let address = format!("127.0.0.1:{}", door.address.rsplit_once(':').unwrap().1);
        let mut waited = false;
        let tell = |_| {
            waited = true;
            true
        };
        let why = join(&address, &Key::from_secret([42; 32]), PlayerId(0), None, "", tell).err();
        assert!(waited && matches!(why, Some(Refusal::Gone(why)) if why.contains("starting up")));
    }

    #[test]
    fn passwords_can_be_typed() {
        assert!(fits_password(" ") && fits_password(&"é".repeat(LONGEST_PASSWORD)));
        assert!(!fits_password("") && !fits_password("a\n") && !fits_password(&"a".repeat(LONGEST_PASSWORD + 1)));
    }
}
