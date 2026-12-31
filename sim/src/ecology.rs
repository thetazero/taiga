//! How animals on loaded land live on, in long steps: they use up food, eat what isn't really there, breed, and grow old.
//! All others are only numbers: see `populations`. What's told about land that isn't loaded is only where beavers' lodges
//! are, and ice dragons.

use crate::animals::{Animal, Kind};
use crate::climate::{Season, WINTER, YEAR, day_of_year, season};
use crate::dragons::is_lair;
use crate::eating::Mouthful;
use crate::hash::HashSet;
use crate::lodges::Lodges;
use crate::nests::{Egg, Nest};
use crate::noise::Random;
use crate::places::same;
use crate::players::{Crowd, PlayerId};
use crate::ranks::Sorts;
use crate::regions::real;
use crate::species::{Food, Site};
use crate::tally::{Tally, Why};
use crate::young::Life;
use crate::{DAY, Flat, Land, climate, heading};
use glam::{IVec3, Vec3Swizzles};
use std::collections::VecDeque;
use std::sync::Arc;

/// Seconds between steps.
pub(crate) const STEP: f64 = DAY / 32.0;
/// How many days that is.
pub(crate) const DAYS: f32 = (STEP / DAY) as f32;
/// How far from a nest a bird may be to lay in it, in blocks.
pub(crate) const AREA: f32 = 64.0;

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
pub(crate) const TURNS_IN: f64 = 1.0;
const USUALLY_FAT: f32 = 0.9;
/// How near a grown bird is that a chick without a mother follows, in blocks.
const TAKES_TO: f32 = 16.0;
/// How much of what they'd need otherwise kinds that hibernate use up in autumn, when they live off what they hoarded.
const HOARD: f32 = 0.6;
/// With how little food left they get up early.
const EMPTY: f32 = 0.12;
/// How many days it takes until a bird that found no place for a nest looks again. That's slow, so they don't all do at once.
pub(crate) const LOOKS_FOR_NEST: f32 = 1.0;

/// How fat bears usually are at a time of year. They don't eat more than it takes.
fn usual_fat(time: f64) -> f32 {
    let day = day_of_year(time) as f32;
    let i = BEAR_FAT.iter().rposition(|f| f.0 <= day).unwrap_or(0).min(BEAR_FAT.len() - 2);
    let ((from, a), (to, b)) = (BEAR_FAT[i], BEAR_FAT[i + 1]);
    a + (b - a) * (day - from) / (to - from)
}

/// With how much fat on it an animal stops eating. The young of bears eat all they can: they grow.
pub(crate) fn appetite(kind: Kind, life: &Life, time: f64) -> f32 {
    let full = kind.species().full;
    if kind == Kind::Bear && !life.is_young() { bear_appetite(time).min(full) } else { full }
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

/// Share what predators of some kind ate of what they caught. The first get theirs first, and what they
/// can't eat is lost: see `Kind::holds`.
pub(crate) fn feast<'a>(hunter: Kind, eaten: Mouthful, eaters: impl Iterator<Item = &'a mut f32>) {
    let mut left = hunter.filled_by_catch(eaten.kcal());
    for food in eaters {
        let eats = left.min(hunter.holds() - *food).max(0.0);
        *food += eats;
        left -= eats;
    }
}

/// How much food those that turn up at a time of year have in them, and how much more or less some have. Those that hunt in
/// caves live off what they caught at some time: see `Kind::holds`.
fn usually_fed(kind: Kind, time: f64, hibernating: bool) -> (f32, f32) {
    if kind.lives_in_caves() && kind.species().hunts.is_some() {
        return ((PECKISH + kind.holds()) / 2.0, (kind.holds() - PECKISH) / 2.0);
    }
    let winter = season(time) == Season::Winter;
    let food = match kind {
        Kind::Bear if hibernating || !winter => usual_fat(time),
        _ if hibernating => kind.species().hibernates.as_ref().map_or(1.0, |h| h.fat),
        _ => USUALLY_FED,
    };
    let soon = kind.hibernates() && season(time) == Season::Autumn;
    (food, if hibernating || soon { SLEEPERS_DIFFER } else { MORE_OR_LESS })
}

