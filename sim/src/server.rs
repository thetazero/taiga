//! The server: runs a world and saves it, in a thread of its own. `client` is what it talks to.

use crate::news::{News, Question, Teller};
use crate::worlds::{self, Saver};
use crate::{Action, ChunkPos, Input, Sim, TICK};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const SAVE_INTERVAL: Duration = Duration::from_secs(60);
/// How much faster time goes by while the player sleeps, and how long that may take each tick, at most.
const SLEEP_SPEED: usize = 40;
const SLEEP_TICK: Duration = Duration::from_millis(12);
/// How many ticks the client can be behind before the world waits for it. So if either of them stalls, it goes on from
/// where it was instead of catching up.
pub(crate) const MAX_BEHIND: u64 = 6;
/// As much as the main thread has on most systems.
const STACK: usize = 8 << 20;

/// What a client sends.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Request {
    /// For each frame.
    Frame {
        /// Whether time stands still.
        paused: bool,
        /// How much `News` it has taken in.
        seen: u64,
    },
    Act(Action),
    Ask(Question),
    /// Save in the background.
    Save,
    /// Save, and say how that went.
    Finish,
}

/// The world that a server is to run.
pub enum Start {
    /// One that isn't saved.
    Unsaved(u32),
    /// A new one, from this seed.
    New(PathBuf, u32),
    Load(PathBuf),
}

/// How a client reaches its server. Once it's dropped, the server is done, after what it's still saving.
pub(crate) struct Link {
    /// Until it's dropped.
    requests: Option<Sender<Request>>,
    news: Receiver<News>,
    thread: Option<JoinHandle<()>>,
}

impl Link {
    pub fn send(&mut self, request: Request) {
        if self.requests.as_ref().is_some_and(|requests| requests.send(request).is_err()) {
            self.fail();
        }
    }

    /// What has come since the last time.
    pub fn receive(&mut self) -> Vec<News> {
        self.news.try_iter().collect()
    }

    /// Wait for some.
    pub fn wait(&mut self) -> News {
        match self.news.recv() {
            Ok(news) => news,
            Err(_) => self.fail(),
        }
    }

    /// The server is gone, so go down with it.
    fn fail(&mut self) -> ! {
        match self.thread.take().map(JoinHandle::join) {
            Some(Err(panic)) => std::panic::resume_unwind(panic),
            _ => unreachable!("a server goes on until its client is gone"),
        }
    }
}

