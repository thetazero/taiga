//! How animals on loaded land live on, in long steps: they use up food, eat what isn't really there, breed, and grow old.
//! All others are only numbers: see `populations`. What's told about land that isn't loaded is only where beavers' lodges
//! are, and ice dragons.

use crate::animals::{Animal, Kind, Random};
use crate::beavers;
use crate::chunk::SIZE;
use crate::climate::{Season, WINTER, YEAR, day_of_year, latitude, season};
use crate::dragons::is_lair;
use crate::hash::{HashMap, HashSet};
use crate::lodges::{Lodges, Search};
use crate::nests::{Egg, Nest};
use crate::noise::smoothstep;
use crate::places::same;
use crate::players::Crowd;
use crate::species::{Food, Site};
use crate::tally::{Tally, Why};
use crate::torus::wrap_cell;
use crate::young::Life;
use crate::{DAY, Flat, Land, climate, heading};
use glam::{IVec3, Vec2, Vec3Swizzles};
use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;
use std::thread::JoinHandle;

/// Seconds between steps.
pub(crate) const STEP: f64 = DAY / 32.0;
/// How many days that is.
pub(crate) const DAYS: f32 = (STEP / DAY) as f32;
/// What's on land that nobody was near yet is found in square areas this wide, in blocks.
pub(crate) const AREA: f32 = 64.0;
/// How far around players that is, in areas.
const KNOWN: i32 = 7;

/// How much of what they'd need otherwise fish use up in winter, when they're sluggish.
const SLUGGISH: f32 = 0.5;
/// An animal finds half as much as it could when only this much of a food is left.
const SCARCE: f32 = 0.15;
/// How many times what it needs an animal eats, at most.
const FEAST: f32 = 3.0;
/// Predators with less food in them than this hunt, but for bears.
pub(crate) const PECKISH: f32 = 0.85;
/// Wolves with less than this also go for the player, and roam to where one is from this far away, in blocks.
pub(crate) const HUNGRY: f32 = 0.75;
const ROAMS_TO_PLAYER: f32 = 400.0;
/// How many wolves at most come for a player, and how many bears.
const PACK: usize = 5;
/// How much of its health a fed animal heals in a day.
pub(crate) const HEALS: f32 = 0.5;

/// A bear hunts when it's this much less fat than it usually is.
const CRAVES: f32 = 0.1;
/// How fat bears usually are on a day of the year. That's their food: it lasts them through winter.
const BEAR_FAT: [(f32, f32); 5] = [(0.0, 0.75), (5.0, 0.97), (9.0, 0.97), (19.33, 0.42), (24.0, 0.75)];
/// How far off a bear knows a cave to hibernate in, in blocks.
pub(crate) const KNOWS_CAVE: f32 = 100.0;

/// How well fed others usually are, and how much more or less some of them are.
const USUALLY_FED: f32 = 0.8;
const MORE_OR_LESS: f32 = 0.2;
/// The same of those that hibernate, or soon will: thinner ones wouldn't.
const SLEEPERS_DIFFER: f32 = 0.1;
/// Animals that hibernate do if they're fat enough as winter starts, which takes this many days; and how many of them do
/// that turn up in winter.
const TURNS_IN: f64 = 1.0;
const USUALLY_FAT: f32 = 0.9;
/// How near a grown bird is that a chick without a mother follows, in blocks.
const TAKES_TO: f32 = 16.0;
/// How much of what they'd need otherwise kinds that hibernate use up in autumn, when they live off what they hoarded.
const HOARD: f32 = 0.6;
/// With how little food left they get up early.
const EMPTY: f32 = 0.12;
/// How well fed those are that were just born.
const BORN_WITH: f32 = 0.6;

/// How many lodges there are in an area with the most shore.
const LODGES: f32 = 1.0;
/// How many beavers live in a lodge on land that isn't loaded, where they're only numbers.
const FAMILY: usize = 2;
/// How many times what it needs a beaver eats of what it stored, at most, and how far from the player it fells trees
/// without being seen, in blocks.
const STORED_FEAST: f32 = 1.1;
pub(crate) const UNSEEN: f32 = 100.0;
/// How likely a beaver without a lodge looks for a place for one in a step.
const LOOKS_FOR_HOME: f32 = 0.125;

/// How fat bears usually are at a time of year. They don't eat more than it takes.
fn usual_fat(time: f64) -> f32 {
    let day = day_of_year(time) as f32;
    let i = BEAR_FAT.iter().rposition(|f| f.0 <= day).unwrap_or(0).min(BEAR_FAT.len() - 2);
    let ((from, a), (to, b)) = (BEAR_FAT[i], BEAR_FAT[i + 1]);
    a + (b - a) * (day - from) / (to - from)
}

/// With how much fat on it an animal stops eating.
pub(crate) fn appetite(kind: Kind, time: f64) -> f32 {
    let full = kind.species().full;
    if kind == Kind::Bear { bear_appetite(time).min(full) } else { full }
}

/// Whether a grown predator that's awake would hunt now.
pub(crate) fn would_hunt(kind: Kind, food: f32, time: f64) -> bool {
    kind.is_out(time) && if kind == Kind::Bear { food < bear_appetite(time) - CRAVES } else { food < PECKISH }
}

/// How fat a bear that's awake wants to be. In winter, that's as fat as it can.
pub(crate) fn bear_appetite(time: f64) -> f32 {
    if season(time) == Season::Winter { 1.0 } else { usual_fat(time) }
}

/// Whether a bear is after the player too, like wolves: it wasn't fat enough to hibernate.
pub(crate) fn bear_is_desperate(food: f32, hibernating: bool, time: f64) -> bool {
    season(time) == Season::Winter && !hibernating && food < HUNGRY
}

/// Share what predators of some kind caught, which is worth this many kcal. The first get theirs first, and what they
/// can't eat is lost: see `Kind::holds`.
pub(crate) fn feast<'a>(hunter: Kind, kcal: f32, eaters: impl Iterator<Item = &'a mut f32>) {
    let mut left = hunter.filled_by_catch(kcal);
    for food in eaters {
        let eats = left.min(hunter.holds() - *food).max(0.0);
        *food += eats;
        left -= eats;
    }
}

/// Where an area is, counted in those from the start. However it's come by, it's the one in the middle of the world: see
/// `torus`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct AreaPos {
    x: i32,
    z: i32,
}