/// How many grown ones an animal is once it's only a number: as many as have as many kcal in their bodies and their
/// stomachs as it has, if they're as well fed as those that turn up. So 10 starved deer are 7.
pub(crate) fn makes(animal: &Animal, time: f64) -> f32 {
    let kind = animal.kind;
    kind.kcal_with(&animal.life, animal.food) / usual_kcal(kind, time, animal.hibernating)
}

/// The same for an egg.
pub(crate) fn egg_makes(kind: Kind, time: f64) -> f32 {
    kind.kcal_in_egg() / usual_kcal(kind, time, false)
}

/// How many kcal a grown one has in it that turns up.
fn usual_kcal(kind: Kind, time: f64, hibernating: bool) -> f32 {
    kind.kcal_with(&Life::default(), usually_fed(kind, time, hibernating).0)
}

/// A grown one that turns up somewhere, as fed as they usually are at that time of year.
pub(crate) fn newcomer(kind: Kind, at: Flat, time: f64, random: &mut Random) -> Animal {
    let winter = kind.hibernates() && season(time) == Season::Winter;
    let hibernating = winter && random.next() < USUALLY_FAT;
    let (food, differs) = usually_fed(kind, time, hibernating);
    let mut new = Animal::at(kind, at.with_y(0.0));
    new.food = (food + random.between(-differs, differs)).clamp(0.1, kind.holds());
    (new.hibernating, new.life) = (hibernating, Life::grown(kind, at));
    new
}

/// How many eggs there are for each bird on land that loads: as many as those that are well fed lay in the time those take
/// to hatch, or fewer if there aren't as many more of them in a day as there can be at most.
pub(crate) fn unhatched(kind: Kind, grows: f32) -> f32 {
    let lays = kind.nests().is_some_and(|site| site != Site::Lair);
    let young = &kind.species().young;
    if !lays {
        return 0.0;
    }
    let well = (grows / real::grows_at_most(kind)).clamp(0.0, 1.0);
    well * (young.hatches / DAY) as f32 / young.every
}