impl Drop for Link {
    /// Lets it finish, so that the world can be opened again.
    fn drop(&mut self) {
        self.requests = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Run a world from now on. Waits until it's there, and returns its seed. The first news is all that's known of it.
pub(crate) fn start(start: Start, load_radius: i32) -> Result<(Link, u32), String> {
    let (requests, heard) = channel();
    let (told, news) = channel();
    let (opened, opening) = channel();
    let run = move || match Server::open(start, load_radius) {
        Ok(mut server) => {
            let _ = told.send(server.tell(Vec::new()));
            let _ = opened.send(Ok(server.sim.world.seed()));
            server.run(&heard, &told);
        }
        Err(error) => {
            let _ = opened.send(Err(error));
        }
    };
    let thread = std::thread::Builder::new().name("server".into()).stack_size(STACK).spawn(run);
    let thread = thread.map_err(|error| error.to_string())?;
    let mut link = Link { requests: Some(requests), news, thread: Some(thread) };
    match opening.recv() {
        Ok(seed) => Ok((link, seed?)),
        Err(_) => link.fail(),
    }
}

pub(crate) struct Server {
    pub sim: Sim,
    /// Unless the world isn't saved.
    saver: Option<Saver>,
    last_save: Instant,
    teller: Teller,
    /// What the player does that's yet to be done.
    todo: VecDeque<Action>,
    /// What they did in the last step that came, and what they pressed in those that came too late.
    held: Input,
    late: Input,
    paused: bool,
    /// How many actions and steps have been done.
    heard: u64,
    steps: u64,
    questions: Vec<Question>,
    not_saved: Option<String>,
    /// How much news there was, and how much of that the client has taken in.
    told: u64,
    seen: Option<u64>,
}

impl Server {
    pub fn open(start: Start, load_radius: i32) -> Result<Self, String> {
        let (sim, saver) = match start {
            Start::Unsaved(seed) => (Sim::new(seed, load_radius), None),
            Start::New(file, seed) => (Sim::new(seed, load_radius), Some(Saver::new(file, None))),
            Start::Load(file) => worlds::open(&file, load_radius).map(|(sim, saver)| (sim, Some(saver)))?,
        };
        Ok(Self::of(sim, saver))
    }

    pub fn of(sim: Sim, saver: Option<Saver>) -> Self {
        Self {
            sim,
            saver,
            last_save: Instant::now(),
            teller: Teller::default(),
            todo: VecDeque::new(),
            held: Input::default(),
            late: Input::default(),
            paused: false,
            heard: 0,
            steps: 0,
            questions: Vec::new(),
            not_saved: None,
            told: 0,
            seen: None,
        }
    }

    fn run(mut self, requests: &Receiver<Request>, news: &Sender<News>) {
        let tick = Duration::from_secs_f32(TICK);
        let mut next = Instant::now();
        loop {
            // Without a tick to come, there's nothing to do until the client says something.
            let wait = if self.waits() { Duration::MAX } else { next.saturating_duration_since(Instant::now()) };
            let mut told = match requests.recv_timeout(wait) {
                Ok(request) => self.hear(request),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let now = Instant::now();
            if told.is_none() && !self.waits() && now >= next {
                // All that it goes by is to be as new as can be.
                while told.is_none()
                    && let Ok(request) = requests.try_recv()
                {
                    told = self.hear(request);
                }
                if told.is_none() {
                    told = Some(self.tick());
                    next += tick;
                    if now > next + tick * MAX_BEHIND as u32 {
                        // Only as far as the client has already gone.
                        next = now - tick * self.steps_left() as u32;
                    }
                }
            }
            if told.is_some_and(|told| news.send(told).is_err()) {
                return;
            }
        }
    }

    /// Whether the client is too far behind, or hasn't drawn anything yet.
    fn waits(&self) -> bool {
        self.seen.is_none_or(|seen| self.told - seen >= MAX_BEHIND)
    }

    /// Returns what's to be told right away.
    pub fn hear(&mut self, request: Request) -> Option<News> {
        match request {
            Request::Frame { paused, seen } => (self.paused, self.seen) = (paused, Some(seen)),
            Request::Act(action) => self.todo.push_back(action),
            Request::Ask(question) => self.questions.push(question),
            Request::Save => self.save(),
            Request::Finish => {
                self.last_save = Instant::now();
                // Whatever they did before that is to be saved too.
                while self.next_step().is_some() {}
                let finished = self.saver.as_mut().map_or(Ok(()), |saver| saver.finish(&mut self.sim));
                let mut news = self.tell(Vec::new());
                news.finished = Some(finished);
                return Some(news);
            }
        }
        None
    }

    /// Do what the player did up to their next step, and return that. None if it isn't there yet.
    fn next_step(&mut self) -> Option<Input> {
        while let Some(action) = self.todo.pop_front() {
            self.heard += 1;
            let Action::Step { number, input } = action else {
                self.sim.act(&action);
                continue;
            };
            let pressed = Input {
                jump: input.jump || self.late.jump,
                dig: input.dig || self.late.dig,
                use_held: input.use_held || self.late.use_held,
                ..input
            };
            self.held = input;
            if number <= self.steps {
                // It went on without this one. But a click isn't lost.
                self.late = pressed;
                continue;
            }
            (self.steps, self.late) = (number, Input::default());
            return Some(pressed);
        }
        None
    }

    fn steps_left(&self) -> usize {
        self.todo.iter().filter(|action| matches!(action, Action::Step { .. })).count()
    }

    pub fn tick(&mut self) -> News {
        let step = self.next_step();
        let mut noises = Vec::new();
        if step.is_none() && self.paused {
            self.sim.hold_still();
            self.sim.world.stream(ChunkPos::containing(self.sim.player.pos));
        } else {
            let start = Instant::now();
            // If it isn't there yet, it's most likely like the last one. The world doesn't wait.
            let input = step.unwrap_or_else(|| {
                self.steps += 1;
                self.held
            });
            self.sim.tick(&input);
            noises.extend_from_slice(&self.sim.noises);
            for _ in 1..SLEEP_SPEED {
                if self.sim.sleep.is_none() || start.elapsed() > SLEEP_TICK {
                    break;
                }
                self.sim.tick(&input);
                // Asleep, it would all be heard at once.
                if self.sim.sleep.is_none() {
                    noises.extend_from_slice(&self.sim.noises);
                }
            }
            if self.last_save.elapsed() > SAVE_INTERVAL {
                self.save();
            }
        }
        if let Some(Err(error)) = self.saver.as_mut().and_then(|saver| saver.poll(&mut self.sim)) {
            self.not_saved = Some(error);
        }
        self.tell(noises)
    }

    fn tell(&mut self, noises: Vec<crate::Noise>) -> News {
        self.told += 1;
        let mut news = self.teller.tell(&self.sim, noises);
        (news.heard, news.steps, news.early) = (self.heard, self.steps, self.steps_left());
        news.answers = self.questions.drain(..).map(|question| self.sim.answer(&question)).collect();
        news.not_saved = self.not_saved.take();
        news
    }

    fn save(&mut self) {
        self.last_save = Instant::now();
        if let Some(saver) = &mut self.saver {
            saver.start(&mut self.sim);
        }
    }
}
