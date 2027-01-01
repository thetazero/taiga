//! Who plays in a world. Everyone comes and goes, and is known again by their `PlayerId`. Nobody is special.
//!
//! They're all in one list, `Players`, which knows whose turn it is, and is read as that one: `entities.me.inventory` is theirs.
//! Once nobody's here, it's still the turn of who left last, but no time goes by. So what one of them does is written as if
//! there were no others, and done for each with `Sim::each`. What's about all of them goes by `Sim::everyone`, or by who's the
//! `nearest`.

use crate::animals::{Animals, is_clear};
use crate::body::{Body, GAP};
use crate::chat::called;
use crate::chunk::HEIGHT;
use crate::death::{Death, Hazard};
use crate::hands::{Did, march};
use crate::heat::Here;
use crate::key::Me;
use crate::ladders::Hold;
use crate::player::Input;
use crate::ranks::Sorts;
use crate::senses::Who;
use crate::shape::in_snow;
use crate::sleds::Puller;
use crate::stats::{Stats, Trek};
use crate::{
    Action, Character, ChunkPos, Entity, Flat, Hands, Inventory, Line, OpenChest, Player, Point, Sim, Sleep, TICK,
    Vitals, Waypoint,
};
use glam::{IVec2, IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::str::FromStr;

/// What a player is known by, so that they find their things again. It's made from their `Key`, and safe to share.
///
/// Before there were keys, it was any number that fits in 64 bits, and whoever knew it could be them. Those are only good for
/// `Sim::claim`. In tests, players have such numbers too.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
pub struct PlayerId(pub u128);

impl PlayerId {
    /// Whether it's from before there were keys.
    pub fn is_old(self) -> bool {
        self.0 <= u64::MAX.into()
    }
}

/// As players share it, and `FromStr` reads it.
impl fmt::Display for PlayerId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.is_old() { write!(f, "{:016x}", self.0) } else { write!(f, "{:032x}", self.0) }
    }
}

impl FromStr for PlayerId {
    type Err = ();

    /// Only all of it, so that nobody is taken for someone else if some of it is missing.
    fn from_str(s: &str) -> Result<Self, ()> {
        let is_whole = [16, 32].contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit());
        u128::from_str_radix(s, 16).ok().filter(|_| is_whole).map(Self).ok_or(())
    }
}

/// Who's in a world that nobody has joined yet, as in tests and pictures. They aren't kept once someone does.
pub const UNNAMED: PlayerId = PlayerId(0);

/// How far from where they are now a player can have been earlier in the same tick, or their client can have them, in blocks.
const AHEAD: f32 = 8.0;

/// Where a player got to, and how they move.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Motion {
    pos: Point,
    velocity: Vec3,
    on_ground: bool,
    fell: f32,
    crashed: f32,
    rise: f32,
    /// Without these, someone on skis would come down the same step again and again.
    stood: f32,
    came_down: f32,
    crouched: f32,
    hold: Option<Hold>,
}

impl Motion {
    pub(crate) fn of(player: &Player) -> Self {
        let Entity { pos, velocity, on_ground, .. } = player.entity;
        let Player { fell, crashed, rise, stood, came_down, crouched, hold, .. } = *player;
        Self { pos, velocity, on_ground, fell, crashed, rise, stood, came_down, crouched, hold }
    }

    pub(crate) fn give(self, player: &mut Player) {
        let Self { pos, velocity, on_ground, fell, crashed, rise, stood, came_down, crouched, hold } = self;
        (player.pos, player.velocity, player.on_ground) = (pos, velocity, on_ground);
        (player.crashed, player.stood, player.came_down) = (crashed, stood, came_down);
        (player.fell, player.rise, player.crouched, player.hold) = (fell, rise, crouched, hold);
    }
}

impl Motion {
    pub(crate) fn pos(&self) -> Point {
        self.pos
    }

    fn is_finite(&self) -> bool {
        let Self { pos, velocity, fell, crashed, rise, stood, came_down, crouched, .. } = self;
        pos.raw().is_finite()
            && velocity.is_finite()
            && (fell + crashed + rise + stood + came_down + crouched).is_finite()
    }

    /// Whether that's somewhere a client may have its player, who was last known to be here.
    pub(crate) fn is_near(&self, pos: Point) -> bool {
        self.is_finite() && self.pos.distance(pos) < AHEAD
    }
}

/// What a player did for a tick.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Step {
    pub input: Input,
    /// Where they got to by that, if it's known, and the `moves` that they knew of then.
    pub went: Option<(Motion, u64)>,
    /// Which way they looked: their yaw and pitch.
    pub way: (f32, f32),
    /// What their client says that they did with their hands.
    pub did: Did,
    /// How many ticks ago what they saw then was.
    pub ago: u32,
    /// What else they did after this and before the next one, in order.
    pub then: Vec<Later>,
}

impl Step {
    /// A step of someone who's right here.
    pub fn here(input: Input) -> Self {
        Self { input, went: None, way: (0.0, 0.0), did: Did::default(), ago: 0, then: Vec::new() }
    }
}

/// Something that isn't a step, which way they looked then, and how many ticks ago what they saw was.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Later {
    pub action: Action,
    pub way: (f32, f32),
    pub ago: u32,
}

/// A player, with all that's their own.
#[derive(Clone)]
pub struct Person {
    pub id: PlayerId,
    pub character: Character,
    /// Whether they're an op of this server: see `ops`. It isn't saved.
    pub is_op: bool,
    pub player: Player,
    pub vitals: Vitals,
    /// How warm it is where they are, and why.
    pub here: Here,
    /// Seconds since they were last hurt by anything but cold and hunger.
    pub since_hurt: f32,
    /// What they die of if that was too much.
    pub(crate) hurt_by: Death,
    /// What the other player is called who hurt them then, if one did.
    pub(crate) killer: Option<String>,
    pub inventory: Inventory,
    pub hands: Hands,
    /// The chest that they have open. It's closed if they can't reach it anymore.
    pub open_chest: Option<OpenChest>,
    /// The line of their fishing rod, while it's cast.
    pub line: Option<Line>,
    /// How many winters they got through.
    pub winters: u32,
    /// Whether they only just did. They do nothing until they `carry_on`, and if they're alone, time stands still.
    pub won: bool,
    /// What they died of, if they're dead.
    pub death: Option<Death>,
    /// When that was, in real seconds since 1970.
    pub(crate) died_at: Option<f64>,
    /// How many more real seconds they can't start again for, as of when that was last looked at.
    pub out_for: u32,
    /// How far they've walked since their last step.
    pub(crate) stride: f32,
    /// Set while they're asleep.
    pub sleep: Option<Sleep>,
    /// The head of the bed they last placed or used.
    pub(crate) bed: Option<IVec3>,
    /// What they marked on the map.
    pub waypoints: Vec<Waypoint>,
    /// Where they died, along x and z.
    pub deaths: Vec<IVec2>,
    /// How often they did. They can take those off the map, but this stays.
    pub times_died: u32,
    /// What else they did in this world, all counted up.
    pub stats: Stats,
    /// How far they got along x and z since they last started from somewhere.
    pub(crate) treks: [Trek; 2],
    /// What the advancements that they have are called.
    pub earned: BTreeSet<String>,
    /// What they did since the last tick, what they did in the last of those steps, and what that all comes to for this tick.
    pub(crate) steps: Vec<Step>,
    pub(crate) held: Input,
    pub(crate) doing: Input,
    /// Whether their client says what they place, dig and hit, so it's not for the server to find out.
    pub(crate) told_uses: bool,
    /// How fast they fell before this tick.
    pub(crate) falling: f32,
    /// How often they were moved by anything but their own steps.
    pub(crate) moves: u64,
    /// Where those took them, and how fast they were then.
    pub(crate) left_at: Option<(Point, Vec3)>,
    /// Whether their client is still being told what's around them. Until it's done, nothing happens to them.
    pub(crate) arriving: bool,
}

impl Person {
    pub(crate) fn who(&self) -> Who {
        Who::Player(self.id)
    }

