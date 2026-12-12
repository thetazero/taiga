//! The client's side: what it knows of a world, and what it tells the server that runs it. What's drawn and heard goes by
//! this.

use crate::hash::HashMap;
use crate::news::{Answer, News, Question};
use crate::server::{self, Link, Request, Start};
use crate::{Action, Chest, Input, Inventory, Player, Sim, TICK, Waypoint};
use glam::{IVec2, IVec3, Vec3};
use std::collections::VecDeque;
use std::ops::Deref;

/// How much of the time to catch up by for each tick that the client is behind the news.
const CATCHES_UP: f32 = 0.05;
/// How many steps the player can be ahead of the news. If it's any later, they stop until it comes.
const MAX_AHEAD: usize = 12;
/// For how much news to look at how early steps were, and how much slower to take them if none had to be as early.
const EARLY_NEWS: u32 = 30;
const SLOWER: f32 = 0.02;

/// What's known of a world: a `Sim` of which only what's drawn and heard is there, and that's only changed by news.
///
/// What the player does to what's their own shows right away, as the server will do the same. News that comes before it
/// has heard of that has it done over again.
pub struct Seen {
    sim: Sim,
    /// What the server hasn't done yet, as far as known, and the number of each.
    unheard: VecDeque<(u64, Action)>,
    /// How many actions there were.
    actions: u64,
    /// How many of those were steps.
    steps: u64,
    /// What `unheard` was done to.
    own: Option<Own>,
    /// How far from where the player really is they are for now, to be drawn: see `show`.
    shift: Vec3,
}

/// What `Sim::foresee` can change.
struct Own {
    player: Player,
    inventory: Inventory,
    open_chest: Option<IVec3>,
    chests: HashMap<IVec3, Chest>,
    waypoints: Vec<Waypoint>,
    deaths: Vec<IVec2>,
}

impl Own {
    fn of(sim: &Sim) -> Self {
        Self {
            player: sim.player.clone(),
            inventory: sim.inventory.clone(),
            open_chest: sim.open_chest,
            chests: sim.chests.clone(),
            waypoints: sim.waypoints.clone(),
            deaths: sim.deaths.clone(),
        }
    }

    fn put_back(self, sim: &mut Sim) {
        let Self { player, inventory, open_chest, chests, waypoints, deaths } = self;
        (sim.player, sim.inventory) = (player, inventory);
        (sim.open_chest, sim.chests) = (open_chest, chests);
        (sim.waypoints, sim.deaths) = (waypoints, deaths);
    }
}

impl Deref for Seen {
    type Target = Sim;

    fn deref(&self) -> &Sim {
        &self.sim
    }
}

impl Seen {
    pub fn new(seed: u32, load_radius: i32) -> Self {
        Self {
            sim: Sim::unknown(seed, load_radius),
            unheard: VecDeque::new(),
            actions: 0,
            steps: 0,
            own: None,
            shift: Vec3::ZERO,
        }
    }

    pub fn learn(&mut self, news: News) {
        self.move_by(-self.shift);
        if let Some(own) = self.own.take() {
            own.put_back(&mut self.sim);
        }
        while self.unheard.front().is_some_and(|(number, _)| *number <= news.heard) {
            self.unheard.pop_front();
        }
        // The server went on without some.
        self.steps = self.steps.max(news.steps);
        news.learn(&mut self.sim);
        if !self.unheard.is_empty() {
            self.own = Some(Own::of(&self.sim));
            for (_, action) in &self.unheard {
                self.sim.foresee(action);
            }
        }
    }

    /// Do as much of this as can be foreseen, until the server does it.
    fn act(&mut self, action: Action) {
        self.move_by(-self.shift);
        if self.own.is_none() {
            self.own = Some(Own::of(&self.sim));
        }
        self.sim.foresee(&action);
        self.actions += 1;
        self.unheard.push_back((self.actions, action));
    }

    /// The next step that the player takes.
    fn step(&mut self, input: Input) -> Action {
        self.steps += 1;
        Action::Step { number: self.steps, input }
    }

    fn steps_ahead(&self) -> usize {
        self.unheard.iter().filter(|(_, action)| matches!(action, Action::Step { .. })).count()
    }

