//! How animals on loaded land live on, in long steps: they use up food, eat what isn't really there, breed, and grow old.
//! All others are only numbers: see `populations`. What's told about land that isn't loaded is only where beavers' lodges
//! are, and ice dragons.

use crate::animals::{Animal, Kind};
use crate::climate::{Season, WINTER, YEAR, day_of_year, season};
use crate::death::Hazard;
use crate::dragons::is_lair;
use crate::eating::Mouthful;
use crate::hash::HashSet;
use crate::lodges::Lodges;
use crate::nests::{Egg, Nest};
use crate::noise::Random;
use crate::places::same;
use crate::players::PlayerId;
use crate::senses::Creature;
use crate::species::Site;
use crate::tally::{Tally, Why};
use crate::young::Life;
use crate::{DAY, Flat, Land, climate};
use glam::IVec3;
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
/// A predator hunts once it has less food in it than this, but for bears, which get fat for winter. Only below this do
/// they and wolves go for players.
pub(crate) const HUNTS_FROM: f32 = 0.5;
/// Once it caught something, it goes on until it has this much, or those that live on small prey would never be fat enough
/// to have young.
pub(crate) const PECKISH: f32 = 0.85;
/// With less than this, it also hunts what it can't finish, and no longer heals.
const FAMISHED: f32 = 0.25;
/// With less than this, players are told that a tame one is starving. One that just had young, or was just born, has more.
const STARVING: f32 = 0.2;
/// Once it has this much again, they're told if it's starving another time. It's more than a few bites over `STARVING`, or
/// they'd hear it all the time of one that finds just enough to live.
const RECOVERED: f32 = 0.25;
/// Animals that don't hunt only heal with more food in them than this. With less, they're glad about what they're given.
pub(crate) const HUNGRY: f32 = 0.75;
/// How many wolves share what one catches, as far as it knows.
const PACK: usize = 5;
/// How much of its health a fed animal heals in a day.
pub(crate) const HEALS: f32 = 0.5;

/// A bear hunts when it's this much less fat than it usually is.
const CRAVES: f32 = 0.1;
/// How fat bears usually are on a day of the year. That's their food: it lasts them through winter.
const BEAR_FAT: [(f32, f32); 5] = [(0.0, 0.75), (5.0, 0.97), (9.0, 0.97), (19.33, 0.42), (24.0, 0.75)];
/// How far off a bear knows a cave to hibernate in, in blocks.
pub(crate) const KNOWS_CAVE: f32 = 100.0;

/// Animals that hibernate do if they're fat enough as winter starts, which takes this many days.
pub(crate) const TURNS_IN: f64 = 1.0;
/// How near a grown bird is that a chick without a mother follows, in blocks.
const TAKES_TO: f32 = 16.0;
/// How much of what they'd need otherwise kinds that hibernate use up in autumn, when they live off what they hoarded.
const HOARD: f32 = 0.6;
/// With how little food left they get up early.
const EMPTY: f32 = 0.12;
/// How many days it takes until a bird that found no place for a nest looks again. That's slow, so they don't all do at once.
pub(crate) const LOOKS_FOR_NEST: f32 = 1.0;

