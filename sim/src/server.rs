//! The server: runs a world and saves it, in a thread of its own. `client` is what it talks to: the one here, if it's part
//! of a game, and others through `net`. `Host` is one without a game.
//!
//! Whoever joins from elsewhere loads first. They're told of what's nearest to them, as fast as they take it in, and say
//! so. Meanwhile, nothing happens to their player. Once they have that, they're told so, and play from then on: only then
//! does the client show the world. They're told of the rest while they play. See `Connection::load`.

use crate::chat::{Said, called, checked_message, died};
use crate::chunk::SIZE;
use crate::client::Wait;
use crate::death::Death;
use crate::key::{Key, Me};
use crate::lists::List;
use crate::metrics;
use crate::net::{self, Door, Guard, Joined, Refusal};
use crate::news::{News, Question, Roll, Teller};
use crate::ops::{self, Command, Known, Names, Order};
use crate::overview::Progress;
use crate::rate::Rate;
use crate::regions::Regions;
use crate::worlds::{self, Saver};
use crate::{Action, Advancements, FAR_VIEW, LOAD_RADIUS, Noise, Origin, PlayerId, Rules, Sim, TICK, made};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use taiga_say::say;

const SAVE_INTERVAL: Duration = Duration::from_secs(60);
/// How much faster time goes by while everyone sleeps, and how long that may take each tick, at most.
pub(crate) const SLEEP_SPEED: usize = 40;
pub(crate) const SLEEP_TICK: Duration = Duration::from_millis(12);
/// How many ticks the client of someone alone can be behind before the world waits for it. So if either of them stalls, it
/// goes on from where it was instead of catching up.
pub(crate) const MAX_BEHIND: u64 = 6;
/// With others, the world goes on. A client that's this much behind is told nothing until it has caught up a bit.
const MAX_UNSEEN: u64 = 120;
/// How many chunks that a friend doesn't have to tell them of in a tick, unless they're this much behind. Or all else
/// would have to wait for those.
const CHUNKS: usize = 4;
const BUSY: u64 = 45;
/// How many ticks apart those get one chunk anyway, or they'd walk out of what they know. If that's only as news is long on its
/// way, whoever just joined has all that's around them within half a minute. A chunk is 1 to 2 kB.
const TRICKLE: u64 = 2;
/// The same for what land looks like from afar, which nobody can walk out of.
const FAR_TRICKLE: u64 = 12;
/// The same while they load, when there's nothing else to wait for it, and how much news can be on its way then.
const LOADS: usize = 32;
const LOADS_AHEAD: u64 = 8;
/// Whoever plays is told what land looks like from afar as fast as while they load, or whoever just joined would see no horizon
/// for a minute. But only so much news with that is on its way at once, or all else would wait for it on a slow connection.
const FAR_AHEAD: usize = 4;
/// Steps that are there before they're needed make up for others that come late. If there were some to spare for this many
/// ticks, from here or from afar, they're taken too. More than so many are never left.
const SPARE_TICKS: (u32, u32) = (8, 45);
const MAX_LEFT: usize = 30;
/// Why there's no world if whoever wanted it didn't wait.
pub(crate) const GIVEN_UP: &str = "they didn't wait";
/// What someone who's banned is told, if they were here.
const YOU_ARE_BANNED: &str = "You were banned";
/// After how many ticks a server tells how long they took: 5 seconds of them.
const TOLD_TICKS: u32 = 300;
/// As much as the main thread has on most systems.
const STACK: usize = 8 << 20;

/// What a client sends.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Request {
    /// For each frame, if it's different.
    Frame {
        /// Whether time stands still, if they're alone and the server is part of their game.
        paused: bool,
        /// How much `News` it has taken in.
        seen: u64,
    },
    Act(Action),
    Ask(Question),
    /// Save in the background.
    Save,
    /// Save, and say how that went.
    Finish {
        /// Whether the file isn't needed after that, if it went well. The world goes on, but it's no longer saved, and
        /// friends have to leave.
        leave: bool,
    },
    /// Let others on the network in.
    Open,
    /// Say this to everyone.
    Say(String),
    Command(Command),
    /// Tell whom that can be about.
    Names,
}

/// Which client it is: `HERE`, or a friend's.
pub(crate) type ClientId = u64;
pub(crate) const HERE: ClientId = 0;

pub(crate) enum Heard {
    Said(ClientId, Request),
    Joined {
        client: ClientId,
        player: Me,
        news: Sender<News>,
    },
    /// The whitelist, the ops or the bans have changed.
    Listed,
    Gone(ClientId),
    /// Someone who runs a server without a game wants to know something of its world.
    Asked(Box<dyn FnOnce(&Sim) + Send>),
    /// Save, and stop. Only for a server without a game.
    Stop,
}

/// The world that a server is to run.
pub enum Start {
    /// One that isn't saved, to look at behind the main menu. It only has a few animals, which
    /// are in view.
    Unsaved(Origin),
    /// One on `made` land that isn't saved, which starts far sooner: neither the snow nor the animals of the whole world are
    /// worked out. For tests.
    Made(u32),
    New(PathBuf, Origin, Rules),
    Load(PathBuf),
}

impl Start {
    /// What the world is called.
    fn name(&self) -> String {
        match self {
            Self::Unsaved(_) | Self::Made(_) => String::new(),
            Self::New(file, ..) | Self::Load(file) => worlds::name(file),
        }
    }
}

/// How often whoever waits for a world hears how far it is.
const TELLS: Duration = Duration::from_millis(50);
/// How much of what was said someone is told at once. That's far more than the game shows.
const MOST_SAID: usize = 50;
/// How long to wait for a server elsewhere to say that it has heard everything.
const PATIENCE: Duration = Duration::from_secs(3);

/// How a client reaches its server. Once it's dropped, the server is done with it, and if it's here, altogether, after what
/// it's still saving.
pub(crate) struct Link {
    /// None once it's done with.
    to: Option<To>,
    /// Whether the server is elsewhere, also once it's done with.
    is_far: bool,
    /// What a server elsewhere is yet to be told: see `flush`.
    unsent: Vec<Request>,
    news: Receiver<News>,
    thread: Option<JoinHandle<()>>,
    is_lost: bool,
}

enum To {
    Here(Sender<Heard>),
    Far(Sender<Vec<Request>>),
}