    /// Steps don't come at the same time as the news. Have the player be where they are this far from one step to the
    /// next, when everything else is `between` two ticks.
    fn show(&mut self, step: f32, between: f32) {
        self.move_by(-self.shift);
        if self.sim.walks() {
            let moved = self.sim.player.pos - self.sim.player.previous_pos;
            self.move_by(moved * (step - between));
        }
    }

    fn move_by(&mut self, by: Vec3) {
        self.shift += by;
        self.sim.player.pos += by;
        self.sim.player.previous_pos += by;
    }
}

/// When to take in news, so that everything moves evenly, although it doesn't come quite evenly.
#[derive(Default)]
struct Pace {
    /// Seconds since the last tick that was taken in.
    since: f32,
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
        // Rather than always be behind after it once came late.
        self.since += seconds * CATCHES_UP * left as f32;
        ticks
    }
}

/// When to take steps: at the same rate as the server's ticks, and just so early that it has each of them in time.
struct Steps {
    /// Seconds since the last.
    since: f32,
    /// The least that any has been early by, in ticks, in the last so much news.
    early: usize,
    news: u32,
    slower: bool,
}

impl Steps {
    fn new() -> Self {
        Self { since: 0.0, early: usize::MAX, news: 0, slower: false }
    }

    fn pass(&mut self, seconds: f32) {
        self.since += seconds * if self.slower { 1.0 - SLOWER } else { 1.0 };
    }

    /// Whether it's time for one.
    fn take(&mut self) -> bool {
        let is_due = self.since >= TICK;
        if is_due {
            self.since -= TICK;
        }
        is_due
    }

    /// `late` is whether the server went on without one.
    fn learn(&mut self, early: usize, late: bool) {
        if late {
            // The next is due right now.
            self.since = self.since.max(TICK);
        }
        self.early = self.early.min(early);
        self.news += 1;
        if self.news == EARLY_NEWS {
            *self = Self { slower: self.early > 0, since: self.since, ..Self::new() };
        }
    }
}

/// Plays a world that a server runs.
pub struct Client {
    seen: Seen,
    link: Link,
    waiting: VecDeque<News>,
    pace: Pace,
    steps: Steps,
    /// How much news was taken in.
    count: u64,
    answers: Vec<Answer>,
    /// How many questions there's no answer to yet.
    asked: usize,
    not_saved: Option<String>,
}

impl Deref for Client {
    type Target = Seen;

    fn deref(&self) -> &Seen {
        &self.seen
    }
}

impl Client {
    /// Have a server run a world here, and play it. Waits until it's there.
    pub fn start(start: Start, load_radius: i32) -> Result<Self, String> {
        let (mut link, seed) = server::start(start, load_radius)?;
        let first = link.wait();
        let mut client = Self {
            seen: Seen::new(seed, load_radius),
            link,
            waiting: VecDeque::new(),
            pace: Pace::default(),
            steps: Steps::new(),
            count: 0,
            answers: Vec::new(),
            asked: 0,
            not_saved: None,
        };
        client.learn(first);
        Ok(client)
    }

    fn learn(&mut self, mut news: News) {
        self.asked -= news.answers.len();
        self.answers.append(&mut news.answers);
        self.not_saved = news.not_saved.take().or(self.not_saved.take());
        self.steps.learn(news.early, news.steps > self.seen.steps);
        self.seen.learn(news);
        self.count += 1;
    }

    /// For each frame: what the player does, and how many seconds it has been. `hear` is called after each tick that was
    /// taken in, to play what's heard in it.
    pub fn frame(&mut self, input: Input, paused: bool, seconds: f32, mut hear: impl FnMut(&Sim)) {
        self.waiting.extend(self.link.receive());
        for _ in 0..self.pace.pass(seconds, self.waiting.len()) {
            let news = self.waiting.pop_front().expect("there's as much as that");
            self.learn(news);
            hear(&self.seen);
        }
        if !paused {
            self.steps.pass(seconds);
            while self.steps.take() {
                if self.seen.steps_ahead() < MAX_AHEAD {
                    let step = self.seen.step(input);
                    self.act(step);
                }
            }
            self.seen.show(self.steps.since / TICK, self.between());
        }
        self.link.send(Request::Frame { paused, seen: self.count });
    }

    /// How far it is from the last tick to the one that was taken in last, 0 to 1, for drawing in between.
    pub fn between(&self) -> f32 {
        (self.pace.since / TICK).min(1.0)
    }

