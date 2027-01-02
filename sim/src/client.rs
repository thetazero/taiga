//! The client's side: what it knows of a world, and what it tells the server that runs it. What's drawn and heard goes by
//! this.

use crate::ahead::Ahead;
use crate::changes::Change;
use crate::chat::Said;
use crate::hands::{Button, Did, Dug, Use};
use crate::net::Refusal;
use crate::news::{Answer, ChunkNews, News, Question};
use crate::opening::Crowd;
use crate::ops::{Command, Names};
use crate::places::Places;
use crate::players::Motion;
use crate::rejoin::keep_joining;
use crate::server::{self, Link, Request, Start};
use crate::torches::Placed;
use crate::{
    Action, Character, Chest, ChunkPos, Forced, Input, Inventory, Key, Me, Noise, OpenChest, Player, PlayerId, Point,
    Sim, TICK, Waypoint,
};
use glam::{IVec2, IVec3};
use std::collections::VecDeque;
use std::ops::Deref;
use std::time::Duration;

const LOST: &str = "the connection broke";
/// How much of the time to catch up by for each tick that the client is behind the news.
const CATCHES_UP: f32 = 0.05;
/// For how much news to look at how much was always left. Only that's caught up with, or what's more than so much: less of
/// it may be needed, if it comes unevenly.
const LEFT_NEWS: u32 = 30;
const MAX_LEFT: usize = 8;
/// How many steps the player can be ahead of the news. If it's any later, they stop until it comes. A server elsewhere may
/// take long, and others play on meanwhile, so that's only for when it's gone.
const MAX_AHEAD: usize = 12;
pub(crate) const MAX_AHEAD_FAR: usize = 300;

/// What's known of a world: a `Sim` of which only what's drawn and heard is there, and that's only changed by news.
///
/// What the player does to what's their own shows right away, as the server will do the same. News that comes before it
/// has heard of that has it done over again. But where their steps take them is for this side to say, unless something else
/// moved them too. And what they place or dig out, and which doors they open, unless the server finds that it can't be: then
/// that's put back.
pub struct Seen {
    sim: Sim,
    /// What the server hasn't done yet, as far as known, and the number of each.
    unheard: VecDeque<(u64, Action)>,
    /// How many actions there were.
    actions: u64,
    /// What `unheard` was done to.
    own: Option<Own>,
    button: Button,
    /// Where the world is changed by what's `unheard`.
    ahead: Vec<Change>,
    /// Where the player really is, and was a tick ago, while they're somewhere else to be drawn: see `show`. Adding to that
    /// and taking it off again would round, which could put them over an edge that they're right at.
    real: Option<(Point, Point)>,
    /// What the player hit, threw and shot, as far as that's `unheard`.
    blows: Ahead,
    /// What the player's hands made heard just now, and the server doesn't tell of: see `Noise::foretold`.
    untold: Vec<Noise>,
    /// Where the player just put up a sign.
    new_sign: Option<IVec3>,
}

/// What `Sim::foresee`, `Sim::use_ahead` and `Sim::dig_ahead` can change.
struct Own {
    character: Character,
    player: Player,
    inventory: Inventory,
    open_chest: Option<OpenChest>,
    chests: Places<IVec3, Chest>,
    /// The one that's open, which may be on a sled.
    opened: Option<Chest>,
    waypoints: Vec<Waypoint>,
    deaths: Vec<IVec2>,
    torches: Places<IVec3, Placed>,
    signs: Places<IVec3, String>,
    /// The chunks that they changed something in.
    chunks: Vec<ChunkNews>,
}

impl Own {
    fn of(sim: &Sim) -> Self {
        Self {
            character: sim.entities.me.character.clone(),
            player: sim.entities.me.player.clone(),
            inventory: sim.entities.me.inventory.clone(),
            open_chest: sim.entities.me.open_chest,
            chests: sim.chests.clone(),
            opened: sim.entities.me.open_chest.and_then(|open| sim.look_in(open).cloned()),
            waypoints: sim.entities.me.waypoints.clone(),
            deaths: sim.entities.me.deaths.clone(),
            torches: sim.torches.clone(),
            signs: sim.signs.clone(),
            chunks: Vec::new(),
        }
    }

    fn put_back(self, sim: &mut Sim) {
        (sim.entities.me.character, sim.entities.me.player, sim.entities.me.inventory) =
            (self.character, self.player, self.inventory);
        if let (Some(open), Some(chest)) = (self.open_chest, self.opened)
            && let Some(place) = sim.chest_on(open)
        {
            *place = chest;
        }
        (sim.entities.me.open_chest, sim.chests) = (self.open_chest, self.chests);
        (sim.entities.me.waypoints, sim.entities.me.deaths, sim.torches) = (self.waypoints, self.deaths, self.torches);
        sim.signs = self.signs;
        self.chunks.into_iter().for_each(|chunk| sim.world.learn_chunk(chunk));
    }

    /// Remember these chunks, before something changes there.
    fn keep(&mut self, sim: &Sim, chunks: impl Iterator<Item = ChunkPos>) {
        for pos in chunks {
            if !self.chunks.iter().any(|chunk| chunk.pos == pos) {
                self.chunks.extend(sim.world.tell_chunk(pos));
            }
        }
    }

    /// Place something here already, or open or close a door. Returns where, if it's a sign.
    fn use_ahead(&mut self, sim: &mut Sim, used: &Use, from: Motion) -> Option<IVec3> {
        self.keep(sim, used.chunks());
        sim.use_ahead(used, from)
    }

    /// Dig something out here already.
    fn dig(&mut self, sim: &mut Sim, dug: Dug, from: Motion) {
        self.keep(sim, sim.chunks_dug(dug, from));
        sim.dig_ahead(dug, from);
    }
}

impl Deref for Seen {
    type Target = Sim;

    fn deref(&self) -> &Sim {
        &self.sim
    }
}

impl Seen {
    /// Show other weather than there is, if there's any to show. The server isn't asked.
    pub fn force_weather(&mut self, forced: Option<Forced>) {
        self.sim.forced_weather = forced;
    }

    /// Have the player be where they are in there, for pictures of what they do. In the game, they move here first.
    pub fn stand_as(&mut self, sim: &Sim) {
        self.sim.entities.me.player = sim.entities.me.player.clone();
    }

    pub fn new(load_radius: i32) -> Self {
        Self {
            sim: Sim::unknown(load_radius),
            unheard: VecDeque::new(),
            actions: 0,
            own: None,
            button: Button::default(),
            ahead: Vec::new(),
            real: None,
            blows: Ahead::default(),
            untold: Vec::new(),
            new_sign: None,
        }
    }

    pub fn learn(&mut self, news: News) {
        self.put_back();
        self.blows.take_back(&mut self.sim);
        let before = (
            self.sim.entities.me.moves,
            Motion::of(&self.sim.entities.me.player),
            self.sim.entities.me.player.previous_pos,
            self.sim.entities.me.player.previous_rise,
        );
        if let Some(own) = self.own.take() {
            own.put_back(&mut self.sim);
        }
        while self.unheard.front().is_some_and(|(number, _)| *number <= news.heard) {
            self.unheard.pop_front();
        }
        let (time, done, mine) = (self.sim.time, news.heard, self.sim.entities.me.hands.clone());
        news.learn(&mut self.sim);
        let (told, heard) = (self.sim.entities.me.hands.clone(), self.sim.noises.len());
        let stays = self.sim.entities.me.moves == before.0 && self.sim.walks();
        let logged = self.sim.world.log().len();
        if !self.unheard.is_empty() {
            let mut own = Own::of(&self.sim);
            for (_, action) in &self.unheard {
                // The arm wasn't put back, and may be raised again since it was lowered.
                let is_done = stays && matches!(action, Action::Step { .. }) || *action == Action::LowerHands;
                if !is_done {
                    self.sim.foresee(action);
                }
                let Action::Step { went, did: Did { blow, dug, used, .. }, .. } = action else { continue };
                if let Some(blow) = blow {
                    self.sim.spend(blow);
                }
                if let Some(dug) = dug {
                    own.dig(&mut self.sim, *dug, *went);
                }
                if let Some(used) = used {
                    own.use_ahead(&mut self.sim, used, *went);
                }
            }
            self.own = Some(own);
        }
        // That was heard when they did it.
        self.sim.noises.truncate(heard);
        self.sim.entities.me.hands = told;
        // Whoever only looks on does nothing.
        if self.actions > 0 {
            self.sim.entities.me.hands.go_on_from(mine);
        }
        // The server may not have heard of that yet.
        if self.unheard.iter().any(|(_, action)| matches!(action, Action::Step { input, .. } if !input.dig)) {
            self.sim.entities.me.hands.let_go();
        }
        // Only what's different from before has to be drawn anew: also what the server didn't do.
        let ahead = self.sim.world.unlog(logged);
        let new = ahead.iter().filter(|change| !self.ahead.contains(change));
        for change in new.chain(self.ahead.iter().filter(|change| !ahead.contains(change))) {
            self.sim.world.log_change(change.at, change.relit);
        }
        self.ahead = ahead;
        if stays {
            before.1.give(&mut self.sim.entities.me.player);
            (self.sim.entities.me.player.previous_pos, self.sim.entities.me.player.previous_rise) =
                (before.2, before.3);
        }
        let passes = self.sim.time != time;
        self.blows.go_on(&mut self.sim, done, passes);
    }

    /// Do as much of this as can be foreseen, until the server does it. Returns what to tell that.
    fn act(&mut self, mut action: Action) -> Action {
        self.put_back();
        self.own.get_or_insert_with(|| Own::of(&self.sim));
        self.sim.foresee(&action);
        if let Action::Step { input, went, moves, did } = &mut action {
            (*went, *moves) = (Motion::of(&self.sim.entities.me.player), self.sim.entities.me.moves);
            *did = self.use_hands(input, *went);
        }
        self.actions += 1;
        self.unheard.push_back((self.actions, action.clone()));
        action
    }

    /// What the player's hands do in the step that's the next action, from there. It shows at once, in the same order as the
    /// server does it: see `Sim::use_hands_as`.
    fn use_hands(&mut self, input: &Input, from: Motion) -> Did {
        let sim = &mut self.sim;
        let own = self.own.as_mut().expect("it's kept before anything is done");
        let (heard, logged) = (sim.noises.len(), sim.world.log().len());
        let moved = sim.arm_now(input);
        let blow = moved.as_ref().and_then(|moved| moved.blow);
        if let Some(blow) = &blow {
            self.blows.deal(sim, blow, self.actions + 1);
        }
        let dug = sim.digs_now(moved.as_ref());
        dug.iter().for_each(|&dug| own.dig(sim, dug, from));
        let used = sim.uses_now(&mut self.button, input);
        if let Some(used) = &used {
            self.new_sign = own.use_ahead(sim, used, from).or(self.new_sign);
        }
        self.untold.extend(sim.noises.drain(heard..));
        self.ahead.extend_from_slice(&sim.world.log()[logged..]);
        Did { blow, dug, used, guards: self.sim.entities.me.hands.arm.guard.holds() }
    }

    /// The next step that the player takes. `act` finds out where that goes.
    fn step(&self, input: Input) -> Action {
        Action::Step {
            input,
            went: Motion::of(&self.sim.entities.me.player),
            moves: self.sim.entities.me.moves,
            did: Did::default(),
        }
    }

    fn steps_ahead(&self) -> usize {
        self.unheard.iter().filter(|(_, action)| matches!(action, Action::Step { .. })).count()
    }

    /// Steps don't come at the same time as the news. Have the player be where they are this far from one step to the
    /// next, when everything else is `between` two ticks.
    fn show(&mut self, step: f32, between: f32) {
        self.put_back();
        if self.sim.walks() {
            let moved = self.sim.entities.me.player.moved();
            let by = moved * (step - between);
            let player = &mut self.sim.entities.me.player;
            self.real = Some((player.pos, player.previous_pos));
            player.pos += by;
            player.previous_pos += by;
        }
        self.sim.entities.me.hands.arm.later = (step - between) * TICK;
    }

    /// Have the player be where they really are.
    fn put_back(&mut self) {
        self.sim.entities.me.hands.arm.later = 0.0;
        if let Some((pos, previous_pos)) = self.real.take() {
            (self.sim.entities.me.player.pos, self.sim.entities.me.player.previous_pos) = (pos, previous_pos);
        }
    }
}

/// When to take in news, so that everything moves evenly, although it doesn't come quite evenly.
#[derive(Default)]
struct Pace {
    /// Seconds since the last tick that was taken in.
    since: f32,
    /// How much was left at least in the last so much news, and in the same before that.
    least: usize,
    news: u32,
    spare: usize,
}

impl Pace {
    /// Some time has passed, and this much news is there. Returns how much of it to take in.
    fn pass(&mut self, seconds: f32, waiting: usize) -> usize {
        self.since += seconds;
        let ticks = ((self.since / TICK) as usize).min(waiting);
        self.since -= ticks as f32 * TICK;
        // It's late, so everything holds still until it's there.
        self.since = self.since.min(TICK);
        let left = waiting - ticks;
        self.least = if self.news == 0 { left } else { self.least.min(left) };
        self.news += ticks as u32;
        if self.news >= LEFT_NEWS {
            (self.spare, self.news) = (self.least, 0);
        }
        // Rather than always be behind after it once came late.
        self.since += seconds * CATCHES_UP * self.spare.min(left).max(left.saturating_sub(MAX_LEFT)) as f32;
        ticks
    }
}

/// Plays a world that a server runs.
pub struct Client {
    seen: Seen,
    link: Link,
    waiting: VecDeque<News>,
    pace: Pace,
    /// Whether no time passed in the last news, as while it's paused.
    is_still: bool,
    /// Seconds since the player's last step.
    since_step: f32,
    /// How much news was taken in.
    count: u64,
    /// What the server was last told of that, and whether it was paused.
    told: Option<(bool, u64)>,
    answers: Vec<Answer>,
    /// How many questions there's no answer to yet.
    asked: usize,
    not_saved: Option<String>,
    opened: Option<Result<String, String>>,
    names: Option<Names>,
    sent_away: Option<String>,
    said: Vec<Said>,
    /// How far it is with loading, of 100, until the player is there.
    loading: Option<u8>,
    ticks_per_second: Option<u32>,
}

impl Deref for Client {
    type Target = Seen;

    fn deref(&self) -> &Seen {
        &self.seen
    }
}

/// What someone who joins a world elsewhere waits for.
#[derive(Clone, PartialEq, Debug)]
pub enum Wait {
    /// It opens after this long, and these wait for it too.
    Opens(Duration, Crowd),
    /// They died in a hardcore world, and are out for this much longer.
    Out(Duration),
    /// They waited there, but it's gone, or not ready. They're trying to get back to it.
    Returns,
    /// They're let in, and this much of what they need is there, of 100.
    Loads(u8),
}

impl Client {
    /// Have a server run a world here, and play it. Waits until it's there. `player` is who to be there, so that
    /// they find their things again, wherever the world is run.
    pub fn start(start: Start, load_radius: i32, player: impl Into<Me>) -> Result<Self, String> {
        Self::start_telling(start, load_radius, player, |_| true)
    }

    /// The same. `tell` is told how far it is with loading, of 100, and returns whether to go on.
    pub fn start_telling(
        start: Start,
        load_radius: i32,
        player: impl Into<Me>,
        mut tell: impl FnMut(u8) -> bool,
    ) -> Result<Self, String> {
        // The land around the player comes last. It's quick, and doesn't start over.
        let mut most = 0;
        let mut tell = |part: u8| {
            most = most.max(part);
            tell(most)
        };
        let link = server::start(start, load_radius, player.into(), &mut tell)?;
        let mut client = Self::of(link, load_radius)?;
        client.wait(tell)?;
        Ok(client)
    }

    /// Play a world that's elsewhere, by its address: a friend's that's open, or one on a separate server. Waits until
    /// all that's around the player is there, or it's clear that it won't be. They find their things again by their
    /// key, or by what they `were` before there were keys. Without the right password, if it has one, it refuses.
    pub fn join(address: &str, key: &Key, was: PlayerId, password: Option<&str>) -> Result<Self, Refusal> {
        Self::join_telling(address, key, was, password, "", |_| true)
    }

    /// The same. `tell` is told what it waits for, and returns whether to go on. If it isn't open yet, others who wait for that
    /// are told their `name`. If the server is restarted before then, it goes back there.
    pub fn join_telling(
        address: &str,
        key: &Key,
        was: PlayerId,
        password: Option<&str>,
        name: &str,
        mut tell: impl FnMut(Wait) -> bool,
    ) -> Result<Self, Refusal> {
        let (link, load_radius) =
            keep_joining(&mut tell, |tell| Link::join(address, key, was, password, name, |wait| tell(wait)))?;
        let mut client = Self::of(link, load_radius)?;
        client.wait(|part| tell(Wait::Loads(part)))?;
        Ok(client)
    }

    /// Wait until it's done with loading. `tell` is as for `start_telling`.
    fn wait(&mut self, mut tell: impl FnMut(u8) -> bool) -> Result<(), String> {
        while let Some(part) = self.loading {
            if !tell(part) {
                return Err(server::GIVEN_UP.into());
            }
            self.load();
            let Some(news) = self.link.wait() else { return Err(self.sent_away.take().unwrap_or(LOST.into())) };
            self.learn(news);
        }
        Ok(())
    }

    /// Say how much was taken in, so that more comes.
    fn load(&mut self) {
        self.seen.sim.world.learn_land();
        self.tell(false);
        self.link.flush();
    }

    /// Say that there was another frame, if it's different.
    fn tell(&mut self, paused: bool) {
        if self.told.replace((paused, self.count)) != Some((paused, self.count)) {
            self.link.send(Request::Frame { paused, seen: self.count });
        }
    }

    pub(crate) fn of(mut link: Link, load_radius: i32) -> Result<Self, String> {
        let first = link.wait().ok_or(LOST)?;
        let mut client = Self {
            seen: Seen::new(load_radius),
            link,
            waiting: VecDeque::new(),
            pace: Pace::default(),
            is_still: false,
            since_step: 0.0,
            count: 0,
            told: None,
            answers: Vec::new(),
            asked: 0,
            not_saved: None,
            opened: None,
            names: None,
            sent_away: None,
            said: Vec::new(),
            loading: None,
            ticks_per_second: None,
        };
        client.learn(first);
        Ok(client)
    }