impl AreaPos {
    pub fn new(x: i32, z: i32) -> Self {
        let wrap = |v| wrap_cell(v, AREA as i32);
        Self { x: wrap(x), z: wrap(z) }
    }

    pub fn saved(self) -> (i32, i32) {
        (self.x, self.z)
    }

    fn beside(self, x: i32, z: i32) -> Self {
        Self::new(self.x + x, self.z + z)
    }

    /// The middle of it.
    fn middle(self) -> Flat {
        ((Vec2::new(self.x as f32, self.z as f32) + 0.5) * AREA).into()
    }
}

fn area_of(p: Flat) -> AreaPos {
    AreaPos::new((p.x.raw() / AREA).floor() as i32, (p.z.raw() / AREA).floor() as i32)
}

/// What new land is like.
struct Scouted {
    /// How many lodges there are, about.
    lodges: f32,
}

impl Scouted {
    fn new(land: &Land, pos: AreaPos) -> Self {
        let middle = pos.middle();
        let warm = 1.0 - smoothstep(0.3, 0.7, -latitude(middle.z.raw()));
        let shore = beavers::shore(land, pos.x * AREA as i32, pos.z * AREA as i32, AREA as i32);
        Self { lodges: LODGES * shore * warm }
    }
}

/// A grown one that turns up somewhere, as fed as they usually are at that time of year. Those that hunt in caves live
/// off what they caught at some time: see `Kind::holds`.
pub(crate) fn newcomer(kind: Kind, at: Flat, time: f64, random: &mut Random) -> Animal {
    let winter = kind.hibernates() && season(time) == Season::Winter;
    let hibernating = winter && random.next() < USUALLY_FAT;
    let food = match kind {
        Kind::Bear if hibernating || !winter => usual_fat(time),
        _ if hibernating => kind.species().hibernates.as_ref().map_or(1.0, |h| h.fat),
        _ => USUALLY_FED,
    };
    let mut new = Animal::at(kind, at.with_y(0.0));
    let soon = kind.hibernates() && season(time) == Season::Autumn;
    let differs = if hibernating || soon { SLEEPERS_DIFFER } else { MORE_OR_LESS };
    new.food = (food + random.between(-differs, differs)).clamp(0.1, 1.0);
    if kind.lives_in_caves() && kind.species().hunts.is_some() {
        new.food = random.between(PECKISH, kind.holds());
    }
    (new.hibernating, new.life) = (hibernating, Life::grown(kind, at));
    new
}

/// How many of the birds on land that loads are still eggs: as many as were laid in the time those take to hatch, if there
/// are this many more of them in a day for each there is.
pub(crate) fn unhatched(kind: Kind, grows: f32) -> f32 {
    let lays = kind.nests().is_some_and(|site| site != Site::Lair);
    if lays { grows.max(0.0) * (kind.species().young.hatches / DAY) as f32 } else { 0.0 }
}

/// How easily an animal finds a food of which this much is left, of all there can be: 0 to 1.
fn finds(left: f32) -> f32 {
    left / (left + SCARCE)
}

/// One that was just born, or hatched.
pub(crate) struct Newborn {
    pub kind: Kind,
    /// Where its mother is, or its nest.
    pub pos: Flat,
    pub life: Life,
    /// The one it gets, if it's tame.
    pub bed: Option<IVec3>,
}

impl Newborn {
    pub const FOOD: f32 = BORN_WITH;

    fn new(kind: Kind, pos: Flat, mother: u32, tame: bool) -> Self {
        Self { kind, pos, life: Life { age: 0.0, id: 0, mother, tame, milk: 0.0 }, bed: None }
    }
}

/// A tame young that's there once there's a free bed for it: see `beds`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Expected {
    /// Of the one with this `Life::id`.
    Of(u32),
    /// Out of an egg in the nest that's here.
    In(IVec3),
}

/// Finds a place for the nest of a bird that's here, away from the others there are: see `World::place_for_nest`.
pub(crate) type NestPlace<'a> = dyn Fn(Kind, Flat, &[IVec3], &mut Random) -> Option<IVec3> + 'a;

/// What's around the animals.
pub(crate) struct Around<'a> {
    pub players: &'a Crowd,
    /// The players that those that are hungry roam to.
    pub hunted: &'a Crowd,
    pub is_loaded: &'a dyn Fn(Flat) -> bool,
    /// How much is left somewhere of what a kind eats that isn't really there, 0 to 1.
    pub left: &'a dyn Fn(Flat, Kind) -> f32,
    /// How many more of a kind there'd be in a day somewhere for each there is, if that's known.
    pub grows: &'a dyn Fn(Flat, Kind) -> Option<f32>,
    pub nest_place: &'a NestPlace<'a>,
    /// Whether they get all that they eat here, as nothing walks to it: see `alone`.
    pub alone: bool,
}

pub struct Ecology {
    land: Arc<Land>,
    /// Which of its edits are known: see `Land::edits`.
    edits: u64,
    /// When the last step was.
    pub(crate) time: Option<f64>,
    /// The land that a player was near, whose lodges are known.
    pub(crate) known: BTreeSet<AreaPos>,
    /// Ice dragons that no player is near enough to see: see `dragons::away`. Whether they were all put into the world, and
    /// until when they've flown about.
    pub(crate) dragons: Vec<Animal>,
    pub(crate) has_dragons: bool,
    pub(crate) flew: Option<f64>,
    pub lodges: Lodges,
    /// Those of birds.
    pub nests: Vec<Nest>,
    /// Where some were that fell apart.
    pub(crate) old_nests: Vec<IVec3>,
    /// The next to look for a bed for comes first.
    pub(crate) expected: VecDeque<Expected>,
    /// What land is like that the player came near since the last step, and where they were when that was last looked
    /// at. It's slow, so that's done in the background.
    scouted: HashMap<AreaPos, Scouted>,
    scouted_from: Vec<AreaPos>,
    scout: Option<JoinHandle<Vec<(AreaPos, Scouted)>>>,
    /// Which kinds ate how many kcal where that aren't really there, since this was last taken.
    pub(crate) ate: Vec<(Kind, Flat, f32)>,
    pub tally: Tally,
    /// The last `Life::id` that was given out.
    pub(crate) last_id: u32,
    pub(crate) random: Random,
}

impl Ecology {
    /// What others know an animal by from now on: its `id`.
    pub(crate) fn name(&mut self, life: &mut Life) -> u32 {
        if life.id == 0 {
            self.last_id += 1;
            life.id = self.last_id;
        }
        life.id
    }