impl Link {
    /// Join a friend's world. Also returns how far around players it's loaded. `name` and `tell` are as for `net::join`.
    pub fn join(
        address: &str,
        key: &Key,
        was: PlayerId,
        password: Option<&str>,
        name: &str,
        tell: impl FnMut(Wait) -> bool,
    ) -> Result<(Self, i32), Refusal> {
        let Joined { load_radius, requests, news, thread } = net::join(address, key, was, password, name, tell)?;
        Ok((Self::of(To::Far(requests), news, Some(thread)), load_radius))
    }

    fn of(to: To, news: Receiver<News>, thread: Option<JoinHandle<()>>) -> Self {
        Self { is_far: matches!(to, To::Far(_)), to: Some(to), unsent: Vec::new(), news, thread, is_lost: false }
    }

    pub fn is_far(&self) -> bool {
        self.is_far
    }

    /// Whether a server elsewhere is gone, or can't be reached any more.
    pub fn is_lost(&self) -> bool {
        self.is_lost
    }

    /// Elsewhere, it only gets there after `flush`.
    pub fn send(&mut self, request: Request) {
        match &self.to {
            Some(To::Here(to)) => {
                if to.send(Heard::Said(HERE, request)).is_err() {
                    self.fail();
                }
            }
            Some(To::Far(_)) => self.unsent.push(request),
            None => {}
        }
    }

    /// Send a server elsewhere what it's yet to be told, all at once, as every packet takes more than what's in most.
    pub fn flush(&mut self) {
        if let Some(To::Far(to)) = &self.to
            && !self.unsent.is_empty()
        {
            // If it's lost, that's noticed when no news comes.
            let _ = to.send(std::mem::take(&mut self.unsent));
        }
    }

    /// What has come since the last time.
    pub fn receive(&mut self) -> Vec<News> {
        let mut all = Vec::new();
        loop {
            match self.news.try_recv() {
                Ok(news) => all.push(news),
                Err(TryRecvError::Empty) => return all,
                Err(TryRecvError::Disconnected) => {
                    if !self.is_far() {
                        self.fail();
                    }
                    self.is_lost = true;
                    return all;
                }
            }
        }
    }

    /// Wait for some. None if it's lost.
    pub fn wait(&mut self) -> Option<News> {
        match self.news.recv() {
            Ok(news) => Some(news),
            Err(_) if self.is_far() => {
                self.is_lost = true;
                None
            }
            Err(_) => self.fail(),
        }
    }

    /// The same, but not for long if it's from elsewhere.
    pub fn wait_a_bit(&mut self) -> Option<News> {
        if self.is_far() { self.news.recv_timeout(PATIENCE).ok() } else { self.wait() }
    }

    /// Be done with a server elsewhere. What it was told last still gets there.
    pub fn hang_up(&mut self) {
        self.flush();
        if self.is_far() {
            (self.to, self.is_lost) = (None, true);
        }
    }

    /// The server here is gone, so go down with it.
    fn fail(&mut self) -> ! {
        match self.thread.take().map(JoinHandle::join) {
            Some(Err(panic)) => std::panic::resume_unwind(panic),
            _ => unreachable!("a server goes on until its client is gone"),
        }
    }
}

#[cfg(test)]
impl Link {
    /// One to a server that a test runs, as if that were elsewhere or not.
    pub fn new(is_far: bool) -> (Self, Receiver<Vec<Request>>, Receiver<Heard>, Sender<News>) {
        let ((requests, asked), (here, heard), (told, news)) = (channel(), channel(), channel());
        let to = if is_far { To::Far(requests) } else { To::Here(here) };
        (Self::of(to, news, None), asked, heard, told)
    }
}