    /// Someone who's new.
    pub(crate) fn new(id: PlayerId, pos: impl Into<Point>) -> Self {
        Self {
            id,
            character: Character::default(),
            is_op: false,
            player: Player::at(pos),
            vitals: Vitals::default(),
            here: Here::default(),
            since_hurt: f32::MAX,
            hurt_by: Hazard::Cold.into(),
            killer: None,
            inventory: Inventory::default(),
            hands: Hands::default(),
            open_chest: None,
            line: None,
            winters: 0,
            won: false,
            death: None,
            died_at: None,
            out_for: 0,
            stride: 0.0,
            sleep: None,
            bed: None,
            waypoints: Vec::new(),
            deaths: Vec::new(),
            times_died: 0,
            stats: Stats::default(),
            treks: Default::default(),
            earned: BTreeSet::new(),
            steps: Vec::new(),
            held: Input::default(),
            doing: Input::default(),
            told_uses: false,
            falling: 0.0,
            moves: 0,
            left_at: None,
            arriving: false,
        }
    }
}

/// All players who are here, and whose turn it is. There's always someone: see `Sim::part`. It's read as the one whose turn it
/// is, so what one of them does is written as if there were no others.
#[derive(Clone)]
pub struct Players {
    all: Vec<Person>,
    turn: usize,
}

impl Deref for Players {
    type Target = Person;

    #[inline]
    fn deref(&self) -> &Person {
        &self.all[self.turn]
    }
}

impl DerefMut for Players {
    #[inline]
    fn deref_mut(&mut self) -> &mut Person {
        &mut self.all[self.turn]
    }
}

impl Players {
    pub(crate) fn only(person: Person) -> Self {
        Self { all: vec![person], turn: 0 }
    }

    /// The one whose turn it is comes first.
    pub(crate) fn all(&self) -> impl Iterator<Item = &Person> {
        std::iter::once(&**self).chain(self.others())
    }

    pub(crate) fn all_mut(&mut self) -> impl Iterator<Item = &mut Person> {
        self.all.iter_mut()
    }

    pub(crate) fn others(&self) -> impl Iterator<Item = &Person> {
        self.all.iter().enumerate().filter(|(i, _)| *i != self.turn).map(|(_, person)| person)
    }

    /// It stays the turn of the same one.
    pub(crate) fn add(&mut self, person: Person) {
        self.all.push(person);
    }

    /// Have only these be here besides the one whose turn it is.
    pub(crate) fn set_others(&mut self, others: impl Iterator<Item = Person>) {
        self.all.swap(0, self.turn);
        self.all.truncate(1);
        self.turn = 0;
        self.all.extend(others);
    }

    /// If it was their turn, it's another's then. None if they aren't here, or nobody else is.
    pub(crate) fn remove(&mut self, id: PlayerId) -> Option<Person> {
        let i = self.position(id).filter(|_| self.all.len() > 1)?;
        let person = self.all.remove(i);
        if i < self.turn || self.turn == self.all.len() {
            self.turn -= 1;
        }
        Some(person)
    }

    fn position(&self, id: PlayerId) -> Option<usize> {
        self.all.iter().position(|p| p.id == id)
    }

    /// Everyone who's here, also those who died and are yet to start again.
    pub fn everyone(&self) -> impl Iterator<Item = Someone<'_>> {
        self.all().map(Person::seen)
    }

    /// Those that animals and the like have to do with.
    pub(crate) fn those_up(&self) -> impl Iterator<Item = Someone<'_>> {
        self.everyone().filter(|p| p.is_up)
    }

    pub fn someone(&self, id: PlayerId) -> Option<Someone<'_>> {
        self.everyone().find(|p| p.id == id)
    }

    /// The same for `those_up`.
    pub(crate) fn positions_up(&self) -> Vec<Point> {
        self.those_up().map(|p| p.player.pos).collect()
    }

    /// Where everyone is, along x and z.
    pub(crate) fn whereabouts(&self) -> Crowd {
        Crowd(self.everyone().map(|p| p.player.pos.xz()).collect())
    }

    /// Whether any part of a player is in a cell.
    pub(crate) fn someone_overlaps(&self, cell: IVec3) -> bool {
        self.someone_overlaps_under(cell, f32::INFINITY)
    }

    /// The same, for those whose feet are lower than this. Nothing is left of the dead.
    pub(crate) fn someone_overlaps_under(&self, cell: IVec3, top: f32) -> bool {
        self.everyone().any(|p| !p.is_dead && p.player.overlaps(cell) && p.player.stands_at().y < top)
    }

    pub(crate) fn get_mut(&mut self, id: PlayerId) -> Option<&mut Person> {
        self.position(id).map(|i| &mut self.all[i])
    }

    /// Make it the turn of a player. Returns whose it was until then, for `pass_back`. None if they aren't here.
    pub(crate) fn pass_to(&mut self, id: PlayerId) -> Option<usize> {
        let i = self.position(id)?;
        Some(std::mem::replace(&mut self.turn, i))
    }

    pub(crate) fn pass_back(&mut self, before: usize) {
        self.turn = before;
    }
}

/// What of a player matters to others.
#[derive(Clone, Copy)]
pub struct Someone<'a> {
    pub id: PlayerId,
    pub character: &'a Character,
    pub player: &'a Player,
    pub inventory: &'a Inventory,
    pub hands: &'a Hands,
    pub line: Option<&'a Line>,
    pub sleep: Option<&'a Sleep>,
    /// Whether they're alive, and neither looking at the end of the winter nor only around.
    pub is_up: bool,
    pub is_dead: bool,
    /// How often they died in this world.
    pub times_died: u32,
    pub(crate) input: &'a Input,
}

/// Where someone is who ever played here, or was when they left, for whoever runs a server.
#[derive(Clone, PartialEq, Debug)]
pub struct Whereabouts {
    pub id: PlayerId,
    pub name: String,
    /// As the game shows it.
    pub at: [f32; 3],
    pub is_here: bool,
    pub is_dead: bool,
}

impl Whereabouts {
    fn of(someone: Someone, is_here: bool) -> Self {
        let Someone { id, character, player, is_dead, .. } = someone;
        Self { id, name: called(character).into(), at: player.pos.raw().into(), is_here, is_dead }
    }
}

/// Whether someone is alive and has arrived, and is neither looking at the end of the winter nor only around.
fn is_up(is_dead: bool, won: bool, arriving: bool, player: &Player) -> bool {
    !is_dead && !won && !arriving && !player.is_spectating()
}

impl Someone<'_> {
    /// Their body, where that is, also in a seat. In bed, it's the half with their head.
    pub(crate) fn body(&self) -> Body {
        let up = Body { pos: self.player.stands_at(), ..self.player.body() };
        self.sleep.map_or(up, |sleep| Body { pos: sleep.halves()[0], width: 0.8, height: Sleep::LIES, ..up })
    }

    /// Where that was a tick ago.
    pub(crate) fn was_at(&self) -> Point {
        if self.sleep.is_some() { self.body().pos } else { self.player.previous_pos }
    }

    /// All that can be hit of them. In bed, that's all of the two cells of it, or the bed would be in the way.
    pub(crate) fn bodies(&self) -> impl Iterator<Item = Body> + use<> {
        let up = self.body();
        let (first, second) = match self.sleep.map(|sleep| sleep.halves()) {
            Some(halves) => {
                let [head, foot] = halves.map(|pos| Body { pos, width: 1.02, height: 1.01, ..up });
                (head, Some(foot))
            }
            None => (up, None),
        };
        std::iter::once(first).chain(second)
    }

    /// How far along a ray they're hit, if they are.
    pub(crate) fn hit(&self, from: Point, direction: Vec3) -> Option<f32> {
        self.bodies().filter_map(|b| b.hit(from, direction)).min_by(f32::total_cmp)
    }

    /// The point of them that's the closest to another.
    pub(crate) fn nearest(&self, to: Point) -> Point {
        let points = self.bodies().map(|b| b.nearest(to));
        points.min_by(|a, b| a.distance(to).total_cmp(&b.distance(to))).expect("they have a body")
    }
}