/// How easily an animal finds a food of which this much is left, of all there can be: 0 to 1.
pub(crate) fn finds(left: f32) -> f32 {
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
    fn wild(kind: Kind, pos: Flat, mother: u32) -> Self {
        Self { kind, pos, life: Life::born(mother, false, None), bed: None }
    }

    fn tame(kind: Kind, pos: Flat, mother: u32, owner: Option<PlayerId>) -> Self {
        Self { kind, pos, life: Life::born(mother, true, owner), bed: None }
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
    /// The players that those that are hungry roam to.
    pub hunted: &'a Crowd,
    pub is_loaded: &'a dyn Fn(Flat) -> bool,
    /// Has one that wants so many kcal eat what it finds somewhere of what its kind eats that isn't really there.
    pub eat: &'a dyn Fn(Flat, Kind, f32) -> Mouthful,
    pub nest_place: &'a NestPlace<'a>,
}

pub struct Ecology {
    land: Arc<Land>,
    /// Which of its edits are known: see `Land::edits`.
    edits: u64,
    /// When the last step was.
    pub(crate) time: Option<f64>,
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
            dragons: Vec::new(),
            has_dragons: false,
            flew: None,
            lodges: Lodges::default(),
            nests: Vec::new(),
            old_nests: Vec::new(),
            expected: VecDeque::new(),
            tally: Tally::default(),
            last_id: 0,
            random,
        }
    }

    /// Let time pass for all animals that are real. Returns those that were born.
    pub(crate) fn advance(&mut self, all: &mut [Animal], around: &Around, time: f64) -> Vec<Newborn> {
        self.notice_edits();
        self.count_residents(all);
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
    }

    /// Whether `advance` has something to do.
    pub(crate) fn is_due(&self, time: f64) -> bool {
        self.time.is_none_or(|last| time < last || time >= last + STEP)
    }

    fn count_residents(&mut self, all: &[Animal]) {
        self.lodges.all.iter_mut().for_each(|lodge| lodge.residents = 0);
        for beaver in all.iter().filter(|a| a.kind.has_lodge() && !a.is_dead()) {
            if let Some(i) = self.lodges.home(beaver.pos.xz()) {
                self.lodges.all[i].residents += 1;
            }
        }
    }

    fn step(&mut self, all: &mut [Animal], around: &Around, time: f64) -> Vec<Newborn> {
        let mut away = std::mem::take(&mut self.dragons);
        let living = all.iter_mut().filter(|a| !a.is_dead() && a.kind.multiplies());
        let mut living: Vec<_> = living.chain(&mut away).collect();
        living.iter_mut().for_each(|animal| hibernate(animal, time));
        crate::young::nurse(&mut living, time);
        for animal in &mut living {
            self.feed(animal, around, time);
            animal.grow(DAYS, time);
            if animal.food <= 0.0 || animal.life.is_over(animal.kind) {
                animal.health = 0.0;
            }
        }
        come_for(&mut living, around.hunted, time);
        crate::milk::make(&mut living, DAYS);
        crate::wool::grow(&mut living, DAYS);
        let mut born = self.breed(&mut living, around, time);
        born.extend(self.hatch(&mut living, around, time));
        away.retain(|a| !a.is_dead());
        self.dragons = away;
        self.count_residents(all);
        born
    }

    /// Let a step pass for dragons where there are no players. Returns how many hatched.
    pub(crate) fn step_away(&mut self, time: f64) -> usize {
        let nobody = Crowd::default();
        let around = Around {
            hunted: &nobody,
            is_loaded: &|_| false,
            eat: &|_, _, _| Mouthful::NOTHING,
            nest_place: &|_, _, _, _| None,
        };
        let born = self.step(&mut [], &around, time);
        born.iter().filter(|new| self.bear_away(new)).count()
    }

    /// Let a dragon hatch where no player is, if that's where its mother is.
    pub(crate) fn bear_away(&mut self, new: &Newborn) -> bool {
        let is_mother = |a: &&Animal| a.life.id > 0 && a.life.id == new.life.mother && !a.is_dead();
        let Some(mother) = self.dragons.iter().find(is_mother) else { return false };
        let mut young = Animal::at(new.kind, mother.lair.map_or(mother.pos, |l| l.middle()));
        (young.food, young.health, young.life) = (new.kind.born_with(), new.life.health(new.kind), new.life);
        young.lair = mother.lair;
        self.dragons.push(young);
        true
    }

    /// Let one use up food, and eat what isn't really there. It goes and eats the rest by itself.
    fn feed(&mut self, animal: &mut Animal, around: &Around, time: f64) {
        let (autumn, winter) = (season(time) == Season::Autumn, season(time) == Season::Winter);
        if animal.misses_meals(climate::hour(time)) {
            return heal(animal);
        }
        let (kind, at) = (animal.kind, animal.pos.xz());
        let species = kind.species();
        // It uses up more the colder it is where it is, and less while it's small.
        let burns = animal.burns() * animal.life.size(kind).min(1.0);
        let uses = match &species.hibernates {
            Some(hibernation) if animal.hibernating => hibernation.uses,
            Some(_) if autumn => HOARD,
            _ if kind.swims() && winter => SLUGGISH,
            _ => 1.0,
        } * burns;
        let needs = kind.must_eat() * DAYS;
        let mut eaten = Mouthful::NOTHING;
        if !animal.hibernating && !animal.life.tame {
            // Up to what it uses up meanwhile, and what it lacks.
            let room = (appetite(kind, &animal.life, time) - animal.food) / DAYS * species.endures;
            // The young eat what they grow by on top.
            let grows = kind.growing_takes(&animal.life, 1.0) * species.endures;
            let wanted = (room + uses).clamp(0.0, FEAST + grows);
            if species.eats.iter().any(|f| f.is_fake()) {
                eaten = (around.eat)(at, kind, wanted * needs);
            }
        }
        animal.food =
            (animal.food + kind.filled_by(eaten.kcal()) - uses * DAYS / species.endures).clamp(0.0, kind.holds());
        animal.grazed = (animal.grazed - needs * burns).max(0.0);
        heal(animal);
    }

    /// Those that are fat enough have young, and then none for a while, at any time of year, unless they hibernate, or
    /// would be too thin for that when winter starts. Tame ones only do once there's a bed: see `expected`.
    fn breed(&mut self, all: &mut [&mut Animal], around: &Around, time: f64) -> Vec<Newborn> {
        let mut born = Vec::new();
        // A dragon has no more of them as long as one lives with it.
        let dragons = all.iter().filter(|a| a.kind == Kind::IceDragon);
        let busy: HashSet<u32> = dragons.map(|a| a.life.mother).filter(|&id| id > 0).collect();
        for mother in all.iter_mut() {
            let kind = mother.kind;
            if !mother.may_have_young() || mother.food - kind.species().young.costs < kind.keeps(time) {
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
                None => born.push(Newborn::wild(kind, pos, id)),
                Some(site) => {
                    // Dragons may be out to hunt.
                    let lair = mother.lair.filter(|_| site == Site::Lair).map_or(pos, |l| l.middle().xz());
                    if !self.lay(kind, id, lair, Egg::default(), around.nest_place) {
                        mother.life.rested = kind.species().young.every - LOOKS_FOR_NEST;
                        continue;
                    }
                    self.tally.note(kind, Why::Laid);
                }
            }
            mother.had_young();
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
                mother.had_young();
                Newborn::tame(mother.kind, mother.pos.xz(), id, mother.life.owner)
            }
            Expected::In(place) => {
                let nest = self.nests.iter_mut().find(|n| n.place.is_some_and(|p| same(p, place)))?;
                let (kind, pos, mother) = (nest.kind, nest.pos, nest.mother);
                let egg = nest.eggs.remove(nest.eggs.iter().position(|egg| egg.tame && egg.hatches(kind))?);
                // The next one needs a bed of its own.
                if nest.eggs.iter().any(|egg| egg.tame && egg.hatches(kind)) {
                    self.expected.push_back(young);
                }
                let is_there = mother > 0 && all.iter().any(|a| a.life.id == mother && !a.is_dead());
                let mother = if is_there { mother } else { self.takes_to(all.iter_mut(), kind, pos) };
                Newborn::tame(kind, pos, mother, egg.owner)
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

    /// There's an egg on land that loaded, which was laid some time ago, in the nest of the nearest wild one of its kind
    /// that has room for it and enough food in it to pay for one. Returns whether there's any. A new nest gets its place later: see
    /// `Sim::settle_nest`.
    pub(crate) fn lay_among(&mut self, all: &mut [Animal], kind: Kind, at: Flat) -> bool {
        let far = |a: &Animal| a.pos.xz().distance(at);
        let has_room = |id: u32| {
            let its = self.nests.iter().find(|n| id > 0 && n.mother == id);
            its.is_none_or(|n| n.eggs.len() < kind.clutch().into())
        };
        let costs = kind.species().young.costs;
        let nests = |a: &Animal| {
            a.kind == kind && !a.life.tame && !a.is_young() && !a.is_dead() && a.food >= kind.species().young.fat
        };
        let near = all.iter_mut().filter(|a| nests(a) && far(a) < AREA && has_room(a.life.id));
        let Some(mother) = near.min_by(|a, b| far(a).total_cmp(&far(b))) else { return false };
        let egg = Egg::warmed(kind.species().young.hatches * f64::from(self.random.next()));
        mother.food -= costs;
        mother.life.rested = mother.life.rested.min((egg.warmed / DAY) as f32);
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
            Newborn::wild(kind, pos, mother)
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

/// Let an animal that's fed heal.
fn heal(animal: &mut Animal) {
    let fed = if animal.kind == Kind::Bear { EMPTY } else { HUNGRY };
    let most = animal.life.health(animal.kind);
    if animal.food > fed {
        animal.health = (animal.health + most * HEALS * DAYS).min(most);
    }
}

/// Whether one roams to players from afar: hungry wolves that aren't tame, and bears that weren't fat enough to hibernate.
pub(crate) fn wants_player(animal: &Animal, time: f64) -> bool {
    let hungry = match animal.kind {
        Kind::Wolf => animal.food < HUNGRY && !animal.life.tame,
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
            come.sort_by_rank(|a| far(a));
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
    use glam::Vec2;

    const SUMMER: f64 = 20.5 * DAY;

    fn one(kind: Kind, food: f32, life: Life) -> Animal {
        let mut animal = Animal::at(kind, Vec2::ZERO.extend(0.0).xzy());
        (animal.food, animal.life, animal.health) = (food, life, life.health(kind));
        animal
    }

    /// Loaded land with enough food, and a place for a nest wherever a bird is.
    fn around(nobody: &Crowd) -> Around<'_> {
        Around {
            hunted: nobody,
            is_loaded: &|_| true,
            eat: &|_, _, wanted| Mouthful::of(wanted * finds(1.0)),
            nest_place: &has_place,
        }
    }

    fn has_place(_: Kind, at: Flat, _: &[IVec3], _: &mut Random) -> Option<IVec3> {
        Some(at.with_y(0.0).floor().as_ivec3())
    }

    /// Let steps pass on loaded land, where this much is left of all food. Returns who was born.
    fn pass(e: &mut Ecology, all: &mut [Animal], time: f64, left: f32) -> Vec<Newborn> {
        let nobody = Crowd::default();
        e.step(all, &Around { eat: &|_, _, wanted| Mouthful::of(wanted * finds(left)), ..around(&nobody) }, time)
    }

    #[test]
    fn the_fat_have_young_unless_they_hibernate() {
        let nobody = Crowd::default();
        let wild = || Kind::ALL.into_iter().filter(|k| k.species().young.every > 0.0 && *k != Kind::IceDragon);
        for kind in wild() {
            for (food, hibernating, has) in [(0.9, false, true), (0.5, false, false), (0.9, true, false)] {
                let mut e = Ecology::on(made::land(1));
                let mut all = vec![one(kind, food, Life::default())];
                (all[0].life.rested, all[0].hibernating) = (kind.species().young.every, hibernating);
                let mut breed = || e.breed(&mut all.iter_mut().collect::<Vec<_>>(), &around(&nobody), SUMMER);
                let young = breed();
                assert!(breed().is_empty(), "it has to rest");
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
    fn a_bear_that_had_a_hungry_cub_or_could_have_one_in_autumn_hibernates() {
        let mut e = Ecology::on(made::land(1));
        let every = Kind::Bear.species().young.every;
        let mother = one(Kind::Bear, 0.92, Life { id: 1, rested: every, ..Life::default() });
        let mut all = vec![mother, one(Kind::Bear, 0.2, Life { age: 3.0, mother: 1, ..Life::default() })];
        let mut time = WINTER - 0.1 * DAY;
        while time < WINTER + 0.1 * DAY {
            time += STEP;
            assert!(pass(&mut e, &mut all, time, 0.0).is_empty());
        }
        assert!(all[0].hibernating, "{}", all[0].food);
    }

    #[test]
    fn a_cub_that_grows_until_winter_hibernates() {
        let mut e = Ecology::on(made::land(1));
        let mut all = vec![one(Kind::Bear, 0.97, Life { age: 3.0, ..Life::default() })];
        let mut time = WINTER - DAY;
        while time < WINTER + DAY / 2.0 {
            time += STEP;
            pass(&mut e, &mut all, time, 0.0);
        }
        assert!(all[0].hibernating && all[0].life.grew_for() > 3.0, "{}", all[0].food);
    }

    #[test]
    fn a_bird_without_a_place_for_a_nest_lays_no_egg() {
        let nobody = Crowd::default();
        let around = Around { nest_place: &|_, _, _, _| None, ..around(&nobody) };
        for kind in Kind::ALL.into_iter().filter(|k| k.nests().is_some_and(|site| site != Site::Lair)) {
            let mut e = Ecology::on(made::land(1));
            let every = kind.species().young.every;
            let mut all = [one(kind, 0.9, Life { rested: every, ..Life::default() })];
            let mut lay = |around: &Around, days: f32| {
                all[0].life.rested += days;
                assert!(e.breed(&mut all.iter_mut().collect::<Vec<_>>(), around, SUMMER).is_empty());
                (e.nests.iter().map(|n| n.eggs.len()).sum::<usize>(), e.tally.count(kind, Why::Laid), all[0].food < 0.9)
            };
            assert_eq!(lay(&around, 0.0), (0, 0, false), "{kind:?}");
            // She has one when she next looks, if there's a place then.
            let has_one = Around { nest_place: &has_place, ..around };
            assert_eq!(lay(&has_one, LOOKS_FOR_NEST / 2.0), (0, 0, false), "{kind:?}");
            assert_eq!(lay(&has_one, LOOKS_FOR_NEST), (1, 1, true), "{kind:?}");
        }
    }

    #[test]
    fn wild_ones_that_stay_fat_have_young_each_time_they_have_rested() {
        let mut e = Ecology::on(made::land(1));
        let mut all = vec![one(Kind::Hare, 0.9, Life::default())];
        let born = (0..(10.0 / DAYS) as u32).map(|_| {
            all[0].food = 0.9;
            pass(&mut e, &mut all, SUMMER, 1.0).len()
        });
        assert_eq!(born.sum::<usize>(), (10.0 / Kind::Hare.species().young.every) as usize);
    }

    #[test]
    fn a_tame_one_has_the_young_that_it_expects_only_once_there_is_a_bed() {
        let nobody = Crowd::default();
        let every = Kind::Deer.species().young.every;
        let mut e = Ecology::on(made::land(1));
        let owner = Some(PlayerId(4));
        let mut all = vec![one(Kind::Deer, 0.9, Life { tame: true, owner, ..Life::default() })];
        let mut breed =
            |all: &mut [Animal]| e.breed(&mut all.iter_mut().collect::<Vec<_>>(), &around(&nobody), SUMMER).len();
        breed(&mut all);
        assert_eq!(all[0].life.id, 0, "it has to rest");
        all[0].life.rested = every;
        assert_eq!((breed(&mut all), breed(&mut all)), (0, 0));
        let id = all[0].life.id;
        assert!(id > 0 && e.expected == [Expected::Of(id)], "{:?}", e.expected);
        assert_eq!((all[0].food, all[0].life.rested), (0.9, every));
        all[0].bed = Some(IVec3::ZERO);
        let mut deliver = |all: &mut [Animal]| e.deliver(all, Expected::Of(id), IVec3::X);
        let new = deliver(&mut all).unwrap();
        assert_eq!((new.life.mother, new.life.tame, new.bed), (id, true, Some(IVec3::X)));
        assert_eq!(new.life.owner, owner, "it's her owner's too");
        assert!((all[0].food - (0.9 - Kind::Deer.species().young.costs)).abs() < 1e-6);
        all[0].food = 0.9;
        assert!(deliver(&mut all).is_none(), "she has to rest");
        (all[0].food, all[0].life.rested) = (0.3, every);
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
            let egg = Egg { warmed: HATCHES - STEP, tame, owner: tame.then_some(PlayerId(4)), ..Egg::default() };
            let warm_at = if warm { WINTER } else { f64::NEG_INFINITY };
            let nest = Nest::new(Kind::Goose, 1, Vec2::ZERO.into());
            e.nests.push(Nest { eggs: vec![egg, Egg::default()], place: Some(IVec3::ZERO), warm_at, ..nest });
            let nobody = Crowd::default();
            let around = Around { is_loaded: &|_| is_loaded, ..around(&nobody) };
            let born = e.hatch(&mut all.iter_mut().collect::<Vec<_>>(), &around, WINTER);
            let mut born = born.into_iter().next();
            if tame {
                assert!(born.is_none(), "it has no bed yet");
                born = e.expected.pop_front().and_then(|young| e.deliver(&mut all, young, IVec3::X));
            }
            assert_eq!(e.nests[0].eggs.len(), if born.is_some() { 1 } else { 2 });
            assert!(born.iter().all(|new| new.life.owner == egg.owner));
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
                (0..(days / DAYS) as u32).for_each(|_| {
                    animal.food = 1.0;
                    animal.grow(DAYS, 0.0);
                });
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
    fn there_are_as_many_eggs_as_were_laid_in_the_time_those_take_to_hatch() {
        let most = real::grows_at_most(Kind::Jay);
        assert!((unhatched(Kind::Jay, most) - 1.25 / 6.0).abs() < 1e-6);
        assert!((unhatched(Kind::Jay, most / 2.0) - 1.25 / 12.0).abs() < 1e-6);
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
        let laid = (0..clutch + 2)
            .filter(|_| {
                jay[0].food = 0.8;
                let laid = e.lay_among(&mut jay, Kind::Jay, here);
                let pays = if laid { Kind::Jay.species().young.costs } else { 0.0 };
                assert!((0.8 - jay[0].food - pays).abs() < 1e-6, "she pays for each");
                laid
            })
            .count();
        assert_eq!((laid, e.nests.len(), e.nests[0].birds()), (clutch, 1, clutch));
        assert!(jay[0].life.id > 0 && e.nests[0].mother == jay[0].life.id);
        assert!(e.nests[0].eggs.iter().all(|egg| (0.0..HATCHES).contains(&egg.warmed)));
    }

    #[test]
    fn animals_become_numbers_by_the_calories_in_them() {
        let year = Life::aged(1.0).age;
        let deer = |age: f32, food: f32| makes(&one(Kind::Deer, food, Life { age, ..Life::default() }), SUMMER);
        assert!((deer(year, USUALLY_FED) - 1.0).abs() < 1e-6);
        assert!((deer(year, 0.0) - 0.7).abs() < 0.02, "it starves");
        assert!((deer(year / 2.0, 0.0) - 0.35).abs() < 0.01, "it's half grown");
        // Going away and back changes nothing, on average.
        let mut random = Random(1);
        for kind in Kind::ALL.into_iter().filter(|k| real::number(*k).is_some()) {
            for time in [SUMMER, climate::AUTUMN + DAY, WINTER + DAY] {
                let each = (0..500).map(|_| makes(&newcomer(kind, Flat::new(0.0, 0.0), time, &mut random), time));
                let usual = each.sum::<f32>() / 500.0;
                assert!((usual - 1.0).abs() < 0.03, "{kind:?} at {time}: {usual}");
            }
        }
        // Laying makes nothing.
        for kind in Kind::ALL.into_iter().filter(|k| unhatched(*k, 1.0) > 0.0) {
            let costs = kind.species().young.costs;
            let [before, after] = [1.0, 1.0 - costs].map(|food| makes(&one(kind, food, Life::default()), SUMMER));
            let egg = egg_makes(kind, SUMMER);
            assert!(egg > 0.0 && after + egg < before, "{kind:?}: {before} {after} {egg}");
        }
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