impl Drop for Link {
    /// Lets it finish, so that the world can be opened again.
    fn drop(&mut self) {
        self.flush();
        let Some(To::Here(to)) = self.to.take() else { return };
        let _ = to.send(Heard::Gone(HERE));
        drop(to);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Run a world from now on. Waits until it's there, with its animals. The first news is all that's known of it.
/// `player` is who plays it. `tell` is told how far it is, of 100, and returns whether to go on.
pub(crate) fn start(
    start: Start,
    load_radius: i32,
    player: Me,
    mut tell: impl FnMut(u8) -> bool,
) -> Result<Link, String> {
    let progress = Arc::new(Progress::default());
    let seen = progress.clone();
    let (requests, heard) = channel();
    let (told, news) = channel();
    let (opened, opening) = channel();
    let door = requests.clone();
    let run = move || match open(start, load_radius, &progress) {
        Ok((mut sim, saver)) => {
            sim.claim(player);
            sim.start_as(player.id);
            let mut server = Server::of(sim, saver, told);
            server.heard = Some(door);
            server.tell(&[]);
            let _ = opened.send(Ok(()));
            // Saving it was up to the client.
            let _ = server.run(&heard);
        }
        Err(error) => {
            let _ = opened.send(Err(error));
        }
    };
    let thread = spawn(run)?;
    let mut link = Link::of(To::Here(requests), news, Some(thread));
    loop {
        match opening.recv_timeout(TELLS) {
            Ok(opened) => return opened.map(|()| link),
            Err(RecvTimeoutError::Timeout) if tell(seen.percent()) => {}
            // It still ends by itself, so that the file can be opened again.
            Err(RecvTimeoutError::Timeout) => seen.cancel(),
            Err(RecvTimeoutError::Disconnected) => link.fail(),
        }
    }
}

fn spawn<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> Result<JoinHandle<T>, String> {
    let thread = std::thread::Builder::new().name("server".into()).stack_size(STACK).spawn(run);
    thread.map_err(|error| error.to_string())
}

/// If less of it is to be loaded than usual, as in tests, there's no far view either, and no wild animals.
fn open(start: Start, load_radius: i32, progress: &Progress) -> Result<(Sim, Option<Saver>), String> {
    let is_played = !matches!(start, Start::Unsaved(_));
    let new = if let Start::New(file, ..) = &start { Some(file.clone()) } else { None };
    let (mut sim, saver) = match start {
        Start::Unsaved(origin) => {
            let mut sim = Sim::to_play(origin, load_radius);
            sim.put_some_in_view();
            (sim, None)
        }
        Start::Made(seed) => return Ok((made::sim(seed, load_radius), None)),
        Start::New(file, origin, rules) => {
            let mut sim = Sim::to_play(origin, load_radius);
            sim.rules = rules;
            // There may be some of another world that was there.
            rules.write(&file)?;
            sim.populations.keep_beside(&file);
            (sim, Some(Saver::new(file, None)))
        }
        Start::Load(file) => worlds::open(&file, load_radius).map(|(sim, saver)| (sim, Some(saver)))?,
    };
    sim.keep_weather();
    if load_radius >= LOAD_RADIUS {
        sim.world.see_far(FAR_VIEW / SIZE);
        if is_played && sim.set_up_animals(progress).is_none() {
            // That's all that there may be of a new one yet.
            for file in new.iter().flat_map(|file| [Rules::file(file), Regions::beside(file)]) {
                let _ = std::fs::remove_file(file);
            }
            return Err(GIVEN_UP.into());
        }
    }
    Ok((sim, saver))
}

/// A server without a game, which others can join by its address, if its `Guard` lets them in. While nobody's there,
/// the world stands still.
pub struct Host {
    /// What others on the same network can reach it by.
    pub address: String,
    to: Sender<Heard>,
    /// How far the world is with getting ready.
    progress: Arc<Progress>,
    /// Says what day it is, as `Sim::day`, once it's ready, or why it can't be.
    opening: Receiver<Result<u32, String>>,
    thread: JoinHandle<Result<(), String>>,
}

impl Host {
    /// Whoever comes before the world is ready, which can take long, is told that it's starting up: see `ready`.
    /// `most_public` is how many public waypoints each player can have, and `ticks` is what to do with how long ticks took,
    /// every few seconds.
    pub fn start(
        start: Start,
        load_radius: i32,
        port: u16,
        guard: Guard,
        most_public: u32,
        advancements: Advancements,
        ticks: Option<fn(&Took)>,
    ) -> Result<Self, String> {
        let (to, heard) = channel();
        let (opened, opening) = channel();
        let door = to.clone();
        let progress = Arc::new(Progress::default());
        let door = Door::open(port, &start.name(), load_radius, None, guard, progress.clone(), door)?;
        let address = door.address.clone();
        let (heard_by, seen) = (to.clone(), progress.clone());
        let run = move || {
            let begin = || -> Result<Server, String> {
                let (mut sim, mut saver) = open(start, load_radius, &seen)?;
                sim.most_public = most_public;
                sim.advancements = advancements;
                // Better to know now if it can't be.
                saver.as_mut().map_or(Ok(()), |saver| saver.finish(&mut sim))?;
                // There are no ticks until someone comes.
                metrics::count_animals(&sim.entities.animals);
                metrics::FAR_DRAGONS.set(sim.animals.ecology.dragons.len() as u64);
                let mut server = Server::apart(sim, saver);
                server.heard = Some(heard_by);
                server.tells_ticks = ticks;
                server.door = Some(door);
                server.let_in();
                Ok(server)
            };
            match begin() {
                Ok(server) => {
                    let _ = opened.send(Ok(server.sim.day()));
                    server.run(&heard)
                }
                Err(error) => {
                    let was_stopped = error == GIVEN_UP;
                    let why = if was_stopped { "it was stopped before its world was ready".into() } else { error };
                    let _ = opened.send(Err(why));
                    Ok(())
                }
            }
        };
        let thread = spawn(run)?;
        Ok(Self { address, to, progress, opening, thread })
    }

    /// Wait until others can join, which is once the world has its animals. Call it once. Returns what day it is there.
    pub fn ready(&self) -> Result<u32, String> {
        self.opening.recv().map_err(|_| "it crashed")?
    }

    /// Call this to have everyone leave, save the world, and stop. If the world isn't ready yet, it's given up.
    pub fn stopper(&self) -> impl Fn() + Send + 'static {
        let (to, progress) = (self.to.clone(), self.progress.clone());
        move || {
            progress.cancel();
            // It may have stopped already.
            drop(to.send(Heard::Stop));
        }
    }

    /// How to ask about its world while it runs.
    pub fn asker(&self) -> Asker {
        Asker(self.to.clone())
    }

    /// Wait until it has stopped. Returns how saving went.
    pub fn wait(self) -> Result<(), String> {
        self.thread.join().unwrap_or_else(|_| Err("it crashed".into()))
    }
}

/// Asks a `Host` about its world, also while nobody's there.
#[derive(Clone)]
pub struct Asker(Sender<Heard>);

impl Asker {
    /// Waits until this was found out, between two ticks. It holds up the next one, so it has to be quick. It's `None` if the
    /// server has stopped.
    pub fn ask<T: Send + 'static>(&self, find: impl FnOnce(&Sim) -> T + Send + 'static) -> Option<T> {
        let (tell, told) = channel();
        // They may no longer wait for it.
        let find = move |sim: &Sim| drop(tell.send(find(sim)));
        self.0.send(Heard::Asked(Box::new(find))).ok()?;
        told.recv().ok()
    }
}

/// Whether a tick took longer than there is for one, so that the next is late.
fn is_late(tick: Duration) -> bool {
    tick.as_secs_f32() > TICK
}

/// Add what was said to what someone is yet to be told. If that's a lot, the oldest is dropped, or it could take all memory.
fn hear(untold: &mut Vec<Said>, said: Said) {
    if untold.len() >= MOST_SAID {
        untold.remove(0);
    }
    untold.push(said);
}

/// How long some ticks took.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Took {
    pub ticks: u32,
    pub total: Duration,
    pub longest: Duration,
    /// How many were late.
    pub late: u32,
}

impl Took {
    fn add(&mut self, tick: Duration) {
        self.ticks += 1;
        self.total += tick;
        self.longest = self.longest.max(tick);
        self.late += u32::from(is_late(tick));
    }
}

/// What the log says when someone came or left, with how many play now. The world also goes on for those who still load.
fn logged(what: &str, playing: usize, waits: bool) -> String {
    let now = if waits { "The world waits until someone's there.".into() } else { format!("Playing now: {playing}.") };
    format!("{what} {now}").trim_start().into()
}

/// What to call someone who's here.
fn name_of(sim: &Sim, player: PlayerId) -> String {
    sim.someone(player).map_or_else(String::new, |someone| called(someone.character).into())
}

/// How many chunks to tell a friend of at once, and in the time of how many what land looks like from afar: in the news with this
/// number, when they've yet to take in so much, and so much that told a lot of the latter. `sees_it` is
/// whether any of that is to be seen from where they are.
fn at_once(loading: bool, told: u64, unseen: u64, far_ahead: usize, sees_it: bool) -> (usize, usize) {
    if loading {
        (LOADS, LOADS)
    } else if told > 1 && unseen > BUSY {
        (usize::from(told.is_multiple_of(TRICKLE)), usize::from(told.is_multiple_of(FAR_TRICKLE)))
    } else {
        (CHUNKS, if sees_it && far_ahead < FAR_AHEAD { LOADS } else { CHUNKS })
    }
}