/// How fat bears usually are at a time of year. They don't eat more than it takes.
pub(crate) fn usual_fat(time: f64) -> f32 {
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

/// Whether a grown predator that's awake would hunt now. `unsated` is whether it's in the middle of a meal: see
/// `Animal::unsated`.
pub(crate) fn would_hunt(kind: Kind, food: f32, unsated: bool, time: f64) -> bool {
    let until = match kind {
        // It has to get fat before winter.
        Kind::Bear => bear_appetite(time) - CRAVES,
        _ if unsated => PECKISH,
        _ => HUNTS_FROM,
    };
    kind.is_out(time) && food < until
}

/// Whether a predator with this much food in it has room for prey with so many kcal. Packs share it, and others do with their
/// young, which have so much `young_room`. If not, it only hunts that when it's famished.
fn has_room(hunter: Kind, food: f32, young_room: f32, kcal: f32) -> bool {
    let (share, young) = if hunter.hunts_in_packs() { (kcal / PACK as f32, 0.0) } else { (kcal, young_room) };
    food < FAMISHED || hunter.filled_by_catch(share) <= hunter.holds() - food + young
}

impl Animal {
    pub(crate) fn would_hunt(&self, time: f64) -> bool {
        would_hunt(self.kind, self.food, self.unsated, time)
    }

    /// How much more food fits in it.
    pub(crate) fn room(&self) -> f32 {
        (self.kind.holds() - self.food).max(0.0)
    }

    pub(crate) fn has_room_for(&self, prey: &Creature) -> bool {
        has_room(self.kind, self.food, self.young_room, prey.kcal)
    }
}

/// How fat a bear that's awake wants to be. In winter, that's as fat as it can.
pub(crate) fn bear_appetite(time: f64) -> f32 {
    if season(time) == Season::Winter { 1.0 } else { usual_fat(time) }
}

/// Share what predators of some kind ate of what they caught. The first get theirs first, and what they
/// can't eat is lost: see `Kind::holds`.
pub(crate) fn feast<'a>(hunter: Kind, eaten: Mouthful, eaters: impl Iterator<Item = &'a mut Animal>) {
    let mut left = hunter.filled_by_catch(eaten.kcal());
    for eater in eaters {
        let eats = left.min(eater.room());
        eater.unsated = (eater.unsated || eater.food < HUNTS_FROM) && eater.food + eats < PECKISH;
        eater.food += eats;
        left -= eats;
    }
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

impl Animal {
    /// What it dies of now, if it starved or is too old.
    pub(crate) fn wastes_away(&self) -> Option<Hazard> {
        if self.is_dead() || !self.kind.lives_on_food() {
            None
        } else if self.life.is_over(self.kind) {
            Some(Hazard::Age)
        } else {
            (self.food <= 0.0).then_some(Hazard::Hunger)
        }
    }

    /// Whether it has so little food in it, if it's tame, that players are told of it along with one that's starving.
    fn runs_low(&self) -> bool {
        self.life.tame && !self.is_dead() && self.food < RECOVERED
    }
}

/// Which players have to be told of now, as they're starving: each once, until it has eaten well over that. Those of a herd
/// run out of food soon after each other, so with the first come all that are nearly there.
pub(crate) fn start_starving(all: &mut [Animal]) -> impl Iterator<Item = &Animal> {
    all.iter_mut().for_each(|a| a.told_starving &= a.runs_low());
    let starts = all.iter().any(|a| a.runs_low() && a.food < STARVING && !a.told_starving);
    all.iter_mut().filter(move |a| starts && a.runs_low() && !a.told_starving).map(|a| {
        a.told_starving = true;
        &*a
    })
}

/// What's around the animals.
pub(crate) struct Around<'a> {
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

    /// Before time passes for all animals that are real, in steps: see `next_step`.
    pub(crate) fn begin(&mut self, all: &[Animal], time: f64) {
        self.notice_edits();
        self.count_residents(all);
        let last = self.time.get_or_insert(time);
        if time < *last || time > *last + YEAR {
            *last = time;
        }
    }

    /// When the next step is, if it's time for one. In each, they `live`, those die that waste away, and the others `multiply`.
    pub(crate) fn next_step(&mut self, time: f64) -> Option<f64> {
        let next = self.time.map(|last| last + STEP).filter(|next| *next <= time)?;
        self.time = Some(next);
        Some(next)
    }

    /// Find out what the land is like now where it changed.
    fn notice_edits(&mut self) {
        let edits = self.land.edits(&mut self.edits);
        for &pos in &edits {
            self.lodges.notice_edit(&self.land, pos);
        }
    }

    /// Whether there's a step to do, or time was changed.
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

    /// The first half of a step: they eat, use up food and grow. Those that starved or are too old have to die right after
    /// it: see `wastes_away`. Dragons where there are no players do so here.
    pub(crate) fn live(&mut self, all: &mut [Animal], around: &Around, time: f64) {
        let mut away = std::mem::take(&mut self.dragons);
        let mut living = living(all, &mut away);
        living.iter_mut().for_each(|animal| hibernate(animal, time));
        crate::young::nurse(&mut living, time);
        for animal in &mut living {
            // Others become numbers where no land is loaded. These wait there, and can't eat.
            if !animal.kind.species().in_world && !(around.is_loaded)(animal.pos.xz()) {
                continue;
            }
            self.feed(animal, around, time);
            animal.grow(DAYS, time);
        }
        away.retain(|a| !a.is_dead() && a.wastes_away().is_none());
        self.dragons = away;
    }

    /// The second half, for those that are still alive. Returns those that were born.
    pub(crate) fn multiply(&mut self, all: &mut [Animal], around: &Around, time: f64) -> Vec<Newborn> {
        let mut away = std::mem::take(&mut self.dragons);
        let mut living = living(all, &mut away);
        crate::milk::make(&mut living, DAYS);
        crate::wool::grow(&mut living, DAYS);
        let mut born = self.breed(&mut living, around, time);
        born.extend(self.hatch(&mut living, around, time));
        self.dragons = away;
        self.count_residents(all);
        born
    }

    /// Let a step pass for dragons where there are no players. Returns how many hatched.
    pub(crate) fn step_away(&mut self, time: f64) -> usize {
        let around =
            Around { is_loaded: &|_| false, eat: &|_, _, _| Mouthful::NOTHING, nest_place: &|_, _, _, _| None };
        self.live(&mut [], &around, time);
        let born = self.multiply(&mut [], &around, time);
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
        if !animal.hibernating && !animal.life.tame && !animal.is_fed_in_nest() {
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
        animal.unsated &= animal.food < PECKISH;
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
    pub(crate) fn takes_to<'a>(&mut self, all: impl Iterator<Item = &'a mut Animal>, kind: Kind, pos: Flat) -> u32 {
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

/// All that time passes for: those that are real, and the dragons that are away.
fn living<'a>(all: &'a mut [Animal], away: &'a mut [Animal]) -> Vec<&'a mut Animal> {
    all.iter_mut().filter(|a| !a.is_dead() && a.kind.lives_on_food()).chain(away).collect()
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
    let fed = match animal.kind {
        Kind::Bear => EMPTY,
        // Those that are badly hurt don't hunt, so they have to get well on what they have.
        kind if kind.species().hunts.is_some() => FAMISHED,
        _ => HUNGRY,
    };
    let most = animal.life.health(animal.kind);
    if animal.food > fed {
        animal.health = (animal.health + most * HEALS * DAYS).min(most);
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
        let mut animal = Animal::at(kind, glam::Vec3::ZERO);
        (animal.food, animal.life, animal.health) = (food, life, life.health(kind));
        animal
    }

    /// Loaded land with enough food, and a place for a nest wherever a bird is.
    fn around() -> Around<'static> {
        Around { is_loaded: &|_| true, eat: &|_, _, wanted| Mouthful::of(wanted * finds(1.0)), nest_place: &has_place }
    }

    fn has_place(_: Kind, at: Flat, _: &[IVec3], _: &mut Random) -> Option<IVec3> {
        Some(at.with_y(0.0).floor().as_ivec3())
    }

    /// Let steps pass on loaded land, where this much is left of all food. Returns who was born.
    fn pass(e: &mut Ecology, all: &mut [Animal], time: f64, left: f32) -> Vec<Newborn> {
        let eat = |_, _, wanted: f32| Mouthful::of(wanted * finds(left));
        let around = Around { eat: &eat, ..around() };
        e.live(all, &around, time);
        e.multiply(all, &around, time)
    }

    #[test]
    fn the_fat_have_young_unless_they_hibernate() {
        let wild = || Kind::ALL.into_iter().filter(|k| k.species().young.every > 0.0 && *k != Kind::IceDragon);
        for kind in wild() {
            for (food, hibernating, has) in [(0.9, false, true), (0.5, false, false), (0.9, true, false)] {
                let mut e = Ecology::on(made::land(1));
                let mut all = vec![one(kind, food, Life::default())];
                (all[0].life.rested, all[0].hibernating) = (kind.species().young.every, hibernating);
                let mut breed = || e.breed(&mut all.iter_mut().collect::<Vec<_>>(), &around(), SUMMER);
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
        let around = Around { nest_place: &|_, _, _, _| None, ..around() };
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
        let every = Kind::Deer.species().young.every;
        let mut e = Ecology::on(made::land(1));
        let owner = Some(PlayerId(4));
        let mut all = vec![one(Kind::Deer, 0.9, Life { tame: true, owner, ..Life::default() })];
        let mut breed = |all: &mut [Animal]| e.breed(&mut all.iter_mut().collect::<Vec<_>>(), &around(), SUMMER).len();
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
    fn a_herd_that_runs_out_of_food_together_is_told_of_once() {
        let tame = Life { tame: true, ..Life::default() };
        let mut herd: Vec<_> = (0..12).map(|i| one(Kind::Deer, 0.21 + 0.003 * i as f32, tame)).collect();
        let told: Vec<_> = (0..40)
            .map(|_| {
                herd.iter_mut().for_each(|deer| deer.food -= 0.0024);
                start_starving(&mut herd).count()
            })
            .filter(|&told| told > 0)
            .collect();
        assert_eq!(told, [12]);
    }

    #[test]
    fn neither_a_mother_nor_her_newborn_is_called_starving_before_she_had_time_to_eat() {
        for kind in Kind::ALL.into_iter().filter(|k| k.is_tamable() && k.nests().is_none()) {
            let young = &kind.species().young;
            let tame = |id, mother, age| Life { id, mother, age, tame: true, ..Life::default() };
            // She had it as soon as she was fat enough.
            let mut all = [
                one(kind, young.fat - young.costs, tame(1, 0, Life::default().age)),
                one(kind, kind.born_with(), tame(2, 1, 0.0)),
            ];
            let mut e = Ecology::on(made::land(1));
            for _ in 0..4 {
                e.live(&mut all, &around(), SUMMER);
                assert_eq!(start_starving(&mut all).count(), 0, "{kind:?}");
            }
        }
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
            let around = Around { is_loaded: &|_| is_loaded, ..around() };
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
    fn who_dies_in_a_step_does_not_take_to_what_hatches_in_it() {
        let mut sim = made::sim(1, 1);
        let at = sim.world.prepare(0, 0);
        let goose = |id, years, far: f32| {
            let life = Life { id, ..Life::aged(years) };
            let mut goose = Animal::at(Kind::Goose, at + glam::Vec3::X * far);
            (goose.life, goose.food) = (life, 0.9);
            goose
        };
        sim.entities.animals = vec![goose(1, 100.0, 0.0), goose(2, 2.0, 3.0)].into();
        let now = sim.time;
        let e = &mut sim.around.animals.ecology;
        (e.last_id, e.time) = (5, Some(now - 1.5 * STEP));
        let egg = Egg { warmed: HATCHES - STEP, ..Egg::default() };
        let nest = Nest::new(Kind::Goose, 3, at.xz());
        e.nests.push(Nest { eggs: vec![egg], place: Some(at.floor().as_ivec3()), warm_at: now, ..nest });
        sim.tick_populations();
        let all = &sim.entities.animals;
        assert!(all[0].died_of == Some((Hazard::Age.into(), None)) && !all[1].is_dead());
        assert_eq!(all.iter().skip(2).map(|a| a.life.mother).collect::<Vec<_>>(), [2]);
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
            assert_eq!(all[0].wastes_away().is_some(), starves, "{kind:?} {left}");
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
    fn hunters_only_start_when_quite_hungry_and_then_eat_their_fill() {
        let hunts = |kind, food, unsated| would_hunt(kind, food, unsated, SUMMER);
        for kind in [Kind::Wolf, Kind::Eagle, Kind::Pike, Kind::IceDragon, Kind::Salamander] {
            assert_eq!([0.4, 0.55].map(|food| hunts(kind, food, false)), [true, false], "{kind:?}");
        }
        let bear = |food, time| would_hunt(Kind::Bear, food, false, time);
        assert_eq!([bear(0.7, WINTER - DAY), bear(0.4, SPRING)], [true, false], "it gets fat for winter");
        assert_eq!([0.55, 0.9].map(|food| hunts(Kind::Wolf, food, true)), [true, false]);
        let mut owl = one(Kind::Owl, 0.45, Life::default());
        let mut eat = |kind: Kind| {
            feast(Kind::Owl, Mouthful::of(kind.worth(&Life::default())), std::iter::once(&mut owl));
            owl.unsated
        };
        assert_eq!([Kind::Rat, Kind::Hare].map(&mut eat), [true, false], "a rat is only a bite, and a hare fills it");
        assert!(!eat(Kind::Rat));
        let mut fed = one(Kind::Wolf, 0.95, Life::default());
        fed.unsated = true;
        pass(&mut Ecology::on(made::land(1)), std::slice::from_mut(&mut fed), SUMMER, 1.0);
        assert!(!fed.unsated, "it was fed something else");
    }

    #[test]
    fn one_that_has_no_young_gets_hungry_and_heals_too() {
        let mut all = vec![one(Kind::Skvader, 1.0, Life::default())];
        all[0].health /= 2.0;
        let health = all[0].health;
        let mut ecology = Ecology::on(made::land(1));
        ecology.live(&mut all, &Around { is_loaded: &|_| false, ..around() }, SUMMER);
        assert_eq!(
            (all[0].food, all[0].life.age),
            (1.0, Life::default().age),
            "no time passes where nothing is loaded"
        );
        pass(&mut ecology, &mut all, SUMMER, 1.0);
        assert!(all[0].food < 1.0 && all[0].health > health);
        all[0].life.rested = 100.0;
        assert!(!all[0].may_have_young());
        all[0].food = 0.0;
        assert_eq!(all[0].wastes_away(), Some(Hazard::Hunger));
    }

    #[test]
    fn hurt_hunters_heal_until_they_are_famished() {
        let heals = |kind: Kind, food: f32| {
            let mut hurt = one(kind, food, Life::default());
            hurt.health /= 2.0;
            let was = hurt.health;
            heal(&mut hurt);
            hurt.health > was
        };
        assert_eq!([0.45, 0.2].map(|food| heals(Kind::Wolf, food)), [true, false]);
        assert!(!heals(Kind::Deer, 0.6));
    }

    #[test]
    fn hunters_leave_what_they_have_no_room_for_until_they_are_famished() {
        let hunts = |hunter: Kind, food, prey: Kind| has_room(hunter, food, 0.0, prey.worth(&Life::default()));
        assert_eq!([0.45, 0.3, 0.2].map(|food| hunts(Kind::Eagle, food, Kind::Hare)), [false, false, true]);
        assert!(hunts(Kind::Eagle, 0.45, Kind::Squirrel) && hunts(Kind::IceDragon, 0.45, Kind::Moose));
        let hare = Kind::Hare.worth(&Life::default());
        assert!(has_room(Kind::Eagle, 0.45, 1.2, hare), "two eaglets at 40% help her finish it");
        // A pack shares a deer, but a moose is too much even for that.
        assert_eq!([Kind::Deer, Kind::Moose].map(|prey| hunts(Kind::Wolf, 0.4, prey)), [true, false]);
        assert!(hunts(Kind::Salamander, PECKISH, Kind::Beetle));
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
}
