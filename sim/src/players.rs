//! Who plays in a world. There's always the one whose world it is, and friends come and go.
//!
//! What's a player's own is right in `Sim` for the one whose turn it is, under names like `player` and `inventory`, and in
//! `Sim::others` for everyone else. So what one of them does is written as if there were no others, and done for each with
//! `Sim::each`. What's about all of them goes by `Sim::everyone`, or by who's the `nearest`.

use crate::body::GAP;
use crate::chunk::HEIGHT;
use crate::heat::Here;
use crate::player::Input;
use crate::{ChunkPos, Hands, Inventory, Line, Player, Sim, Sleep, Vitals, Waypoint, vitals};
use glam::{IVec2, IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// What a player is known by, so that they find their things again.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
pub struct PlayerId(pub u64);

/// The one whose world it is, or who plays alone.
pub const OWNER: PlayerId = PlayerId(0);

/// Where a player got to, and how they move.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Motion {
    pos: Vec3,
    velocity: Vec3,
    on_ground: bool,
    fell: f32,
    rise: f32,
}

impl Motion {
    pub(crate) fn of(player: &Player) -> Self {
        let Player { pos, velocity, on_ground, fell, rise, .. } = *player;
        Self { pos, velocity, on_ground, fell, rise }
    }

    pub(crate) fn give(self, player: &mut Player) {
        let Self { pos, velocity, on_ground, fell, rise } = self;
        (player.pos, player.velocity, player.on_ground) = (pos, velocity, on_ground);
        (player.fell, player.rise) = (fell, rise);
    }
}

/// What a player did for a tick.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Step {
    pub input: Input,
    /// Where they got to by that, if it's known, and the `moves` that they knew of then.
    pub went: Option<(Motion, u64)>,
}