/// What a server knows of a client.
struct Connection {
    client: ClientId,
    player: PlayerId,
    news: Sender<News>,
    /// Whether they don't have what they need to play yet.
    loading: bool,
    teller: Teller,
    /// What the player does that's yet to be done, and how much news they had seen then.
    todo: VecDeque<(Action, u64)>,
    /// How many actions have been done.
    heard: u64,
    /// How many steps were left at least in the last so many ticks, and how many to take besides the next.
    least: usize,
    ticks: u32,
    spare: usize,
    /// Seconds that were skipped here, of less than a tick.
    skipped: f32,
    paused: bool,
    questions: Vec<Question>,
    /// How much news there was, and how much of that the client has taken in.
    told: u64,
    seen: Option<u64>,
    /// The numbers of the news they've yet to take in that told a lot of what land looks like from afar.
    far_ahead: VecDeque<u64>,
    /// How many ticks a second they were last told that there are.
    told_rate: Option<u32>,
    /// What else to tell.
    not_saved: Option<String>,
    finished: Option<Result<(), String>>,
    opened: Option<Result<String, String>>,
    names: Option<Names>,
    /// Why they have to go now.
    sent_away: Option<String>,
    said: Vec<Said>,
    /// Whether others were told that they came.
    has_come: bool,
    /// What they had died of when it was last looked.
    death: Option<Death>,
}

impl Connection {
    fn new(client: ClientId, player: PlayerId, news: Sender<News>) -> Self {
        Self {
            client,
            player,
            news,
            loading: true,
            teller: Teller::default(),
            todo: VecDeque::new(),
            heard: 0,
            least: usize::MAX,
            ticks: 0,
            spare: 0,
            skipped: 0.0,
            paused: false,
            questions: Vec::new(),
            told: 0,
            seen: None,
            far_ahead: VecDeque::new(),
            told_rate: None,
            not_saved: None,
            finished: None,
            opened: None,
            names: None,
            sent_away: None,
            said: Vec::new(),
            // Whose world it is was there before anyone.
            has_come: client == HERE,
            death: None,
        }
    }

    fn unseen(&self) -> u64 {
        self.told - self.seen.unwrap_or(0)
    }

    fn steps_left(&self) -> usize {
        self.todo.iter().filter(|(action, _)| matches!(action, Action::Step { .. })).count()
    }

    /// So many seconds were skipped here. They went on meanwhile, and would be that much ahead from then on.
    fn lose(&mut self, seconds: f32) {
        self.skipped += seconds;
        let ticks = (self.skipped / TICK) as usize;
        self.skipped -= ticks as f32 * TICK;
        self.spare += ticks;
    }

    /// Do what the player did up to and with their next so many steps. They take those in the next tick.
    fn act(&mut self, sim: &mut Sim, mut steps: usize) {
        while steps > 0
            && let Some((action, seen)) = self.todo.pop_front()
        {
            self.heard += 1;
            steps -= usize::from(matches!(action, Action::Step { .. }));
            // There's news for each tick.
            sim.act_seeing(&action, self.told.saturating_sub(seen) as u32);
        }
    }

    /// The same for a tick.
    fn take_steps(&mut self, sim: &mut Sim) {
        let steps = (1 + std::mem::take(&mut self.spare)).max(self.steps_left().saturating_sub(MAX_LEFT));
        self.act(sim, steps);
        self.least = self.least.min(self.steps_left());
        self.ticks += 1;
        if self.ticks == if self.client == HERE { SPARE_TICKS.0 } else { SPARE_TICKS.1 } {
            (self.spare, self.least, self.ticks) = (self.least, usize::MAX, 0);
        }
    }

    /// Whether they're to be told nothing yet, as they're still taking in what they need: either a lot is on its way, or
    /// all that they need.
    fn takes_in(&self, sim: &Sim) -> bool {
        self.loading && self.unseen() > 0 && (self.unseen() >= LOADS_AHEAD || self.teller.has_enough(sim))
    }

    /// Whether they're yet to take in what's nearest to them. Here, everything is shared, and shown as it comes.
    fn lacks(&self, sim: &Sim) -> bool {
        self.client != HERE && (self.unseen() > 0 || !self.teller.has_enough(sim))
    }

    /// How far they are, of 100, if they aren't done with loading.
    fn load(&self, sim: &Sim) -> Option<u8> {
        self.loading.then(|| {
            let (has, all) = self.teller.loaded(sim);
            (99 * has / all.max(1)) as u8
        })
    }

    /// Returns whether they're still there.
    fn tell(&mut self, sim: &Sim, noises: &[Noise], roll: &Roll, rate: Option<u32>) -> bool {
        if self.finished.is_none() && self.sent_away.is_none() && self.takes_in(sim) {
            return true;
        }
        let loading = self.load(sim);
        self.told += 1;
        let seen = self.seen.unwrap_or(0);
        self.far_ahead.retain(|told| *told > seen);
        let most = match self.client {
            HERE => (usize::MAX, usize::MAX),
            _ => at_once(self.loading, self.told, self.unseen(), self.far_ahead.len(), self.teller.lacks_far()),
        };
        if most.1 == LOADS {
            self.far_ahead.push_back(self.told);
        }
        let noises = noises.iter().filter(|noise| noise.foretold != Some(self.player)).copied().collect();
        let mut news = self.teller.tell_with(sim, noises, most, (self.client != HERE).then_some(roll));
        (news.heard, news.loading) = (self.heard, loading);
        news.answers = self.questions.drain(..).map(|question| sim.answer(&question)).collect();
        (news.not_saved, news.finished) = (self.not_saved.take(), self.finished.take());
        (news.opened, news.said) = (self.opened.take(), std::mem::take(&mut self.said));
        (news.names, news.sent_away) = (self.names.take(), self.sent_away.take());
        if self.told_rate != rate {
            (self.told_rate, news.ticks_per_second) = (rate, rate);
        }
        if self.client != HERE {
            news.thin();
        }
        self.news.send(news).is_ok()
    }
}