    pub fn on(land: Arc<Land>) -> Self {
        let random = Random(land.seed_if_known().wrapping_mul(0x9E37_79B1));
        Self {
            land,
            edits: 0,
            time: None,
            known: BTreeSet::new(),
            dragons: Vec::new(),
            has_dragons: false,
            flew: None,
            lodges: Lodges::default(),
            nests: Vec::new(),
            old_nests: Vec::new(),
            expected: VecDeque::new(),
            scouted: HashMap::default(),
            scouted_from: Vec::new(),
            scout: None,
            ate: Vec::new(),
            tally: Tally::default(),
            last_id: 0,
            random,
        }
    }

    /// Let time pass for all animals that are real. Returns those that were born.
    pub(crate) fn advance(&mut self, all: &mut [Animal], around: &Around, time: f64) -> Vec<Newborn> {
        self.notice_edits();
        self.discover(around.players, time);
        self.settle_beavers(all);
        self.count_residents(all, around);
        let last = self.time.get_or_insert(time);
        if time < *last || time > *last + YEAR {
            *last = time;
        }
        let mut last = *last;
        let mut born = Vec::new();
        while last + STEP <= time {
            last += STEP;
            born.extend(self.step(all, around, last));
        }
        self.time = Some(last);
        born
    }

    /// Find out what the land is like now where it changed.
    fn notice_edits(&mut self) {
        let edits = self.land.edits(&mut self.edits);
        for &pos in &edits {
            self.lodges.notice_edit(&self.land, pos);
        }
        let middle = |v: i32| (v * SIZE + SIZE / 2) as f32;
        let changed: HashSet<_> =
            edits.iter().map(|pos| area_of(Vec2::new(middle(pos.x), middle(pos.z)).into())).collect();
        for pos in changed {
            // It's left for the next step.
            self.scouted.remove(&pos);
        }
    }

    /// Whether `advance` has something to do.
    pub(crate) fn is_due(&self, time: f64) -> bool {
        self.time.is_none_or(|last| time < last || time >= last + STEP)
    }

    /// Areas around one that have no animals yet.
    fn unknown(&self, pos: AreaPos) -> impl Iterator<Item = AreaPos> {
        let within = (-KNOWN..=KNOWN).flat_map(|dx| (-KNOWN..=KNOWN).map(move |dz| (dx, dz)));
        let within =
            within.filter(|(dx, dz)| dx * dx + dz * dz <= KNOWN * KNOWN).map(move |(dx, dz)| pos.beside(dx, dz));
        within.filter(|pos| !self.known.contains(pos))
    }

    /// Do a bit of what's slow, every tick, so that it isn't all in one.
    pub(crate) fn prepare(&mut self, players: &Crowd, time: f64) {
        self.lodges.search(&self.land, time, players);
        // At first, it's all needed at once.
        if self.known.is_empty() {
            return;
        }
        if let Some(scout) = self.scout.take_if(|s| s.is_finished()) {
            self.scouted.extend(scout.join().expect("looking at land doesn't panic"));
        }
        let here = players.0.iter().map(|p| area_of(*p));
        if self.scout.is_none() && !here.clone().eq(self.scouted_from.iter().copied()) {
            self.scouted_from = here.collect();
            let unknown = self.scouted_from.iter().flat_map(|here| self.unknown(*here));
            let new: HashSet<_> = unknown.filter(|pos| !self.scouted.contains_key(pos)).collect();
            if !new.is_empty() {
                let land = self.land.clone();
                let scout = move || new.into_iter().map(|pos| (pos, Scouted::new(&land, pos))).collect();
                self.scout = Some(crate::background::spawn("scout", scout));
            }
        }
    }

    /// Find the lodges on land around the players, if it's new.
    fn discover(&mut self, players: &Crowd, time: f64) {
        let mut scouted = std::mem::take(&mut self.scouted);
        self.scouted_from.clear();
        // Nobody has seen any of it yet.
        let is_first = self.known.is_empty();
        let mut new: Vec<AreaPos> = Vec::new();
        for here in players.0.iter().map(|p| area_of(*p)) {
            // What wasn't scouted yet is far off, and left for the next step.
            let waits = self.known.contains(&here);
            let unknown = self.unknown(here).filter(|pos| !waits || scouted.contains_key(pos));
            let unknown: Vec<_> = unknown.filter(|pos| !new.contains(pos)).collect();
            new.extend(unknown);
        }
        // Spread evenly, so that no land has none by chance.
        let mut owed = self.random.next();
        let mut searches = Vec::new();
        for pos in new {
            let Scouted { lodges } = scouted.remove(&pos).unwrap_or_else(|| Scouted::new(&self.land, pos));
            self.known.insert(pos);
            owed += lodges;
            while owed >= 1.0 {
                owed -= 1.0;
                searches.push(Search::new(self.shore_in(pos), true));
            }
        }
        if is_first {
            self.lodges.search_all(&self.land, time, searches);
        } else {
            self.lodges.searches.extend(searches);
        }
    }

    /// Somewhere in an area, by water if that's found.
    fn shore_in(&mut self, area: AreaPos) -> Flat {
        let mut place =
            || area.middle() + Vec2::new(self.random.between(-0.5, 0.5), self.random.between(-0.5, 0.5)) * AREA;
        let first = place();
        let is_shore = |p: &Flat| beavers::is_shore(&self.land, p.x.floor() as i32, p.z.floor() as i32);
        std::iter::once(first).chain(std::iter::repeat_with(place).take(40)).find(is_shore).unwrap_or(first)
    }

    /// Now and then, a beaver without a lodge looks for a place for one.
    fn settle_beavers(&mut self, all: &[Animal]) {
        for beaver in all.iter().filter(|a| a.kind == Kind::Beaver && !a.is_dead()) {
            let at = beaver.pos.xz();
            let looks = self.lodges.searches.is_empty() && self.lodges.home(at).is_none();
            if looks && self.random.next() < LOOKS_FOR_HOME {
                self.lodges.searches.push_back(Search::new(at, false));
            }
        }
    }