    fn learn(&mut self, mut news: News) {
        self.asked = self.asked.saturating_sub(news.answers.len());
        self.answers.append(&mut news.answers);
        self.not_saved = news.not_saved.take().or(self.not_saved.take());
        self.opened = news.opened.take().or(self.opened.take());
        self.names = news.names.take().or(self.names.take());
        self.sent_away = news.sent_away.take().or(self.sent_away.take());
        self.said.append(&mut news.said);
        self.loading = news.loading;
        self.ticks_per_second = news.ticks_per_second.or(self.ticks_per_second);
        let before = self.seen.time;
        self.seen.learn(news);
        self.is_still = self.seen.time == before;
        self.count += 1;
    }

    /// Where the player put up a sign since this was last asked.
    pub fn take_new_sign(&mut self) -> Option<IVec3> {
        self.seen.new_sign.take()
    }

    /// For each frame: what the player does, and how many seconds it has been. With others, the world goes on even if it's
    /// `paused`. `hear` is called after each tick that was taken in, to play what's heard in it.
    pub fn frame(&mut self, input: Input, paused: bool, seconds: f32, mut hear: impl FnMut(&Sim)) {
        self.waiting.extend(self.link.receive());
        while self.loading.is_some() {
            let Some(news) = self.waiting.pop_front() else { return self.load() };
            self.learn(news);
        }
        for _ in 0..self.pace.pass(seconds, self.waiting.len()) {
            let news = self.waiting.pop_front().expect("there's as much as that");
            self.learn(news);
            hear(&self.seen);
        }
        // What couldn't be learned with the news.
        self.seen.sim.world.learn_land();
        let stands = paused && self.can_pause();
        // First, so that the server knows what the player saw when they took the next steps.
        self.tell(stands);
        // What else there is to say goes with the next step, which is soon.
        let mut waits = false;
        if !stands {
            let input = if paused { Input::default() } else { input };
            let most = if self.link.is_far() { MAX_AHEAD_FAR } else { MAX_AHEAD };
            self.since_step += seconds;
            waits = self.seen.steps_ahead() < most;
            while self.since_step >= TICK && self.seen.steps_ahead() < most {
                self.since_step -= TICK;
                let step = self.seen.step(input);
                self.act(step);
                waits = false;
            }
            // If one is still due, it can't be taken yet, so the player stands still at the end of the last.
            self.since_step = self.since_step.min(TICK);
        }
        // At once, as the next news may be long in coming.
        if !self.seen.untold.is_empty() {
            let untold = std::mem::take(&mut self.seen.untold);
            let told = std::mem::replace(&mut self.seen.sim.noises, untold);
            hear(&self.seen);
            self.seen.sim.noises = told;
        }
        self.seen.show(self.since_step / TICK, self.between());
        if !waits {
            self.link.flush();
        }
    }

    /// Whether the world can't be reached any more, as whoever it belongs to left it, or the connection broke. It's as it
    /// was then.
    pub fn is_lost(&self) -> bool {
        self.link.is_lost() && self.waiting.is_empty()
    }

    /// Whether the world is elsewhere.
    pub fn is_guest(&self) -> bool {
        self.link.is_far()
    }

    /// How many ticks a second the server says it runs. None until it has for a second.
    pub fn ticks_per_second(&self) -> Option<u32> {
        self.ticks_per_second
    }

    /// Whether time stands still while they've paused: if nobody else is there, and not on a separate server.
    pub fn can_pause(&self) -> bool {
        self.seen.is_alone() && !self.is_guest()
    }

    /// Let others on the network join. Where they can, or why not, is in `opened` after some later frame.
    pub fn open(&mut self) {
        self.link.send(Request::Open);
    }

    pub fn opened(&self) -> Option<&Result<String, String>> {
        self.opened.as_ref()
    }

    /// Why others can't join, only once.
    pub fn take_open_error(&mut self) -> Option<String> {
        self.opened.take_if(|opened| opened.is_err())?.err()
    }

    /// How far it is from the tick before to the one that was taken in last, 0 to 1, for drawing in between. While no time
    /// passes, news still comes, and everything stays at the end of the last tick, which is where the next one starts.
    pub fn between(&self) -> f32 {
        if self.is_still { 1.0 } else { (self.pace.since / TICK).min(1.0) }
    }

    pub fn act(&mut self, action: Action) {
        let action = self.seen.act(action);
        self.link.send(Request::Act(action));
        if self.link.is_lost() {
            // There will be no news to go on from.
            self.seen.unheard.clear();
        }
    }

    /// Ask the server something. The answer is in `answers` after some later frame.
    pub fn ask(&mut self, questions: impl IntoIterator<Item = Question>) {
        for question in questions {
            self.link.send(Request::Ask(question));
            self.asked += 1;
        }
        self.link.flush();
    }

    /// Whether there's an answer to everything. It's better not to ask for more before that.
    pub fn is_answered(&self) -> bool {
        self.asked == 0
    }

    /// Those that came since this was last asked.
    pub fn answers(&mut self) -> Vec<Answer> {
        std::mem::take(&mut self.answers)
    }

    /// Say something to everyone.
    pub fn say(&mut self, text: String) {
        self.link.send(Request::Say(text));
        self.link.flush();
    }

    /// Move, kill, kick or ban someone, or the like. If it can't be done, `said` tells why.
    pub fn command(&mut self, command: Command) {
        self.link.send(Request::Command(command));
        self.link.flush();
    }

    /// Ask whom commands can be about. That's in `names` after some later frame.
    pub fn ask_names(&mut self) {
        self.link.send(Request::Names);
        self.link.flush();
    }

    /// Those that came since this was last asked.
    pub fn names(&mut self) -> Option<Names> {
        self.names.take()
    }

    /// Why the player had to leave, if they were kicked or banned.
    pub fn sent_away(&self) -> Option<&str> {
        self.sent_away.as_deref()
    }

    /// What was said since this was last asked, also by the player.
    pub fn said(&mut self) -> Vec<Said> {
        std::mem::take(&mut self.said)
    }

    /// Save the world, in the background.
    pub fn save(&mut self) {
        self.link.send(Request::Save);
    }

    /// The same, but wait for it.
    pub fn finish_saving(&mut self) -> Result<(), String> {
        self.finish(false)
    }

    /// Save it for the last time, so that its file can be opened again. If that can't be, it's as if this wasn't called.
    /// What's here can still be seen, but it's no longer saved.
    pub fn leave(&mut self) -> Result<(), String> {
        self.finish(true)?;
        self.link.hang_up();
        Ok(())
    }

    fn finish(&mut self, leave: bool) -> Result<(), String> {
        self.link.send(Request::Finish { leave });
        self.link.flush();
        loop {
            // Nothing of a friend's world is saved here, so there's nothing to lose.
            let Some(mut news) = self.waiting.pop_front().or_else(|| self.link.wait_a_bit()) else { return Ok(()) };
            let finished = news.finished.take();
            self.learn(news);
            if let Some(finished) = finished {
                return finished;
            }
        }
    }