pub(crate) struct Server {
    pub sim: Sim,
    /// Unless the world isn't saved, or no longer.
    saver: Option<Saver>,
    last_save: Instant,
    /// When the next tick is due, since the start.
    pub next: Duration,
    /// The first is the one here, if there is one.
    connections: Vec<Connection>,
    /// What those elsewhere believe of the animals.
    roll: Roll,
    /// How friends' clients can say something.
    heard: Option<Sender<Heard>>,
    door: Option<Door>,
    /// How long time may go by faster for in each tick while everyone sleeps.
    pub sleep_tick: Duration,
    /// How long ticks took lately, and who's told of that.
    took: Took,
    tells_ticks: Option<fn(&Took)>,
    /// How many there are a second, which everyone's told.
    rate: Rate,
}

impl Server {
    /// `news` is for the client here.
    pub fn of(sim: Sim, saver: Option<Saver>, news: Sender<News>) -> Self {
        Self { connections: vec![Connection::new(HERE, sim.entities.me.id, news)], ..Self::empty(sim, saver) }
    }

    /// One without a client here.
    pub fn apart(mut sim: Sim, saver: Option<Saver>) -> Self {
        sim.part(sim.entities.me.id);
        sim.goes_on = true;
        Self::empty(sim, saver)
    }

    fn empty(sim: Sim, saver: Option<Saver>) -> Self {
        let connections = Vec::new();
        Self {
            sim,
            saver,
            last_save: Instant::now(),
            next: Duration::ZERO,
            connections,
            roll: Roll::default(),
            heard: None,
            door: None,
            sleep_tick: SLEEP_TICK,
            took: Took::default(),
            tells_ticks: None,
            rate: Rate::default(),
        }
    }

    fn here(&self) -> Option<&Connection> {
        self.connections.first().filter(|c| c.client == HERE)
    }