    pub fn act(&mut self, action: Action) {
        self.seen.act(action.clone());
        self.link.send(Request::Act(action));
    }

    /// Ask the server something. The answer is in `answers` after some later frame.
    pub fn ask(&mut self, questions: impl IntoIterator<Item = Question>) {
        for question in questions {
            self.link.send(Request::Ask(question));
            self.asked += 1;
        }
    }

    /// Whether there's an answer to everything. It's better not to ask for more before that.
    pub fn is_answered(&self) -> bool {
        self.asked == 0
    }

    /// Those that came since this was last asked.
    pub fn answers(&mut self) -> Vec<Answer> {
        std::mem::take(&mut self.answers)
    }

    /// Save the world, in the background.
    pub fn save(&mut self) {
        self.link.send(Request::Save);
    }

    /// The same, but wait for it.
    pub fn finish_saving(&mut self) -> Result<(), String> {
        self.link.send(Request::Finish);
        loop {
            let mut news = self.waiting.pop_front().unwrap_or_else(|| self.link.wait());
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
    use crate::news::Teller;
    use crate::server::{MAX_BEHIND, Server};
    use crate::{Block, Item, Move, made};

    /// A server and a client with nothing between them, and one that's told everything in bytes.
    struct Test {
        server: Server,
        seen: Seen,
        far: Seen,
    }

    impl Test {
        fn new(sim: Sim) -> Self {
            let (seed, radius) = (sim.world.seed(), sim.world.load_radius());
            Self { server: Server::of(sim, None), seen: Seen::new(seed, radius), far: Seen::new(seed, radius) }
        }

        fn tick(&mut self, input: Input) {
            self.server.hear(Request::Frame { paused: false, seen: 0 });
            let step = self.seen.step(input);
            self.act(step);
            let news = self.server.tick();
            let bytes = rmp_serde::to_vec(&news).unwrap();
            self.far.learn(rmp_serde::from_slice(&bytes).unwrap());
            self.seen.learn(news);
        }

        fn act(&mut self, action: Action) {
            self.server.hear(Request::Act(action.clone()));
            self.seen.act(action.clone());
            self.far.act(action);
        }

        /// Everything that's drawn is the same for both clients as on the server.
        fn check(&self) {
            let sim = &self.server.sim;
            for seen in [&self.seen, &self.far] {
                let chunks = || sim.world.chunks.keys().filter(|pos| seen.world.chunk(**pos).is_some());
                assert!(chunks().count() > 9 && chunks().count() == seen.world.chunks.len());
                for &pos in chunks() {
                    assert!(seen.world.chunk(pos).unwrap().blocks() == sim.world.chunk(pos).unwrap().blocks());
                    assert!(seen.world.buried.shared(&pos) == sim.world.buried.shared(&pos));
                    assert!(seen.world.fills.shared(&pos) == sim.world.fills.shared(&pos));
                    assert_eq!(seen.world.is_snowed(pos), sim.world.is_snowed(pos));
                }
                assert!(seen.player == sim.player && seen.vitals == sim.vitals && seen.hands == sim.hands);
                assert!(seen.inventory == sim.inventory && seen.animals.all == sim.animals.all);
                assert!(seen.noises == sim.noises && seen.drops == sim.drops && seen.fires == sim.fires);
                assert_eq!((seen.time, seen.death, seen.open_chest), (sim.time, sim.death, sim.open_chest));
                let near = |p: &IVec3| p.as_vec3().distance(sim.player.pos) < 20.0;
                let notches = |sim: &Sim| sim.world.notches.keys().copied().filter(near).count();
                assert_eq!(notches(seen), notches(sim));
                assert_eq!(seen.target().map(|t| t.pos), sim.target().map(|t| t.pos));
                assert_eq!(seen.looked_at(9.0), sim.looked_at(9.0));
                assert!(seen.placing() == sim.placing());
                assert_eq!(seen.heat.air(), sim.heat.air());
                assert_eq!((seen.is_under_roof(), seen.held_flame()), (sim.is_under_roof(), sim.held_flame()));
                assert!(seen.sleep == sim.sleep && seen.waypoints == sim.waypoints && seen.deaths == sim.deaths);
            }
        }
    }

    #[test]
    fn clients_see_the_world_as_it_is() {
        let mut sim = made::sim(1, 4);
        sim.inventory.add(Item::Block(Block::Dirt), 5);
        let mut test = Test::new(sim);
        test.act(Action::Look { right: 0.4, up: -1.0 });
        for i in 0..1200 {
            let digs = (300..600).contains(&i);
            let walk = glam::Vec2::new(0.0, if digs { 0.0 } else { 1.0 });
            test.tick(Input { walk, dig: digs, use_held: i == 700, jump: i % 90 == 0, ..Input::default() });
            if i == 250 {
                test.act(Action::Look { right: 1.0, up: -0.3 });
            }
            if i == 900 {
                let sim = &mut test.server.sim;
                let p = sim.player.pos.floor().as_ivec3() + IVec3::new(2, 1, 0);
                sim.world.set(p, Block::Torch);
                sim.world.add_snow(3.0);
            }
            if i % 100 == 99 {
                test.check();
            }
        }
    }

    #[test]
    fn what_the_player_does_shows_right_away_and_stays() {
        let mut sim = made::sim(1, 2);
        sim.inventory.add(Item::Stick, 7);
        let mut test = Test::new(sim);
        (0..5).for_each(|_| test.tick(Input::default()));
        let yaw = test.seen.player.yaw;
        test.server.hear(Request::Frame { paused: true, seen: 0 });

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
            let counts = [0, 3].map(|i| seen.inventory.slots()[i].map(|s| s.1));
            (seen.player.yaw - yaw - 0.5).abs() < 1e-5 && counts == [Some(3), Some(4)] && seen.inventory.selected() == 3
        };
        assert!(is_done(&test.seen));
        let news = test.server.tick();
        test.seen.learn(news);
        assert!(is_done(&test.seen) && test.seen.unheard.len() == 4);

        // Even when it has only heard of some.
        for (i, action) in actions.iter().enumerate() {
            test.server.hear(Request::Act(action.clone()));
            let news = test.server.tick();
            test.seen.learn(news);
            assert!(is_done(&test.seen) && test.seen.unheard.len() == 3 - i);
        }
        assert!(test.seen.own.is_none() && test.seen.inventory == test.server.sim.inventory);
    }

    #[test]
    fn actions_that_no_longer_make_sense_do_nothing() {
        let mut sim = made::sim(1, 1);
        sim.inventory.add(Item::Stick, 7);
        let before = sim.inventory.clone();
        for action in [
            Action::Move(Move::SendAcross(crate::CHEST_FROM + 1)),
            Action::Move(Move::Craft { recipe: usize::MAX, all: true }),
            Action::ThrowFrom { slot: crate::CHEST_FROM, all: true },
            Action::SetSign(3, crate::Sign::ALL[0]),
            Action::RemoveWaypoint(0),
            Action::RemoveDeath(IVec2::ZERO),
            Action::Respawn,
        ] {
            sim.act(&action);
        }
        assert!(sim.inventory == before && sim.drops.is_empty());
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

    /// Wait for news until this holds.
    fn play(client: &mut Client, input: Input, paused: bool, until: impl Fn(&Client) -> bool) {
        for _ in 0..4000 {
            client.frame(input, paused, TICK, |_| ());
            if until(client) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs_f32(TICK));
        }
        panic!("it never happened");
    }

    #[test]
    fn a_world_is_played_saved_and_loaded_through_its_server() {
        let folder = std::env::temp_dir().join(format!("taiga-server-{}", std::process::id()));
        let file = crate::worlds::unused(&folder);
        let mut client = Client::start(Start::New(file.clone(), 1), 2).unwrap();
        let start = client.time;
        client.act(Action::AddWaypoint(Waypoint::new(IVec2::new(3, 4))));
        play(&mut client, Input::default(), false, |client| client.time > start + 0.5);

        // Nothing happens while it's paused, but questions are answered.
        play(&mut client, Input::default(), true, |client| client.unheard.is_empty());
        client.ask([Question::Bed]);
        play(&mut client, Input::default(), true, Client::is_answered);
        assert!(client.answers() == [Answer::Bed(None)]);
        let time = client.time;
        let count = client.count;
        play(&mut client, Input::default(), true, |client| client.count > count + 10);
        assert_eq!(client.time, time);

        client.finish_saving().unwrap();
        drop(client);
        let loaded = Client::start(Start::Load(file.clone()), 2).unwrap();
        assert!(loaded.time >= time && loaded.waypoints == [Waypoint::new(IVec2::new(3, 4))]);
        drop(loaded);
        assert!(Client::start(Start::Load(folder.join("none.txt")), 2).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_world_waits_for_a_client_that_stalls() {
        let mut client = Client::start(Start::Unsaved(1), 1).unwrap();
        client.link.send(Request::Frame { paused: false, seen: 1 });
        for _ in 0..MAX_BEHIND {
            let news = client.link.wait();
            client.learn(news);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(client.link.receive().is_empty());
    }

    #[test]
    fn a_teller_says_little_when_little_changes() {
        let mut sim = made::sim(1, 4);
        while !sim.world.is_settled() {
            sim.tick(&Input::default());
        }
        let mut teller = Teller::default();
        let first = rmp_serde::to_vec(&teller.tell(&sim, Vec::new())).unwrap().len();
        sim.tick(&Input::default());
        teller.tell(&sim, Vec::new());
        sim.tick(&Input::default());
        let next = rmp_serde::to_vec(&teller.tell(&sim, Vec::new())).unwrap().len();
        assert!(next * 20 < first, "{next} bytes after {first}");
    }

    /// Walks, runs, jumps and turns through a world where things happen, with everything that client and server tell each
    /// other this many ticks late. Returns how far from where the client had them the news ever put the player.
    fn walk_late(ticks: usize) -> f32 {
        let mut sim = made::sim(1, 4);
        while !sim.world.is_settled() {
            sim.tick(&Input::default());
        }
        let mut test = Test::new(sim);
        test.tick(Input::default());
        let (mut to_server, mut to_client) = (VecDeque::new(), VecDeque::new());
        // So that the server has each step in time.
        (0..2 * ticks).for_each(|_| to_client.push_back(None));
        let start = test.seen.player.pos;
        let mut farthest = 0.0_f32;
        for i in 0..900 {
            let run = i % 200 > 100;
            let look = Action::Look { right: 0.02 * (i as f32 * 0.05).sin(), up: 0.0 };
            let step = test.seen.step(Input { walk: glam::Vec2::Y, run, jump: i % 70 < 5, ..Input::default() });
            for action in [look, step] {
                test.seen.act(action.clone());
                to_server.push_back(action);
            }
            if to_server.len() > 2 * ticks {
                for action in to_server.drain(..2) {
                    test.server.hear(Request::Act(action));
                }
                to_client.push_back(Some(test.server.tick()));
            }
            if let Some(news) = to_client.pop_front().flatten() {
                let before = test.seen.player.pos;
                test.seen.learn(news);
                farthest = farthest.max(test.seen.player.pos.distance(before));
            }
        }
        assert!(test.seen.player.pos.distance(start) > 30.0);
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
    fn a_step_that_comes_too_late_is_only_taken_once() {
        let mut test = Test::new(made::sim(1, 2));
        (0..60).for_each(|_| test.tick(Input { walk: glam::Vec2::Y, ..Input::default() }));
        // The server guesses that they walk on. It still counts that they jumped, if late.
        let late = test.seen.step(Input { walk: glam::Vec2::Y, jump: true, ..Input::default() });
        test.seen.act(late.clone());
        let news = test.server.tick();
        test.seen.learn(news);
        test.server.hear(Request::Act(late));
        let ticks = test.server.sim.time;
        test.tick(Input { walk: glam::Vec2::Y, ..Input::default() });
        assert!(test.server.sim.player.velocity.y > 5.0 && test.server.sim.time - ticks < 1.5 * f64::from(TICK));
        assert!(test.seen.unheard.is_empty() && test.seen.player == test.server.sim.player);
    }

    #[test]
    fn steps_are_taken_just_in_time() {
        // How early they'd be in the end, if they were this early at first.
        for at_first in [0.0, 0.3, 2.5, 6.0_f32] {
            let mut steps = Steps::new();
            let mut lead = at_first;
            for _ in 0..6000 {
                steps.pass(TICK);
                let mut taken = 0.0;
                while steps.take() {
                    taken += 1.0;
                }
                // The server takes one each tick.
                lead += taken - 1.0;
                let late = lead < 0.0;
                steps.learn(lead.max(0.0) as usize, late);
            }
            assert!((0.0..2.0).contains(&lead), "{lead} ticks early after {at_first}");
        }
    }
}