    /// What went wrong with saving in the background since this was last asked, if something did.
    pub fn take_save_error(&mut self) -> Option<String> {
        self.not_saved.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Stat;
    use crate::animals::{Animal, Kind};
    use crate::boats::{Boat, Fitting, Hull, Section};
    use crate::changes::LogReader;
    use crate::cover::Cover;
    use crate::net::Message;
    use crate::news::{NewsKnown, Roll, Teller};
    use crate::ops::Order;
    use crate::server::Host;
    use crate::server::{HERE, Heard, MAX_BEHIND, Server};
    use crate::{Block, Guard, Item, Move, Rules, Sound, Theirs, UNNAMED, climate, made};
    use glam::{Vec2, Vec3};
    use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
    use std::time::Instant;

    /// A world where no animals come up.
    fn calm() -> Sim {
        let mut sim = made::sim(1, 2);
        sim.animals.spawning = false;
        sim
    }

    /// Let time pass until everything near the player is loaded.
    fn settle(mut sim: Sim) -> Sim {
        made::settle(&mut sim);
        sim
    }

    /// Fill all cells from one corner to the other, both of them too, by where they are from `at`.
    fn fill(sim: &mut Sim, at: IVec3, from: (i32, i32, i32), to: (i32, i32, i32), block: impl Fn(IVec3) -> Block) {
        for p in cells(from, to) {
            sim.world.set(at + p, block(p));
        }
    }

    fn cells(from: (i32, i32, i32), to: (i32, i32, i32)) -> impl Iterator<Item = IVec3> {
        let along = move |z: i32| (from.1..=to.1).map(move |y| (y, z));
        (from.0..=to.0).flat_map(move |x| (from.2..=to.2).flat_map(along).map(move |(y, z)| IVec3::new(x, y, z)))
    }

    fn on_dirt(p: IVec3) -> Block {
        if p.y < 0 { Block::Dirt } else { Block::Air }
    }

    /// A server and a client with nothing between them, and one that's told everything in bytes.
    struct Test {
        server: Server,
        news: Receiver<News>,
        ticks: u64,
        seen: Seen,
        far: Seen,
        /// What the server and the far client know of what was told.
        known: [NewsKnown; 2],
    }

    impl Test {
        fn new(sim: Sim) -> Self {
            let radius = sim.world.load_radius();
            let (told, news) = channel();
            Self {
                server: Server::of(sim, None, told),
                news,
                ticks: 0,
                seen: Seen::new(radius),
                far: Seen::new(radius),
                known: Default::default(),
            }
        }

        fn hear(&mut self, request: Request) {
            self.server.hear(Heard::Said(HERE, request));
        }

        /// What the server tells after another tick, as if all before had been seen.
        fn news(&mut self) -> News {
            self.hear(Request::Frame { paused: false, seen: self.ticks });
            self.ticks += 1;
            self.server.tick();
            self.news.recv().unwrap()
        }

        fn tick(&mut self, input: Input) {
            let step = self.seen.step(input);
            self.act(step);
            self.learn();
        }

        /// Both take in what the server tells after another tick.
        fn learn(&mut self) {
            let news = self.news();
            self.far.learn(over_network(&news, &mut self.known));
            self.seen.learn(news);
        }

        fn act(&mut self, action: Action) {
            let action = self.seen.act(action);
            self.far.act(action.clone());
            self.hear(Request::Frame { paused: false, seen: self.ticks });
            self.hear(Request::Act(action));
        }

        /// Everything that's drawn is the same for both clients as on the server.
        fn check(&self) {
            let sim = &self.server.sim;
            for seen in [&self.seen, &self.far] {
                let chunks = || sim.world.chunks.loaded().filter(|pos| seen.world.chunk(**pos).is_some());
                assert!(chunks().count() > 9 && chunks().count() == seen.world.chunks.count());
                for &pos in chunks() {
                    let [theirs, real] = [seen, sim].map(|sim| sim.world.chunk(pos).unwrap());
                    assert!(theirs.runs() == real.runs() && theirs.levels() == real.levels());
                    assert!(seen.world.chunks.buried.shared(&pos) == sim.world.chunks.buried.shared(&pos));
                    let afar = |sim: &Sim, (x, z)| (sim.world.land.top(x, z), sim.world.land.tree_in(x, z));
                    assert!(pos.columns().all(|at| afar(seen, at) == afar(sim, at)));
                    assert!(seen.world.chunks.fills.shared(&pos) == sim.world.chunks.fills.shared(&pos));
                    assert_eq!(seen.world.is_snowed(pos), sim.world.is_snowed(pos));
                }
                assert!(
                    seen.entities.me.player == sim.entities.me.player
                        && seen.entities.me.vitals == sim.entities.me.vitals
                        && seen.entities.me.hands.is_as_told(&sim.entities.me.hands)
                );
                assert!(seen.entities.me.inventory == sim.entities.me.inventory);
                let rows = |sim: &Sim| sim.entities.animals.iter().map(crate::Animal::row).collect::<Vec<_>>();
                assert_eq!(rows(seen), rows(sim));
                assert!(
                    seen.noises == sim.noises && seen.entities.drops == sim.entities.drops && seen.fires == sim.fires
                );
                assert_eq!(
                    (seen.time, seen.entities.me.death, seen.entities.me.open_chest),
                    (sim.time, sim.entities.me.death, sim.entities.me.open_chest)
                );
                assert_eq!(seen.target().map(|t| t.pos), sim.target().map(|t| t.pos));
                assert_eq!(seen.looked_at(9.0), sim.looked_at(9.0));
                assert!(seen.placing() == sim.placing());
                assert_eq!(seen.air(), sim.air());
                assert_eq!((seen.is_under_roof(), seen.held_flame()), (sim.is_under_roof(), sim.held_flame()));
                assert!(
                    seen.entities.me.sleep == sim.entities.me.sleep
                        && seen.entities.me.waypoints == sim.entities.me.waypoints
                        && seen.entities.me.deaths == sim.entities.me.deaths
                );
            }
        }
    }

    /// How long ticks take, while someone goes far away and comes back, by what goes on meanwhile. `WORLD` is one that
    /// `cost_of_land` in `server/tests/cost.rs` made, with 2 far views:
    /// `WORLD=2.taiga cargo test --release -p taiga-sim --lib report_ticks -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_ticks() {
        let folder = std::env::temp_dir().join(format!("taiga-ticks-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (from, path) = (std::path::PathBuf::from(std::env::var("WORLD").unwrap()), folder.join("world.taiga"));
        std::fs::copy(&from, &path).unwrap();
        // So that it isn't surveyed again.
        let _ = std::fs::copy(from.with_file_name("played.survey"), path.with_extension("survey"));
        let (mut sim, saver) = crate::worlds::open(&path, crate::LOAD_RADIUS).unwrap();
        sim.keep_weather();
        sim.start_as(UNNAMED);
        sim.world.see_far(crate::FAR_VIEW / crate::chunk::SIZE);
        let mut test = Test::new(made::sim(1, 1));
        let (told, news) = channel();
        (test.server, test.news) = (Server::of(sim, Some(saver), told), news);
        test.seen = Seen::new(crate::LOAD_RADIUS);
        let home = test.server.sim.entities.me.player.pos;

        fn play(test: &mut Test, what: &str, least: f32, done: fn(&Sim) -> bool) {
            let (mut server, mut client, start) = (Vec::new(), Vec::new(), Instant::now());
            let ms = |since: Instant| since.elapsed().as_secs_f64() * 1000.0;
            while start.elapsed().as_secs_f32() < least || !done(&test.server.sim) {
                assert!(start.elapsed().as_secs() < 120, "{what} isn't done");
                let begun = Instant::now();
                let news = test.news();
                server.push(ms(begun));
                let begun = Instant::now();
                test.seen.learn(news);
                client.push(ms(begun));
                let next = Duration::from_secs_f32(TICK) * server.len() as u32;
                std::thread::sleep(next.saturating_sub(start.elapsed()));
            }
            print!("{what:<22} {:>5} ticks", server.len());
            for (who, mut all) in [("server", server), ("client", client)] {
                all.sort_by(f64::total_cmp);
                let [half, most, longest] = [0.5, 0.99, 1.0].map(|part| all[((all.len() - 1) as f64 * part) as usize]);
                print!("; {who} {half:>6.2} ms, 99% within {most:>6.2}, longest {longest:>7.2}");
            }
            println!("; {} chunks in memory", test.server.sim.world.chunks.in_memory().count());
        }
        let go = |test: &mut Test, to: crate::Point| {
            let sim = &mut test.server.sim;
            let at = to.floor().as_ivec3();
            sim.entities.me.player.pos = sim.world.prepare(at.x, at.z);
            sim.entities.me.player.hold_still();
        };
        let is_all_there = |sim: &Sim| sim.world.is_settled() && sim.world.chunks.has_far();
        play(&mut test, "the first view", 1.0, is_all_there);
        play(&mut test, "nothing much", 8.0, |_| true);
        test.hear(Request::Save);
        play(&mut test, "a save", 4.0, |_| true);
        go(&mut test, home + Vec3::X * (2 * crate::FAR_VIEW + 200) as f32);
        play(&mut test, "far away", 1.0, is_all_there);
        test.hear(Request::Save);
        play(&mut test, "a save, and letting go", 8.0, |_| true);
        go(&mut test, home);
        play(&mut test, "back again", 1.0, is_all_there);
        test.hear(Request::Save);
        play(&mut test, "a save, and letting go", 8.0, |_| true);
        drop(test);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn clients_see_the_world_as_it_is() {
        let mut sim = made::sim(1, 4);
        sim.entities.me.inventory.add(Item::Block(Block::Dirt), 5);
        let mut test = Test::new(sim);
        test.act(Action::Look { right: 0.4, up: -1.0 });
        for i in 0..1200 {
            let digs = (300..600).contains(&i);
            let walk = Vec2::new(0.0, if digs { 0.0 } else { 1.0 });
            test.tick(Input { walk, dig: digs, use_held: i == 700, jump: i % 90 == 0, ..Input::default() });
            if i == 250 {
                test.act(Action::Look { right: 1.0, up: -0.3 });
            }
            if i == 900 {
                let sim = &mut test.server.sim;
                let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::new(2, 1, 0);
                sim.world.set(p, Block::Torch);
                sim.world.add_snow(3.0);
                // Something that's seen from afar.
                let middle = ChunkPos::containing(sim.entities.me.player.pos);
                let (x, z) = (middle.x * 16 + 8, middle.z * 16 + 8);
                let top = sim.world.ground(x, z).unwrap();
                (1..4).for_each(|y| sim.world.set(IVec3::new(x, top + y, z), Block::Stone));
            }
            if i % 100 == 99 {
                test.check();
            }
        }
    }

    /// It's the server's, for everyone, and it's still there once the world is opened again.
    #[test]
    fn everyone_sees_weather_that_was_conjured() {
        let mut sim = made::sim(1, 2);
        sim.time = climate::WINTER + 300.0;
        sim.rules.cheats = true;
        sim.keep_weather();
        sim.finish_cover();
        let mut test = Test::new(sim);
        let is_same = |test: &Test| {
            let sim = &test.server.sim;
            let at = |sim: &Sim| format!("{:?}", sim.weather().at(sim.entities.me.player.pos));
            [&test.seen, &test.far].iter().all(|seen| at(seen) == at(sim) && seen.world.cover == sim.world.cover)
        };
        let first = test.server.sim.world.cover.clone();
        // The snow of the world comes a bit at a time.
        (0..130).for_each(|_| test.tick(Input::default()));
        assert!(is_same(&test) && test.far.world.cover.is_known());
        test.act(Action::Conjure("clear".into()));
        (0..500).for_each(|_| test.tick(Input::default()));
        assert!(is_same(&test) && test.far.weather().at(test.far.entities.me.player.pos).clouds < 0.1);
        test.act(Action::Conjure("storm".into()));
        (0..500).for_each(|_| test.tick(Input::default()));
        let storms = |sim: &Sim| sim.weather().at(sim.entities.me.player.pos).storm;
        assert!(is_same(&test) && storms(&test.far) > 0.5);

        let folder = std::env::temp_dir().join(format!("taiga-weather-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("world.taiga");
        let sim = &mut test.server.sim;
        crate::worlds::Saver::new(path.clone(), None).finish(sim).unwrap();
        let (mut loaded, saver) = crate::worlds::open(&path, 2).unwrap();
        loaded.keep_weather();
        assert!(!first.is_same(&sim.world.cover), "it's kept up to date");
        assert!(loaded.world.cover == sim.world.cover);
        // Also what's next.
        for after in [0.0, 60.0, 200.0] {
            for sim in [&mut *sim, &mut loaded] {
                sim.time += after;
                sim.world.time = sim.time;
                sim.world.keep_up_weather();
            }
            assert!(storms(&loaded) > 0.5 && storms(&loaded) == storms(sim));
        }
        drop(saver);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn clients_see_doors_swing_in_the_wind() {
        let mut sim = made::sim(1, 2);
        let blows = |sim: &Sim| sim.weather().at(sim.entities.me.player.pos).wind > 1.0;
        sim.time = climate::WINTER;
        while !blows(&sim) {
            sim.time += 20.0;
        }
        let door = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::X * 4;
        for (up, half) in [(0, Block::OpenDoor), (1, Block::OpenDoorTop)] {
            let at = door + IVec3::Y * up;
            sim.world.set(at, half);
            sim.world.set(at + IVec3::Z, Block::Planks);
            sim.world.set(at - IVec3::Z, Block::Planks);
        }
        let mut test = Test::new(sim);
        let mut swung = 0;
        for _ in 0..600 {
            test.tick(Input::default());
            let turns = |sim: &Sim| sim.swung_doors(0.5).iter().map(|leaf| (leaf.at, leaf.turn)).collect::<Vec<_>>();
            let real = turns(&test.server.sim);
            swung += real.len();
            assert_eq!((turns(&test.seen), turns(&test.far)), (real.clone(), real));
        }
        assert!(swung > 100, "{swung}");
    }

    #[test]
    fn what_the_player_does_shows_right_away_and_stays() {
        let mut sim = made::sim(1, 2);
        sim.entities.me.inventory.add(Item::Stick, 7);
        let mut test = Test::new(sim);
        (0..5).for_each(|_| test.tick(Input::default()));
        let yaw = test.seen.entities.me.player.yaw;

        // The server only hears of it after it has told of another tick.
        let actions = [
            Action::Look { right: 0.5, up: 0.0 },
            Action::Move(Move::Lift { slot: 0, half: true }),
            Action::Move(Move::PutDown { slot: 3, one: false }),
            Action::Move(Move::Select(3)),
        ];
        for action in &actions {
            test.seen.act(action.clone());
        }
        let is_done = |seen: &Seen| {
            let counts = [0, 3].map(|i| seen.entities.me.inventory.slots()[i].map(|s| s.1));
            (seen.entities.me.player.yaw - yaw - 0.5).abs() < 1e-5
                && counts == [Some(3), Some(4)]
                && seen.entities.me.inventory.selected() == 3
        };
        assert!(is_done(&test.seen));
        test.learn();
        assert!(is_done(&test.seen) && test.seen.unheard.len() == 4);

        // Even when it has only heard of some.
        for (i, action) in actions.iter().enumerate() {
            test.hear(Request::Act(action.clone()));
            test.learn();
            assert!(is_done(&test.seen) && test.seen.unheard.len() == 3 - i);
        }
        assert!(test.seen.own.is_none() && test.seen.entities.me.inventory == test.server.sim.entities.me.inventory);
    }

    #[test]
    fn a_chest_that_was_closed_stays_closed() {
        let mut sim = calm();
        let chest = sim.entities.me.player.pos.floor().as_ivec3() - IVec3::Z * 2;
        fill(&mut sim, chest, (-1, 0, 0), (1, 2, 2), |_| Block::Air);
        sim.world.set(chest, Block::Chest);
        sim.entities.me.player.look_at(chest.as_vec3() + 0.5);
        let mut test = Test::new(sim);
        test.tick(Input::default());
        let open =
            |test: &Test| [&test.server.sim, &test.seen.sim, &test.far.sim].map(|sim| sim.entities.me.open_chest);
        for _ in 0..3 {
            test.tick(Input { use_held: true, ..Input::default() });
            assert_eq!(open(&test), [Some(OpenChest::At(chest)); 3]);
            test.tick(Input::default());
            test.act(Action::CloseInventory);
            for _ in 0..5 {
                test.tick(Input::default());
                assert_eq!(open(&test), [None; 3]);
            }
        }
    }

    #[test]
    fn sitting_down_in_a_boat_faces_its_front() {
        let mut sim = calm();
        let middle = sim.entities.me.player.pos.floor().as_ivec3();
        fill(&mut sim, middle, (-4, -1, -4), (4, 3, 4), on_dirt);
        let mut boat = Boat::at(middle.as_vec3() + Vec3::new(0.5, 0.0, 0.5), 2.0);
        boat.sections = vec![Section { width: 2, hull: Some(Hull::Wood), ..Section::default() }; 3];
        boat.sections[1].room[0] = Some(Fitting::Seat);
        let seat = boat.place(boat.room_at(1, 0)) + Vec3::Y * 0.3;
        sim.entities.me.player.pos = boat.place(Vec3::new(2.0, 0.0, 0.0));
        sim.entities.me.player.hold_still();
        sim.entities.boats.push(boat);
        sim.entities.me.player.look_at(seat);
        let mut test = Test::new(sim);
        test.tick(Input::default());
        test.tick(Input { use_held: true, ..Input::default() });
        let check = |test: &Test, right: f32, up: f32| {
            for sim in [&test.server.sim, &test.seen.sim, &test.far.sim] {
                let (player, yaw) = (&sim.entities.me.player, test.server.sim.entities.boats[0].yaw + right);
                assert!(player.seated && (player.yaw - yaw).abs() < 1e-3 && (player.pitch - up).abs() < 1e-3);
            }
        };
        check(&test, 0.0, 0.0);
        // They can look around from there, also while the button is still held.
        test.act(Action::Look { right: 0.5, up: 0.2 });
        for _ in 0..5 {
            test.tick(Input { use_held: true, ..Input::default() });
            check(&test, 0.5, 0.2);
        }
    }

    #[test]
    fn players_get_up_after_sleeping_or_dying() {
        let mut sim = calm();
        while !sim.is_night() {
            sim.time += 60.0;
        }
        let foot = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::X * 2;
        sim.world.set(foot, Block::of_bed(false, IVec3::X));
        sim.world.set(foot + IVec3::X, Block::of_bed(true, IVec3::X));
        let mut test = Test::new(sim);
        test.tick(Input::default());
        test.server.sim.go_to_sleep(foot);
        let walks = |test: &Test| [&test.server.sim, &test.seen.sim, &test.far.sim].map(|sim| sim.walks());
        (0..5).for_each(|_| test.tick(Input::default()));
        assert_eq!(walks(&test), [false; 3]);
        test.tick(Input { jump: true, ..Input::default() });
        test.tick(Input::default());
        assert_eq!(walks(&test), [true; 3]);

        test.server.sim.strike_down();
        test.tick(Input::default());
        assert_eq!(walks(&test), [false; 3]);
        test.act(Action::Respawn);
        test.tick(Input::default());
        assert_eq!(walks(&test), [true; 3]);

        // In a hardcore world, they're told how long they have to wait.
        test.server.sim.rules.hardcore = true;
        test.server.sim.strike_down();
        (0..2).for_each(|_| test.tick(Input::default()));
        test.act(Action::Respawn);
        test.tick(Input::default());
        assert_eq!(walks(&test), [false; 3]);
        assert!([&test.seen.sim, &test.far.sim].iter().all(|sim| (590..=600).contains(&sim.entities.me.out_for)));
    }

    #[test]
    fn actions_that_no_longer_make_sense_do_nothing() {
        let mut sim = made::sim(1, 1);
        sim.entities.me.inventory.add(Item::Stick, 7);
        let before = sim.entities.me.inventory.clone();
        for action in [
            Action::Move(Move::SendAcross(crate::CHEST_FROM + 1)),
            Action::Move(Move::Craft { recipe: usize::MAX, all: true }),
            Action::ThrowFrom { slot: crate::CHEST_FROM, all: true },
            Action::SetSign(3, crate::Sign::ALL[0]),
            Action::SetPublic(0, true),
            Action::RemoveWaypoint(0),
            Action::RemoveDeath(IVec2::ZERO),
            Action::Respawn,
        ] {
            sim.act(&action);
        }
        assert!(sim.entities.me.inventory == before && sim.entities.drops.is_empty());
    }

    /// Frames at this rate, with news that comes this unevenly, in seconds. Returns how far each of them gets, in ticks,
    /// after the first second, and how late the last is.
    fn frames(rate: f32, uneven: f32) -> (Vec<f32>, f32) {
        let mut pace = Pace::default();
        let (mut taken, mut waiting, mut before, mut steps) = (0, 0, 0.0, Vec::new());
        let mut late = 0.0;
        for i in 1..(rate * 10.0) as u32 {
            let time = i as f32 / rate;
            // Each tick is told this much after it's due.
            let delay = |tick: u32| uneven * ((tick * 7919) % 13) as f32 / 13.0;
            while (taken + waiting + 1) as f32 * TICK + delay(taken + waiting + 1) <= time {
                waiting += 1;
            }
            let ticks = pace.pass(1.0 / rate, waiting as usize) as u32;
            (taken, waiting) = (taken + ticks, waiting - ticks);
            let at = taken as f32 + (pace.since / TICK).min(1.0) - 1.0;
            if time > 1.0 {
                steps.push(at - before);
            }
            (before, late) = (at, time / TICK - at);
        }
        (steps, late)
    }

    #[test]
    fn everything_moves_evenly() {
        for rate in [30.0, 59.9, 60.0, 75.0, 144.0, 240.0] {
            for uneven in [0.0, 0.002, 0.005] {
                let (steps, late) = frames(rate, uneven);
                let even = 60.0 / rate;
                let off = steps.iter().filter(|s| (*s - even).abs() > 0.15 * even.max(0.5)).count();
                assert!(off * 50 < steps.len(), "{off} of {} frames at {rate} Hz, {uneven}", steps.len());
                // The last tick is only just being moved to, so that's one in itself.
                assert!((0.9..2.6).contains(&late), "{late} ticks late at {rate} Hz, {uneven}");
            }
        }
    }

    /// Wait for news until this holds. Without an input, it's paused.
    fn play(client: &mut Client, input: Option<Input>, until: impl Fn(&Client) -> bool) {
        play_all(&mut [client], input, |all| until(all[0]));
    }

    /// The same for several at once.
    fn play_all(all: &mut [&mut Client], input: Option<Input>, mut until: impl FnMut(&[&mut Client]) -> bool) {
        for _ in 0..4000 {
            all.iter_mut().for_each(|c| c.frame(input.unwrap_or_default(), input.is_none(), TICK, |_| ()));
            if until(all) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs_f32(TICK));
        }
        panic!("it never happened");
    }

    /// This many frames while it's paused.
    fn pause(all: &mut [&mut Client], mut frames: usize) {
        play_all(all, None, |_| {
            frames -= 1;
            frames == 0
        });
    }

    #[test]
    fn a_world_is_played_saved_and_loaded_through_its_server() {
        let folder = std::env::temp_dir().join(format!("taiga-server-{}", std::process::id()));
        let file = crate::worlds::unused(&folder);
        let mut client = Client::start(Start::New(file.clone(), 1, Rules::default()), 2, UNNAMED).unwrap();
        let start = client.time;
        client.act(Action::AddWaypoint(Waypoint::new(IVec2::new(3, 4))));
        play(&mut client, IDLE, |client| client.time > start + 0.5);

        // Nothing happens while it's paused, but questions are answered.
        play(&mut client, None, |client| client.unheard.is_empty());
        client.ask([Question::Bed]);
        play(&mut client, None, Client::is_answered);
        assert!(client.answers() == [Answer::Bed(None)]);
        let time = client.time;
        let count = client.count;
        play(&mut client, None, |client| client.count > count + 10);
        assert_eq!(client.time, time);

        client.finish_saving().unwrap();
        assert!(Client::start(Start::Load(file.clone()), 2, UNNAMED).is_err());
        client.leave().unwrap();
        // The menu still shows the one that was left.
        let loaded = Client::start(Start::Load(file.clone()), 2, UNNAMED).unwrap();
        play(&mut client, None, |_| true);
        drop(client);
        assert!(loaded.time >= time && loaded.entities.me.waypoints == [Waypoint::new(IVec2::new(3, 4))]);
        drop(loaded);
        assert!(Client::start(Start::Load(folder.join("none.txt")), 2, UNNAMED).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_new_world_that_nobody_waits_for_leaves_nothing_behind() {
        let folder = std::env::temp_dir().join(format!("taiga-given-up-{}", std::process::id()));
        let file = crate::worlds::unused(&folder);
        let start = Start::New(file, 1, Rules::default());
        // One as big as those that are played, so it's set up with its animals.
        assert!(Client::start_telling(start, crate::LOAD_RADIUS, UNNAMED, |_| false).is_err());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_world_waits_for_a_client_that_stalls() {
        let mut client = Client::start(Start::Unsaved(1), 1, UNNAMED).unwrap();
        // It's only there once it has what the player stands on.
        assert!(client.world.at(client.entities.me.player.pos.floor().as_ivec3()).is_some());
        client.link.send(Request::Frame { paused: false, seen: client.count });
        for _ in 0..MAX_BEHIND {
            let news = client.link.wait().unwrap();
            client.learn(news);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(client.link.receive().is_empty());
    }

    #[test]
    fn everyone_is_told_how_many_ticks_a_second_the_server_runs() {
        let mut party = Party::of_two(calm(), 0.05, 0.0);
        let told = |party: &Party| [0, 1].map(|i| party.all[i].client.ticks_per_second().unwrap());
        party.play(2.5);
        assert!(told(&party).iter().all(|rate| (59..=61).contains(rate)), "{:?}", told(&party));
        party.takes = 0.05;
        party.play(3.0);
        assert!(told(&party).iter().all(|rate| (19..=21).contains(rate)), "{:?}", told(&party));
    }

    #[test]
    fn a_teller_says_little_when_little_changes() {
        let mut sim = settle(made::sim(1, 4));
        let mut teller = Teller::default();
        let mut known = NewsKnown::default();
        let mut roll = Roll::default();
        let mut tell = |sim: &Sim| {
            roll.update(&sim.entities.animals, sim.ticks);
            teller.tell_with(sim, Vec::new(), usize::MAX, Some(&roll)).write(&mut known).len()
        };
        let first = tell(&sim);
        sim.tick(&Input::default());
        tell(&sim);
        sim.tick(&Input::default());
        let next = tell(&sim);
        assert!(next * 20 < first, "{next} bytes after {first}");
    }

    #[test]
    fn what_is_left_out_for_clients_elsewhere_is_not_missed() {
        let mut sim = calm();
        let at = sim.entities.me.player.pos.floor().as_ivec3();
        let fire = at + IVec3::X * 3;
        let torch = at - IVec3::X * 3;
        sim.world.set(fire, Block::of_fire(60.0));
        sim.fires.insert(fire, 40.0);
        sim.world.set(torch, Block::Torch);
        sim.entities.drops.push(crate::Drop::at(
            Item::Stick,
            crate::food::Batch { rot: 0.0, count: 1 },
            sim.entities.me.player.pos + Vec3::Z * 3.0,
        ));
        let mut party = Party::of_two(sim, 0.0, 0.0);
        for _ in 0..30 {
            party.play(1.0);
            let (real, seen) = (&party.server.sim, &party.all[1].client);
            assert!((real.flames(fire) - seen.flames(fire)).abs() < 0.02);
            assert_eq!(
                (real.torches.len(), real.entities.drops.len()),
                (seen.torches.len(), seen.entities.drops.len())
            );
            let flame = |sim: &Sim| sim.torches.values().map(|t| t.flame()).sum::<f32>();
            assert!((flame(real) - flame(seen)).abs() < 0.02);
            assert_eq!(real.entities.drops[0].item, seen.entities.drops[0].item);
            assert!(real.entities.drops[0].pos.distance(seen.entities.drops[0].pos) < 0.1);
            let theirs = real.someone(PlayerId(1)).unwrap();
            assert_eq!(theirs.player.pos, seen.entities.me.player.pos);
        }
        assert!(party.server.sim.flames(fire) < 0.7, "it burns down");
    }

    /// Walks, runs, jumps and turns through a world where things happen, with everything that client and server tell each
    /// other this many ticks late. Returns how far from where the client had them the news ever put the player.
    fn walk_late(ticks: usize) -> f32 {
        let mut test = Test::new(settle(made::sim(1, 4)));
        test.tick(Input::default());
        let (mut to_server, mut to_client) = (VecDeque::new(), VecDeque::new());
        // So that the server has each step in time.
        (0..2 * ticks).for_each(|_| to_client.push_back(None));
        let start = test.seen.entities.me.player.pos;
        let mut farthest = 0.0_f32;
        for i in 0..900 {
            let run = i % 200 > 100;
            let look = Action::Look { right: 0.02 * (i as f32 * 0.05).sin(), up: 0.0 };
            let step = test.seen.step(Input { walk: Vec2::Y, run, jump: i % 70 < 5, ..Input::default() });
            for action in [look, step] {
                to_server.push_back(test.seen.act(action));
            }
            if to_server.len() > 2 * ticks {
                for action in to_server.drain(..2) {
                    test.hear(Request::Act(action));
                }
                to_client.push_back(Some(test.news()));
            }
            if let Some(news) = to_client.pop_front().flatten() {
                let before = test.seen.entities.me.player.pos;
                test.seen.learn(news);
                farthest = farthest.max(test.seen.entities.me.player.pos.distance(before));
            }
        }
        assert!(test.seen.entities.me.player.pos.distance(start) > 30.0);
        farthest
    }

    #[test]
    fn the_player_moves_right_away_and_the_server_agrees() {
        for ticks in [0, 1, 6] {
            let off = walk_late(ticks);
            // Only as much as snow or grass that just changed under their feet.
            assert!(off < 0.02, "{off} blocks off after {ticks} ticks");
        }
    }

    #[test]
    fn a_step_that_comes_late_still_counts() {
        let mut test = Test::new(made::sim(1, 2));
        (0..60).for_each(|_| test.tick(Input { walk: Vec2::Y, ..Input::default() }));
        let late = test.seen.step(Input { walk: Vec2::Y, jump: true, ..Input::default() });
        let late = test.seen.act(late);
        // The world goes on without it.
        let (time, ticks) = (test.server.sim.time, test.server.sim.ticks);
        test.learn();
        assert!(test.server.sim.time > time && test.server.sim.ticks == ticks + 1);
        test.hear(Request::Act(late));
        test.tick(Input { walk: Vec2::Y, ..Input::default() });
        (0..40).for_each(|_| test.tick(Input { walk: Vec2::Y, ..Input::default() }));
        // In the end it took both, as one that was there early was to spare.
        assert!(
            test.seen.unheard.is_empty() && test.seen.entities.me.player.pos == test.server.sim.entities.me.player.pos
        );
    }

    const IDLE: Option<Input> = Some(Input { walk: Vec2::ZERO, ..WALK });
    const WALK: Input = Input {
        walk: Vec2::Y,
        jump: false,
        run: false,
        crouch: false,
        hop: false,
        dig: false,
        use_held: false,
        flies: 0.0,
    };

    #[test]
    fn the_player_moves_evenly() {
        // Not every rate with every delay, which would take long.
        let rates = [30.0, 59.9, 60.0, 75.0, 144.0].map(|rate| (0.02, rate));
        for (delay, rate) in rates.into_iter().chain([(0.0, 59.9), (0.0, 144.0), (0.04, 59.9), (0.04, 144.0)]) {
            let (mut party, from) = Party::walking(delay, rate);
            party.play(8.0);
            let (most, least) = party.ahead(from);
            assert!(most < 1.1 && least > -1.1, "{least} to {most} ticks ahead at {rate} Hz, {delay} s late");
            assert!(!goes_back(&party.all[0].drawn[from..]), "at {rate} Hz, {delay} s late");
        }
    }

    #[test]
    fn a_stall_takes_the_player_no_farther_than_its_time() {
        for delay in [0.0, 0.02] {
            for stall in [0.05, 0.1, 0.15] {
                let (mut party, from) = Party::walking(delay, 60.0);
                party.frame(stall);
                party.play(0.25);
                let (most, least) = party.ahead(from);
                // The longest isn't all caught up with.
                let least_allowed = -2.1 - ((stall - 0.1).max(0.0) as f32) / TICK;
                // While it stalls, the picture does too.
                let left = party.server.steps_left();
                assert!(most < 2.1, "{most} ticks too far after {stall} s, {delay} s late");
                assert!(left <= 2, "{left} steps wait after {stall} s, {delay} s late");
                assert!(least > least_allowed - stall as f32 / TICK, "{least} ticks");
            }
        }
    }

    #[test]
    fn the_player_stands_still_while_the_server_stalls() {
        for rate in [60.0, 144.0] {
            let (mut party, from) = Party::walking(0.0, rate);
            party.busy = party.now + 0.5;
            party.play(1.5);
            assert!(!goes_back(&party.all[0].drawn[from..]), "at {rate} Hz");
            // They did stop, and went on.
            let (most, least) = party.ahead(from);
            assert!(most < 1.1 && (-25.0..-12.0).contains(&least), "{least} to {most} ticks ahead at {rate} Hz");
        }
    }

    #[test]
    fn whats_around_a_chunk_that_comes_back_is_drawn_anew() {
        let mut test = Test::new(settle(made::sim(1, 4)));
        test.tick(Input::default());
        let known = |test: &Test| test.seen.world.chunks.loaded().copied().collect::<crate::hash::HashSet<_>>();
        let mut log = LogReader::default();
        let mut go = |by: f32| {
            test.server.sim.entities.me.player.pos.x += by;
            test.tick(Input::default());
            while !test.server.sim.world.is_settled() {
                test.tick(Input::default());
            }
            (0..5).for_each(|_| test.tick(Input::default()));
            (known(&test), test.seen.world.changes_for(&mut log).to_vec())
        };
        let before = go(0.0).0;
        let away = go(96.0).0;
        let (after, now) = go(-96.0);
        let back: Vec<_> = after.iter().filter(|pos| before.contains(pos) && !away.contains(pos)).collect();
        let is_told = |pos: &&&ChunkPos| now.iter().any(|c| ChunkPos::of_block(c.at.x, c.at.z) == ***pos);
        assert!(back.len() > 9);
        assert_eq!(back.iter().filter(is_told).count(), back.len());
    }

    #[test]
    fn nothing_is_held_down_after_a_pause() {
        let mut party = Party::new(made::sim(1, 2));
        party.does(0, Input { dig: true, ..WALK }, 1.0);
        party.all[0].paused = true;
        party.does(0, Input::default(), 0.5);
        let (before, dug) = (party.pos(0), party.server.sim.entities.me.hands.digging());
        let speed = party.server.sim.entities.me.player.velocity.length();
        party.all[0].paused = false;
        for _ in 0..12 {
            party.frame(1.0 / 144.0);
            let sim = &party.server.sim;
            assert!(
                sim.entities.me.hands.digging().is_none() || sim.entities.me.hands.digging() == dug,
                "they still dig"
            );
        }
        // They only slide to a halt.
        let moved = party.pos(0).distance(before);
        assert!(moved < 3.0 * speed * TICK, "{moved} blocks");
    }

    #[test]
    fn whats_drawn_stands_still_while_paused_and_goes_on_from_there() {
        let mut party = Party::new(made::sim(1, 2));
        party.all[0].input = WALK;
        let mut times = Vec::new();
        // The time that rain and snow are drawn at, too.
        let mut frames = |party: &mut Party, count: usize, paused: bool| {
            party.all[0].paused = paused;
            for _ in 0..count {
                party.frame(1.0 / 144.0);
                let client = &party.all[0].client;
                times.push(client.time + f64::from(client.between() * TICK));
            }
        };
        frames(&mut party, 300, false);
        frames(&mut party, 100, true);
        frames(&mut party, 100, false);
        let drawn = &party.all[0].drawn;
        // It takes a moment until the server knows.
        let still = 310..400;
        assert!(times[still.clone()].iter().all(|&time| time == times[310]));
        assert!(drawn[still].iter().all(|&at| at == drawn[310]));
        assert!(times[499] > times[399] + 0.5);
        for i in 290..499 {
            let (passed, went) = (times[i + 1] - times[i], drawn[i].z - drawn[i + 1].z);
            assert!((-1e-6..1.5 * f64::from(TICK)).contains(&passed), "{passed} s at frame {i}");
            assert!((-1e-3..0.15).contains(&went), "{went} blocks at frame {i}");
        }
    }

    /// A friend, or the one whose world it is, whose connection takes this long each way, and up to that much longer.
    struct Friend {
        id: u64,
        client: Client,
        delay: f64,
        uneven: f64,
        sent: Receiver<Vec<Request>>,
        here: Receiver<Heard>,
        told: Receiver<News>,
        news: Sender<News>,
        to_server: VecDeque<(f64, Heard)>,
        to_client: VecDeque<(f64, News)>,
        known: [NewsKnown; 2],
        input: Input,
        paused: bool,
        /// Where they were in each frame, and where the others were.
        drawn: Vec<Point>,
        others: Vec<Vec<Point>>,
        heard: Vec<crate::Sound>,
    }

    /// News as it gets to a client elsewhere, by what both sides know.
    fn over_network(news: &News, [server, client]: &mut [NewsKnown; 2]) -> News {
        News::read(&news.write(server), client).expect("it can be read")
    }

    impl Friend {
        /// When something that's sent now gets there. Nothing overtakes anything.
        fn arrives(&self, now: f64, after: f64) -> f64 {
            let luck = crate::noise::hash01(7, (now * 1e4) as i32, self.id as i32);
            (now + self.delay + self.uneven * f64::from(luck)).max(after)
        }

        /// What the server has told by now is on its way.
        fn is_told(&mut self, now: f64) {
            for mut news in self.told.try_iter() {
                if self.id != HERE {
                    news = over_network(&news, &mut self.known);
                }
                let after = self.to_client.back().map_or(0.0, |n| n.0);
                self.to_client.push_back((self.arrives(now, after), news));
            }
        }

        fn frame(&mut self, now: f64, seconds: f64) {
            while self.to_client.front().is_some_and(|n| n.0 <= now) {
                self.news.send(self.to_client.pop_front().unwrap().1).unwrap();
            }
            // As the app has it.
            self.client.frame(self.input, self.paused, seconds.min(0.1) as f32, |sim| {
                self.heard.extend(sim.noises.iter().map(|noise| noise.sound));
            });
            let said = self.sent.try_iter().flatten().map(|request| Heard::Said(self.id, request));
            for heard in said.chain(self.here.try_iter()) {
                let after = self.to_server.back().map_or(0.0, |r| r.0);
                self.to_server.push_back((self.arrives(now, after), heard));
            }
            let at = |player: &Player| player.drawn_at(self.client.between());
            self.drawn.push(at(&self.client.entities.me.player));
            self.others.push(self.client.others().map(|other| at(&other.player)).collect());
        }
    }

    /// Several who play together, by a made-up clock.
    struct Party {
        server: Server,
        all: Vec<Friend>,
        now: f64,
        /// How many frames a second everyone draws, not at the same time as the server's ticks.
        rate: f64,
        /// The server's tick takes until then.
        busy: f64,
        /// How long each of them takes.
        takes: f64,
        /// When each frame was.
        frames: Vec<f64>,
    }

    impl Party {
        fn new(sim: Sim) -> Self {
            let (telling, told) = channel();
            let mut server = Server::of(settle(sim), None, telling);
            server.tell(&[]);
            let mut party =
                Self { server, all: Vec::new(), now: 0.0, rate: 60.0, busy: 0.0, takes: 0.0, frames: Vec::new() };
            party.add(HERE, told, 0.0, 0.0);
            party
        }

        /// The same with a friend, who has loaded.
        fn of_two(sim: Sim, delay: f64, uneven: f64) -> Self {
            let mut party = Self::new(sim);
            party.join(1, delay, uneven);
            party
        }

        /// Someone alone who has walked for a bit, and which frame that's in.
        fn walking(delay: f64, rate: f64) -> (Self, usize) {
            let mut party = Self { rate, ..Self::new(made::sim(1, 2)) };
            party.all[0].delay = delay;
            party.does(0, WALK, 3.0);
            let from = party.frames.len() - 1;
            (party, from)
        }

        fn add(&mut self, id: u64, told: Receiver<News>, delay: f64, uneven: f64) {
            let (link, sent, here, news) = Link::new(id != HERE);
            let (mut first, mut known) = (told.recv().unwrap(), Default::default());
            if id != HERE {
                first = over_network(&first, &mut known);
            }
            news.send(first).unwrap();
            let world = &self.server.sim.world;
            let client = Client::of(link, world.load_radius()).unwrap();
            self.all.push(Friend {
                id,
                client,
                delay,
                uneven,
                sent,
                here,
                told,
                news,
                to_server: VecDeque::new(),
                to_client: VecDeque::new(),
                known,
                input: Input::default(),
                paused: false,
                drawn: Vec::new(),
                others: Vec::new(),
                heard: Vec::new(),
            });
        }

        /// Someone joins, and has loaded.
        fn join(&mut self, id: u64, delay: f64, uneven: f64) {
            self.begin_to_join(id, delay, uneven);
            let has_loaded = |_| {
                self.play(1.0 / self.rate);
                self.all.last().unwrap().client.loading.is_none()
            };
            assert!((0..1000).any(has_loaded));
        }

        fn begin_to_join(&mut self, id: u64, delay: f64, uneven: f64) {
            let (news, told) = channel();
            self.server.hear(Heard::Joined { client: id, player: PlayerId(id.into()).into(), news });
            self.add(id, told, delay, uneven);
        }

        fn leave(&mut self, id: u64) {
            self.all.retain(|f| f.id != id);
            self.server.hear(Heard::Gone(id));
        }

        fn play(&mut self, seconds: f64) {
            let frame = 1.0 / self.rate;
            (0..(seconds / frame) as u32).for_each(|_| self.frame(frame));
        }

        /// One of them does this from now on, for so many seconds.
        fn does(&mut self, who: usize, input: Input, seconds: f64) {
            self.all[who].input = input;
            self.play(seconds);
        }

        fn frame(&mut self, seconds: f64) {
            let end = self.now + seconds;
            loop {
                // Whatever is first: something gets to the server, or it's time for a tick.
                let due = self.server.next.as_secs_f64().max(self.now).max(self.busy);
                let next = |friend: &Friend| friend.to_server.front().map_or(f64::INFINITY, |r| r.0);
                let first = self.all.iter_mut().min_by(|a, b| next(a).total_cmp(&next(b))).unwrap();
                let heard = next(first);
                let ticks = !self.server.waits() && due < heard;
                let at = if ticks { due } else { heard };
                if at > end {
                    break;
                }
                self.now = self.now.max(at);
                if ticks {
                    // Rounded up, or it could be just before it's due.
                    assert!(self.server.pass(std::time::Duration::from_secs_f64(at + 1e-7)));
                    self.busy = self.busy.max(self.now + self.takes);
                } else {
                    self.server.hear(first.to_server.pop_front().unwrap().1);
                }
                self.all.iter_mut().for_each(|friend| friend.is_told(self.now));
            }
            self.now = end;
            self.frames.push(end);
            self.all.iter_mut().for_each(|friend| friend.frame(end, seconds));
        }

        /// How many ticks of walking the first one was drawn ahead of where they'd be if they walked evenly all the time
        /// from this frame on: the most and the least.
        fn ahead(&self, from: usize) -> (f32, f32) {
            let speed = -self.server.sim.entities.me.player.velocity.z;
            assert!(speed > 1.0, "they walk");
            let (drawn, frames) = (&self.all[0].drawn[from..], &self.frames[from..]);
            let ticks = |(at, time): (&Point, &f64)| ((drawn[0].z - at.z) / speed - (time - frames[0]) as f32) / TICK;
            let ahead = drawn.iter().zip(frames).map(ticks);
            ahead.fold((f32::MIN, f32::MAX), |(most, least), a| (most.max(a), least.min(a)))
        }

        /// Where the server has someone.
        fn pos(&self, id: u64) -> Point {
            self.server.sim.someone(PlayerId(id.into())).unwrap().player.pos
        }

        fn put(&mut self, id: u64, pos: impl Into<Point>) {
            let pos = pos.into();
            let sim = &mut self.server.sim;
            sim.as_player(PlayerId(id.into()), |sim| {
                sim.entities.me.player.pos =
                    sim.world.prepare(pos.x.floor() as i32, pos.z.floor() as i32) + Vec3::Y * 0.01;
                sim.entities.me.player.hold_still();
            });
        }
    }

    /// Whether someone who walks north does.
    fn goes_back(places: &[Point]) -> bool {
        places.windows(2).any(|w| w[1].z - w[0].z >= 1e-3)
    }

    /// The most that something moved from one frame to the next, along the ground.
    fn fastest(places: &[Point]) -> f32 {
        places.windows(2).map(|w| (w[1] - w[0]).with_y(0.0).length()).fold(0.0, f32::max)
    }

    /// They only play once they have all that's around them, and until then nothing happens to them.
    #[test]
    fn whoever_joins_loads_first() {
        for delay in [0.0, 0.3] {
            let mut sim = made::sim(1, 4);
            sim.time = climate::WINTER;
            sim.world.cover = Cover::all_like(1, sim.time, Vec2::ZERO);
            let mut party = Party::new(sim);
            party.begin_to_join(1, delay, 0.0);
            let is_up = |party: &Party| party.server.sim.someone(PlayerId(1)).unwrap().is_up;
            assert!(party.all[1].client.loading.is_some() && !is_up(&party));
            // All of that at once: it would look bare without.
            assert!(party.all[1].client.world.cover == party.server.sim.world.cover);
            party.all[1].input = WALK;
            let (from, mut parts) = (party.pos(1), vec![0]);
            while let Some(part) = party.all[1].client.loading {
                assert!(party.pos(1) == from && part >= *parts.last().unwrap() && parts.len() < 600, "{parts:?}");
                parts.push(part);
                party.play(1.0 / 60.0);
            }
            let client = &party.all[1].client;
            let near = ChunkPos::containing(client.entities.me.player.pos).within(4);
            assert!(near.iter().all(|pos| client.world.chunk(*pos).is_some()));
            assert!(is_up(&party) && parts.iter().any(|part| (1..99).contains(part)), "{parts:?}");
            party.play(2.0 + 2.0 * delay);
            let went = party.pos(1).distance(from);
            assert!(went > 0.1, "{went}");
        }
    }

    #[test]
    fn whoever_is_moved_far_away_loads_that_first_and_then_plays_on() {
        let mut sim = calm();
        sim.rules.cheats = true;
        let mut party = Party::of_two(sim, 0.05, 0.0);
        party.join(2, 0.0, 0.0);
        party.put(2, party.pos(2) + Vec3::X * 400.0);
        party.all[1].input = WALK;
        let who = PlayerId(2).to_string();
        party.all[1].client.command(Command { order: Order::Teleport, who });
        let mut loads = |party: &mut Party| {
            party.play(1.0 / 60.0);
            party.all[1].client.loading.is_some()
        };
        assert!((0..60).any(|_| loads(&mut party)) && (0..600).any(|_| !loads(&mut party)));
        let from = party.pos(1);
        assert!(from.distance(party.pos(2)) < 3.0);
        assert!(party.all[1].client.world.chunk(ChunkPos::containing(from)).is_some());
        party.play(2.0);
        let (there, seen) = (party.pos(1), party.all[1].client.entities.me.player.pos);
        assert!((0.1..20.0).contains(&there.distance(from)) && there.distance(seen) < 2.0, "{from} {there} {seen}");
    }

    #[test]
    fn friends_move_right_away_however_slow_the_connection() {
        for (delay, uneven) in [(0.0, 0.0), (0.05, 0.01), (0.15, 0.03), (0.5, 0.1)] {
            let mut party = Party::of_two(made::sim(1, 2), delay, uneven);
            party.play(2.0 + 4.0 * delay);
            let from = party.all[1].drawn.len() - 1;
            party.does(1, Input { run: true, ..WALK }, 6.0);
            let friend = &party.all[1];
            let drawn = &friend.drawn[from..];
            // They set off at once, and nothing ever puts them back or ahead.
            assert!(drawn[10].distance(drawn[0]) > 0.2, "{delay}: {} after 10 frames", drawn[10].distance(drawn[0]));
            assert!(!goes_back(drawn), "{delay}: they go back");
            let step = fastest(&drawn[120..]);
            let usual = drawn[120].distance(drawn[300]) / 180.0;
            assert!(step < usual * 1.6, "{delay}: {step} in a frame, {usual} usually");
            // Everyone else sees them where they were not long ago.
            party.does(1, Input::default(), 2.0 + 4.0 * delay);
            let at = party.all[1].client.entities.me.player.pos;
            let seen = party.all[0].client.others().next().unwrap().player.pos;
            assert!(at.distance(party.pos(1)) < 1e-3 && at.distance(seen) < 1e-3, "{delay}: {at} {seen}");
            // And moving evenly, but for what comes unevenly.
            let seen: Vec<_> = party.all[0].others[from + 120..].iter().map(|o| o[0]).collect();
            assert!(fastest(&seen) < usual * 4.0, "{delay}: {} in a frame, {usual} usually", fastest(&seen));
        }
    }

    /// A friend this far from the server throws a spear at a deer that goes by, and aims ahead of where they see it. If it
    /// `stalls`, the server just did for 0.3 seconds. Returns after how long they see it fly, how far it goes in a frame at
    /// most, and whether it hit.
    fn spear_a_deer(delay: f64, stalls: bool) -> (f64, f32, bool) {
        const SPEED: f32 = 6.0;
        const FAR: f32 = 7.0;
        let mut party = Party::of_two(calm(), delay, 0.0);
        let feet = party.pos(1).floor().as_ivec3();
        fill(&mut party.server.sim, feet, (-9, -1, -12), (9, 5, 3), on_dirt);
        party.put(HERE, party.pos(1) + Vec3::Z * 12.0);
        let start = party.pos(1) + Vec3::new(-7.0, 0.0, -FAR);
        let mut deer = crate::Animal::at(crate::animals::Kind::Deer, start);
        // It goes nowhere by itself.
        (deer.asleep, deer.life.tame) = (true, true);
        party.server.sim.entities.animals = vec![deer].into();
        party.server.sim.as_player(PlayerId(1), |sim| {
            sim.entities.me.inventory = Inventory::default();
            sim.entities.me.inventory.add(Item::Spear, 1);
        });
        let frame = |party: &mut Party, dig: bool| {
            if let Some(deer) = party.server.sim.entities.animals.first_mut().filter(|deer| !deer.is_dead()) {
                deer.pos += Vec3::X * SPEED * TICK;
            }
            party.does(1, Input { dig, ..Input::default() }, 1.01 / 60.0);
        };
        (0..30).for_each(|_| frame(&mut party, false));
        if stalls {
            party.busy = party.now + 0.3;
        }
        (0..60).for_each(|i| frame(&mut party, i > 30));
        let client = &mut party.all[1].client;
        let (eye, seen) = (client.entities.me.player.eye(1.0), client.entities.animals[0].middle());
        let ahead = Vec3::X * SPEED * FAR / 28.0 + Vec3::Y * 0.2;
        let mut aimed = client.entities.me.player.clone();
        aimed.look_at(seen + ahead);
        assert!(eye.distance(seen) < 9.0);
        client.act(Action::Look {
            right: aimed.yaw - client.entities.me.player.yaw,
            up: aimed.pitch - client.entities.me.player.pitch,
        });
        let from = party.now;
        let (mut flew, mut at) = (None, Vec::new());
        for _ in 0..90 {
            frame(&mut party, false);
            let client = &party.all[1].client;
            assert!(
                client.entities.drops.len() <= 1 && client.entities.me.inventory.count(Item::Spear) == 0,
                "there's only one"
            );
            if let Some(drop) = client.entities.drops.iter().find(|drop| drop.flying) {
                flew = flew.or(Some(party.now - from));
                at.push(drop.drawn_at(client.between()));
            }
        }
        let heard = |sound: crate::Sound| party.all[1].heard.iter().filter(|s| **s == sound).count();
        let hits = heard(crate::Sound::Strike);
        assert!(heard(crate::Sound::Throw) == 1 && hits <= 1, "{hits} hits are heard after {delay} s");
        let whole = crate::animals::Kind::Deer.health();
        let farthest = at.windows(2).map(|w| w[0].distance(w[1])).fold(0.0, f32::max);
        (
            flew.unwrap_or(f64::INFINITY),
            farthest,
            party.server.sim.entities.animals.first().is_none_or(|deer| deer.health < whole),
        )
    }

    #[test]
    fn a_spear_flies_at_once_and_hits_what_was_aimed_at_however_late_the_server_is() {
        let all = [(0.0, false), (0.04, false), (0.04, true), (0.12, true)]
            .map(|(delay, stalls)| (delay, stalls, spear_a_deer(delay, stalls)));
        // It flies 28 blocks a second, evenly, also once the server tells of it.
        assert!(all.iter().all(|(_, _, (after, far, hit))| *after < 0.04 && *far < 1.0 && *hit), "{all:?}");
    }

    #[test]
    fn every_hit_counts_even_if_the_server_is_always_slow() {
        for who in [HERE, 1] {
            let mut party = Party::of_two(calm(), 0.02, 0.0);
            let feet = party.pos(who).floor().as_ivec3();
            fill(&mut party.server.sim, feet, (-4, -1, -4), (4, 4, 4), on_dirt);
            party.put(1 - who, party.pos(who) + Vec3::Z * 12.0);
            let mut deer = crate::Animal::at(crate::animals::Kind::Deer, party.pos(who) + Vec3::NEG_Z * 1.8);
            let (whole, at) = (deer.health, deer.pos);
            (deer.asleep, deer.life.tame) = (true, true);
            party.server.sim.entities.animals = vec![deer].into();
            party.play(0.5);
            // 30 ticks a second.
            party.takes = 1.0 / 30.0;
            let friend = &mut party.all[who as usize];
            let mut aimed = friend.client.entities.me.player.clone();
            aimed.look_at(at + Vec3::Y);
            let (right, up) = (
                aimed.yaw - friend.client.entities.me.player.yaw,
                aimed.pitch - friend.client.entities.me.player.pitch,
            );
            friend.client.act(Action::Look { right, up });
            let mut hits = 0;
            for i in 0..900 {
                party.does(who as usize, Input { dig: i < 870, ..Input::default() }, 1.01 / 60.0);
                let deer = &mut party.server.sim.entities.animals[0];
                hits += usize::from(deer.health < whole);
                // It gets well at once, and stays there.
                (deer.health, deer.pos, deer.velocity, deer.asleep, deer.fear) = (whole, at, Vec3::ZERO, true, 0.0);
            }
            let shown = party.all[who as usize].heard.iter().filter(|s| **s == crate::Sound::Strike).count();
            assert!(shown > 20 && hits + 1 >= shown, "{hits} of {shown} hits of {who} count");
        }
    }

    #[test]
    fn a_spear_is_raised_right_after_it_was_lowered() {
        let mut sim = calm();
        sim.entities.me.inventory = Inventory::default();
        sim.entities.me.inventory.add(Item::Spear, 1);
        let mut test = Test::new(sim);
        test.tick(Input::default());
        let dig = |test: &mut Test| {
            let step = test.seen.step(Input { dig: true, ..Input::default() });
            test.seen.act(step);
        };
        test.seen.act(Action::LowerHands);
        dig(&mut test);
        assert!(test.seen.entities.me.hands.takes_aim());
        // The server hasn't heard of any of that.
        test.learn();
        assert!(test.seen.entities.me.hands.takes_aim());
        dig(&mut test);
        test.seen.act(Action::LowerHands);
        test.learn();
        assert!(!test.seen.entities.me.hands.takes_aim());
    }

    #[test]
    fn everyone_sees_a_cart_that_a_friend_pushes() {
        let mut sim = calm();
        let middle = sim.entities.me.player.pos.floor().as_ivec3();
        let rails = |p: IVec3| if p.x == 2 && p.y == 0 { Block::Rails } else { on_dirt(p) };
        fill(&mut sim, middle, (-3, -2, -14), (3, 3, 6), rails);
        let start = middle.as_vec3() + Vec3::new(2.5, 0.1, 0.5);
        sim.entities.sleds.push(crate::Sled::cart_at(start, 0.0));
        let mut party = Party::of_two(sim, 0.05, 0.0);
        party.put(1, start + Vec3::Z * 1.5);
        party.play(1.0);
        party.does(1, WALK, 2.0);
        party.does(1, Input::default(), 10.0);
        let at = party.server.sim.entities.sleds[0].pos;
        assert!((at - Point::from(start)).z < -4.0, "{start} to {at}");
        for friend in &party.all {
            assert_eq!(friend.client.entities.sleds[0], party.server.sim.entities.sleds[0]);
        }
    }

    #[test]
    fn everyone_sees_a_boat_turn_smoothly() {
        use crate::heading::angle;

        let mut sim = calm();
        let middle = sim.entities.me.player.pos.floor().as_ivec3();
        let is_pool = |p: IVec3| (-3..0).contains(&p.y) && p.x.abs() < 8 && p.z.abs() < 8;
        let pool = |p: IVec3| if is_pool(p) { Block::Water } else { on_dirt(p) };
        fill(&mut sim, middle, (-9, -4, -9), (9, 5, 9), pool);
        let mut party = Party::new(sim);
        // One to row with them, and one to watch.
        party.join(1, 0.05, 0.0);
        party.join(2, 0.05, 0.0);
        party.put(2, middle.as_vec3() + Vec3::new(8.5, 0.0, 0.5));
        let sim = &mut party.server.sim;
        let mut boat = Boat::at(middle.as_vec3() + Vec3::new(0.5, -0.3, 0.5), 0.0);
        boat.sections = vec![Section { width: 1, hull: Some(Hull::Wood), ..Default::default() }; 4];
        for s in [1, 2] {
            boat.sections[s].room[0] = Some(Fitting::Seat);
        }
        boat.rowers = vec![(sim.entities.me.id, (2, 0)), (PlayerId(1), (1, 0))];
        sim.entities.boats.push(boat);
        party.play(2.0);
        party.does(0, Input { walk: Vec2::X, ..Input::default() }, 3.0);
        for rate in [50.0, 60.0, 144.0] {
            party.rate = rate;
            party.play(1.0);
            // Which way the boat is for each of them in each frame, and how far from that the rowers face.
            let mut seen = vec![Vec::new(); 3];
            for _ in 0..rate as u32 {
                party.play(1.5 / rate);
                for (friend, seen) in party.all.iter().zip(&mut seen) {
                    let (client, t) = (&friend.client, friend.client.between());
                    let yaw = client.entities.boats[0].drawn(t).1;
                    let rowers = client.everyone().filter(|p| p.player.seated);
                    let mut beside: Vec<_> = rowers.map(|p| (p.id, angle(p.player.facing(t) - yaw))).collect();
                    beside.sort_by_key(|b| b.0);
                    seen.push((yaw, beside));
                }
            }
            for (who, seen) in seen.iter().enumerate() {
                let turns: Vec<_> = seen.windows(2).map(|w| angle(w[1].0 - w[0].0)).collect();
                let usual = turns.iter().sum::<f32>() / turns.len() as f32;
                assert!(usual * rate as f32 > 0.5, "it turns {usual} in a frame");
                let uneven = turns.iter().map(|by| (by - usual).abs()).fold(0.0, f32::max);
                assert!(uneven < usual * 0.2, "{who} at {rate} Hz: {uneven} off from {usual}");
                for (_, beside) in seen {
                    assert_eq!(beside.len(), 2);
                    for (a, b) in beside.iter().zip(&seen[0].1) {
                        let off = angle(a.1 - b.1).abs();
                        assert!(off < 1e-3, "{who} at {rate} Hz: a rower is {off} off from the boat");
                    }
                }
            }
        }
    }

    /// Someone in single player, or who joined with a connection that takes this long, with 64 planks in hand. Returns who
    /// it is in `all`.
    fn builder(delay: Option<f64>) -> (Party, usize) {
        let mut sim = calm();
        // Blocks stay where the tests put them.
        sim.collapses = false;
        let mut party = Party::new(sim);
        let who = delay.map_or(0, |delay| {
            party.join(1, delay, delay / 5.0);
            // Not where the other one stands.
            party.put(1, party.pos(0) + Vec3::X * 6.0);
            1
        });
        let id = PlayerId(party.all[who].id.into());
        party.server.sim.as_player(id, |sim| sim.entities.me.inventory.add(Item::Block(Block::Planks), 64));
        party.play(1.0 + 4.0 * delay.unwrap_or(0.0));
        (party, who)
    }

    const CONNECTIONS: [Option<f64>; 5] = [None, Some(0.0), Some(0.05), Some(0.15), Some(0.4)];

    fn planks(sim: &Sim) -> u32 {
        sim.entities.me.inventory.count(Item::Block(Block::Planks))
    }

    #[test]
    fn what_someone_places_is_there_at_once() {
        for delay in CONNECTIONS {
            let (mut party, who) = builder(delay);
            let late = delay.unwrap_or(0.0);
            party.all[who].client.act(Action::Look { right: 0.0, up: -0.9 });
            party.play(0.5);
            let client = &party.all[who].client;
            let [(at, _)] = client.placing()[..] else { panic!("there's room for one") };
            let mut log = LogReader::default();
            client.world.changes_for(&mut log);
            party.all[who].input = Input { use_held: true, ..Input::default() };
            // Two frames, as a step may not be due in the first.
            party.play(2.0 / 60.0);
            party.all[who].input = Input::default();
            let client = &party.all[who].client;
            assert_eq!((client.world.at(at), planks(client)), (Some(Block::Planks), 63), "{delay:?}");
            assert!(client.world.changes_for(&mut log).iter().any(|change| change.at == at), "it's drawn");
            if late > 0.0 {
                assert_ne!(party.server.sim.world.at(at), Some(Block::Planks), "{delay:?}: it isn't known yet");
            }
            // And it stays.
            for _ in 0..(60.0 * (0.5 + 4.0 * late)) as u32 {
                party.play(1.0 / 60.0);
                let client = &party.all[who].client;
                assert_eq!((client.world.at(at), planks(client)), (Some(Block::Planks), 63), "{delay:?}");
            }
            assert_eq!(party.server.sim.world.at(at), Some(Block::Planks));
            assert_eq!(party.server.sim.as_player(PlayerId(party.all[who].id.into()), |sim| planks(sim)), Some(63));
        }
    }

    #[test]
    fn everything_is_placed_as_the_server_does_it() {
        use crate::item::{ICE, LIT_TORCH, TORCH};

        let blocks = [Block::Chest, Block::Door, Block::Bed, Block::Snow1, Block::Campfire, Block::SpruceSapling];
        for item in blocks
            .map(Item::Block)
            .into_iter()
            .chain([Block::Ladder, Block::Sign].map(Item::Block))
            .chain([ICE, TORCH, LIT_TORCH])
        {
            let mut sim = calm();
            let middle = sim.entities.me.player.pos.floor().as_ivec3();
            let (from, to) = ((-4, -1, -4), (4, 3, 4));
            fill(&mut sim, middle, from, to, on_dirt);
            sim.entities.me.inventory.add(item, 3);
            (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (0.0, -0.6);
            if item == Item::Block(Block::Ladder) {
                // It needs a wall.
                (0..3).for_each(|y| sim.world.set(middle + IVec3::new(0, y, -2), Block::Planks));
            }
            let mut test = Test::new(sim);
            (0..20).for_each(|_| test.tick(Input::default()));
            let cell = |sim: &Sim, p: IVec3| (sim.world.at(middle + p), sim.world.buried(middle + p));
            let look = |sim: &Sim| cells(from, to).map(|p| cell(sim, p)).collect::<Vec<_>>();
            let before = look(&test.seen);

            let step = test.seen.step(Input { use_held: true, ..Input::default() });
            test.act(step);
            let ahead = look(&test.seen);
            assert!(ahead != before, "{item:?} is there at once");
            assert_eq!(look(&test.server.sim), before);
            test.learn();
            assert!(look(&test.server.sim) == ahead, "{item:?} is the same on the server");
            // Nor is it used, or another one placed, while the button is still held.
            (0..5).for_each(|_| test.tick(Input { use_held: true, ..Input::default() }));
            for sim in [&test.server.sim, &test.seen.sim, &test.far.sim] {
                assert!(look(sim) == ahead && sim.entities.me.open_chest.is_none(), "{item:?} stays");
                assert_eq!(sim.entities.me.inventory.count(item), if item == ICE { 0 } else { 2 }, "{item:?}");
            }
        }
    }

    /// Someone who looks down at flat dirt, and what they'd dig there.
    fn digger(delay: Option<f64>) -> (Party, usize, IVec3) {
        let (mut party, who) = builder(delay);
        let feet = party.pos(party.all[who].id).floor().as_ivec3();
        fill(&mut party.server.sim, feet, (-3, -3, -3), (3, 3, 3), on_dirt);
        party.all[who].client.act(Action::Look { right: 0.0, up: -0.9 });
        party.play(0.5 + 4.0 * delay.unwrap_or(0.0));
        let at = party.all[who].client.target().unwrap().pos;
        assert_eq!(party.all[who].client.world.at(at), Some(Block::Dirt));
        party.all[who].heard.clear();
        (party, who, at)
    }

    /// What they and the server tell each other from now on takes this long, and then comes all at once.
    fn stall(party: &mut Party, who: usize, seconds: f64) {
        let delay = std::mem::replace(&mut party.all[who].delay, seconds);
        party.play(1.0 / 30.0);
        party.all[who].delay = delay;
    }

    /// Have them dig until it's gone for them. Returns how many seconds that took.
    fn dig_out(party: &mut Party, who: usize, at: IVec3) -> f64 {
        let from = party.now;
        party.all[who].input = Input { dig: true, ..Input::default() };
        while party.all[who].client.world.at(at) != Some(Block::Air) {
            assert!(party.now < from + 3.0, "it's never dug out");
            party.play(1.0 / 60.0);
        }
        party.all[who].input = Input::default();
        party.now - from
    }

    #[test]
    fn what_someone_digs_out_is_gone_at_once() {
        for delay in CONNECTIONS {
            let (mut party, who, at) = digger(delay);
            let late = delay.unwrap_or(0.0);
            let took = dig_out(&mut party, who, at);
            assert!((0.75..0.9).contains(&took), "{delay:?}: it took {took}");
            if late > 0.0 {
                assert_eq!(party.server.sim.world.at(at), Some(Block::Dirt), "{delay:?}: it isn't known yet");
            }
            for _ in 0..(60.0 * (0.5 + 4.0 * late)) as u32 {
                party.play(1.0 / 60.0);
                assert_eq!(party.all[who].client.world.at(at), Some(Block::Air), "{delay:?}: it stays gone");
            }
            assert_eq!(party.server.sim.world.at(at), Some(Block::Air));
            let heard = |what: fn(&Sound) -> bool| party.all[who].heard.iter().filter(|s| what(s)).count();
            let (digs, breaks) = (heard(|s| matches!(s, Sound::Dig(_))), heard(|s| matches!(s, Sound::Break(_))));
            assert!((3..=4).contains(&digs) && breaks == 1, "{delay:?}: heard {digs} times, and {breaks}");
        }
    }

    #[test]
    fn a_chest_is_dug_out_with_or_without_something_in_it() {
        for full in [true, false] {
            let (mut party, who, at) = digger(Some(0.15));
            party.server.sim.world.set(at, Block::Chest);
            if full {
                let mut chest = Chest::default();
                chest.items.add(Item::Rock, 1);
                party.server.sim.chests.insert(at, chest);
            }
            party.play(1.0);
            party.all[who].heard.clear();
            dig_out(&mut party, who, at);
            party.play(0.5);
            assert_eq!(party.server.sim.world.at(at), Some(Block::Air));
            assert!(party.server.sim.chests.is_empty());
            assert!(party.all[who].heard.iter().any(|s| matches!(s, Sound::Break(_))), "{full}");
        }
    }

    #[test]
    fn who_only_looks_on_sees_what_the_hands_do() {
        let mut sim = calm();
        let at = sim.entities.me.player.pos.floor().as_ivec3() - IVec3::Y;
        sim.world.set(at, Block::Stone);
        sim.entities.me.player.pitch = -1.5;
        let (mut teller, mut seen) = (Teller::default(), Seen::new(2));
        for _ in 0..10 {
            sim.tick(&Input { dig: true, ..Input::default() });
            seen.learn(teller.tell(&sim, Vec::new(), usize::MAX));
        }
        assert!(sim.entities.me.hands.digging().is_some());
        assert_eq!(seen.entities.me.hands.digging(), sim.entities.me.hands.digging());
    }

    #[test]
    fn others_see_how_far_along_what_someone_digs_is() {
        let (mut party, who, at) = digger(Some(0.05));
        party.all[who].input = Input { dig: true, ..Input::default() };
        let from = party.now;
        let mut seen = Vec::new();
        while party.all[0].client.world.at(at) == Some(Block::Dirt) {
            assert!(party.now < from + 3.0, "it's never dug out");
            party.play(1.0 / 60.0);
            let digs = party.all[0].client.others().next().unwrap().hands.digging();
            seen.extend(digs.filter(|&(pos, _)| crate::places::same(pos, at)).map(|(_, progress)| progress));
        }
        assert!(seen.is_sorted(), "{seen:?}");
        assert!(seen[0] < 0.2 && seen.last().unwrap() > &0.8, "{seen:?}");
    }

    #[test]
    fn who_takes_a_sled_can_dig_on_once_they_let_go() {
        let (mut party, who, at) = digger(Some(0.4));
        party.server.sim.entities.sleds.push(crate::Sled::at(at.as_vec3() + Vec3::new(0.5, 1.0, 0.5), 0.0));
        party.play(2.0);
        party.all[who].input = Input { dig: true, ..Input::default() };
        let from = party.now;
        while !party.all[who].client.entities.me.hands.is_lifted() {
            assert!(party.now < from + 5.0, "it's never taken");
            party.play(1.0 / 60.0);
        }
        assert!(party.server.sim.entities.sleds.is_empty());
        party.play(0.5);
        assert!(
            party.all[who].client.entities.me.hands.digging().is_none(),
            "what's behind it stays as long as they hold the button"
        );
        party.all[who].input = Input::default();
        party.play(0.05);
        party.all[who].input = Input { dig: true, ..Input::default() };
        party.play(0.05);
        for _ in 0..30 {
            party.play(1.0 / 60.0);
            let client = &party.all[who].client;
            assert!(
                client.entities.me.hands.digging().is_some_and(|(_, progress)| progress > 0.0),
                "it doesn't wait for the server"
            );
        }
    }

    /// Also as they fall, and when the server takes longer for each tick than there is.
    #[test]
    fn who_digs_on_and_on_digs_the_same_as_the_server() {
        // The last one's connection stalls for 4 seconds.
        let all = [(None, 0.0, false), (Some(0.15), 0.0, false), (Some(0.4), 0.0, false), (Some(0.05), 0.03, false)];
        for (delay, takes, stalls) in all.into_iter().chain([(Some(0.05), 0.0, true)]) {
            let (mut party, who, _) = digger(delay);
            let id = PlayerId(party.all[who].id.into());
            let feet = party.pos(party.all[who].id).floor().as_ivec3();
            fill(&mut party.server.sim, feet, (0, -12, 0), (0, -1, 0), |_| Block::Dirt);
            let shovel = Item::Tool(crate::Tool::Shovel, crate::Metal::Copper);
            party.server.sim.as_player(id, |sim| {
                sim.entities.me.inventory = Inventory::default();
                sim.entities.me.inventory.add(shovel, 1);
            });
            party.all[who].client.act(Action::Look { right: 0.0, up: -2.0 });
            party.play(1.0 + 4.0 * delay.unwrap_or(0.0));
            party.takes = takes;
            party.all[who].input = Input { dig: true, ..Input::default() };
            let left =
                |sim: &Sim| (1..=12).filter(|down| sim.world.at(feet - IVec3::Y * *down) == Some(Block::Dirt)).count();
            let mut last = 12;
            for i in 0..if stalls { 270 } else { 150 } {
                if stalls && i == 10 {
                    stall(&mut party, who, 4.0);
                }
                party.play(1.0 / 60.0);
                let now = left(&party.all[who].client);
                assert!(now <= last, "{delay:?}: a block came back");
                last = now;
            }
            party.all[who].input = Input::default();
            party.play(3.0);
            assert!(last < 9, "{delay:?}: only {last} left");
            assert_eq!([left(&party.all[who].client), left(&party.server.sim)], [last; 2], "{delay:?}, {takes}");
            let worn = party.server.sim.as_player(id, |sim| sim.entities.me.inventory.uses(shovel));
            assert_eq!(worn, Some(party.all[who].client.entities.me.inventory.uses(shovel)), "{delay:?}");
        }
    }

    #[test]
    fn what_a_scythe_cuts_is_gone_at_once_and_stays_gone_for_who_turns_and_walks_away() {
        let (mut party, who, _) = digger(Some(0.3));
        let id = PlayerId(party.all[who].id.into());
        let feet = party.pos(party.all[who].id).floor().as_ivec3();
        fill(&mut party.server.sim, feet, (-3, 0, -3), (3, 0, 3), |_| Block::TallGrass3);
        party.server.sim.as_player(id, |sim| {
            sim.entities.me.inventory = Inventory::default();
            sim.entities.me.inventory.add(Item::Tool(crate::Tool::Scythe, crate::Metal::Copper), 1);
        });
        party.play(2.0);
        let left =
            |sim: &Sim| cells((-3, 0, -3), (3, 0, 3)).filter(|&p| sim.world.at(feet + p) != Some(Block::Air)).count();
        let target = party.all[who].client.target().unwrap().pos;
        assert_eq!((left(&party.all[who].client), target.y), (49, feet.y));
        dig_out(&mut party, who, target);
        let now = left(&party.all[who].client);
        assert!((20..40).contains(&now) && left(&party.server.sim) == 49, "{now} are left before the server knows");
        party.all[who].client.act(Action::Look { right: 2.0, up: 0.0 });
        party.all[who].input = WALK;
        for _ in 0..90 {
            party.play(1.0 / 60.0);
            assert_eq!(left(&party.all[who].client), now, "none comes back");
        }
        assert_eq!(left(&party.server.sim), now);
    }

    #[test]
    fn digging_counts_while_the_server_itself_stalls() {
        let (mut party, who, _) = digger(Some(0.05));
        let feet = party.pos(party.all[who].id).floor().as_ivec3();
        fill(&mut party.server.sim, feet, (0, -12, 0), (0, -1, 0), |_| Block::Dirt);
        party.all[who].client.act(Action::Look { right: 0.0, up: -2.0 });
        party.play(1.0);
        let id = PlayerId(party.all[who].id.into());
        // They have no time left from when they joined.
        party.server.sim.as_player(id, |sim| sim.entities.me.hands.limits = Default::default());
        party.busy = party.now + 2.0;
        party.does(who, Input { dig: true, ..Input::default() }, 2.5);
        party.does(who, Input::default(), 2.0);
        let left = |sim: &Sim| (1..=12).filter(|y| sim.world.at(feet - IVec3::Y * *y) == Some(Block::Dirt)).count();
        let both = [left(&party.all[who].client), left(&party.server.sim)];
        assert!(both[0] == both[1] && both[0] <= 10, "{both:?} are left");
    }

    #[test]
    fn what_cannot_be_dug_out_after_all_is_there_again() {
        let (mut party, who, at) = digger(Some(0.15));
        party.does(who, Input { dig: true, ..Input::default() }, 0.75);
        // That takes much longer.
        party.server.sim.world.set(at, Block::Stone);
        dig_out(&mut party, who, at);
        party.play(1.0);
        assert_eq!(party.all[who].client.world.at(at), Some(Block::Stone));
        assert_eq!(party.server.sim.world.at(at), Some(Block::Stone));
    }

    /// Have them look at a place.
    fn aim(party: &mut Party, who: usize, at: Vec3) {
        let client = &mut party.all[who].client;
        let mut aimed = client.entities.me.player.clone();
        aimed.look_at(at);
        client.act(Action::Look {
            right: aimed.yaw - client.entities.me.player.yaw,
            up: aimed.pitch - client.entities.me.player.pitch,
        });
    }

    #[test]
    fn digging_is_heard_at_once_while_the_connection_stalls() {
        let (mut party, who, at) = digger(Some(0.05));
        stall(&mut party, who, 3.0);
        party.play(0.2);
        party.all[who].heard.clear();
        dig_out(&mut party, who, at);
        let breaks = |party: &Party| party.all[who].heard.iter().filter(|s| matches!(s, Sound::Break(_))).count();
        assert_eq!(breaks(&party), 1);
        party.play(4.0);
        assert_eq!(breaks(&party), 1, "not again later");
    }

    #[test]
    fn what_they_did_last_is_done_before_it_is_saved() {
        let mut party = Party::new(calm());
        party.play(0.5);
        party.server.sim.entities.me.inventory.add(Item::Rock, 3);
        let slot =
            party.server.sim.entities.me.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == Item::Rock));
        party.server.sim.entities.me.inventory.select(slot.unwrap());
        let step = party.all[0].client.seen.step(Input::default());
        let last = [Request::Act(step), Request::Act(Action::Throw { all: true }), Request::Finish { leave: false }];
        last.into_iter().for_each(|request| party.server.hear(Heard::Said(HERE, request)));
        assert_eq!(party.server.sim.entities.me.inventory.count(Item::Rock), 0);
    }

    #[test]
    fn a_door_opens_at_once_and_is_heard_once() {
        for delay in CONNECTIONS {
            let (mut party, who, at) = digger(delay);
            let (door, late) = (at + IVec3::Y, delay.unwrap_or(0.0));
            party.server.sim.world.set(door, Block::Trapdoor);
            party.play(0.5 + 4.0 * late);
            aim(&mut party, who, door.as_vec3() + Vec3::new(0.5, 0.05, 0.5));
            let open = Block::Trapdoor.toggled();
            party.does(who, Input { use_held: true, ..Input::default() }, 2.0 / 60.0);
            for i in 0..(60.0 * (0.5 + 4.0 * late)) as u32 {
                assert_eq!(party.all[who].client.world.at(door), open, "{delay:?}, frame {i}");
                party.play(1.0 / 60.0);
            }
            assert_eq!(party.server.sim.world.at(door), open);
            let heard = party.all[who].heard.iter().filter(|s| **s == crate::Sound::Door).count();
            assert_eq!(heard, 1, "{delay:?}");
        }
    }

    /// What everyone relies on when the connection stalls: see `Sim::do_steps`.
    #[test]
    fn whatever_someone_does_while_it_stalls_comes_to_the_same() {
        let pick = Item::Tool(crate::Tool::Pick, crate::Metal::Steel);
        let play = |stalls: Option<f64>| {
            let (mut party, who, at) = digger(Some(0.05));
            let (id, feet) = (PlayerId(party.all[who].id.into()), party.pos(party.all[who].id).floor().as_ivec3());
            let (door, chest) = (feet + IVec3::X * 2, feet - IVec3::X * 2);
            let world = &mut party.server.sim.world;
            world.set(at, Block::Stone);
            world.set(door, Block::Trapdoor);
            world.set(chest, Block::Chest);
            party.server.sim.as_player(id, |sim| {
                sim.entities.me.inventory = Inventory::default();
                sim.entities.me.inventory.add(pick, 1);
                sim.entities.me.inventory.add(Item::Block(Block::Planks), 20);
            });
            party.play(1.0);
            if let Some(seconds) = stalls {
                stall(&mut party, who, seconds);
            }
            let click = |party: &mut Party| {
                party.does(who, Input { use_held: true, ..Input::default() }, 3.1 / 60.0);
                party.does(who, Input::default(), 3.1 / 60.0);
            };
            // They dig with the pick, throw it at their feet and take it up again, fill the hole, and then use a trapdoor and a chest.
            dig_out(&mut party, who, at);
            party.all[who].client.act(Action::Throw { all: true });
            party.all[who].client.act(Action::Move(Move::Select(1)));
            click(&mut party);
            aim(&mut party, who, door.as_vec3() + Vec3::new(0.5, 0.9, 0.5));
            click(&mut party);
            aim(&mut party, who, chest.as_vec3() + Vec3::new(0.5, 0.6, 0.5));
            click(&mut party);
            party.play(5.0);
            let client = &*party.all[who].client;
            party.server.sim.as_player(id, |sim| {
                let look = |sim: &Sim| {
                    let has = [pick, Item::Block(Block::Planks)].map(|item| sim.entities.me.inventory.count(item));
                    ([at, door].map(|p| sim.world.at(p)), has, sim.entities.me.open_chest.is_some())
                };
                assert_eq!(look(client), look(sim), "{stalls:?}: both have the same");
                look(sim)
            })
        };
        let all = [None, Some(1.0), Some(3.0)].map(play);
        let done = ([Some(Block::Planks), Block::Trapdoor.toggled()], [1, 19], true);
        assert_eq!(all, [Some(done); 3]);
    }

    /// How long the server's longest tick is, and a client's longest frame, when someone digs on and on and the connection
    /// stalls: `cargo test --release -p taiga-sim --lib report_digging -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_digging() {
        for (delay, seconds) in [(0.15, 0.0), (0.4, 0.0), (0.05, 4.5)] {
            let (mut party, who, at) = digger(Some(delay));
            fill(&mut party.server.sim, at, (0, -30, 0), (0, 0, 0), |_| Block::Dirt);
            let from = party.pos(party.all[who].id);
            party.server.sim.entities.animals = (0..300)
                .map(|i| Animal::at(Kind::Deer, from + Vec3::new((i % 20) as f32 + 9.0, 0.0, (i / 20) as f32)))
                .collect();
            party.play(2.0);
            if seconds > 0.0 {
                stall(&mut party, who, seconds);
            }
            party.all[who].input = Input { dig: true, ..Input::default() };
            let (mut frames, mut ticks) = (Vec::new(), Vec::new());
            for _ in 0..600 {
                let begun = Instant::now();
                party.server.tick();
                ticks.push(begun.elapsed().as_secs_f64() * 1000.0);
                let begun = Instant::now();
                party.all[who].frame(party.now, 1.0 / 60.0);
                frames.push(begun.elapsed().as_secs_f64() * 1000.0);
                let friend = &mut party.all[who];
                friend.is_told(party.now);
                while friend.to_server.front().is_some_and(|heard| heard.0 <= party.now) {
                    party.server.hear(friend.to_server.pop_front().unwrap().1);
                }
                party.now += 1.0 / 60.0;
            }
            for (what, all) in [("server's tick", &mut ticks), ("client's frame", &mut frames)] {
                all.sort_by(f64::total_cmp);
                println!("{delay} s late, stalls {seconds} s: {what} {:.3} ms, longest {:.2}", all[300], all[599]);
            }
        }
    }

    #[test]
    fn everyone_sees_what_is_written_on_a_sign() {
        let mut sim = calm();
        let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::X;
        sim.world.set(p, Block::BirchSign);
        let mut test = Test::new(sim);
        test.tick(Input::default());
        for text in ["To the lake", "To the\nmill", ""] {
            test.act(Action::Write(p, text.into()));
            (0..3).for_each(|_| test.tick(Input::default()));
            for sim in [&test.server.sim, &test.seen.sim, &test.far.sim] {
                assert_eq!(sim.signs.get(&p).map_or("", String::as_str), text);
            }
        }
    }

    #[test]
    fn what_is_written_shows_at_once() {
        let (mut party, who) = builder(Some(0.15));
        let p = party.pos(who as u64).floor().as_ivec3() + IVec3::X;
        party.server.sim.world.set(p, Block::BirchSign);
        party.play(1.0);
        party.all[who].client.act(Action::Write(p, "Mill".into()));
        for _ in 0..60 {
            assert_eq!(party.all[who].client.signs.get(&p).map(String::as_str), Some("Mill"));
            party.play(1.0 / 60.0);
        }
        // It's gone before the server hears what to write.
        party.server.sim.world.set(p, Block::Air);
        party.all[who].client.act(Action::Write(p, "Lake".into()));
        party.play(1.0);
        assert_eq!(party.all[who].client.signs.get(&p), None);
    }

    #[test]
    fn it_is_known_where_a_sign_was_put_up_on_the_way() {
        let (mut party, who) = builder(Some(0.05));
        let id = PlayerId(party.all[who].id.into());
        party.server.sim.as_player(id, |sim| {
            sim.entities.me.inventory = Inventory::default();
            sim.entities.me.inventory.add(Item::Block(Block::Sign), 20);
        });
        party.all[who].client.act(Action::Look { right: 0.0, up: -0.9 });
        party.play(1.0);
        let mut put = 0;
        for i in 0..120 {
            party.all[who].input = Input { use_held: i % 20 < 2, ..WALK };
            party.play(1.0 / 60.0);
            let client = &mut party.all[who].client;
            if let Some(at) = client.take_new_sign() {
                assert!(client.world.at(at).is_some_and(Block::is_sign), "there's none at {at}");
                put += 1;
            }
        }
        party.does(who, Input::default(), 1.0);
        let left = party.all[who].client.entities.me.inventory.count(Item::Block(Block::Sign));
        assert!(put > 1 && left == 20 - put, "{put} put up, {left} left");
    }

    #[test]
    fn what_cannot_be_placed_after_all_is_gone_again() {
        let (mut party, who) = builder(Some(0.15));
        // No tall grass is in the way.
        let feet = party.pos(who as u64).floor().as_ivec3();
        fill(&mut party.server.sim, feet, (-2, 0, -2), (2, 1, 2), |_| Block::Air);
        party.all[who].client.act(Action::Look { right: 0.0, up: -0.9 });
        party.play(1.0);
        let [(at, _)] = party.all[who].client.placing()[..] else { panic!("there's room for one") };
        // Someone else was first.
        party.server.sim.world.set(at, Block::Stone);
        party.does(who, Input { use_held: true, ..Input::default() }, 2.0 / 60.0);
        party.all[who].input = Input::default();
        assert_eq!(party.all[who].client.world.at(at), Some(Block::Planks));
        party.play(1.0);
        let client = &party.all[who].client;
        assert_eq!((client.world.at(at), planks(client)), (Some(Block::Stone), 64));
    }

    /// Someone places blocks while they move like this, looking this far up. Returns how many they placed.
    fn place_on_the_move(delay: Option<f64>, up: f32, input: Input) -> u32 {
        let (mut party, who) = builder(delay);
        let late = delay.unwrap_or(0.0);
        party.all[who].client.act(Action::Look { right: 0.0, up });
        party.play(0.5 + 4.0 * late);
        party.all[who].input = input;
        for i in 0..300 {
            party.play(1.0 / 60.0);
            let client = &mut party.all[who].client;
            // Where they really are, rather than where they're drawn.
            client.seen.put_back();
            let at = client.entities.me.player.pos;
            assert!(
                !client.entities.me.player.is_stuck(&client.world),
                "{delay:?} late, {up} up: stuck at {at} in frame {i}"
            );
        }
        // The server has them there too, and they can go on.
        party.does(who, Input::default(), 1.0 + 4.0 * late);
        let at = party.pos(party.all[who].id);
        assert!(party.all[who].client.entities.me.player.pos.distance(at) < 1e-3);
        party.does(who, Input { jump: true, walk: -Vec2::Y, ..Input::default() }, 1.0 + 4.0 * late);
        assert!(party.pos(party.all[who].id).distance(at) > 0.5, "{delay:?} late, {up} up: they can't leave {at}");
        let id = PlayerId(party.all[who].id.into());
        64 - party.server.sim.as_player(id, |sim| planks(sim)).unwrap()
    }

    #[test]
    fn nobody_gets_stuck_in_what_they_place() {
        let places = Input { use_held: true, ..Input::default() };
        for delay in CONNECTIONS {
            // Right below them as they jump, and in front of them as they walk or run there.
            let jumping = place_on_the_move(delay, -1.5, Input { jump: true, ..places });
            assert!(jumping > 2, "{delay:?} late: {jumping} placed");
            for (up, run) in [(-1.2, false), (-1.0, false), (-0.8, false), (-1.0, true), (-0.7, true)] {
                let placed = place_on_the_move(delay, up, Input { run, use_held: true, ..WALK });
                assert!(placed > 0, "{delay:?} late, {up} up: nothing placed");
            }
        }
    }

    #[test]
    fn whoever_is_in_a_block_is_pushed_up() {
        for delay in CONNECTIONS {
            // Up to their knees, only their head, and both.
            for cells in [vec![0], vec![1], vec![0, 1]] {
                let (mut party, who) = builder(delay);
                let id = party.all[who].id;
                let from = party.pos(id);
                let feet = from.floor().as_ivec3();
                for up in &cells {
                    party.server.sim.world.set(feet + IVec3::Y * *up, Block::Stone);
                }
                let top = (feet.y + cells[cells.len() - 1] + 1) as f32;
                party.play(1.0 + 4.0 * delay.unwrap_or(0.0));
                let sides = |pos: Point| (pos - from).with_y(0.0).length();
                for at in [party.pos(id), party.all[who].client.entities.me.player.pos] {
                    assert!((at.y - top).abs() < 0.01 && sides(at) < 0.01, "{delay:?} {cells:?}: {from} to {at}");
                }
                assert_eq!(party.all[who].client.entities.me.player.health, 100.0);
            }
        }
    }

    #[test]
    fn a_head_in_a_block_suffocates() {
        for delay in [None, Some(0.15)] {
            let (mut party, who) = builder(delay);
            let feet = party.pos(party.all[who].id).floor().as_ivec3();
            // There's no way up.
            (1..5).for_each(|up| party.server.sim.world.set(feet + IVec3::Y * up, Block::Stone));
            party.play(3.0);
            let client = &party.all[who].client;
            assert!(
                (60.0..85.0).contains(&client.entities.me.player.health),
                "{delay:?}: {}",
                client.entities.me.player.health
            );
            assert!(client.entities.me.death.is_none());
            party.play(9.0);
            assert_eq!(party.all[who].client.entities.me.death, Some(crate::death::Hazard::Buried.into()), "{delay:?}");
        }
    }

    #[test]
    fn what_moves_a_friend_gets_to_them_later() {
        let mut party = Party::of_two(made::sim(1, 2), 0.1, 0.02);
        party.play(1.0);
        party.does(1, WALK, 1.0);
        // As a wolf does.
        party.server.sim.as_player(PlayerId(1), |sim| sim.entities.me.player.velocity += Vec3::new(8.0, 3.0, 0.0));
        let before = party.pos(1).x;
        party.play(1.0);
        assert!(party.pos(1).x - before > 0.5, "{} from {before}", party.pos(1).x);
        party.does(1, Input::default(), 1.5);
        assert!(party.all[1].client.entities.me.player.pos.distance(party.pos(1)) < 1e-3);
    }

    #[test]
    fn the_world_is_there_around_everyone_however_far_apart() {
        let mut party = Party::of_two(made::sim(1, 2), 0.05, 0.0);
        party.join(2, 0.05, 0.0);
        let home = party.pos(0);
        let places = [(1, Vec3::new(3000.0, 0.0, -2000.0)), (2, Vec3::new(-9000.0, 0.0, 5000.0))];
        places.iter().for_each(|&(id, by)| party.put(id, home + by));
        party.play(4.0);
        for (id, by) in places {
            let friend = &party.all[id as usize].client;
            let apart = (friend.entities.me.player.pos - home - by).with_y(0.0).length();
            assert!(apart < 20.0, "{id} is {apart} blocks from there");
            assert!(
                friend.world.chunks.count() > 12
                    && friend.world.chunk(ChunkPos::containing(friend.entities.me.player.pos)).is_some()
            );
            // They only hear of what's around them.
            let far = |pos: &ChunkPos| pos.distance_squared(ChunkPos::containing(friend.entities.me.player.pos)) > 25;
            assert!(!friend.world.chunks.loaded().any(far));
            // What they do shows there, and they walk there.
            let p = party.pos(id).floor().as_ivec3() + IVec3::new(2, -1, 0);
            party.server.sim.world.set(p, Block::Planks);
            party.all[id as usize].input = WALK;
            let from = party.pos(id);
            party.play(2.0);
            assert!(party.pos(id).distance(from) > 0.5);
            assert_eq!(party.all[id as usize].client.world.at(p), Some(Block::Planks));
        }
        assert!(party.pos(0).distance(home) < 1.0);
    }

    /// Where the coordinates are far from 0, so that they round more.
    #[test]
    fn a_friend_who_crouches_stays_on_an_edge_and_is_seen_to() {
        let mut party = Party::of_two(calm(), 0.05, 0.01);
        party.put(1, party.pos(0) + Vec3::new(3000.0, 0.0, 0.0));
        party.play(2.0);
        let end = party.pos(1).floor().as_ivec3() + IVec3::Y * 2;
        fill(&mut party.server.sim, end, (-3, -1, -3), (3, 3, 3), |_| Block::Air);
        (0..3).for_each(|y| party.server.sim.world.set(end - IVec3::Y * y, Block::Planks));
        party.play(0.5);
        party.put(1, end.as_vec3() + Vec3::new(0.5, 1.01, 0.5));
        party.play(0.5);
        for yaw in [0.4, 2.0, 4.0] {
            party.all[1].client.act(Action::Look { right: yaw, up: 0.0 });
            party.does(1, Input { crouch: true, ..WALK }, 3.0);
            let friend = &party.all[1].client.entities.me.player;
            assert!(friend.crouched == 1.0 && friend.pos.y > end.y as f32 + 0.9, "{} on {end}", friend.pos);
            assert!(party.pos(1).y > end.y as f32 + 0.9);
            // Also once they stand up there.
            party.does(1, Input::default(), 0.5);
            assert!(party.pos(1).y > end.y as f32 + 0.9);
        }
        party.all[1].input = Input { crouch: true, ..Input::default() };
        party.put(1, party.pos(0) + Vec3::X * 2.0);
        party.play(1.0);
        let crouched = |party: &Party| party.all[0].client.others().next().unwrap().player.crouched;
        assert_eq!(crouched(&party), 1.0);
        party.does(1, Input::default(), 1.0);
        assert_eq!(crouched(&party), 0.0);
    }

    /// Also when they let go in there.
    #[test]
    fn a_friend_who_crouches_gets_through_a_low_gap() {
        let mut sim = calm();
        sim.collapses = false;
        let mut party = Party::of_two(sim, 0.05, 0.01);
        party.play(2.0);
        let start = party.pos(1).floor().as_ivec3();
        fill(&mut party.server.sim, start, (-3, -1, -8), (3, 3, 3), |p| match p.y {
            -1 => Block::Planks,
            1 if (-4..=-2).contains(&p.z) => Block::TopSlab,
            _ => Block::Air,
        });
        party.play(0.5);
        party.put(1, start.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
        party.play(0.5);
        let yaw = party.all[1].client.entities.me.player.yaw;
        party.all[1].client.act(Action::Look { right: -yaw, up: 0.0 });
        let gone = |party: &Party| -(party.pos(1).z - start.z);
        party.does(1, WALK, 2.0);
        assert!(
            gone(&party) < 1.0,
            "they walked in: {} from {start}, {}",
            party.pos(1),
            party.all[1].client.entities.me.player.crouched
        );
        party.does(1, Input { crouch: true, ..WALK }, 1.0);
        assert!((1.0..4.0).contains(&gone(&party)), "{}", gone(&party));
        party.does(1, Input::default(), 0.5);
        assert_eq!(
            (
                party.all[1].client.entities.me.player.crouched,
                party.server.sim.others().next().unwrap().player.crouched
            ),
            (1.0, 1.0)
        );
        party.does(1, WALK, 3.0);
        assert!(gone(&party) > 4.3, "{}", gone(&party));
        assert_eq!(party.all[1].client.entities.me.player.crouched, 0.0);
    }

    #[test]
    fn friends_meet_across_the_seam_of_the_coordinates() {
        let around = crate::torus::AROUND as f32;
        let mut party = Party::of_two(made::sim(1, 2), 0.05, 0.0);
        // One goes on and on to the east, and the other to the west, until they're at the same place.
        let home = party.pos(0);
        for part in 1..=12 {
            let by = around / 2.0 * part as f32 / 12.0;
            let (a, b) = (party.pos(0), party.pos(1));
            party.put(0, Point { x: a.x + -around / 24.0, ..home });
            party.put(1, Point { x: b.x + around / 24.0, ..home });
            party.play(0.5);
            let apart = (party.pos(1) - party.pos(0)).x.abs();
            let wanted = (2.0 * by).min(around - 2.0 * by);
            assert!(apart < wanted + 20.0, "they're {apart} apart");
            assert!(part < 12 || apart < 20.0, "they're {apart} apart");
        }
        party.play(1.0);
        let seen = party.all[1].client.others().next().unwrap().player.pos;
        assert!(seen.distance(party.all[1].client.entities.me.player.pos) < 20.0);
        assert!(
            party.all.iter().all(|f| f
                .client
                .world
                .chunk(ChunkPos::containing(f.client.entities.me.player.pos))
                .is_some())
        );
    }

    /// Two sleep, or only the one whose world it is, until one of them has nothing left to eat.
    fn wake_up_hungry(hungry: u64, friend_sleeps: bool) {
        let mut sim = calm();
        while !sim.is_night() {
            sim.time += 60.0;
        }
        let mut party = Party::of_two(sim, 0.05, 0.0);
        party.put(1, party.pos(0) + Vec3::X * 4.0);
        party.play(1.0);
        for id in 0..=u64::from(friend_sleeps) {
            party.server.sim.as_player(PlayerId(id.into()), |sim| {
                let foot = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Z * 2;
                sim.world.set(foot, Block::of_bed(false, IVec3::Z));
                sim.world.set(foot + IVec3::Z, Block::of_bed(true, IVec3::Z));
                sim.go_to_sleep(foot);
            });
        }
        party.play(2.0);
        let asleep = |party: &Party| [0, 1].map(|id| party.server.sim.someone(PlayerId(id)).unwrap().sleep.is_some());
        assert_eq!(asleep(&party), [true, friend_sleeps]);
        party.server.sim.as_player(PlayerId(hungry.into()), |sim| sim.entities.me.vitals.food = 0.0);
        party.play(0.5);
        // Only they wake up.
        assert!(party.server.sim.is_night());
        assert_eq!(asleep(&party), [hungry != 0, friend_sleeps && hungry != 1]);

        let at = |party: &Party| [0, 1].map(|i| [party.pos(i as u64), party.all[i].client.entities.me.player.pos]);
        let from = at(&party);
        party.all.iter_mut().for_each(|friend| friend.input = WALK);
        party.play(1.5);
        for (id, (from, to)) in from.into_iter().zip(at(&party)).enumerate() {
            let moved = [0, 1].map(|i| from[i].distance(to[i]));
            assert!(moved.iter().all(|&by| by > 2.0), "{id} moved {moved:?} after {hungry} woke up hungry");
        }
    }

    #[test]
    fn everyone_can_move_after_one_wakes_up_hungry_at_night() {
        wake_up_hungry(0, true);
        wake_up_hungry(1, true);
        wake_up_hungry(0, false);
    }

    #[test]
    fn it_only_pauses_for_someone_alone() {
        let mut party = Party::new(made::sim(1, 2));
        party.play(0.5);
        party.all[0].paused = true;
        party.play(0.5);
        let time = party.server.sim.time;
        party.play(1.0);
        assert_eq!(party.server.sim.time, time);
        party.join(1, 0.05, 0.0);
        party.play(1.0);
        assert!(party.server.sim.time > time + 0.9, "it goes on");
        party.leave(1);
        party.play(0.2);
        let time = party.server.sim.time;
        party.play(1.0);
        assert_eq!(party.server.sim.time, time);
    }

    #[test]
    fn everyone_hears_what_is_said_and_who_comes_leaves_or_dies() {
        let mut party = Party::of_two(calm(), 0.05, 0.0);
        party.play(0.5);
        let event = |what: &str| Said::Event(what.into());
        // They hadn't said what they're called.
        assert!(party.all.iter_mut().all(|friend| friend.client.said() == [event("Someone joined.")]));
        party.all[1].client.act(Action::Become(Character { name: "Zoë".into(), ..Character::default() }));
        party.play(0.5);
        party.all[1].client.say(" Hello\n".into());
        party.all[1].client.say(" ".into());
        party.play(0.5);
        party.server.sim.as_player(PlayerId(1), |sim| sim.turn().hurt_me(crate::death::Hazard::Fall, 1000.0));
        party.play(0.5);
        let all = [Said::Message { name: "Zoë".into(), text: "Hello".into() }, event("Zoë fell to their death.")];
        assert!(party.all.iter_mut().all(|friend| friend.client.said() == all));
        party.leave(1);
        party.play(0.5);
        assert_eq!(party.all[0].client.said(), [event("Zoë left.")]);
        // Who's alone hears of their animals, too.
        let mut deer = Animal::at(Kind::Deer, party.server.sim.entities.me.player.pos);
        deer.life.tame = true;
        party.server.sim.turn().drain(crate::death::Hazard::Hunger, &mut deer, 1000.0);
        party.server.sim.entities.animals.push(deer);
        party.play(0.5);
        assert_eq!(party.all[0].client.said(), [event("A tame deer starved.")]);
    }

    #[test]
    fn what_someone_earns_is_told_to_all_and_their_stats_to_them() {
        let mut sim = calm();
        sim.rules.advancements = true;
        let mut party = Party::of_two(sim, 0.05, 0.0);
        party.play(0.5);
        party.all.iter_mut().for_each(|friend| drop(friend.client.said()));
        party.server.sim.as_player(PlayerId(1), |sim| sim.entities.me.stats.add_of(Stat::Smelted, "copper ingot", 1.0));
        // It's looked at every second.
        party.play(1.5);
        let all = [Said::Event("Someone earned an advancement: Copper Age.".into())];
        assert!(party.all.iter_mut().all(|friend| friend.client.said() == all));
        party.all.iter_mut().for_each(|friend| friend.client.ask([Question::Stats]));
        party.play(0.5);
        let smelted = party.all.iter_mut().map(|friend| {
            let [Answer::Stats(feats)] = &friend.client.answers()[..] else { panic!("that's not what was asked") };
            (feats.stats.total(Stat::Smelted, None), feats.earned.len())
        });
        assert!(smelted.eq([(0.0, 0), (1.0, 1)]));
    }

    #[test]
    fn the_world_goes_on_when_one_of_several_stalls() {
        let mut party = Party::of_two(made::sim(1, 2), 0.02, 0.0);
        party.play(1.0);
        let host = party.all.remove(0);
        let time = party.server.sim.time;
        party.play(5.0);
        assert!(party.server.sim.time > time + 4.9);
        // It wasn't told of all that.
        assert!(host.told.try_iter().count() < 130);
    }

    fn key(n: u8) -> Key {
        Key::from_secret([n; 32])
    }

    #[test]
    fn friends_join_over_the_network_and_find_their_things_again() {
        let mut host = Client::start(Start::Made(1), 1, UNNAMED).unwrap();
        // It's closed until then.
        assert!(Client::join("127.0.0.1", &key(11), UNNAMED, None).is_err());
        host.open();
        play(&mut host, IDLE, |host| host.opened().is_some());
        host.opened().unwrap().clone().unwrap();

        let friend = |n: u8| Client::join("127.0.0.1", &key(n), UNNAMED, None).unwrap();
        let (mut a, mut b) = (friend(11), friend(12));
        play_all(&mut [&mut host, &mut a, &mut b], IDLE, |all| {
            all.iter().all(|c| {
                c.others().count() == 2 && c.world.chunk(ChunkPos::containing(c.entities.me.player.pos)).is_some()
            })
        });
        a.act(Action::AddWaypoint(Waypoint::new(IVec2::new(3, 4))));
        a.act(Action::AddWaypoint(Waypoint::new(IVec2::new(50, 60))));
        a.act(Action::SetPublic(1, true));
        a.act(Action::Become(Character { name: "Ida".into(), ..Character::default() }));
        // Everyone sees that one, from now on.
        let shown =
            Theirs { by: "Ida".into(), waypoint: Waypoint { public: true, ..Waypoint::new(IVec2::new(50, 60)) } };
        let sees = |client: &Client| client.theirs == [shown.clone()];
        play_all(&mut [&mut host, &mut a, &mut b], IDLE, |all| sees(all[0]) && sees(all[2]));
        assert!(a.theirs.is_empty());
        let marks = a.entities.me.waypoints.clone();
        a.act(Action::Move(Move::Select(4)));
        // Whoever leaves is gone for the others.
        drop(a);
        play_all(&mut [&mut host, &mut b], IDLE, |all| all.iter().all(|c| c.others().count() == 1));
        assert!(sees(&host) && sees(&b));
        let mut a = friend(11);
        assert!(a.entities.me.waypoints == marks && a.entities.me.inventory.selected() == 4);
        assert!(b.entities.me.waypoints.is_empty() && host.entities.me.waypoints.is_empty());

        // The host goes, so they can't stay.
        host.leave().unwrap();
        play_all(&mut [&mut host, &mut a, &mut b], IDLE, |all| all[1..].iter().all(|c| c.is_lost()));
        // The menu still shows the one that was left.
        a.leave().unwrap();
        pause(&mut [&mut host, &mut a], 3);
        drop((host, a, b));
        assert!(Client::join("127.0.0.1", &key(11), UNNAMED, None).is_err());
    }

    /// Run a world without a game, not at the usual port, which another test needs. Returns where it can be joined, too.
    fn serve(start: Start) -> (Host, String) {
        serve_guarded(start, Guard::default())
    }

    fn serve_guarded(start: Start, guard: Guard) -> (Host, String) {
        let host = Host::start(start, 2, 0, guard, crate::MOST_PUBLIC, crate::Advancements::default(), None).unwrap();
        host.ready().unwrap();
        let port = host.address.rsplit_once(':').unwrap().1.to_string();
        (host, format!("127.0.0.1:{port}"))
    }

    #[test]
    fn a_server_saves_where_everyone_is_when_its_stopped() {
        let folder = std::env::temp_dir().join(format!("taiga-stopped-{}", std::process::id()));
        let file = crate::worlds::unused(&folder);
        let (host, address) = serve(Start::New(file.clone(), 1, Rules::default()));
        let mut a = Client::join(&address, &key(21), UNNAMED, None).unwrap();
        let from = a.entities.me.player.pos;
        a.act(Action::Move(Move::Select(4)));
        play_all(&mut [&mut a], Some(WALK), |all| all[0].entities.me.player.pos.distance(from) > 2.0);
        // They stand still, and the server has heard of all of the walk.
        let walked = a.actions;
        play_all(&mut [&mut a], IDLE, |all| all[0].unheard.iter().all(|(number, _)| *number > walked));
        host.stopper()();
        host.wait().unwrap();
        play_all(&mut [&mut a], IDLE, |all| all[0].is_lost());
        let at = a.entities.me.player.pos;
        drop(a);
        let (host, address) = serve(Start::Load(file));
        let a = Client::join(&address, &key(21), UNNAMED, None).unwrap();
        assert!(
            a.entities.me.player.pos.distance(at) < 1.0 && a.entities.me.inventory.selected() == 4,
            "{} from {at}",
            a.entities.me.player.pos
        );
        drop(a);
        host.stopper()();
        host.wait().unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_server_shows_up_by_itself_while_it_runs() {
        let folder = std::env::temp_dir().join(format!("taiga-shown-{}", std::process::id()));
        let (host, address) = serve(Start::New(crate::worlds::unused(&folder), 1, Rules::default()));
        // Even for two who look on the same computer.
        let mut lookouts = [crate::Lookout::new().unwrap(), crate::Lookout::new().unwrap()];
        let port = address.rsplit_once(':').unwrap().1;
        let shows = |lookout: &mut crate::Lookout| {
            lookout.look().iter().any(|w| w.name == "World 1" && w.address.ends_with(&format!(":{port}")))
        };
        let mut wait = |shown: bool| {
            let is_so = |_| {
                std::thread::sleep(std::time::Duration::from_millis(100));
                // Both look each time, or what one was told would wait.
                lookouts.each_mut().map(|lookout| shows(lookout)) == [shown; 2]
            };
            assert!((0..100).any(is_so), "it should be shown: {shown}");
        };
        wait(true);
        host.stopper()();
        host.wait().unwrap();
        wait(false);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_server_can_be_asked_about_its_world_while_nobody_is_there() {
        let (host, _) = serve(Start::Made(1));
        let asker = host.asker();
        assert_eq!(asker.ask(|sim| sim.count_animals().len()), Some(crate::animals::Kind::ALL.len()));
        host.stopper()();
        host.wait().unwrap();
        assert_eq!(asker.ask(|_| ()), None);
    }

    #[test]
    fn a_server_runs_a_world_while_anyone_is_there() {
        let (me, friend) = (key(21), key(22));
        let (host, address) = serve(Start::Made(1));
        let mut a = Client::join(&address, &me, UNNAMED, None).unwrap();
        let mut b = Client::join(&address, &friend, UNNAMED, None).unwrap();
        play_all(&mut [&mut a, &mut b], IDLE, |all| all.iter().all(|c| c.others().count() == 1));
        // The first one goes, and the other stays.
        drop(a);
        play_all(&mut [&mut b], IDLE, |all| all[0].is_alone());
        // Even if they pause.
        let time = b.time;
        assert!(!b.can_pause());
        pause(&mut [&mut b], 30);
        assert!(b.time > time + 0.25);

        // Once nobody's there, no time goes by.
        drop(b);
        let time = Client::join(&address, &me, UNNAMED, None).unwrap().time;
        std::thread::sleep(std::time::Duration::from_millis(700));
        let a = Client::join(&address, &me, UNNAMED, None).unwrap();
        assert!(a.time < time + 0.5, "{} from {time}", a.time);
        drop(a);
        host.stopper()();
        host.wait().unwrap();
    }

    #[test]
    fn those_who_are_early_wait_and_get_in_once_a_server_opens() {
        let starts = crate::made::sim(1, 1).time;
        let began = Instant::now();
        let wait = Duration::from_secs(2);
        let guard = Guard { opens: Some(std::time::SystemTime::now() + wait), ..Guard::default() };
        let (host, address) = serve_guarded(Start::Made(1), guard);
        // Someone doesn't wait for it.
        let left = Client::join_telling(&address, &key(63), UNNAMED, None, "", |_| false);
        assert!(matches!(left, Err(Refusal::Other(why)) if why == server::GIVEN_UP));
        let join = |n: u8| {
            let mut heard = Vec::new();
            let tell = |wait| {
                heard.push((began.elapsed(), wait));
                true
            };
            let client = Client::join_telling(&address, &key(n), UNNAMED, None, &format!("P{n}"), tell).unwrap();
            (client, heard)
        };
        let join = &join;
        let [(mut a, heard), (mut b, also_heard)] =
            std::thread::scope(|all| [61, 62].map(|n| all.spawn(move || join(n))).map(|joined| joined.join().unwrap()));
        for (heard, other) in [(heard, "P62"), (also_heard, "P61")] {
            assert!(heard.iter().any(|(_, wait)| matches!(wait, Wait::Opens(_, crowd) if crowd.names == [other])));
            assert!(matches!(heard[0].1, Wait::Opens(left, _) if left <= wait));
            let let_in = heard.iter().find(|(_, wait)| matches!(wait, Wait::Loads(_))).unwrap();
            assert!(let_in.0 >= wait, "let in after {:?}", let_in.0);
        }
        // No time went by before that.
        let since = (began.elapsed() - wait).as_secs_f64();
        assert!(a.time - starts <= since + 0.1, "{} in {since} seconds", a.time - starts);
        play_all(&mut [&mut a, &mut b], IDLE, |all| all.iter().all(|c| c.others().count() == 1));
        drop((a, b));
        host.stopper()();
        host.wait().unwrap();
    }

    #[test]
    fn who_dies_in_a_hardcore_world_elsewhere_has_to_go() {
        let mut sim = calm();
        sim.rules.hardcore = true;
        let mut party = Party::of_two(sim, 0.05, 0.0);
        party.play(0.5);
        party.all[0].client.said();
        let id = party.server.sim.others().next().unwrap().id;
        party.server.sim.as_player(id, |sim| sim.strike_down());
        party.play(0.5);
        assert!(party.server.sim.is_alone());
        assert_eq!(party.all[1].told.try_recv().err(), Some(TryRecvError::Disconnected));
        // They know why, and so do others.
        let client = &party.all[1].client;
        assert!((590..=600).contains(&client.entities.me.out_for));
        let last = [crate::chat::died("Someone", client.entities.me.death.unwrap(), None), "Someone left.".into()]
            .map(Said::Event);
        assert_eq!(party.all[0].client.said(), last);
    }

    #[test]
    fn who_is_out_waits_and_then_starts_again() {
        let folder = std::env::temp_dir().join(format!("taiga-out-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let me = key(65);
        // Returns what they waited for, if this is how many seconds they still have to when the world is saved.
        let join = |left: f64| {
            let mut sim = made::sim(1, 1);
            sim.rules.hardcore = true;
            sim.join(me.id());
            sim.as_player(me.id(), |sim| {
                (sim.entities.me.player.health, sim.entities.me.death) = (0.0, Some(crate::death::Hazard::Fall.into()))
            });
            let file = crate::worlds::unused(&folder);
            sim.rules.write(&file).unwrap();
            sim.as_player(me.id(), |sim| sim.entities.me.died_at = Some(crate::hardcore::now() - 600.0 + left));
            crate::worlds::Saver::new(file.clone(), None).finish(&mut sim).unwrap();
            let (host, address) = serve(Start::Load(file));
            let mut heard = Vec::new();
            let tell = |wait| {
                heard.push(wait);
                true
            };
            let client = Client::join_telling(&address, &me, UNNAMED, None, "", tell).unwrap();
            assert!(client.entities.me.death.is_none() && client.entities.me.out_for == 0);
            drop(client);
            host.stopper()();
            host.wait().unwrap();
            heard.swap_remove(0)
        };
        // It can take longer than that to load the world, and then they aren't out anymore.
        let waited = [1.0, 4.0, 16.0].into_iter().any(|most| match join(most) {
            Wait::Out(left) => left <= Duration::from_secs_f64(most),
            _ => false,
        });
        assert!(waited);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_full_server_says_so_until_someone_leaves() {
        let guard = Guard { most: std::num::NonZeroUsize::new(1), ..Guard::default() };
        let (host, address) = serve_guarded(Start::Made(1), guard);
        let a = Client::join(&address, &key(51), UNNAMED, None).unwrap();
        let join = || Client::join(&address, &key(52), UNNAMED, None);
        assert!(matches!(join(), Err(Refusal::Other(why)) if why.contains("full (1 of 1 players)")));
        drop(a);
        // It takes a moment until the server knows.
        let gets_in = |_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            join().is_ok()
        };
        assert!((0..60).any(gets_in));
        host.stopper()();
        host.wait().unwrap();
    }

    #[test]
    fn only_those_on_the_whitelist_are_in_a_server() {
        let folder = std::env::temp_dir().join(format!("taiga-whitelist-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("whitelist.txt");
        let (me, friend) = (key(41), key(42));
        std::fs::write(&file, format!("{} Me\n{} Friend\n", me.id(), friend.id())).unwrap();
        let guard = Guard { whitelist: Some(file.clone()), ..Guard::default() };
        let (host, address) = serve_guarded(Start::Made(1), guard);
        let join = |key: &Key, was| Client::join(&address, key, was, None);
        let mut a = join(&me, UNNAMED).unwrap();
        let mut b = join(&friend, UNNAMED).unwrap();
        // Someone else isn't let in, nor by saying that they were someone who is.
        for was in [UNNAMED, me.id()] {
            assert!(matches!(join(&key(43), was), Err(Refusal::Other(why)) if why.contains("whitelist")));
        }
        std::fs::write(&file, format!("{} Me\n", me.id())).unwrap();
        play_all(&mut [&mut a, &mut b], IDLE, |all| all[1].is_lost());
        assert!(join(&friend, UNNAMED).is_err());
        play_all(&mut [&mut a], IDLE, |all| all[0].is_alone());
        assert!(!a.is_lost());
        host.stopper()();
        host.wait().unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn ops_kick_and_ban_others_and_make_more_ops() {
        let folder = std::env::temp_dir().join(format!("taiga-ops-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let [ops, banned] = ["ops.txt", "banned.txt"].map(|name| folder.join(name));
        let (me, friend) = (key(51), key(52));
        std::fs::write(&ops, format!("# Mine\n{} Me\n", me.id())).unwrap();
        let guard = Guard { ops: Some(ops.clone()), banned: Some(banned.clone()), ..Guard::default() };
        let (host, address) = serve_guarded(Start::Made(1), guard);
        let join = |key: &Key, name: &str| {
            let mut client = Client::join(&address, key, UNNAMED, None)?;
            client.act(Action::Become(Character { name: name.into(), ..Character::default() }));
            Ok::<_, Refusal>(client)
        };
        let (mut a, mut b) = (join(&me, "Me").unwrap(), join(&friend, "Zoë").unwrap());
        assert!(a.entities.me.is_op && a.has_cheats() && !b.entities.me.is_op && !b.has_cheats());
        play_all(&mut [&mut a, &mut b], IDLE, |all| {
            all[0].others().any(|other| other.character.name == "Zoë") && all[1].others().count() == 1
        });
        let order = |order, who: &str| Command { order, who: who.into() };
        let hears = |client: &Client, what: &str| client.said.iter().any(|said| said.to_string() == what);

        b.command(order(Order::Kick, "Me"));
        play_all(&mut [&mut a, &mut b], IDLE, |all| hears(all[1], "Only ops can do that."));
        assert!(!hears(&a, "Only ops can do that."), "nobody else has to know");

        a.command(order(Order::Kick, "zoë"));
        play_all(&mut [&mut a, &mut b], IDLE, |all| all[1].is_lost() && hears(all[0], "Zoë was kicked."));
        assert!(b.sent_away() == Some("You were kicked") && !hears(&a, "Zoë left."));

        // They may come back after that, but not once they're banned, which works while they're gone.
        drop(join(&friend, "Zoë").unwrap());
        play_all(&mut [&mut a], IDLE, |all| all[0].is_alone());
        a.command(order(Order::Ban, "Zoë"));
        play_all(&mut [&mut a], IDLE, |all| hears(all[0], "Zoë was banned."));
        assert!(std::fs::read_to_string(&banned).unwrap().ends_with(&format!("\n{} Zoë\n", friend.id())));
        assert!(matches!(join(&friend, "Zoë"), Err(Refusal::Other(why)) if why.contains("banned")));

        // A name can look like an old ID.
        a.command(order(Order::Ban, "deadbeefdeadbeef"));
        play_all(&mut [&mut a], IDLE, |all| hears(all[0], "deadbeefdeadbeef hasn't played here."));

        a.command(order(Order::Unban, "Zoë"));
        a.command(order(Order::Op, "Zoë"));
        a.ask_names();
        play_all(&mut [&mut a], IDLE, |all| all[0].names.is_some());
        let names = a.names().unwrap();
        assert_eq!((names.known, names.here), (vec!["Me".into(), "Zoë".into()], vec!["Me".to_string()]));
        assert_eq!((names.ops, names.banned), (vec!["Me".into(), "Zoë".into()], vec![]));
        let mut b = join(&friend, "Zoë").unwrap();
        assert!(b.entities.me.is_op);
        // By hand.
        std::fs::write(&ops, format!("{} Zoë\n", friend.id())).unwrap();
        play_all(&mut [&mut a, &mut b], IDLE, |all| !all[0].entities.me.is_op);
        assert!(b.entities.me.is_op);
        host.stopper()();
        host.wait().unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }
}