    /// Until the client here is gone, or it's told to stop. Returns how saving went then.
    fn run(mut self, heard: &Receiver<Heard>) -> Result<(), String> {
        let start = Instant::now();
        loop {
            let first = match heard.recv_timeout(self.wait(start.elapsed())) {
                Ok(heard) => Some(heard),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
            // All that a tick goes by is to be as new as can be.
            for heard in first.into_iter().chain(heard.try_iter()) {
                match heard {
                    Heard::Gone(HERE) => return Ok(()),
                    Heard::Stop => return self.stop(),
                    _ => self.hear(heard),
                }
            }
            self.sim.world.pace.begin(start + self.next + Duration::from_secs_f32(TICK));
            if self.pass(start.elapsed()) {
                self.sim.world.pace.end();
            }
        }
    }

    /// Have everyone leave, and save.
    fn stop(&mut self) -> Result<(), String> {
        self.door = None;
        self.part_all();
        self.finish_saving()
    }

    /// Have all but the client here leave.
    fn part_all(&mut self) {
        let friends: Vec<_> = self.connections.iter().map(|c| c.client).filter(|client| *client != HERE).collect();
        friends.into_iter().for_each(|client| self.part(client));
    }

    fn finish_saving(&mut self) -> Result<(), String> {
        self.last_save = Instant::now();
        self.saver.as_mut().map_or(Ok(()), |saver| saver.finish(&mut self.sim))
    }

    fn open_door(&mut self, port: u16, guard: Guard) -> Result<(), String> {
        if self.door.is_none()
            && let Some(heard) = &self.heard
        {
            let name = self.saver.as_ref().map_or("", |saver| &saver.name);
            let inside = self.here().map(|c| c.player);
            self.door = Some(Door::open(
                port,
                name,
                self.sim.world.load_radius(),
                inside,
                guard,
                Arc::default(),
                heard.clone(),
            )?);
            self.let_in();
        }
        Ok(())
    }

    /// Whether they're on the whitelist, if there is one, and not banned.
    fn lets_in(&self, player: PlayerId) -> bool {
        let Some(door) = &self.door else { return true };
        door.listed.as_ref().is_none_or(|listed| listed.has(player)) && !self.is_banned(player)
    }

    fn is_banned(&self, player: PlayerId) -> bool {
        self.door.as_ref().and_then(|door| door.banned.as_ref()).is_some_and(|banned| banned.has(player))
    }

    /// The files that say who may do what have changed: some may have to go, and others are ops now, or no longer.
    fn heed_lists(&mut self) {
        let off = |c: &&Connection| c.client != HERE && !self.lets_in(c.player);
        let off: Vec<_> = self.connections.iter().filter(off).map(|c| (c.client, c.player)).collect();
        for (client, player) in off {
            if self.is_banned(player) {
                self.send_away(client, YOU_ARE_BANNED);
            } else {
                self.part(client);
            }
        }
        let players: Vec<_> = self.connections.iter().map(|c| c.player).collect();
        players.into_iter().for_each(|player| self.heed_op(player));
    }

    /// Find out whether someone who's here is an op.
    fn heed_op(&mut self, player: PlayerId) {
        let is_op = self.door.as_ref().and_then(|door| door.ops.as_ref()).is_some_and(|ops| ops.has(player));
        self.sim.as_player(player, |sim| sim.set_op(is_op));
    }

    /// Tell a client why it has to go, and have it do so.
    fn send_away(&mut self, client: ClientId, why: &str) {
        if let Some(i) = self.connections.iter().position(|c| c.client == client) {
            self.connections[i].sent_away = Some(why.into());
            self.tell_one(i, &[]);
        }
        self.part(client);
    }

    /// The same for someone who may not even be here. Everyone else is told this instead of that they left.
    fn throw_out(&mut self, player: PlayerId, why: &str, told: &str) {
        if let Some(connection) = self.connections.iter_mut().find(|c| c.client != HERE && c.player == player) {
            connection.has_come = false;
            let client = connection.client;
            self.send_away(client, why);
        }
        self.log(told);
        self.say(Said::Event(told.into()));
    }

    /// Everyone who ever played here.
    fn known(&self) -> Vec<Known> {
        self.sim.whereabouts_of_all().into_iter().map(Known::from).collect()
    }

    /// Whom someone's commands can be about, as far as they're to know.
    fn names_for(&mut self, player: PlayerId) -> Names {
        let (has_cheats, is_op) =
            self.sim.as_player(player, |sim| (sim.has_cheats(), sim.entities.me.is_op)).unwrap_or_default();
        let sorted = |names: Vec<String>| {
            let names: std::collections::BTreeSet<_> = names.into_iter().filter(|name| !name.is_empty()).collect();
            names.into_iter().collect::<Vec<_>>()
        };
        let known = if has_cheats { self.known() } else { Vec::new() };
        let here = known.iter().filter(|known| known.is_here).map(|known| known.name.clone()).collect();
        let listed = |list: Option<&List>| {
            let all = list.filter(|_| is_op).map(List::all).unwrap_or_default();
            sorted(all.into_iter().map(|(_, name)| name).collect())
        };
        let door = self.door.as_ref();
        Names {
            here: sorted(here),
            ops: listed(door.and_then(|door| door.ops.as_ref())),
            banned: listed(door.and_then(|door| door.banned.as_ref())),
            known: sorted(known.into_iter().map(|known| known.name).collect()),
        }
    }

    /// Do what a player says after a slash, or say why not.
    fn obey(&mut self, player: PlayerId, Command { order, who }: &Command) -> Result<(), String> {
        let (has_cheats, is_op) =
            self.sim.as_player(player, |sim| (sim.has_cheats(), sim.entities.me.is_op)).unwrap_or_default();
        if order.is_for_ops() && !is_op {
            return Err("Only ops can do that.".into());
        }
        if !has_cheats {
            return Err("Cheats are off.".into());
        }
        let known = self.known();
        match order {
            Order::Spawn => {
                let kind = ops::kind(who)?;
                self.sim.as_player(player, |sim| sim.spawn(kind));
            }
            Order::Teleport => {
                let (who, to) = ops::pair(who, player, &known)?;
                if who.id == to.id {
                    return Err(format!("{} is there already.", who.name));
                }
                if who.is_dead {
                    return Err(format!("{} is dead.", who.name));
                }
                self.sim.teleport(who.id, to.id);
                for connection in self.connections.iter_mut().filter(|c| c.player == who.id) {
                    connection.loading = true;
                }
            }
            Order::Kill | Order::Kick => {
                let here: Vec<_> = known.into_iter().filter(|known| known.is_here).collect();
                let who = ops::one(who, &here, "isn't here")?;
                if *order == Order::Kick {
                    self.throw_out(who.id, "You were kicked", &format!("{} was kicked.", who.name));
                } else if who.is_dead {
                    return Err(format!("{} is dead already.", who.name));
                } else if self.sim.as_player(who.id, |sim| sim.strike_down()) != Some(true) {
                    return Err(format!("{} is still joining.", who.name));
                }
            }
            Order::Ban | Order::Op => {
                let list = self.list(*order)?;
                // By their ID, also those who are yet to come. Old ones are as short as a name can be.
                let id = who.trim().parse::<PlayerId>().ok().filter(|id| !id.is_old());
                let stranger = id.filter(|id| known.iter().all(|known| known.id != *id));
                let stranger = stranger.map(|id| Known::listed(id, String::new()));
                let who = match &stranger {
                    Some(stranger) => stranger,
                    None => ops::one(who, &known, "hasn't played here")?,
                };
                let name = if who.name.is_empty() { "Someone" } else { &who.name };
                if who.id.is_old() {
                    return Err(format!("{name} hasn't been here since players have IDs."));
                }
                let is_ban = *order == Order::Ban;
                if list.has(who.id) {
                    return Err(format!("{name} is {} already.", if is_ban { "banned" } else { "an op" }));
                }
                list.add(who.id, &who.name)?;
                if is_ban {
                    self.throw_out(who.id, YOU_ARE_BANNED, &format!("{name} was banned."));
                }
                self.heed_lists();
            }
            Order::Unban | Order::Deop => {
                let list = self.list(*order)?;
                // By what they're called there, or by now.
                let named = list.all().into_iter().map(|(id, name)| Known::listed(id, name));
                let all: Vec<_> = named.chain(known.into_iter().filter(|known| list.has(known.id))).collect();
                let is_not = if *order == Order::Unban { "isn't banned" } else { "isn't an op" };
                list.remove(ops::one(who, &all, is_not)?.id)?;
                self.heed_lists();
            }
        }
        Ok(())
    }

    /// What a command changes.
    fn list(&self, order: Order) -> Result<List, String> {
        let door = self.door.as_ref();
        let list = door
            .and_then(|door| if matches!(order, Order::Op | Order::Deop) { &door.ops } else { &door.banned }.clone());
        list.ok_or_else(|| "This world has no such list.".into())
    }

    /// How long there's nothing to do for, unless a client says something.
    fn wait(&self, now: Duration) -> Duration {
        if self.waits() { Duration::MAX } else { self.next.saturating_sub(now) }
    }

    /// It's this long since the start. If that's time for a tick, do it, and tell of it. Returns whether it was.
    pub fn pass(&mut self, now: Duration) -> bool {
        if !self.wait(now).is_zero() {
            return false;
        }
        let tick = Duration::from_secs_f32(TICK);
        self.rate.count(now);
        self.next += tick;
        if now > self.next + tick * MAX_BEHIND as u32 {
            // Only as far as the client here has already gone, after the step that this tick takes.
            let next = now.saturating_sub(tick * self.steps_left().saturating_sub(1) as u32);
            let late = std::mem::replace(&mut self.next, next);
            let lost = self.next.saturating_sub(late).as_secs_f32();
            // Before the tick, which takes the steps that came meanwhile.
            for connection in &mut self.connections {
                self.sim.as_player(connection.player, |sim| sim.entities.me.hands.limits.wait(lost));
                if connection.client != HERE {
                    connection.lose(lost);
                }
            }
        }
        let start = Instant::now();
        self.tick();
        let took = start.elapsed();
        metrics::TICK.add(took);
        metrics::LATE.add(u64::from(is_late(took)));
        metrics::ALL_ASLEEP.set(u64::from(self.sim.all_sleep()));
        metrics::count_animals(&self.sim.entities.animals);
        metrics::CHUNKS_LOADED.set(self.sim.world.chunks.count() as u64);
        if let Some(tell) = self.tells_ticks {
            self.took.add(took);
            if self.took.ticks == TOLD_TICKS {
                tell(&std::mem::take(&mut self.took));
            }
        }
        true
    }

    /// Whether nobody's there, or the client here is too far behind, or hasn't drawn anything yet. With others, that's no
    /// reason to wait.
    pub fn waits(&self) -> bool {
        match self.here() {
            Some(here) => self.sim.is_alone() && (here.seen.is_none() || here.unseen() >= MAX_BEHIND),
            None => self.connections.is_empty(),
        }
    }

    pub fn steps_left(&self) -> usize {
        self.here().map_or(0, Connection::steps_left)
    }

    pub fn hear(&mut self, heard: Heard) {
        match heard {
            Heard::Said(client, request) => {
                if let Some(i) = self.connections.iter().position(|c| c.client == client) {
                    self.answer(i, request);
                }
            }
            // They may have been taken off it since they were let in.
            Heard::Joined { player, .. } if !self.lets_in(player.id) => {}
            Heard::Joined { client, player, news } => {
                self.sim.claim(player);
                let player = player.id;
                // They may come back before it's known that they were gone. Then, for others, they always were there.
                let before = self.connections.iter().position(|c| c.client != HERE && c.player == player);
                let has_come = before.is_some_and(|i| self.connections[i].has_come);
                if let Some(i) = before {
                    self.take_out(i);
                }
                self.sim.join(player);
                // Also if they were only cut off: they may have missed it.
                self.sim.tell_again_who_starves();
                self.heed_op(player);
                // Until they have what's nearest to them, even if it's loaded here.
                let death = self.sim.as_player(player, |sim| {
                    sim.come_back();
                    sim.entities.me.arriving = true;
                    sim.entities.me.death
                });
                if self.connections.is_empty() {
                    self.sim.world.chunks.wait_from_now();
                    // There were no ticks while nobody was there.
                    self.rate = Rate::default();
                }
                let connection = Connection::new(client, player, news);
                self.connections.push(Connection { has_come, death: death.flatten(), ..connection });
                metrics::PLAYERS.set(self.connections.len() as u64);
                self.tell_one(self.connections.len() - 1, &[]);
            }
            Heard::Gone(client) => self.part(client),
            Heard::Listed => self.heed_lists(),
            Heard::Asked(find) => find(&self.sim),
            // That's up to `run`.
            Heard::Stop => {}
        }
    }

    /// Forget a connection, once all that came from it is done. Returns whose it was.
    fn take_out(&mut self, i: usize) -> PlayerId {
        let mut connection = self.connections.remove(i);
        metrics::PLAYERS.set(self.connections.len() as u64);
        if self.connections.is_empty() {
            // The world stands still, so nothing would tell that they're done, or that nobody sleeps any more.
            metrics::CHUNKS_WAITING.set(0);
            metrics::ALL_ASLEEP.set(0);
        }
        self.sim.as_player(connection.player, |sim| connection.act(sim, usize::MAX));
        connection.player
    }

    /// The world is ready, so whoever comes from now on can be let in. The door has to know before that who's out.
    fn let_in(&self) {
        self.tell_door();
        if let Some(door) = &self.door {
            door.let_in();
        }
    }

    /// Tell whoever lets players in who's out.
    fn tell_door(&self) {
        if let Some(door) = &self.door {
            door.outs.set(self.sim.deaths_of_players());
        }
    }

    /// A friend is gone, or has to go.
    fn part(&mut self, client: ClientId) {
        // They may try to come back as soon as they hear of it.
        self.tell_door();
        let Some(i) = self.connections.iter().position(|c| c.client == client && client != HERE) else { return };
        let (has_come, death) = (self.connections[i].has_come, self.connections[i].death);
        let player = self.take_out(i);
        // Who has to go because of that is gone before the next tick would say it.
        let died_of = self.sim.as_player(player, |sim| Some((sim.entities.me.death?, sim.entities.me.killer.clone())));
        if let Some((of, killer)) = died_of.flatten().filter(|_| death.is_none() && has_come) {
            self.say(Said::Event(died(&name_of(&self.sim, player), of, killer.as_deref())));
        }
        let left = has_come.then(|| format!("{} left.", name_of(&self.sim, player)));
        self.sim.part(player);
        if let Some(left) = left {
            self.log(&left);
            self.say(Said::Event(left));
        } else if self.connections.is_empty() {
            // The last to go was still loading, so it wasn't said that they came.
            self.log("");
        }
        if self.connections.is_empty()
            && let Err(error) = self.finish_saving()
        {
            say!("Couldn't save: {error}");
        }
    }

    /// Tell everyone who's here.
    fn say(&mut self, said: Said) {
        self.connections.iter_mut().for_each(|c| hear(&mut c.said, said.clone()));
    }

    /// Say what happened, if it's a server without a game.
    fn log(&self, what: &str) {
        if self.here().is_none() {
            let playing = self.connections.iter().filter(|c| c.has_come).count();
            say!("{}", logged(what, playing, self.connections.is_empty()));
        }
    }

    /// The client with this number here says something.
    fn answer(&mut self, i: usize, request: Request) {
        let connection = &mut self.connections[i];
        let is_here = connection.client == HERE;
        match request {
            Request::Frame { paused, seen } => {
                (connection.paused, connection.seen) = (paused, Some(seen.min(connection.told)))
            }
            Request::Act(action) => connection.todo.push_back((action, connection.seen.unwrap_or(connection.told))),
            Request::Ask(question) => connection.questions.push(question),
            Request::Finish { .. } if !is_here => {
                connection.finished = Some(Ok(()));
                self.tell_one(i, &[]);
            }
            Request::Save if is_here => self.save(),
            Request::Finish { leave } => {
                // Whatever they did before that is to be saved too.
                for connection in &mut self.connections {
                    self.sim.as_player(connection.player, |sim| {
                        connection.act(sim, usize::MAX);
                        if sim.has_steps() {
                            sim.catch_up();
                        }
                    });
                }
                let finished = self.finish_saving();
                if leave && finished.is_ok() {
                    // So that it can be opened again.
                    self.saver = None;
                    self.door = None;
                    self.part_all();
                }
                self.connections[i].finished = Some(finished);
                self.tell_one(i, &[]);
            }
            Request::Open if is_here => {
                let opened = self.open_door(net::PORT, Guard::default());
                let address = self.door.as_ref().map(|door| door.address.clone()).unwrap_or_default();
                self.connections[i].opened = Some(opened.map(|()| address));
            }
            Request::Say(text) => {
                let name = name_of(&self.sim, connection.player);
                if let Some(text) = checked_message(&text) {
                    self.say(Said::Message { name, text });
                }
            }
            Request::Command(command) => {
                let (client, player) = (connection.client, connection.player);
                if let Err(why) = self.obey(player, &command)
                    && let Some(connection) = self.connections.iter_mut().find(|c| c.client == client)
                {
                    hear(&mut connection.said, Said::Event(why));
                }
            }
            Request::Names => {
                let player = connection.player;
                self.connections[i].names = Some(self.names_for(player));
            }
            Request::Save | Request::Open => {}
        }
    }

    pub fn tick(&mut self) {
        // Someone alone in a world of their own sees what became of them.
        let is_alone = self.connections.len() == 1 && self.here().is_some();
        let (mut said, mut joined, mut has_died) = (Vec::new(), Vec::new(), false);
        for connection in &mut self.connections {
            let death = self.sim.as_player(connection.player, |sim| {
                // Before they start again.
                let death = sim.entities.me.death.map(|death| (death, sim.entities.me.killer.clone()));
                connection.take_steps(sim);
                death
            });
            let name = || name_of(&self.sim, connection.player);
            // What they're called is the first that their client says.
            if !connection.has_come && connection.heard > 0 {
                connection.has_come = true;
                let what = format!("{} joined.", name());
                joined.push(what.clone());
                said.push(Said::Event(what));
            }
            let death = death.flatten();
            if let Some((of, killer)) = death.as_ref().filter(|_| connection.death.is_none() && !is_alone) {
                said.push(Said::Event(died(&name(), *of, killer.as_deref())));
            }
            has_died |= death.is_some() && connection.death.is_none();
            connection.death = death.map(|d| d.0);
        }
        if has_died {
            // Those whose connection is stuck aren't sent away yet, but may already be coming back.
            self.tell_door();
        }
        joined.iter().for_each(|what| self.log(what));
        said.into_iter().for_each(|said| self.say(said));
        let mut noises = Vec::new();
        if self.sim.is_alone() && self.here().is_some_and(|here| here.paused) && !self.sim.has_steps() {
            self.sim.pause();
        } else {
            let start = Instant::now();
            self.sim.pass();
            noises.extend_from_slice(&self.sim.noises);
            for _ in 1..SLEEP_SPEED {
                if !self.sim.all_sleep() || start.elapsed() > self.sleep_tick {
                    break;
                }
                self.sim.pass();
                // Asleep, it would all be heard at once.
                if !self.sim.all_sleep() {
                    noises.extend_from_slice(&self.sim.noises);
                }
            }
            for what in std::mem::take(&mut self.sim.to_say) {
                self.say(Said::Event(what));
            }
            if self.last_save.elapsed() > SAVE_INTERVAL {
                self.save();
            }
        }
        let mut lap = metrics::Lap::start();
        if let Some(Err(error)) = self.saver.as_mut().and_then(|saver| saver.poll(&mut self.sim)) {
            match self.connections.first_mut().filter(|c| c.client == HERE) {
                Some(here) => here.not_saved = Some(error),
                None => say!("Couldn't save: {error}"),
            }
        }
        lap.end(&metrics::SAVING);
        self.tell(&noises);
        lap.end(&metrics::TELLING);
    }

    /// Tell everyone what's new, but those who are still busy with what was.
    pub fn tell(&mut self, noises: &[Noise]) {
        if self.connections.iter().any(|c| c.client != HERE) {
            self.roll.update(&self.sim.entities.animals, self.sim.ticks);
        }
        for i in (0..self.connections.len()).rev() {
            if self.connections[i].unseen() < MAX_UNSEEN {
                self.tell_one(i, noises);
            } else {
                self.connections[i].teller.miss(&self.roll);
            }
        }
    }

    fn tell_one(&mut self, i: usize, noises: &[Noise]) {
        let (roll, rate) = (&self.roll, self.rate.per_second());
        let connection = &mut self.connections[i];
        let is_there = self.sim.as_player(connection.player, |sim| {
            sim.count_down();
            if connection.loading && !connection.lacks(sim) {
                sim.touch_down();
                connection.loading = sim.entities.me.arriving;
            }
            // Who dies in a hardcore world has to go, unless it's run by their game. They hear what of first.
            let is_out = sim.entities.me.out_for > 0 && connection.client != HERE && !connection.loading;
            connection.tell(sim, noises, roll, rate) && !is_out
        });
        if is_there != Some(true) {
            self.part(self.connections[i].client);
        }
    }

    fn save(&mut self) {
        self.last_save = Instant::now();
        let mut lap = metrics::Lap::start();
        if let Some(saver) = &mut self.saver {
            saver.start(&mut self.sim);
        }
        lap.end(&metrics::SAVING);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_that_was_said_waits_for_who_is_behind() {
        let mut untold = Vec::new();
        (0..1000).for_each(|i| hear(&mut untold, Said::Event(i.to_string())));
        assert_eq!(untold.len(), MOST_SAID);
        assert_eq!(untold.last(), Some(&Said::Event("999".into())));
    }

    #[test]
    fn the_log_says_who_came_or_left_and_how_many_are_there() {
        assert_eq!(logged("Zoë joined.", 2, false), "Zoë joined. Playing now: 2.");
        assert_eq!(logged("Zoë left.", 0, true), "Zoë left. The world waits until someone's there.");
        // Someone else still loads, and then gives up.
        assert_eq!(logged("Zoë left.", 0, false), "Zoë left. Playing now: 0.");
        assert_eq!(logged("", 0, true), "The world waits until someone's there.");
    }

    #[test]
    fn who_keeps_up_soon_sees_the_horizon_and_who_does_not_is_told_less() {
        assert_eq!(at_once(true, 5, 5, 5, false), (LOADS, LOADS));
        // They just got in.
        assert_eq!(at_once(false, 20, 3, 3, true), (CHUNKS, LOADS));
        // Others went somewhere, out of sight.
        assert_eq!(at_once(false, 20, 3, 3, false), (CHUNKS, CHUNKS));
        assert_eq!(at_once(false, 20, 5, FAR_AHEAD, true), (CHUNKS, CHUNKS));
        let busy = [0, TRICKLE, TRICKLE + 1].map(|more| at_once(false, FAR_TRICKLE * 9 + more, BUSY + 1, 0, true));
        assert_eq!(busy, [(1, 1), (1, 0), (0, 0)]);
    }

    #[test]
    fn who_is_far_away_has_all_around_them_within_half_a_minute() {
        // So much is always on its way if it takes a second there and back.
        let told: usize = (0..1800).map(|told| at_once(false, told, 60, 0, true).0).sum();
        let needed = crate::ChunkPos::new(0, 0).within(LOAD_RADIUS).len();
        assert!(told >= needed, "{told} of {needed}");
    }

    #[test]
    fn ticks_are_late_once_they_take_longer_than_there_is() {
        let mut took = Took::default();
        [4, 16, 17].into_iter().for_each(|ms| took.add(Duration::from_millis(ms)));
        let ms = Duration::from_millis;
        assert_eq!(took, Took { ticks: 3, total: ms(37), longest: ms(17), late: 1 });
    }
}