    fn count_residents(&mut self, all: &[Animal], around: &Around) {
        for lodge in &mut self.lodges.all {
            lodge.residents = if (around.is_loaded)(lodge.xz()) { 0 } else { FAMILY };
        }
        for beaver in all.iter().filter(|a| a.kind == Kind::Beaver && !a.is_dead()) {
            if let Some(i) = self.lodges.home(beaver.pos.xz()).filter(|&i| (around.is_loaded)(self.lodges.all[i].xz()))
            {
                self.lodges.all[i].residents += 1;
            }
        }
    }

    fn step(&mut self, all: &mut [Animal], around: &Around, time: f64) -> Vec<Newborn> {
        let mut away = std::mem::take(&mut self.dragons);
        let living = all.iter_mut().filter(|a| !a.is_dead() && a.kind.multiplies());
        let mut living: Vec<_> = living.chain(&mut away).collect();
        for animal in &mut living {
            hibernate(animal, time);
            self.feed(animal, around, time);
            grow(animal);
            if animal.food <= 0.0 || animal.life.is_over(animal.kind) {
                animal.health = 0.0;
            }
        }
        come_for(&mut living, around.hunted, time);
        crate::milk::make(&mut living, DAYS);
        let mut born = self.breed(&mut living, around);
        born.extend(self.hatch(&mut living, around, time));
        away.retain(|a| !a.is_dead());
        self.dragons = away;
        self.count_residents(all, around);
        self.lodges.lack(time);
        self.lodges.rot(time);
        born
    }

    /// Let a step pass for dragons where there are no players. Returns how many hatched.
    pub(crate) fn step_away(&mut self, time: f64) -> usize {
        let nobody = Crowd::default();
        let around = Around {
            players: &nobody,
            hunted: &nobody,
            is_loaded: &|_| false,
            left: &|_, _| 0.0,
            grows: &|_, _| None,
            nest_place: &|_, _, _, _| None,
            alone: false,
        };
        let born = self.step(&mut [], &around, time);
        born.iter().filter(|new| self.bear_away(new)).count()
    }

    /// Let a dragon hatch where no player is, if that's where its mother is.
    pub(crate) fn bear_away(&mut self, new: &Newborn) -> bool {
        let is_mother = |a: &&Animal| a.life.id > 0 && a.life.id == new.life.mother && !a.is_dead();
        let Some(mother) = self.dragons.iter().find(is_mother) else { return false };
        let mut young = Animal::at(new.kind, mother.lair.map_or(mother.pos, |l| l.middle()));
        (young.food, young.health, young.life) = (Newborn::FOOD, new.life.health(new.kind), new.life);
        young.lair = mother.lair;
        self.dragons.push(young);
        true
    }

    /// Let one use up food, and eat what isn't really there. It goes and eats the rest by itself.
    fn feed(&mut self, animal: &mut Animal, around: &Around, time: f64) {
        let (autumn, winter) = (season(time) == Season::Autumn, season(time) == Season::Winter);
        if !around.alone && animal.misses_meals(climate::hour(time)) {
            return heal(animal);
        }
        let (kind, at) = (animal.kind, animal.pos.xz());
        let species = kind.species();
        // It uses up more the colder it is where it is.
        let burns = kind.burns(animal.feels);
        let uses = match &species.hibernates {
            Some(hibernation) if animal.hibernating => hibernation.uses,
            Some(_) if autumn => HOARD,
            _ if kind.swims() && winter => SLUGGISH,
            _ => 1.0,
        } * burns;
        let needs = kind.must_eat() * DAYS;
        // How much it eats, of what it needs.
        let mut gains = 0.0;
        let lodge = if winter && kind.eats(Food::Branches) { self.lodges.home(at) } else { None };
        if let Some(i) = lodge {
            // Under the ice.
            let wanted = needs * burns;
            gains = self.lodges.eat(i, if animal.food < 1.0 { wanted * STORED_FEAST } else { wanted }) / needs;
        } else if !animal.hibernating && !animal.life.tame {
            // Up to what it uses up meanwhile, and what it lacks.
            let room = (appetite(kind, time) - animal.food) / DAYS * species.endures;
            let wanted = (room + uses).clamp(0.0, FEAST);
            if around.alone || species.eats.iter().any(|f| f.is_fake()) {
                gains = wanted * finds((around.left)(at, kind));
                self.ate.push((kind, at, gains * needs));
            }
        }
        animal.food = (animal.food + (gains - uses) * DAYS / species.endures).clamp(0.0, kind.holds());
        animal.grazed = (animal.grazed - needs * burns).max(0.0);
        heal(animal);
    }

    /// Those that are fat enough have young, at any time of year, unless they hibernate. Wild ones have as many as there'd be
    /// more of them if they were only numbers. Tame ones have as many as they can, but only once there's a bed: see `expected`.
    fn breed(&mut self, all: &mut [&mut Animal], around: &Around) -> Vec<Newborn> {
        let mut born = Vec::new();
        // A dragon has no more of them as long as one lives with it.
        let dragons = all.iter().filter(|a| a.kind == Kind::IceDragon);
        let busy: HashSet<u32> = dragons.map(|a| a.life.mother).filter(|&id| id > 0).collect();
        for mother in all.iter_mut() {
            let kind = mother.kind;
            let young = &kind.species().young;
            if !mother.may_have_young() {
                continue;
            }
            // Only where one lives, not where it just stays.
            if kind.nests() == Some(Site::Lair) && !mother.lair.is_some_and(|l| is_lair(&self.land, &l)) {
                continue;
            }
            // Tame ones lay where they are: see `tame`.
            if busy.contains(&mother.life.id) || (mother.life.tame && kind.nests().is_some()) {
                continue;
            }
            let grows = if mother.life.tame { None } else { (around.grows)(mother.pos.xz(), kind) };
            if self.random.next() >= grows.unwrap_or(young.a_day) * DAYS {
                continue;
            }
            let nest = self.nests.iter().position(|n| mother.life.id > 0 && n.mother == mother.life.id);
            if nest.is_some_and(|i| self.nests[i].eggs.len() >= kind.clutch().into()) {
                continue;
            }
            let id = self.name(&mut mother.life);
            if mother.life.tame {
                self.expect(Expected::Of(id));
                continue;
            }
            let pos = mother.pos.xz();
            match kind.nests() {
                None => born.push(Newborn::new(kind, pos, id, false)),
                Some(site) => {
                    // Dragons may be out to hunt.
                    let lair = mother.lair.filter(|_| site == Site::Lair).map_or(pos, |l| l.middle().xz());
                    if !self.lay(kind, id, lair, Egg::of(false), around.nest_place) {
                        continue;
                    }
                    self.tally.note(kind, Why::Laid);
                }
            }
            mother.food -= young.costs;
        }
        born
    }