impl Person {
    fn seen(&self) -> Someone<'_> {
        let Self { id, character, player, inventory, hands, line, sleep, doing, .. } = self;
        let (is_dead, line, sleep) = (self.death.is_some(), line.as_ref(), sleep.as_ref());
        let is_up = is_up(is_dead, self.won, self.arriving, player);
        let times_died = self.times_died;
        Someone { id: *id, character, player, inventory, hands, line, sleep, is_up, is_dead, times_died, input: doing }
    }
}

/// What clients are told of other players: what's seen of them.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Look {
    id: PlayerId,
    character: Character,
    player: Player,
    hands: Hands,
    inventory: Inventory,
    line: Option<Line>,
    sleep: Option<Sleep>,
    is_dead: bool,
    times_died: u32,
    won: bool,
}

impl Look {
    fn of(someone: Someone) -> Self {
        let Someone { id, character, player, inventory, hands, line, sleep, is_up, is_dead, times_died, .. } = someone;
        let player_spectates = player.is_spectating();
        let (player, hands, inventory) = (player.clone(), hands.clone(), inventory.shown());
        Self {
            id,
            character: character.clone(),
            player,
            hands,
            inventory,
            line: line.cloned(),
            sleep: sleep.cloned(),
            is_dead,
            times_died,
            won: !is_up && !is_dead && !player_spectates,
        }
    }

    pub fn thin(&mut self) {
        self.hands.thin();
        self.player.thin();
    }

    /// Someone of whom no more than this is known.
    pub fn person(self) -> Person {
        let Self { id, character, player, hands, inventory, line, sleep, is_dead, times_died, won } = self;
        // It isn't told of what.
        let death = is_dead.then_some(Hazard::Cold.into());
        Person {
            character,
            player,
            hands,
            inventory,
            line,
            sleep,
            death,
            times_died,
            won,
            ..Person::new(id, Vec3::ZERO)
        }
    }
}

impl Sim {
    /// Whether nobody else is here.
    pub fn is_alone(&self) -> bool {
        self.entities.me.others().next().is_none()
    }

    /// Whether the player is alive, and neither looking at the end of the winter nor only around.
    pub fn is_up(&self) -> bool {
        is_up(
            self.entities.me.death.is_some(),
            self.entities.me.won,
            self.entities.me.arriving,
            &self.entities.me.player,
        )
    }