macro_rules! own {
    ($($(#[$about:meta])* $field:ident: $kind:ty = $default:expr,)*) => {
        /// What's a player's own. `Sim` has the same for the one whose turn it is.
        #[derive(Clone)]
        pub struct Person {
            $($(#[$about])* pub(crate) $field: $kind,)*
            pub(crate) here: Here,
        }

        impl Person {
            pub(crate) fn new(id: PlayerId, pos: Vec3) -> Self {
                let mut person = Self { $($field: $default,)* here: Here::default() };
                (person.id, person.player) = (id, Player::at(pos));
                person
            }
        }

        impl Sim {
            /// Have it be another's turn, in exchange.
            fn trade(&mut self, other: &mut Person) {
                $(std::mem::swap(&mut self.$field, &mut other.$field);)*
                std::mem::swap(&mut self.heat.here, &mut other.here);
            }
        }
    };
}

own! {
    id: PlayerId = OWNER,
    player: Player = Player::at(Vec3::ZERO),
    vitals: Vitals = Vitals::default(),
    since_hurt: f32 = f32::MAX,
    hurt_by: &'static str = vitals::FROZE,
    inventory: Inventory = Inventory::default(),
    hands: Hands = Hands::default(),
    open_chest: Option<IVec3> = None,
    line: Option<Line> = None,
    winters: u32 = 0,
    won: bool = false,
    death: Option<&'static str> = None,
    stride: f32 = 0.0,
    sleep: Option<Sleep> = None,
    bed: Option<IVec3> = None,
    waypoints: Vec<Waypoint> = Vec::new(),
    deaths: Vec<IVec2> = Vec::new(),
    treading: Option<IVec3> = None,
    steps: Vec<Step> = Vec::new(),
    held: Input = Input::default(),
    doing: Input = Input::default(),
    falling: f32 = 0.0,
    moves: u64 = 0,
    left_at: Option<(Vec3, Vec3)> = None,
}

/// What of a player matters to others.
#[derive(Clone, Copy)]
pub struct Someone<'a> {
    pub id: PlayerId,
    pub player: &'a Player,
    pub inventory: &'a Inventory,
    pub hands: &'a Hands,
    pub line: Option<&'a Line>,
    pub sleep: Option<&'a Sleep>,
    /// Whether they're alive, and not looking at the end of the winter.
    pub is_up: bool,
    pub is_dead: bool,
    pub(crate) input: &'a Input,
}

impl Person {
    fn seen(&self) -> Someone<'_> {
        let Self { id, player, inventory, hands, line, sleep, doing, .. } = self;
        let (is_dead, line, sleep) = (self.death.is_some(), line.as_ref(), sleep.as_ref());
        let is_up = !is_dead && !self.won;
        Someone { id: *id, player, inventory, hands, line, sleep, is_up, is_dead, input: doing }
    }
}

/// What clients are told of other players: what's seen of them.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Look {
    id: PlayerId,
    player: Player,
    hands: Hands,
    inventory: Inventory,
    line: Option<Line>,
    sleep: Option<Sleep>,
    is_dead: bool,
    won: bool,
}

impl Look {
    fn of(someone: Someone) -> Self {
        let Someone { id, player, inventory, hands, line, sleep, is_up, is_dead, .. } = someone;
        let (player, hands, inventory) = (player.clone(), hands.clone(), inventory.shown());
        Self { id, player, hands, inventory, line: line.cloned(), sleep: sleep.cloned(), is_dead, won: !is_up && !is_dead }
    }

    /// Someone of whom no more than this is known.
    pub fn person(self) -> Person {
        let Self { id, player, hands, inventory, line, sleep, is_dead, won } = self;
        // It isn't told of what.
        let death = is_dead.then_some(vitals::FROZE);
        Person { player, hands, inventory, line, sleep, death, won, ..Person::new(id, Vec3::ZERO) }
    }
}

impl Sim {
    /// Whether nobody else is here.
    pub fn is_alone(&self) -> bool {
        self.others.is_empty()
    }

    /// Whether the player is alive, and not looking at the end of the winter.
    pub(crate) fn is_up(&self) -> bool {
        self.death.is_none() && !self.won
    }

    /// The one whose turn it is.
    pub fn me(&self) -> Someone<'_> {
        let Self { id, player, inventory, hands, line, sleep, doing, .. } = self;
        let (is_dead, line, sleep) = (self.death.is_some(), line.as_ref(), sleep.as_ref());
        Someone { id: *id, player, inventory, hands, line, sleep, is_up: self.is_up(), is_dead, input: doing }
    }

    /// All but the one whose turn it is.
    pub fn others(&self) -> impl Iterator<Item = Someone<'_>> {
        self.others.iter().map(Person::seen)
    }

    /// Everyone who's here, also those who died and are yet to start again.
    pub fn everyone(&self) -> impl Iterator<Item = Someone<'_>> {
        std::iter::once(self.me()).chain(self.others())
    }

    /// Those that animals and the like have to do with.
    pub(crate) fn those_up(&self) -> impl Iterator<Item = Someone<'_>> {
        self.everyone().filter(|p| p.is_up)
    }

    pub fn someone(&self, id: PlayerId) -> Option<Someone<'_>> {
        self.everyone().find(|p| p.id == id)
    }

    /// Who's the closest to a point.
    pub(crate) fn nearest(&self, to: Vec3) -> Someone<'_> {
        let far = |p: &Someone| p.player.pos.distance_squared(to);
        self.everyone().min_by(|a, b| far(a).total_cmp(&far(b))).expect("there's always the one whose turn it is")
    }

    /// How far a point is from whoever is the closest to it.
    pub(crate) fn far_from_players(&self, p: Vec3) -> f32 {
        self.nearest(p).player.pos.distance(p)
    }

    /// Where everyone is.
    pub(crate) fn positions(&self) -> Vec<Vec3> {
        self.everyone().map(|p| p.player.pos).collect()
    }

    /// The same, along x and z.
    pub(crate) fn whereabouts(&self) -> Crowd {
        Crowd(self.everyone().map(|p| Vec2::new(p.player.pos.x, p.player.pos.z)).collect())
    }

    /// The chunks that they're in.
    pub(crate) fn centers(&self) -> Vec<ChunkPos> {
        let mut centers: Vec<_> = self.everyone().map(|p| ChunkPos::containing(p.player.pos)).collect();
        // The same whoever's turn it is.
        centers.sort_unstable_by_key(|pos| (pos.x, pos.z));
        centers.dedup();
        centers
    }

    /// Whether any part of a player is in a cell.
    pub(crate) fn someone_overlaps(&self, cell: IVec3) -> bool {
        self.everyone().any(|p| p.player.overlaps(cell))
    }

    /// Do something for each player, as if it were their turn.
    pub(crate) fn each(&mut self, mut what: impl FnMut(&mut Self)) {
        what(self);
        for i in 0..self.others.len() {
            self.in_turn(i, &mut what);
        }
    }

    /// The same for those who are alive and so on.
    pub(crate) fn each_up(&mut self, mut what: impl FnMut(&mut Self)) {
        self.each(|sim| {
            if sim.is_up() {
                what(sim);
            }
        });
    }

    /// Do something as if it were someone's turn. None if they aren't here.
    pub(crate) fn as_player<T>(&mut self, id: PlayerId, what: impl FnOnce(&mut Self) -> T) -> Option<T> {
        if self.id == id {
            return Some(what(self));
        }
        let i = self.others.iter().position(|p| p.id == id)?;
        Some(self.in_turn(i, what))
    }

    fn in_turn<T>(&mut self, i: usize, what: impl FnOnce(&mut Self) -> T) -> T {
        // They trade places, so that everyone is still somewhere.
        let mut other = std::mem::replace(&mut self.others[i], Person::new(OWNER, Vec3::ZERO));
        self.trade(&mut other);
        self.others[i] = other;
        let done = what(self);
        let mut other = std::mem::replace(&mut self.others[i], Person::new(OWNER, Vec3::ZERO));
        self.trade(&mut other);
        self.others[i] = other;
        done
    }

    /// Someone comes: back to where they left, or for the first time, near the one whose world it is.
    pub(crate) fn join(&mut self, id: PlayerId) {
        if self.someone(id).is_some() {
            return;
        }
        let is_new = self.away.iter().all(|p| p.id != id);
        let person = match self.away.iter().position(|p| p.id == id) {
            Some(i) => self.away.swap_remove(i),
            None => {
                let near = self.player.pos.floor().as_ivec3();
                let mut person = Person::new(id, self.world.prepare_spawn(IVec2::new(near.x, near.z)));
                person.winters = self.winters;
                person
            }
        };
        self.others.push(person);
        self.as_player(id, |sim| {
            sim.moves += 1;
            sim.come_along(sim.window);
            let p = sim.player.pos.floor().as_ivec3();
            // So that they don't fall through what isn't there yet.
            sim.world.prepare(p.x, p.z);
            // Something may have been built there since.
            let is_stuck = |sim: &Self| !sim.player.body().touched(&sim.world).is_empty();
            for _ in 0..HEIGHT {
                if is_new || !is_stuck(sim) {
                    break;
                }
                sim.player.pos.y = sim.player.pos.y.floor() + 1.0 + GAP;
            }
            sim.player.previous_pos = sim.player.pos;
        });
    }

    /// Someone goes. They and their things are kept for when they come back.
    pub(crate) fn part(&mut self, id: PlayerId) {
        let Some(i) = self.others.iter().position(|p| p.id == id) else { return };
        self.in_turn(i, |sim| {
            // They may have gone on since the last tick.
            sim.add_up_input();
            if sim.is_up() {
                sim.take_steps();
            }
            sim.leave_boat();
            sim.let_go();
            sim.clear_cursor();
            sim.take_in_line();
            (sim.open_chest, sim.sleep) = (None, None);
            sim.hands = Hands::default();
            (sim.held, sim.doing) = Default::default();
            sim.steps.clear();
            sim.player.velocity = Vec3::new(0.0, sim.player.velocity.y.min(0.0), 0.0);
            sim.player.previous_pos = sim.player.pos;
        });
        let person = self.others.remove(i);
        self.away.push(person);
    }

    /// Let go of what the player pulls.
    pub(crate) fn let_go(&mut self) {
        let id = self.id;
        self.sleds.iter_mut().filter(|sled| sled.pulled == Some(id)).for_each(|sled| sled.pulled = None);
        self.boats.iter_mut().for_each(|boat| boat.dragged = boat.dragged.filter(|d| d.0 != id));
    }

    /// Those that a client is told of.
    pub(crate) fn looks(&self) -> Vec<Look> {
        self.others().map(Look::of).collect()
    }

    /// Whether the player did something that's for the next tick.
    pub(crate) fn has_steps(&self) -> bool {
        !self.steps.is_empty()
    }

    /// Instead of a tick. Afterwards, the player holds nothing down until they say so.
    pub(crate) fn pause(&mut self) {
        self.held = Input::default();
        self.hold_still();
        self.world.stream(&self.centers());
    }

    /// Where the player ended up after what they did since the last tick, and what they do in this one.
    pub(crate) fn take_steps(&mut self) {
        self.notice_move();
        let from = self.player.pos;
        let mut fell = 0.0_f32;
        self.player.load = self.inventory.load();
        let steps = std::mem::take(&mut self.steps);
        if self.walks() {
            for step in steps {
                match step.went.filter(|w| w.1 == self.moves && w.0.pos.is_finite()) {
                    // Each player's own computer knows best, or they'd be put back again and again when it's slow to
                    // tell.
                    Some((went, _)) => went.give(&mut self.player),
                    None => self.walk(&step.input),
                }
                fell = fell.max(self.player.fell);
            }
        } else {
            let doing = self.doing;
            self.walk(&doing);
            fell = self.player.fell;
            // Whatever their own computer has by now is of no use.
            self.moves += 1;
        }
        (self.player.previous_pos, self.player.fell) = (from, fell);
        self.left_at = Some((self.player.pos, self.player.velocity));
    }

    /// What the player does in this tick: all that they did since the last one. If nothing has come, they're most likely
    /// still doing the same.
    pub(crate) fn add_up_input(&mut self) {
        let mut doing = self.steps.last().map_or(self.held, |step| step.input);
        self.held = doing;
        for Step { input, .. } in &self.steps {
            // However short it was.
            (doing.jump, doing.dig) = (doing.jump | input.jump, doing.dig | input.dig);
            doing.use_held |= input.use_held;
        }
        self.doing = doing;
    }

    /// If anything but their own steps moved the player, they have to be told.
    pub(crate) fn notice_move(&mut self) {
        let now = (self.player.pos, self.player.velocity);
        if self.left_at.replace(now).is_some_and(|before| before != now) {
            self.moves += 1;
        }
    }
}

/// Where players are, along x and z.
#[derive(Clone, Default)]
pub struct Crowd(pub Vec<Vec2>);

impl From<Vec2> for Crowd {
    fn from(player: Vec2) -> Self {
        Self(vec![player])
    }
}

impl Crowd {
    /// Who's the closest to a point.
    pub(crate) fn nearest(&self, to: Vec2) -> Option<Vec2> {
        let far = |p: &Vec2| p.distance_squared(to);
        self.0.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// How far that is.
    pub(crate) fn distance(&self, to: Vec2) -> f32 {
        self.nearest(to).map_or(f32::INFINITY, |p| p.distance(to))
    }
}

/// How far a chunk is from the closest of some others, squared.
pub(crate) fn chunks_from(centers: &[ChunkPos], pos: ChunkPos) -> i32 {
    centers.iter().map(|center| pos.distance_squared(*center)).min().unwrap_or(i32::MAX)
}