    fn expect(&mut self, young: Expected) {
        if !self.expected.contains(&young) {
            self.expected.push_back(young);
        }
    }

    /// Let a tame one have the young that it expects, which gets this bed, or an egg hatch that's ready to.
    pub(crate) fn deliver(&mut self, all: &mut [Animal], young: Expected, bed: IVec3) -> Option<Newborn> {
        let new = match young {
            Expected::Of(id) => {
                let mother = all.iter_mut().find(|a| a.life.id == id && a.expects_tame())?;
                mother.food -= mother.kind.species().young.costs;
                Newborn::new(mother.kind, mother.pos.xz(), id, true)
            }
            Expected::In(place) => {
                let nest = self.nests.iter_mut().find(|n| n.place.is_some_and(|p| same(p, place)))?;
                let (kind, pos, mother) = (nest.kind, nest.pos, nest.mother);
                nest.eggs.remove(nest.eggs.iter().position(|egg| egg.tame && egg.hatches(kind))?);
                // The next one needs a bed of its own.
                if nest.eggs.iter().any(|egg| egg.tame && egg.hatches(kind)) {
                    self.expected.push_back(young);
                }
                let is_there = mother > 0 && all.iter().any(|a| a.life.id == mother && !a.is_dead());
                let mother = if is_there { mother } else { self.takes_to(all.iter_mut(), kind, pos) };
                Newborn::new(kind, pos, mother, true)
            }
        };
        Some(Newborn { bed: Some(bed), ..new })
    }

    /// Put an egg in the nest of a bird, or in a new one near here if it has none. Returns whether there's a place for
    /// that.
    fn lay(&mut self, kind: Kind, mother: u32, at: Flat, egg: Egg, nest_place: &NestPlace) -> bool {
        let is_lair = kind.nests() == Some(Site::Lair);
        if let Some(nest) = self.nests.iter_mut().find(|n| n.mother == mother) {
            let has_place = is_lair || nest.place.is_some();
            nest.eggs.extend(has_place.then_some(egg));
            return has_place;
        }
        let nest = if is_lair {
            Nest::new(kind, mother, at)
        } else {
            let others: Vec<_> = self.nests.iter().filter_map(|n| n.place).collect();
            let Some(place) = nest_place(kind, at, &others, &mut self.random) else { return false };
            Nest::at(kind, mother, place)
        };
        self.nests.push(Nest { eggs: vec![egg], ..nest });
        true
    }

    /// A bird on land that loaded is an egg, which was laid some time ago, in the nest of the nearest wild one of its kind
    /// that has room for it. Returns whether there's any. A new nest gets its place later: see
    /// `Sim::settle_nest`.
    pub(crate) fn lay_among(&mut self, all: &mut [Animal], kind: Kind, at: Flat) -> bool {
        let far = |a: &Animal| a.pos.xz().distance(at);
        let has_room = |id: u32| {
            let its = self.nests.iter().find(|n| id > 0 && n.mother == id);
            its.is_none_or(|n| n.eggs.len() < kind.clutch().into())
        };
        let nests = |a: &Animal| a.kind == kind && !a.life.tame && !a.is_young() && !a.is_dead();
        let near = all.iter_mut().filter(|a| nests(a) && far(a) < AREA && has_room(a.life.id));
        let Some(mother) = near.min_by(|a, b| far(a).total_cmp(&far(b))) else { return false };
        let egg = Egg::warmed(kind.species().young.hatches * f64::from(self.random.next()));
        let id = self.name(&mut mother.life);
        match self.nests.iter_mut().find(|n| n.mother == id) {
            Some(nest) => nest.eggs.push(egg),
            None => self.nests.push(Nest { eggs: vec![egg], ..Nest::new(kind, id, mother.pos.xz()) }),
        }
        true
    }

    /// Eggs hatch once they were kept warm for long enough, and those of tame ones once there's a bed too: see `nests`.
    /// On land that isn't loaded, nothing becomes of those that are still there. What's left of empty nests is gone after
    /// winter, if their birds are.
    fn hatch(&mut self, all: &mut [&mut Animal], around: &Around, time: f64) -> Vec<Newborn> {
        let mothers: HashSet<u32> = all.iter().map(|a| a.life.id).filter(|&id| id > 0).collect();
        let (mut born, mut ready) = (Vec::new(), Vec::new());
        // Dragons live on everywhere. Nothing becomes of others before their nest has a place.
        let lives = |n: &Nest| (around.is_loaded)(n.pos) && n.place.is_some() || n.kind == Kind::IceDragon;
        for nest in self.nests.iter_mut().filter(|n| !n.eggs.is_empty() && lives(n)) {
            let (kind, pos) = (nest.kind, nest.pos);
            let warm = match kind.nests() {
                Some(Site::Lair) => mothers.contains(&nest.mother),
                _ => nest.is_warm(time),
            };
            nest.eggs.iter_mut().for_each(|egg| egg.pass(warm, STEP));
            let bad = nest.eggs.extract_if(.., |egg| egg.is_bad()).filter(|egg| !egg.tame).count();
            self.tally.note_some(kind, Why::Spoiled, bad);
            let hatched = nest.eggs.extract_if(.., |egg| !egg.tame && egg.hatches(kind));
            born.extend(hatched.map(|_| (kind, pos, nest.mother)));
            if nest.eggs.iter().any(|egg| egg.hatches(kind)) {
                ready.extend(nest.place);
            }
        }
        ready.into_iter().for_each(|place| self.expect(Expected::In(place)));
        if season(time) == Season::Winter {
            let lasts = |n: &Nest| !n.eggs.is_empty() || mothers.contains(&n.mother);
            let left = self.nests.extract_if(.., |n| !lasts(n));
            self.old_nests.extend(left.filter_map(|n| n.place));
        }
        let hatched = born.into_iter().map(|(kind, pos, mother)| {
            let all = all.iter_mut().map(|a| &mut **a);
            let mother = if mothers.contains(&mother) { mother } else { self.takes_to(all, kind, pos) };
            Newborn::new(kind, pos, mother, false)
        });
        hatched.collect()
    }