    /// The one whose turn it is.
    pub fn me(&self) -> Someone<'_> {
        self.entities.me.seen()
    }

    /// Everyone who ever played here, where they are or were when they left, and what they have.
    pub fn known(&self) -> impl Iterator<Item = (PlayerId, Point, &Inventory)> {
        self.entities.me.all().chain(&self.away).map(|p| (p.id, p.player.pos, &p.inventory))
    }

    /// The same with what they're called, and whether they're here now. A tick can wait for it: it takes 0.1 ms for 1000 players.
    pub fn whereabouts_of_all(&self) -> Vec<Whereabouts> {
        let here = self.everyone().map(|p| Whereabouts::of(p, !self.is_empty));
        let away = self.away.iter().map(|p| Whereabouts::of(p.seen(), false));
        // A new world has someone in it before anyone joins.
        here.chain(away).filter(|p| p.id != UNNAMED).collect()
    }

    /// All but the one whose turn it is.
    pub fn others(&self) -> impl Iterator<Item = Someone<'_>> {
        self.entities.me.others().map(Person::seen)
    }

    /// Everyone who's here, also those who died and are yet to start again.
    pub fn everyone(&self) -> impl Iterator<Item = Someone<'_>> {
        self.entities.me.everyone()
    }

    /// Those that animals and the like have to do with.
    pub(crate) fn those_up(&self) -> impl Iterator<Item = Someone<'_>> {
        self.entities.me.those_up()
    }

    pub fn someone(&self, id: PlayerId) -> Option<Someone<'_>> {
        self.entities.me.someone(id)
    }

    /// Whether nothing solid is between two points.
    pub fn is_clear(&self, from: Point, to: Point) -> bool {
        is_clear(&self.world, from, to)
    }

    /// How far one can go from a point that way, up to `reach`, before anything solid or snow is less than `room` away.
    pub fn room_toward(&self, from: Point, way: Vec3, reach: f32, room: f32) -> f32 {
        let corners = (0..8).map(|i| Vec3::from([1, 2, 4].map(|side| if i & side == 0 { -room } else { room })));
        corners.map(|corner| self.free_toward(from + corner, way, reach)).fold(reach, f32::min)
    }

    /// The same without any room.
    fn free_toward(&self, from: Point, way: Vec3, reach: f32) -> f32 {
        let hit = |(p, enters): (IVec3, f32)| {
            // Nobody knows what's there.
            let Some(block) = self.world.at(p) else { return Some(enters) };
            let parts = if block.is_solid() {
                self.world.shape(p)
            } else {
                // Only the snow around it, if there's any.
                let layers = self.world.snow_at(p).map_or(0, |snow| snow.0);
                in_snow(vec![], layers).into_iter().map(|snow| snow.moved(p.as_vec3())).collect()
            };
            let parts = parts.into_iter().chain(self.world.ice_shape(p));
            parts.filter_map(|part| Some(part.hit(from, way)?.0)).min_by(f32::total_cmp)
        };
        let entered = march(from, way, reach).map(|step| (step.pos, step.enters));
        std::iter::once((from.floor().as_ivec3(), 0.0)).chain(entered).find_map(hit).map_or(reach, |far| far.min(reach))
    }

    /// Who's the closest to a point.
    pub(crate) fn nearest(&self, to: Point) -> Someone<'_> {
        let far = |p: &Someone| p.player.pos.distance_squared(to);
        self.everyone().min_by(|a, b| far(a).total_cmp(&far(b))).expect("there's always the one whose turn it is")
    }

    /// How far a point is from whoever is the closest to it.
    pub(crate) fn far_from_players(&self, p: Point) -> f32 {
        self.nearest(p).player.pos.distance(p)
    }

    /// Where everyone is.
    pub(crate) fn positions(&self) -> Vec<Point> {
        self.everyone().map(|p| p.player.pos).collect()
    }

    /// The chunks that they're in.
    pub(crate) fn centers(&self) -> Vec<ChunkPos> {
        let mut centers: Vec<_> = self.everyone().map(|p| ChunkPos::containing(p.player.pos)).collect();
        // The same whoever's turn it is.
        centers.sort_by_rank(|pos| (pos.x, pos.z));
        centers.dedup();
        centers
    }

    /// Do something for each player, as if it were their turn.
    pub(crate) fn each(&mut self, mut what: impl FnMut(&mut Self)) {
        what(self);
        let turn = self.entities.me.turn;
        for i in (0..self.entities.me.all.len()).filter(|i| *i != turn) {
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
    pub fn as_player<T>(&mut self, id: PlayerId, what: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let i = self.entities.me.position(id)?;
        Some(self.in_turn(i, what))
    }

    fn in_turn<T>(&mut self, i: usize, what: impl FnOnce(&mut Self) -> T) -> T {
        let turn = std::mem::replace(&mut self.entities.me.turn, i);
        let done = what(self);
        self.entities.me.turn = turn;
        done
    }

    /// Someone comes: back to where they left, or for the first time, at the start.
    pub fn join(&mut self, id: PlayerId) {
        if !self.is_empty && self.someone(id).is_some() {
            return;
        }
        if id != self.entities.me.id {
            let person = match self.away.iter().position(|p| p.id == id) {
                Some(i) => self.away.swap_remove(i),
                None => Person::new(id, self.world.start_point()),
            };
            if self.is_empty {
                let last = std::mem::replace(&mut *self.entities.me, person);
                if last.id != UNNAMED {
                    self.away.push(last);
                }
            } else {
                self.entities.me.add(person);
            }
        }
        self.is_empty = false;
        self.as_player(id, |sim| sim.arrive());
    }

    /// Someone who's yet to come was known by another number, from before there were keys: what was theirs is theirs under
    /// their ID, unless that has something already. From then on, that number is of no use to anyone who knows it.
    pub fn claim(&mut self, me: Me) {
        let Me { id, was } = me;
        if was == UNNAMED || !was.is_old() || self.known().any(|(known, ..)| known == id) {
            return;
        }
        let (all, Animals { ecology, .. }) = (&mut self.entities.animals, &mut self.around.animals);
        let eggs = ecology.nests.iter_mut().flat_map(|n| &mut n.eggs).map(|egg| &mut egg.owner);
        let owners = all.iter_mut().map(|a| &mut a.life.owner).chain(eggs);
        owners.filter(|owner| **owner == Some(was)).for_each(|owner| *owner = Some(id));
        if let Some(person) = self.away.iter_mut().find(|p| p.id == was) {
            person.id = id;
        } else if self.entities.me.id == was {
            self.entities.me.id = id;
            // What they were doing when it was saved.
            for sled in &mut self.entities.sleds {
                sled.rider = sled.rider.map(|rider| if rider == was { id } else { rider });
                let mine = sled.ropes.iter_mut().filter(|who| **who == Puller::Player(was));
                mine.for_each(|who| *who = Puller::Player(id));
            }
            for boat in &mut self.entities.boats {
                let rowers = boat.rowers.iter_mut().map(|(rower, _)| rower);
                rowers
                    .chain(boat.dragged.as_mut().map(|(by, _)| by))
                    .filter(|who| **who == was)
                    .for_each(|who| *who = id);
            }
        }
    }

    /// For a world that was just loaded or made: only this one is here, and if it was them who was here last, they go on
    /// with what they were doing.
    pub fn start_as(&mut self, id: PlayerId) {
        if id != self.entities.me.id {
            self.part(self.entities.me.id);
            self.join(id);
        }
    }

    /// The player is here from now on. They wait until where they stand is loaded, like any other place.
    pub(crate) fn arrive(&mut self) {
        self.entities.me.arriving = true;
        self.touch_down();
    }

    /// Whoever arrives does so once where they stand is loaded, and would be told of: they'd fall through what isn't there.
    pub(crate) fn touch_down(&mut self) {
        let here = ChunkPos::containing(self.entities.me.player.pos);
        if self.entities.me.arriving && self.world.chunks.is_loaded(&here) && self.world.is_snowed_if_ever(here) {
            self.stand_here();
        }
    }

    /// They're there, and where they stand is loaded.
    pub(crate) fn stand_here(&mut self) {
        self.entities.me.arriving = false;
        self.entities.me.moves += 1;
        // A seat or a bed holds them where they are.
        if self.walks() {
            self.get_unstuck();
        }
        self.entities.me.player.hold_still();
    }

    /// Something may have been built where they are since they left, or a tree stands at the start. They duck if that's
    /// enough, as they may have before, or else they're put on top.
    fn get_unstuck(&mut self) {
        let is_stuck = |sim: &Self| !sim.entities.me.player.body().touched(&sim.world.chunks).is_empty();
        if is_stuck(self) {
            self.entities.me.player.crouched = 1.0;
        }
        for _ in 0..HEIGHT {
            if !is_stuck(self) {
                break;
            }
            self.entities.me.player.pos.y = self.entities.me.player.pos.y.floor() + 1.0 + GAP;
        }
    }

    /// Someone goes. They and their things are kept for when they come back.
    pub(crate) fn part(&mut self, id: PlayerId) {
        if self.as_player(id, Self::finish_up).is_none() {
            return;
        }
        match self.entities.me.remove(id) {
            Some(person) => self.away.push(person),
            None => self.is_empty = true,
        }
    }

    /// Do what they did since the last tick, without another.
    pub(crate) fn catch_up(&mut self) {
        self.add_up_input();
        if self.is_up() {
            self.take_steps();
        }
        self.do_steps();
    }

    /// Have the player be done with everything, before they go.
    pub(crate) fn finish_up(&mut self) {
        self.catch_up();
        if self.entities.me.player.is_spectating() {
            self.entities.me.player.spectate();
        }
        self.entities.me.here.leave_room();
        self.leave_seat();
        self.let_go();
        self.clear_cursor();
        self.take_in_line();
        (self.entities.me.open_chest, self.entities.me.sleep) = (None, None);
        self.entities.me.hands = Hands::default();
        (self.entities.me.held, self.entities.me.doing) = Default::default();
        self.entities.me.steps.clear();
        self.entities.me.arriving = false;
        self.entities.me.player.velocity = Vec3::new(0.0, self.entities.me.player.velocity.y.min(0.0), 0.0);
        self.entities.me.player.hold_still();
    }

    /// Let go of what the player pulls.
    pub(crate) fn let_go(&mut self) {
        let id = self.entities.me.id;
        self.entities.sleds.iter_mut().for_each(|sled| sled.lose_rope(Puller::Player(id)));
        self.entities.boats.iter_mut().for_each(|boat| boat.dragged = boat.dragged.filter(|d| d.0 != id));
    }

    /// Those that a client is told of.
    pub(crate) fn looks(&self) -> Vec<Look> {
        self.others().map(Look::of).collect()
    }

    /// Whether the player did something that's for the next tick.
    pub(crate) fn has_steps(&self) -> bool {
        !self.entities.me.steps.is_empty()
    }

    /// Instead of a tick. Afterwards, the player holds nothing down until they say so.
    pub(crate) fn pause(&mut self) {
        self.entities.me.held = Input::default();
        self.hold_still();
        self.stream();
    }

    /// Where the player ended up after what they did since the last tick, and what they do in this one.
    pub(crate) fn take_steps(&mut self) {
        self.notice_move();
        let (from, risen) = (self.entities.me.player.pos, self.entities.me.player.rise);
        let (mut fell, mut crashed) = (0.0_f32, 0.0_f32);
        self.notice_carried();
        let steps = std::mem::take(&mut self.entities.me.steps);
        if let Some(last) = steps.last() {
            self.entities.me.told_uses = last.went.is_some();
        }
        if self.walks() {
            for step in &steps {
                self.entities.me.player.grips = step.input.use_held;
                match step.went.filter(|w| w.1 == self.entities.me.moves && w.0.is_finite()) {
                    // Each player's own computer knows best, or they'd be put back again and again when it's slow to
                    // tell.
                    Some((went, _)) => went.give(&mut self.entities.me.player),
                    None => self.walk(&step.input),
                }
                fell = fell.max(self.entities.me.player.fell);
                crashed = crashed.max(self.entities.me.player.crashed);
            }
        } else {
            let doing = self.entities.me.doing;
            self.walk(&doing);
            (fell, crashed) = (self.entities.me.player.fell, self.entities.me.player.crashed);
            // Whatever their own computer has by now is of no use.
            self.entities.me.moves += 1;
        }
        (self.entities.me.player.previous_pos, self.entities.me.player.previous_rise) = (from, risen);
        self.wear_picks();
        (self.entities.me.player.fell, self.entities.me.player.crashed) = (fell, crashed);
        self.entities.me.left_at = Some((self.entities.me.player.pos, self.entities.me.player.velocity));
        // What they do with their hands comes later in the tick.
        self.entities.me.steps = steps;
    }

    /// What else the player did in the steps that this tick took: with their hands, and in between. All of it's done as if it
    /// had come on time, one step after another, from where they were and looked then. So it comes to the same however late
    /// it is, and nothing else has to know of that.
    pub(crate) fn do_steps(&mut self) {
        let mut last = self.entities.me.player.previous_pos;
        let mut is_moved = false;
        for Step { input, went, way, did, ago, then } in std::mem::take(&mut self.entities.me.steps) {
            let now =
                (Motion::of(&self.entities.me.player), (self.entities.me.player.yaw, self.entities.me.player.pitch));
            // If something else moved them since, like a chair that they sat down on, their client didn't know.
            let told =
                went.map(|w| w.0).filter(|w| !is_moved && (w.is_near(last) || w.is_near(self.entities.me.player.pos)));
            let theirs = told.unwrap_or(now.0);
            last = theirs.pos;
            // As with their steps, only the server knows where a ride has them by now, and what else is on it.
            let from = if self.walks() { theirs } else { now.0 };
            let is_known = went.is_some() && !is_moved;
            // Whoever says that they took more steps than there was time for does nothing in those.
            let has_time = self.entities.me.hands.limits.step(input.dig);
            // Whether their hands were busy on a face then, and not by now.
            self.entities.me.player.grips = input.use_held;
            if has_time && self.is_up() && !self.sleeps_on(&input) {
                self.standing(from, if is_known { way } else { now.1 }, |sim| {
                    sim.use_hands_as(&input, &did, theirs, ago);
                });
            }
            for Later { action, way, ago } in then {
                let from = if Motion::of(&self.entities.me.player) == now.0 {
                    from
                } else {
                    Motion::of(&self.entities.me.player)
                };
                self.standing(from, if is_known { way } else { now.1 }, |sim| sim.act_seeing(&action, ago));
            }
            is_moved |= Motion::of(&self.entities.me.player) != now.0;
        }
    }

    /// What the player does in this tick: all that they did since the last one. If nothing has come, they're most likely
    /// still doing the same.
    pub(crate) fn add_up_input(&mut self) {
        let mut doing = self.entities.me.steps.last().map_or(self.entities.me.held, |step| step.input);
        self.entities.me.held = doing;
        self.entities.me.hands.limits.wait(TICK);
        for Step { input, .. } in &self.entities.me.steps {
            // However short it was.
            (doing.jump, doing.dig) = (doing.jump | input.jump, doing.dig | input.dig);
            doing.crouch |= input.crouch;
            doing.use_held |= input.use_held;
        }
        self.entities.me.doing = doing;
    }

    /// If anything but their own steps moved the player, they have to be told.
    pub fn notice_move(&mut self) {
        let now = (self.entities.me.player.pos, self.entities.me.player.velocity);
        if self.entities.me.left_at.replace(now) != Some(now) {
            self.entities.me.moves += 1;
        }
    }
}

/// Where players are, along x and z.
#[derive(Clone, Default)]
pub struct Crowd(pub Vec<Flat>);

impl From<Vec2> for Crowd {
    fn from(player: Vec2) -> Self {
        Self(vec![player.into()])
    }
}

impl Crowd {
    /// Who's the closest to a point.
    pub(crate) fn nearest(&self, to: Flat) -> Option<Flat> {
        let far = |p: &Flat| p.distance_squared(to);
        self.0.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// How far that is.
    pub(crate) fn distance(&self, to: Flat) -> f32 {
        self.nearest(to).map_or(f32::INFINITY, |p| p.distance(to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::{Animal, Kind};
    use crate::{Block, DAY, Item, made};

    const FRIEND: PlayerId = PlayerId(5);

    #[test]
    fn what_someone_does_on_a_ride_is_done_where_that_is_by_now() {
        for seated in [false, true] {
            let mut sim = made::sim(1, 1);
            sim.entities.me.inventory = Inventory::default();
            sim.entities.me.inventory.add(Item::Rock, 1);
            sim.entities.drops.clear();
            sim.entities.me.player.seated = seated;
            sim.entities.me.hands.limits.wait(TICK);
            let behind =
                Motion { pos: sim.entities.me.player.pos + Vec3::NEG_X * 2.0, ..Motion::of(&sim.entities.me.player) };
            let throw = Later { action: Action::Throw { all: true }, way: (0.0, 0.0), ago: 0 };
            sim.entities.me.steps = vec![Step {
                went: Some((behind, sim.entities.me.moves)),
                then: vec![throw],
                ..Step::here(Input::default())
            }];
            sim.do_steps();
            let from = if seated { sim.entities.me.player.pos } else { behind.pos };
            assert!(sim.entities.drops[0].pos.xz().distance(from.xz()) < 1.0, "seated: {seated}");
        }
    }

    #[test]
    fn hands_are_busy_on_a_face_only_in_the_steps_that_hold_on_to_it() {
        let hold = Hold { top: Point::ZERO, on: IVec3::NEG_Z, firm: 0.5, picks: true, climbed: 0.0 };
        let [holds, lets_go] = [true, false].map(|use_held| Input { use_held, dig: true, ..Input::default() });
        for (first, last, digs) in [(lets_go, holds, true), (holds, lets_go, false)] {
            let mut sim = made::sim(1, 1);
            sim.entities.me.told_uses = true;
            sim.entities.me.player.pitch = -1.5;
            sim.entities.me.player.hold = Some(hold);
            let under = sim.entities.me.player.pos.floor().as_ivec3() - IVec3::Y;
            sim.world.set(under, Block::Snow);
            (0..60).for_each(|_| sim.entities.me.hands.limits.wait(TICK));
            let here = Some((Motion::of(&sim.entities.me.player), sim.entities.me.moves));
            let way = (sim.entities.me.player.yaw, sim.entities.me.player.pitch);
            let did = Did { dug: Some(crate::hands::Dug { pos: under, yaw: way.0 }), ..Did::default() };
            sim.entities.me.steps =
                vec![Step { went: here, way, did, ..Step::here(first) }, Step { went: here, way, ..Step::here(last) }];
            sim.do_steps();
            assert_eq!(sim.world.at(under) != Some(Block::Snow), digs);
        }
    }

    /// Two on flat land, this far from each other.
    fn two(apart: f32) -> Sim {
        let mut sim = made::sim(1, 2);
        sim.animals.spawning = false;
        sim.tick(&Input::default());
        sim.join(FRIEND);
        let to = sim.entities.me.player.pos + Vec3::X * apart;
        sim.as_player(FRIEND, |sim| {
            sim.entities.me.player.pos = sim.world.prepare(to.x.floor() as i32, to.z.floor() as i32) + Vec3::Y * 0.01;
        });
        ticks(&mut sim, 60);
        sim
    }

    fn ticks(sim: &mut Sim, count: u32) {
        (0..count).for_each(|_| sim.pass());
    }

    #[test]
    fn walls_and_trees_are_in_the_way_but_grass_isnt() {
        let mut sim = made::sim(1, 1);
        let cell = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Y * 40;
        let from = Point::from(cell.as_vec3() + 0.5);
        let blocks = [Block::Air, Block::TallGrass3, Block::Planks, Block::SpruceLeaves, Block::SpruceLog];
        for (block, far) in blocks.into_iter().zip([4.0, 4.0, 2.4, 2.4, 2.4]) {
            sim.world.set(cell + IVec3::X * 3, block);
            let room = sim.room_toward(from, Vec3::X, 4.0, 0.1);
            assert!((room - far).abs() < 1e-3, "{room} to {block:?}");
        }
        // Neither is what's in snow, over that.
        let over_snow = from + Vec3::Y * 0.2;
        for block in [Block::SnowyGrass2, Block::Torch] {
            sim.world.set(cell + IVec3::X * 3, block);
            if block == Block::Torch {
                sim.world.bury(cell + IVec3::X * 3, 2);
            }
            assert!(sim.world.snow_at(cell + IVec3::X * 3).is_some());
            assert_eq!(sim.room_toward(over_snow, Vec3::X, 4.0, 0.1), 4.0, "over {block:?}");
            let into_snow = sim.room_toward(from + Vec3::Y * -0.3, Vec3::X, 4.0, 0.1);
            assert!((into_snow - 2.4).abs() < 1e-3, "{into_snow} to the snow around {block:?}");
        }
        // It isn't straight ahead, but too close to get by.
        sim.world.set(cell + IVec3::X * 3, Block::Air);
        sim.world.set(cell + IVec3::new(2, 1, 0), Block::Planks);
        let from = from + Vec3::Y * 0.3;
        assert_eq!(sim.room_toward(from, Vec3::X, 4.0, 0.1), 4.0);
        assert!(sim.room_toward(from, Vec3::X, 4.0, 0.3) < 1.5);
    }

    #[test]
    fn whoever_arrives_waits_until_their_chunk_is_loaded_like_any_other() {
        let mut sim = Sim::unvisited(made::land(1), 2);
        sim.world.waits = true;
        sim.arrive();
        let (from, here) = (sim.entities.me.player.pos, ChunkPos::containing(sim.entities.me.player.pos));
        assert!(!sim.is_up() && sim.world.chunks.count() == 0);
        for _ in 0..100 {
            assert_eq!(sim.entities.me.player.pos, from);
            sim.tick(&Input::default());
            sim.touch_down();
            if sim.is_up() {
                break;
            }
        }
        assert!(sim.is_up() && sim.world.is_snowed_if_ever(here));
    }

    fn friend<T>(sim: &mut Sim, what: impl FnOnce(&mut Sim) -> T) -> T {
        sim.as_player(FRIEND, what).expect("they're here")
    }

    #[test]
    fn players_can_hit_shoot_and_kill_each_other() {
        let mut sim = two(2.0);
        sim.entities.me.character.name = "Max".into();
        let health = |sim: &mut Sim| friend(sim, |sim| sim.entities.me.player.health);
        let at = friend(&mut sim, |sim| sim.entities.me.player.pos) + Vec3::Y;
        sim.entities.me.player.look_at(at);
        let dig = Input { dig: true, ..Input::default() };
        sim.tick(&dig);
        let hit = health(&mut sim);
        assert!(hit < 100.0 && friend(&mut sim, |sim| sim.entities.me.player.velocity.x > 0.0), "{hit}");
        for (item, throws) in [(Item::Arrow, false), (Item::Spear, true)] {
            let before = health(&mut sim);
            sim.entities.me.inventory.add(item, 1);
            let at = friend(&mut sim, |sim| sim.entities.me.player.pos) + Vec3::Y;
            sim.entities.me.player.look_at(at);
            if throws {
                sim.throw_spear(item, 0)
            } else {
                sim.shoot(1.0, 0)
            }
            ticks(&mut sim, 30);
            assert!(health(&mut sim) < before - 10.0, "{item:?}");
        }
        assert_eq!(sim.entities.me.player.health, 100.0, "neither hit who let it go");
        friend(&mut sim, |sim| sim.entities.me.player.health = 1.0);
        let Some(who) = sim.victim_in_reach() else { panic!("they're still close") };
        sim.strike(who);
        ticks(&mut sim, 1);
        assert_eq!(friend(&mut sim, |sim| sim.died_of()).as_deref(), Some("Max killed you."));
        let loaded = made::load(&sim.save(), 1).expect("it was just saved");
        let dead =
            loaded.away.iter().chain(loaded.entities.me.others()).find(|p| p.id == FRIEND).expect("they were there");
        assert_eq!(dead.killer.as_deref(), Some("Max"));
        assert_eq!(sim.victim_in_reach(), None, "nothing is left of the dead");
    }

    /// The friend sleeps, in a bed with this head and foot, away from where they got in.
    fn friend_in_bed() -> (Sim, [IVec3; 2]) {
        let mut sim = two(3.0);
        let foot = sim.entities.me.player.pos.floor().as_ivec3() - IVec3::X * 2;
        let head = foot + IVec3::Z;
        for (p, is_head) in [(foot, false), (head, true)] {
            sim.world.set(p, Block::of_bed(is_head, IVec3::Z));
            (1..5).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
        }
        sim.time = 0.95 * DAY;
        friend(&mut sim, |sim| sim.go_to_sleep(head));
        assert!(friend(&mut sim, |sim| sim.entities.me.sleep.is_some()));
        (sim, [head, foot])
    }

    #[test]
    fn who_sleeps_is_hit_in_their_bed_and_not_where_they_got_in() {
        let (mut sim, bed) = friend_in_bed();
        let stood = friend(&mut sim, |sim| sim.entities.me.player.pos);
        sim.entities.me.player.look_at(stood + Vec3::Y);
        assert_eq!(sim.victim_in_reach(), None);
        for p in bed {
            sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.4, 0.5));
            assert_eq!(sim.victim_in_reach(), Some(crate::senses::Who::Player(FRIEND)), "{p}");
        }
        let shown: Vec<_> = sim.hitboxes(1.0).into_iter().map(|h| h.at).collect();
        let at = |p: IVec3| Point::from(p.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        assert!(bed.iter().all(|&p| shown.iter().any(|h| h.distance(at(p)) < 0.01)), "{shown:?}");
    }

    #[test]
    fn what_falls_on_a_bed_hurts_who_is_in_it_once() {
        let lost = |half: usize, beside: IVec3, up: i32| {
            let (mut sim, bed) = friend_in_bed();
            let over = bed[half] + beside + IVec3::Y * (1 + up);
            (0..4).for_each(|y| sim.world.set(bed[half] + beside + IVec3::Y * (y + 1), Block::Air));
            if beside != IVec3::ZERO {
                sim.world.set(bed[half] + beside, Block::Air);
            }
            let before = friend(&mut sim, |sim| sim.entities.me.player.health);
            sim.drop_block(Block::Stone, over);
            let mut hits = 0;
            let mut last = before;
            for _ in 0..90 {
                sim.tick_falling_blocks();
                let health = friend(&mut sim, |sim| sim.entities.me.player.health);
                hits += u32::from(health < last);
                last = health;
            }
            assert!(sim.entities.falling_blocks.is_empty());
            hits
        };
        for half in [0, 1] {
            assert_eq!([1, 2, 3].map(|up| lost(half, IVec3::ZERO, up)), [1; 3], "{half}");
            assert_eq!(lost(half, IVec3::X, 2), 0, "beside {half}");
        }
    }

    #[test]
    fn an_arrow_can_come_down_on_who_shot_it() {
        let mut sim = two(5.0);
        sim.entities.me.inventory.add(Item::Arrow, 1);
        sim.entities.me.player.pitch = std::f32::consts::FRAC_PI_2;
        sim.shoot(0.0, 0);
        ticks(&mut sim, 30);
        assert_eq!(sim.entities.me.player.health, 100.0);
        ticks(&mut sim, 60 * 8);
        assert!(sim.entities.me.player.health < 100.0);
        assert_eq!(sim.entities.me.hurt_by, Death::OwnWeapon);
    }

    #[test]
    fn everyone_has_their_own_things() {
        let mut sim = two(3.0);
        sim.entities.me.inventory.add(Item::Stick, 3);
        friend(&mut sim, |sim| {
            sim.entities.me.inventory.add(Item::Berries(crate::Berry::Blueberry), 2);
            (sim.entities.me.vitals.food, sim.entities.me.vitals.warmth) = (30.0, 20.0);
        });
        ticks(&mut sim, 120);
        assert!(
            sim.entities.me.inventory.count(Item::Stick) == 3
                && sim.entities.me.inventory.count(Item::Berries(crate::Berry::Blueberry)) == 0
        );
        assert!(sim.entities.me.vitals.food > 90.0 && sim.entities.me.id == UNNAMED);
        let theirs = friend(&mut sim, |sim| {
            (
                sim.entities.me.inventory.count(Item::Berries(crate::Berry::Blueberry)),
                sim.entities.me.vitals.food,
                sim.entities.me.id,
            )
        });
        assert!(theirs.0 == 2 && theirs.1 < 31.0 && theirs.2 == FRIEND);
    }

    #[test]
    fn one_dies_and_the_others_go_on() {
        let mut sim = two(3.0);
        friend(&mut sim, |sim| sim.turn().damage_player(1000.0, Hazard::Fall));
        ticks(&mut sim, 30);
        assert_eq!(friend(&mut sim, |sim| sim.entities.me.death), Some(Hazard::Fall.into()));
        assert!(sim.entities.me.death.is_none() && sim.those_up().count() == 1);
        let time = sim.time;
        ticks(&mut sim, 30);
        assert!(sim.time > time);
        friend(&mut sim, Sim::respawn);
        ticks(&mut sim, 5);
        assert_eq!(sim.those_up().count(), 2);
    }

    #[test]
    fn what_the_dead_had_is_there_for_others_at_once() {
        let mut sim = two(6.0);
        let at = friend(&mut sim, |sim| {
            sim.entities.me.inventory.add(Item::Stick, 3);
            sim.turn().damage_player(1000.0, Hazard::Fall);
            sim.live(false);
            assert!(sim.entities.me.death.is_some() && sim.entities.me.inventory.count(Item::Stick) == 0);
            sim.entities.me.player.pos
        });
        let sticks = |sim: &Sim| -> u32 {
            sim.entities
                .drops
                .iter()
                .filter(|d| d.item == Item::Stick && d.pos.distance(at) < 2.0)
                .map(|d| d.batch.count)
                .sum()
        };
        assert_eq!(sticks(&sim), 3);
        sim.entities.me.player.pos = at;
        ticks(&mut sim, 60);
        assert_eq!((sim.entities.me.inventory.count(Item::Stick), sticks(&sim)), (3, 0));
        // In older saves, the dead still have their things.
        friend(&mut sim, |sim| {
            assert!(sim.entities.me.death.is_some());
            sim.entities.me.inventory.add(Item::Stick, 2);
            sim.respawn();
            assert_eq!(sim.entities.me.inventory.count(Item::Stick), 0);
        });
        assert_eq!(sticks(&sim), 2);
    }

    #[test]
    fn time_only_goes_by_faster_once_everyone_sleeps() {
        let mut sim = two(6.0);
        while !sim.is_night() {
            sim.time += DAY / 24.0;
        }
        let go_to_bed = |sim: &mut Sim| {
            let foot = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Z * 2;
            sim.world.set(foot, Block::Bed);
            sim.world.set(foot - IVec3::Z, Block::BedHead);
            sim.go_to_sleep(foot);
            assert!(sim.entities.me.sleep.is_some());
        };
        assert_eq!(sim.in_bed(), (0, 2));
        go_to_bed(&mut sim);
        assert_eq!(sim.in_bed(), (1, 2));
        assert!(!sim.all_sleep());
        friend(&mut sim, go_to_bed);
        assert!(sim.all_sleep());
        ticks(&mut sim, 10);
        assert!(sim.all_sleep(), "they sleep on");
        // Whoever is dead isn't waited for.
        friend(&mut sim, |sim| (sim.entities.me.sleep, sim.entities.me.death) = (None, Some(Hazard::Cold.into())));
        assert_eq!(sim.in_bed(), (1, 1));
        assert!(sim.all_sleep());
    }

    #[test]
    fn a_bed_that_is_destroyed_is_nobodys() {
        let mut sim = two(6.0);
        let (bed, other) = (IVec3::new(4, 70, 9), IVec3::new(8, 70, 9));
        [bed, other].into_iter().for_each(|p| sim.world.set(p, Block::BedHead));
        // Two share one, and one of them isn't here.
        sim.entities.me.bed = Some(bed);
        friend(&mut sim, |sim| sim.entities.me.bed = Some(other));
        let mut left = Person::new(PlayerId(77), sim.entities.me.player.pos);
        left.bed = Some(bed);
        sim.away.push(left);
        ticks(&mut sim, 1);
        assert_eq!((sim.entities.me.bed, sim.away[0].bed), (Some(bed), Some(bed)));
        sim.world.set(bed, Block::Air);
        ticks(&mut sim, 1);
        assert_eq!((sim.entities.me.bed, sim.away[0].bed), (None, None));
        assert_eq!(friend(&mut sim, |sim| sim.entities.me.bed), Some(other));
    }

    #[test]
    fn wolves_go_for_whoever_is_closest() {
        let mut sim = two(16.0);
        let at = friend(&mut sim, |sim| sim.entities.me.player.pos);
        let mut wolf = Animal::at(Kind::Wolf, at + Vec3::X * 8.0);
        wolf.food = 0.2;
        sim.entities.animals.push(wolf);
        let mut seconds = 0;
        while friend(&mut sim, |sim| sim.entities.me.player.health) > 99.0 {
            ticks(&mut sim, 60);
            seconds += 1;
            assert!(seconds < 20, "it never bit them");
        }
        assert!(sim.entities.me.player.health > 99.0);
        // Once they're dead, it's the other's turn.
        friend(&mut sim, |sim| sim.turn().damage_player(1000.0, Hazard::Cold));
        ticks(&mut sim, 1200);
        assert!(sim.entities.me.player.health < 99.0);
    }

    #[test]
    fn friends_are_saved_and_come_back() {
        let mut sim = two(4.0);
        let bed = IVec3::new(4, 70, 9);
        sim.world.set(bed, Block::BedHead);
        friend(&mut sim, |sim| {
            sim.entities.me.inventory.add(Item::Berries(crate::Berry::Blueberry), 2);
            (sim.entities.me.vitals.food, sim.entities.me.bed, sim.entities.me.winters) = (30.0, Some(bed), 2);
        });
        let at = friend(&mut sim, |sim| sim.entities.me.player.pos);
        // Both while they're here, and after they left.
        for parts in [false, true] {
            if parts {
                sim.part(FRIEND);
                assert!(sim.is_alone());
            }
            let mut loaded = Sim::load_on(&sim.save(), 2, Some(made::land(1))).unwrap();
            assert!(loaded.is_alone());
            loaded.join(FRIEND);
            let same = friend(&mut loaded, |sim| {
                let near = sim.entities.me.player.pos.distance(at) < 0.1;
                near && sim.entities.me.inventory.count(Item::Berries(crate::Berry::Blueberry)) == 2
                    && sim.entities.me.vitals.food < 31.0
                    && sim.entities.me.bed == Some(bed)
            });
            assert!(same && loaded.others().count() == 1 && loaded.away.is_empty());
        }
    }

    #[test]
    fn everyone_who_ever_played_is_somewhere() {
        const ME: PlayerId = PlayerId(7);
        let mut sim = made::sim(1, 1);
        sim.part(UNNAMED);
        assert_eq!(sim.whereabouts_of_all(), []);
        sim.join(ME);
        sim.entities.me.character.name = "Zoë".into();
        sim.join(FRIEND);
        let at = |sim: &Sim, id| {
            let all = sim.whereabouts_of_all();
            assert_eq!(all.len(), 2);
            let one = all.into_iter().find(|p| p.id == id).unwrap();
            (one.name, one.at, one.is_here)
        };
        let place = friend(&mut sim, |sim| {
            sim.entities.me.player.pos.x += 3.0;
            sim.entities.me.player.pos.raw().to_array()
        });
        let mine = sim.entities.me.player.pos.raw().to_array();
        assert_eq!(at(&sim, ME), ("Zoë".into(), mine, true));
        assert_eq!(at(&sim, FRIEND), ("Someone".into(), place, true));
        sim.part(FRIEND);
        assert_eq!(at(&sim, FRIEND), ("Someone".into(), place, false));
        assert!(at(&sim, ME).2);
        // The last to leave is still the one whose turn it is.
        sim.part(ME);
        assert_eq!(at(&sim, ME), ("Zoë".into(), mine, false));
    }

    #[test]
    fn ids_are_read_as_theyre_shown() {
        for id in [PlayerId(0x1f), PlayerId(u128::from(u64::MAX) + 1), PlayerId(u128::MAX)] {
            assert_eq!(id.to_string().parse(), Ok(id));
        }
        assert!(["", "1f", "+000000000000001", &"f".repeat(31)].iter().all(|s| s.parse::<PlayerId>().is_err()));
    }

    #[test]
    fn whoever_had_a_number_finds_their_things_by_their_id() {
        let ids = [1, 2].map(|n| crate::Key::from_secret([n; 32]).id());
        let sticks = |sim: &mut Sim, id| sim.as_player(id, |sim| sim.entities.me.inventory.count(Item::Stick)).unwrap();
        let mut sim = made::sim(1, 2);
        sim.start_as(PlayerId(7));
        sim.entities.me.inventory.add(Item::Stick, 3);
        sim.entities.boats.push(crate::Boat::at(sim.entities.me.player.pos, 0.0));
        sim.entities.boats[0].rowers = vec![(PlayerId(7), (0, 0))];
        sim.join(FRIEND);
        friend(&mut sim, |sim| sim.entities.me.inventory.add(Item::Stick, 5));
        sim.part(FRIEND);
        let i = sim.add_tame(crate::animals::Kind::Deer, sim.entities.me.player.pos, false);
        sim.entities.animals[i].life.owner = Some(FRIEND);
        for (id, was) in [(ids[0], PlayerId(7)), (ids[1], FRIEND)] {
            sim.claim(Me { id, was });
        }
        assert_eq!(sim.entities.animals[i].life.owner, Some(ids[1]));
        sim.join(ids[1]);
        assert_eq!(ids.map(|id| sticks(&mut sim, id)), [3, 5]);
        assert_eq!(sim.entities.boats[0].rowers, [(ids[0], (0, 0))]);
        // Nobody else gets them by that number, nor by an ID, nor by none.
        let thief = crate::Key::from_secret([3; 32]).id();
        [PlayerId(7), FRIEND, ids[0], ids[1], UNNAMED].into_iter().for_each(|was| sim.claim(Me { id: thief, was }));
        assert!(sim.known().count() == 2 && sim.known().all(|(id, ..)| ids.contains(&id)));
    }

    #[test]
    fn anyone_can_go_and_come_back() {
        const ME: PlayerId = PlayerId(7);
        let sticks = |sim: &mut Sim, id| sim.as_player(id, |sim| sim.entities.me.inventory.count(Item::Stick)).unwrap();
        let mut sim = made::sim(1, 2);
        sim.animals.spawning = false;
        // Whoever was in it before anyone joined isn't kept.
        sim.entities.me.inventory.add(Item::Stick, 9);
        sim.start_as(ME);
        assert!(sim.entities.me.id == ME && sim.is_alone() && sim.away.is_empty() && sticks(&mut sim, ME) == 0);
        sim.join(FRIEND);
        sim.entities.me.inventory.add(Item::Stick, 3);
        friend(&mut sim, |sim| sim.entities.me.inventory.add(Item::Stick, 5));
        ticks(&mut sim, 60);
        let at = sim.entities.me.player.pos;

        // The first goes, and the world goes on.
        sim.part(ME);
        assert!(sim.is_alone() && sim.entities.me.id == FRIEND && sticks(&mut sim, FRIEND) == 5);
        let time = sim.time;
        ticks(&mut sim, 60);
        assert!(sim.time > time);
        sim.join(ME);
        assert!(
            sticks(&mut sim, ME) == 3
                && sim.as_player(ME, |sim| sim.entities.me.player.pos).unwrap().distance(at) < 0.1
        );

        // All of them go, and any of them can be the first to come back, also once it was loaded.
        sim.part(FRIEND);
        sim.part(ME);
        assert!(sim.is_empty);
        for (id, count) in [(FRIEND, 5), (ME, 3), (ME, 3)] {
            let mut loaded = Sim::load_on(&sim.save(), 2, Some(made::land(1))).unwrap();
            loaded.start_as(id);
            assert!(loaded.is_alone() && loaded.away.len() == 1 && sticks(&mut loaded, id) == count);
            loaded.join(PlayerId(8));
            assert_eq!(sticks(&mut loaded, PlayerId(8)), 0);
        }
        sim.join(FRIEND);
        sim.join(ME);
        assert!(sim.everyone().count() == 2 && sim.away.is_empty());
        assert_eq!((sticks(&mut sim, FRIEND), sticks(&mut sim, ME)), (5, 3));
    }

    #[test]
    fn on_a_server_time_goes_on_for_the_dead() {
        for goes_on in [false, true] {
            let mut sim = two(3.0);
            sim.part(FRIEND);
            sim.goes_on = goes_on;
            sim.turn().damage_player(1000.0, Hazard::Fall);
            ticks(&mut sim, 5);
            let time = sim.time;
            ticks(&mut sim, 5);
            assert_eq!(sim.time > time, goes_on);
        }
    }

    #[test]
    fn whoever_leaves_is_no_longer_in_the_boat() {
        let mut sim = two(3.0);
        let mut boat = crate::Boat::at(sim.entities.me.player.pos, 0.0);
        boat.sections = vec![crate::boats::Section { width: 1, ..Default::default() }; 2];
        boat.rowers = vec![(UNNAMED, (0, 0)), (FRIEND, (1, 0))];
        sim.entities.boats.push(boat);
        sim.part(FRIEND);
        assert_eq!(sim.entities.boats[0].rowers, [(UNNAMED, (0, 0))]);
    }

    #[test]
    fn it_stays_the_turn_of_the_same_player_as_others_go() {
        let ids = |ids: &[u128]| ids.iter().map(|&id| Person::new(PlayerId(id), Vec3::ZERO)).collect::<Vec<_>>();
        // Who goes, and whose turn it is then, of three where it was the second's.
        for (goes, then) in [(1, 2), (2, 3), (3, 2)] {
            let mut players = Players { all: ids(&[1, 2, 3]), turn: 1 };
            assert_eq!(players.remove(PlayerId(goes)).map(|p| p.id.0), Some(goes));
            assert_eq!((players.id.0, players.all().count()), (then, 2), "{goes} goes");
        }
        let mut last = Players::only(Person::new(FRIEND, Vec3::ZERO));
        assert!(last.remove(FRIEND).is_none() && last.id == FRIEND, "there's always someone");
    }

    #[test]
    fn whoever_comes_back_is_in_none_of_the_rooms_of_before() {
        let mut sim = two(3.0);
        friend(&mut sim, |sim| sim.entities.me.here = crate::heat::Here::in_room(7));
        sim.part(FRIEND);
        sim.join(FRIEND);
        assert!(friend(&mut sim, |sim| sim.room().is_none()));
        ticks(&mut sim, 2);
    }

    #[test]
    fn only_bodies_are_in_the_way() {
        let mut sim = two(6.0);
        let cell = |sim: &mut Sim| friend(sim, |sim| sim.entities.me.player.pos.floor().as_ivec3());
        let body = cell(&mut sim);
        friend(&mut sim, |sim| {
            sim.entities.me.player.spectate();
            sim.entities.me.player.pos += Vec3::new(0.0, 10.0, 0.0);
        });
        let eye = cell(&mut sim);
        assert!(!sim.entities.me.someone_overlaps(eye) && sim.entities.me.someone_overlaps(body));
        assert!(!sim.is_occupied(eye, Block::Planks) && sim.is_occupied(body, Block::Planks));
        friend(&mut sim, |sim| {
            sim.entities.me.player.spectate();
            sim.turn().damage_player(1000.0, Hazard::Fall);
        });
        ticks(&mut sim, 1);
        assert!(!sim.entities.me.someone_overlaps(body));
    }

    #[test]
    fn the_dead_leave_what_they_sat_in_and_pulled() {
        let mut sim = two(3.0);
        let at = friend(&mut sim, |sim| sim.entities.me.player.pos);
        let car = |kind| crate::Sled { kind, ..crate::Sled::at(at, 0.0) };
        sim.entities.sleds = vec![car(crate::sleds::SledKind::EngineCar), car(crate::sleds::SledKind::Sled)].into();
        (sim.entities.sleds[0].rider, sim.entities.sleds[1].ropes) = (Some(FRIEND), vec![Puller::Player(FRIEND)]);
        friend(&mut sim, |sim| {
            (sim.entities.me.player.seated, sim.entities.me.player.aboard) = (true, true);
            sim.turn().damage_player(1000.0, Hazard::Fall);
            sim.live(false);
            assert!(
                sim.entities.me.death.is_some() && !sim.entities.me.player.seated && !sim.entities.me.player.aboard
            );
        });
        assert!(sim.entities.sleds[0].rider.is_none() && sim.entities.sleds[1].ropes.is_empty());
    }

    #[test]
    fn trees_grow_around_bodies_and_boats() {
        let mut sim = two(6.0);
        let body = friend(&mut sim, |sim| {
            let body = sim.entities.me.player.pos;
            sim.entities.me.player.spectate();
            sim.entities.me.player.pos += Vec3::Y * 30.0;
            body
        });
        let boat = sim.entities.me.player.pos + Vec3::Z * 9.0;
        sim.entities.boats.push(crate::Boat { sections: vec![Default::default(); 2], ..crate::Boat::at(boat, 0.0) });
        sim.tick_trees();
        let near = |p: Point| sim.world.bodies.iter().any(|b| b.distance(p) < 1.5);
        assert!(near(body) && near(boat) && !near(body + Vec3::Y * 30.0));
    }
}