    /// Whom one that just hatched without a mother follows: the nearest that's grown, if one is near.
    fn takes_to<'a>(&mut self, all: impl Iterator<Item = &'a mut Animal>, kind: Kind, pos: Flat) -> u32 {
        let far = |a: &Animal| a.pos.xz().distance(pos);
        let near = all.filter(|a| a.kind == kind && !a.is_young() && !a.is_dead() && far(a) < TAKES_TO);
        near.min_by(|a, b| far(a).total_cmp(&far(b))).map_or(0, |bird| self.name(&mut bird.life))
    }

    /// Give a bird that turned up a nest near it that nobody has.
    pub(crate) fn give_nest(&mut self, bird: &mut Animal, all: &[Animal]) {
        let kind = bird.kind;
        if !matches!(kind.nests(), Some(site) if site != Site::Lair) {
            return;
        }
        let at = bird.pos.xz();
        let is_had = |id: u32| all.iter().any(|a| a.life.id == id && !a.is_dead());
        let free = self.nests.iter().position(|n| n.kind == kind && n.pos.distance(at) < AREA && !is_had(n.mother));
        if let Some(i) = free {
            self.nests[i].mother = self.name(&mut bird.life);
        }
    }
}

fn hibernate(animal: &mut Animal, time: f64) {
    let Some(hibernation) = &animal.kind.species().hibernates else { return };
    let winter = season(time) == Season::Winter;
    let starts = winter && time.rem_euclid(YEAR) < WINTER + TURNS_IN * DAY;
    let was = animal.hibernating;
    animal.hibernating = if was { winter && animal.food > EMPTY } else { starts && animal.food >= hibernation.fat };
}

fn grow(animal: &mut Animal) {
    let before = animal.life.health(animal.kind);
    animal.life.age += DAYS;
    animal.health *= animal.life.health(animal.kind) / before;
}

/// Let an animal that's fed heal.
fn heal(animal: &mut Animal) {
    let fed = if animal.kind == Kind::Bear { EMPTY } else { HUNGRY };
    let most = animal.life.health(animal.kind);
    if animal.food > fed {
        animal.health = (animal.health + most * HEALS * DAYS).min(most);
    }
}

/// Whether one roams to players from afar: hungry wolves, and bears that weren't fat enough to hibernate.
pub(crate) fn wants_player(animal: &Animal, time: f64) -> bool {
    let hungry = match animal.kind {
        Kind::Wolf => animal.food < HUNGRY,
        Kind::Bear => bear_is_desperate(animal.food, animal.hibernating, time),
        _ => false,
    };
    hungry && animal.kind.eats(Food::Player) && !animal.is_young() && !animal.is_dead()
}

/// Head those for players that want them, but no more than a pack of wolves, or a bear, for each.
fn come_for(all: &mut [&mut Animal], hunted: &Crowd, time: f64) {
    for player in &hunted.0 {
        let far = |a: &Animal| a.pos.xz().distance(*player);
        for (kind, most) in [(Kind::Wolf, PACK), (Kind::Bear, 1)] {
            let come = all.iter_mut().filter(|a| a.kind == kind && far(a) < ROAMS_TO_PLAYER && wants_player(a, time));
            let mut come: Vec<_> = come.collect();
            come.sort_by(|a, b| far(a).total_cmp(&far(b)));
            for animal in come.into_iter().take(most) {
                animal.heading = heading::yaw((*player - animal.pos.xz()).extend(0.0).xzy());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::{AUTUMN, SPRING};
    use crate::made;
    use crate::nests::HATCHES;

    const SUMMER: f64 = 20.5 * DAY;

    fn one(kind: Kind, food: f32, life: Life) -> Animal {
        let mut animal = Animal::at(kind, Vec2::ZERO.extend(0.0).xzy());
        (animal.food, animal.life, animal.health) = (food, life, life.health(kind));
        animal
    }

    /// Loaded land with enough food, and a place for a nest wherever a bird is.
    fn around(nobody: &Crowd) -> Around<'_> {
        Around {
            players: nobody,
            hunted: nobody,
            is_loaded: &|_| true,
            left: &|_, _| 1.0,
            grows: &|_, _| None,
            nest_place: &has_place,
            alone: false,
        }
    }

    fn has_place(_: Kind, at: Flat, _: &[IVec3], _: &mut Random) -> Option<IVec3> {
        Some(at.with_y(0.0).floor().as_ivec3())
    }

    /// Let steps pass on loaded land, where this much is left of all food. Returns who was born.
    fn pass(e: &mut Ecology, all: &mut [Animal], time: f64, left: f32) -> Vec<Newborn> {
        let nobody = Crowd::default();
        e.step(all, &Around { left: &|_, _| left, ..around(&nobody) }, time)
    }

    #[test]
    fn the_fat_have_young_unless_they_hibernate() {
        let nobody = Crowd::default();
        let wild = || Kind::ALL.into_iter().filter(|k| k.species().young.a_day > 0.0 && *k != Kind::IceDragon);
        for kind in wild() {
            for (food, hibernating, has) in [(0.9, false, true), (0.5, false, false), (0.9, true, false)] {
                let mut e = Ecology::on(made::land(1));
                let mut all = vec![one(kind, food, Life::default())];
                let mut young = Vec::new();
                for _ in 0..5000 {
                    (all[0].food, all[0].life.age, all[0].hibernating) = (food, Life::default().age, hibernating);
                    young.extend(e.breed(&mut all.iter_mut().collect::<Vec<_>>(), &around(&nobody)));
                }
                if kind.nests().is_some() {
                    assert!(young.is_empty(), "they're still eggs");
                    assert_eq!(e.nests.iter().any(|n| !n.eggs.is_empty()), has, "{kind:?} {food} {hibernating}");
                } else {
                    assert_eq!(!young.is_empty(), has, "{kind:?} {food} {hibernating}");
                }
                let id = all[0].life.id;
                assert!(young.iter().all(|new| new.life.is_young() && new.life.mother == id && id > 0));
            }
        }
    }

    #[test]
    fn a_bird_without_a_place_for_a_nest_lays_no_egg() {
        let nobody = Crowd::default();
        let around = Around { grows: &|_, _| Some(1.0 / DAYS), nest_place: &|_, _, _, _| None, ..around(&nobody) };
        for kind in Kind::ALL.into_iter().filter(|k| k.nests().is_some_and(|site| site != Site::Lair)) {
            let mut e = Ecology::on(made::land(1));
            let mut all = [one(kind, 0.9, Life::default())];
            let mut lay = |around: &Around| {
                assert!(e.breed(&mut all.iter_mut().collect::<Vec<_>>(), around).is_empty());
                (e.nests.iter().map(|n| n.eggs.len()).sum::<usize>(), e.tally.count(kind, Why::Laid), all[0].food < 0.9)
            };
            assert_eq!(lay(&around), (0, 0, false), "{kind:?}");
            // She has one as soon as there's a place.
            assert_eq!(lay(&Around { nest_place: &has_place, ..around }), (1, 1, true), "{kind:?}");
        }
    }

    #[test]
    fn wild_ones_have_young_as_fast_as_numbers_grow() {
        let nobody = Crowd::default();
        let born = |grows: f32| {
            let mut e = Ecology::on(made::land(1));
            let mut all = vec![one(Kind::Hare, 0.9, Life::default())];
            let around = Around { grows: &|_, _| Some(grows), ..around(&nobody) };
            let some = (0..5000).map(|_| {
                all[0].food = 0.9;
                e.breed(&mut all.iter_mut().collect::<Vec<_>>(), &around).len()
            });
            some.sum::<usize>() as f32 / (5000.0 * DAYS)
        };
        assert_eq!(born(-0.04), 0.0);
        assert!((0.03..0.12).contains(&born(0.07)));
    }

    #[test]
    fn a_tame_one_has_the_young_that_it_expects_only_once_there_is_a_bed() {
        let nobody = Crowd::default();
        let mut e = Ecology::on(made::land(1));
        let mut all = vec![one(Kind::Deer, 0.9, Life { tame: true, ..Life::default() })];
        for _ in 0..5000 {
            assert!(e.breed(&mut all.iter_mut().collect::<Vec<_>>(), &around(&nobody)).is_empty());
        }
        let id = all[0].life.id;
        assert!(id > 0 && e.expected == [Expected::Of(id)], "{:?}", e.expected);
        assert_eq!(all[0].food, 0.9);
        all[0].bed = Some(IVec3::ZERO);
        let mut deliver = |all: &mut [Animal]| e.deliver(all, Expected::Of(id), IVec3::X);
        let new = deliver(&mut all).unwrap();
        assert_eq!((new.life.mother, new.life.tame, new.bed), (id, true, Some(IVec3::X)));
        assert!((all[0].food - (0.9 - Kind::Deer.species().young.costs)).abs() < 1e-6);
        all[0].food = 0.3;
        assert!(deliver(&mut all).is_none(), "she got thin");
        (all[0].food, all[0].life.tame) = (0.9, false);
        assert!(deliver(&mut all).is_none(), "she's wild again");
    }

    #[test]
    fn eggs_hatch_by_how_warm_they_are_and_not_by_what_became_of_their_mother() {
        // Whom what hatches follows, and whether it's tame, from the egg of a tame one.
        let hatches_from = |tame: bool, mother: Option<u32>, warm: bool, is_loaded: bool| {
            let mut e = Ecology::on(made::land(1));
            e.last_id = 5;
            let mut all: Vec<_> =
                mother.map(|id| one(Kind::Goose, 0.9, Life { id, ..Life::default() })).into_iter().collect();
            let egg = Egg { warmed: HATCHES - STEP, ..Egg::of(tame) };
            let warm_at = if warm { WINTER } else { f64::NEG_INFINITY };
            let nest = Nest::new(Kind::Goose, 1, Vec2::ZERO.into());
            e.nests.push(Nest { eggs: vec![egg, Egg::of(false)], place: Some(IVec3::ZERO), warm_at, ..nest });
            let nobody = Crowd::default();
            let around = Around { is_loaded: &|_| is_loaded, ..around(&nobody) };
            let born = e.hatch(&mut all.iter_mut().collect::<Vec<_>>(), &around, WINTER);
            let mut born = born.into_iter().next();
            if tame {
                assert!(born.is_none(), "it has no bed yet");
                born = e.expected.pop_front().and_then(|young| e.deliver(&mut all, young, IVec3::X));
            }
            assert_eq!(e.nests[0].eggs.len(), if born.is_some() { 1 } else { 2 });
            born.map(|new| (new.life.mother, new.life.tame))
        };
        let hatches = |mother, warm, is_loaded| {
            let [wild, tame] = [false, true].map(|tame| hatches_from(tame, mother, warm, is_loaded));
            assert_eq!(wild, tame.map(|(mother, _)| (mother, false)));
            tame
        };
        assert_eq!(hatches(Some(1), true, true), Some((1, true)));
        assert_eq!(hatches(Some(0), true, true), Some((6, true)), "another took over");
        assert_eq!(hatches(None, true, true), Some((0, true)), "it's in a warm room");
        assert_eq!(hatches(Some(1), false, true), None, "she doesn't sit");
        assert_eq!(hatches(Some(1), true, false), None, "the land isn't loaded");
    }

    #[test]
    fn they_grow_up_and_die_of_old_age() {
        for kind in Kind::ALL.into_iter().filter(|k| k.multiplies()) {
            let mut animal = one(kind, 1.0, Life { age: 0.0, ..Life::default() });
            let mut age = |days: f32| {
                (0..(days / DAYS) as u32).for_each(|_| grow(&mut animal));
                (animal.life, animal.health)
            };
            let year = (YEAR / DAY) as f32;
            assert!(age(0.9 * year).0.is_young());
            let (life, health) = age(0.2 * year);
            assert!(!life.is_young() && !life.is_over(kind));
            assert!((health / life.health(kind) - 1.0).abs() < 0.01, "{health}");
            assert!(!age(2.0 * year).0.is_over(kind));
            assert!(age(kind.species().lives * year).0.is_over(kind));
        }
    }

    #[test]
    fn they_live_on_what_is_not_really_there_as_long_as_there_is_some() {
        let kinds = [Kind::Perch, Kind::Goose];
        for (kind, left, starves) in kinds.into_iter().flat_map(|k| [(k, 1.0, false), (k, 0.0, true)]) {
            let mut e = Ecology::on(made::land(1));
            let mut all = vec![one(kind, 0.7, Life::default())];
            let days = kind.species().endures;
            (0..(days / DAYS) as u32).for_each(|_| drop(pass(&mut e, &mut all, AUTUMN, left)));
            assert_eq!(all[0].is_dead(), starves, "{kind:?} {left}");
        }
    }

    #[test]
    fn wild_and_tame_ones_get_hungry_faster_in_the_cold() {
        let left = |tame: bool, feels: f32| {
            let mut e = Ecology::on(made::land(1));
            let mut all = vec![one(Kind::Deer, 0.6, Life { tame, ..Life::default() })];
            all[0].feels = feels;
            (0..32).for_each(|_| drop(pass(&mut e, &mut all, WINTER, 0.0)));
            all[0].food
        };
        let used = [10.0, -20.0, -35.0].map(|feels| 0.6 - left(false, feels));
        assert!((used[0] * Kind::Deer.species().endures - 1.0).abs() < 0.01, "{used:?}");
        assert!(used[0] < used[1] && (used[2] / used[0] - 1.5).abs() < 0.01, "{used:?}");
        assert_eq!(left(true, -20.0), left(false, -20.0));
    }

    #[test]
    fn chipmunks_and_bears_hibernate_if_they_are_fat() {
        for kind in [Kind::Chipmunk, Kind::Bear] {
            for (food, sleeps) in [(0.95, true), (0.4, false)] {
                let mut animal = one(kind, food, Life::default());
                hibernate(&mut animal, WINTER + 100.0);
                assert_eq!(animal.hibernating, sleeps, "{kind:?} {food}");
                animal.food = 0.3;
                hibernate(&mut animal, SPRING - 100.0);
                assert_eq!(animal.hibernating, sleeps, "it lives on its fat");
                hibernate(&mut animal, SPRING + 100.0);
                assert!(!animal.hibernating);
            }
        }
        let mut deer = one(Kind::Deer, 1.0, Life::default());
        hibernate(&mut deer, WINTER + 100.0);
        assert!(!deer.hibernating);
    }

    #[test]
    fn those_just_fat_enough_to_hibernate_last_a_cold_winter() {
        for kind in [Kind::Chipmunk, Kind::Bear] {
            let hibernation = kind.species().hibernates.as_ref().unwrap();
            let days = ((SPRING - WINTER) / DAY) as f32;
            let uses = hibernation.uses * kind.burns(crate::cold::USUAL_WINTER) * days / kind.species().endures;
            assert!(hibernation.fat - uses > EMPTY, "{kind:?} {uses}");
        }
    }

    #[test]
    fn those_that_turn_up_late_in_autumn_are_fat_enough_to_hibernate() {
        let mut random = Random(1);
        for kind in [Kind::Chipmunk, Kind::Bear] {
            let fat = kind.species().hibernates.as_ref().unwrap().fat;
            let mut turns_up = || newcomer(kind, Vec2::ZERO.into(), WINTER - 0.1 * DAY, &mut random).food;
            assert!((0..200).all(|_| turns_up() >= fat), "{kind:?}");
        }
    }

    #[test]
    fn a_pack_of_hungry_wolves_and_one_thin_bear_roam_to_a_player() {
        let player = Crowd(vec![Vec2::new(200.0, 0.0).into()]);
        let come = |kind: Kind, food: f32, time: f64| {
            let mut all = vec![one(kind, food, Life::default()); 8];
            come_for(&mut all.iter_mut().collect::<Vec<_>>(), &player, time);
            all.iter().filter(|a| a.heading != 0.0).count()
        };
        assert_eq!([come(Kind::Wolf, 0.4, SUMMER), come(Kind::Wolf, 0.9, SUMMER)], [PACK, 0]);
        assert_eq!([come(Kind::Bear, 0.5, WINTER + DAY), come(Kind::Bear, 0.5, SUMMER)], [1, 0]);
        assert_eq!(come(Kind::Deer, 0.4, SUMMER), 0);
    }

    #[test]
    fn birds_that_turn_up_have_the_nests_that_nobody_has() {
        let mut e = Ecology::on(made::land(1));
        e.nests.push(Nest::new(Kind::Jay, 9, Vec2::new(20.0, 0.0).into()));
        let birds = vec![one(Kind::Jay, 0.8, Life::default()); 200];
        e.last_id = 9;
        let mut had: Vec<Animal> = Vec::new();
        for mut bird in birds {
            e.give_nest(&mut bird, &had);
            had.push(bird);
        }
        assert_eq!((e.nests.len(), e.nests[0].mother), (1, had[0].life.id));
    }

    #[test]
    fn as_many_birds_are_eggs_as_were_laid_in_the_time_those_take_to_hatch() {
        assert!((unhatched(Kind::Jay, 0.07) - 0.0875).abs() < 1e-6);
        assert_eq!(unhatched(Kind::Jay, -0.06), 0.0, "they starve");
        assert_eq!(unhatched(Kind::Hare, 0.07), 0.0);
    }

    #[test]
    fn eggs_on_land_that_loads_are_in_nests_of_wild_birds_near_them() {
        let mut e = Ecology::on(made::land(1));
        let here = Flat::from(Vec2::ZERO);
        let grown = Life::default();
        let mut others = vec![
            one(Kind::Jay, 0.8, Life { tame: true, ..grown }),
            one(Kind::Jay, 0.8, Life { age: 1.0, ..grown }),
            one(Kind::Robin, 0.8, grown),
        ];
        assert!(!e.lay_among(&mut others, Kind::Jay, here), "none of them would");
        let mut jay = vec![one(Kind::Jay, 0.8, grown)];
        assert!(!e.lay_among(&mut jay, Kind::Jay, Vec2::new(AREA + 1.0, 0.0).into()), "it's too far off");
        let clutch = usize::from(Kind::Jay.clutch());
        let laid = (0..clutch + 2).filter(|_| e.lay_among(&mut jay, Kind::Jay, here)).count();
        assert_eq!((laid, e.nests.len(), e.nests[0].birds()), (clutch, 1, clutch));
        assert!(jay[0].life.id > 0 && e.nests[0].mother == jay[0].life.id);
        assert!(e.nests[0].eggs.iter().all(|egg| (0.0..HATCHES).contains(&egg.warmed)));
    }

    #[test]
    fn hardly_any_hunter_in_a_cave_that_loads_is_hungry() {
        let mut random = Random(1);
        for kind in [Kind::Salamander, Kind::CaveSpider] {
            let hungry = (0..100).filter(|_| {
                let new = newcomer(kind, Flat::new(0.0, 0.0), 0.0, &mut random);
                would_hunt(kind, new.food, 0.0)
            });
            assert!(hungry.count() < 5, "{kind:?}");
        }
    }
}
