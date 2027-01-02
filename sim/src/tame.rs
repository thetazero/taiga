//! Tame deer, moose, sheep, geese, hares and wolves. How they get tame is in `taming`. One stays tame for good. It isn't
//! afraid of players, and comes to those that hold out something to eat: to its owner, if they do. That's who tamed it, and
//! its young are theirs too. If a player hits it, it runs from them for a bit, and
//! a moose kicks them first. It has to be looked after:
//!
//! - It's no longer in its wild herd, so it doesn't run or travel with that.
//! - It has a collar, so that everyone sees that it's tame.
//! - When it dies, everyone is told what of: see `Sim::note_death`.
//! - It eats what grows around it, and fodder that lies there or is in crates it gets to: as much as a wild one. When it's
//!   very hungry, everyone sees that, and it goes back to the nearest crate with some, however far that is.
//! - It doesn't know where to shelter from the cold, but for the bed that it has, if someone made one: see `beds`. Hares
//!   also dig burrows, as wild ones do, if they have no bed or it's too cold in that.
//! - A goose that's fed lays eggs in its bed, or without one in a nest wherever it's kept, also in winter: as often as
//!   a wild one, and each takes as much out of it. It sits on them, and those that nobody takes hatch into tame ones, but
//!   only if there's a free bed for the gosling: see `nests`.
//! - A deer, a moose, a sheep or a hare only has young if there's a free bed for it: see `beds`.
//! - Any that's grown and isn't a bird can be harnessed to a sled, also with others: see `teams`. It pulls it wherever it
//!   goes, so also to who holds out something to eat, and otherwise stands and waits with it.
//! - A grown moose with a saddle on can be ridden: see `riding`.
//! - A deer that's fed gives milk while it has young: see `milk`.
//! - A grown sheep can be shorn, and its wool grows back if it's fed: see `wool`.
//! - A hare leaps for joy when it gets tame, and once it's full. It also does so now and then by itself if
//!   it's well fed, as wild ones do.
//! - A wolf eats meat and fish. When it's very hungry and gets to none, it hunts what wild ones hunt, but never players or
//!   other tame animals. Those don't fear it, but wild ones do. Fires and torches don't scare it. It needs no bed, and has no
//!   young.
//! - Nothing but walls and fences keeps it from walking off, and predators out, who jump over what's low, and dig under it
//!   where the ground is soft. Geese and hares get in and out through an animal flap, but so does a wolf: see `flaps`.
//!
//! The land around tame animals stays loaded, so they live on where they are when the players are away.

use crate::animals::{Animal, Animals, EATS_PLANT, Kind, is_clear};
use crate::drops::Drop;
use crate::eating::{Larder, Mouthful, eat_from_hand};
use crate::ecology::{HUNGRY, PECKISH};
use crate::food::Holder;
use crate::milk::Vessel;
use crate::nests::{CLUTCH, Egg, Nest};
use crate::paths::{self, Aim, Through};
use crate::places::same;
use crate::senses::Creature;
use crate::sleds::Puller;
use crate::stats::Stat;
use crate::tally::Why;
use crate::young::Life;
use crate::{Block, Cure, Flat, Item, Meat, Piece, Point, Setting, Sim, Sound, TICK, TICK_RATE, Turn};
use glam::{IVec3, Vec3, Vec3Swizzles};

/// Someone who holds out something to eat is followed from this near, until this near, and how fast, in blocks. What's big
/// stops earlier: see `Animal::comes_to`.
pub(crate) const COMES_FROM: f32 = 14.0;
const COMES_TO: f32 = 2.2;
const COMES: f32 = 3.2;
/// How far its nose is from their middle as it stops, at least. It still slides on by 0.3.
const NOSE_OFF: f32 = 1.0;
/// How far off fodder is found, and how far it's eaten from.
const FINDS_FODDER: f32 = 16.0;
const EATS_FROM: f32 = 1.5;
/// How hungry it is when it goes back to a crate farther off than that, and when players see that it's hungry. It has
/// enough left for days of walking.
const GOES_BACK: f32 = 0.5;
/// How much food is in one that's put there by a script.
const WELL_FED: f32 = 0.9;
/// For how many ticks it eats what grows where it is after it can't get any closer to that.
const GIVES_UP: u32 = 30 * TICK_RATE as u32;
/// It makes another nest once it's this far from the one it has, in blocks.
pub(crate) const NEST_LEFT: f32 = 16.0;
/// How many seconds it is between its calls.
const HONKS: f32 = 60.0;

impl Kind {
    /// Whether it gets tame when it's fed often enough.
    pub fn is_tamable(self) -> bool {
        matches!(self, Kind::Deer | Kind::Moose | Kind::Sheep | Kind::Goose | Kind::Hare | Kind::Wolf)
    }

    /// How far ahead of its middle the nose of one that can be tame is at most, when it's grown, in blocks.
    fn nose(self) -> f32 {
        if self == Kind::Moose { 2.2 } else { 1.2 }
    }

    /// What players see that it wants when it's hungry.
    pub fn fodder(self) -> Item {
        if self == Kind::Wolf { Item::Meat(Meat::Game(Piece::Medium), Cure::Raw) } else { Item::Fiber }
    }

    /// Whether it can be fed an item. Fiber is hay.
    pub fn likes(self, item: Item) -> bool {
        if self == Kind::Wolf {
            return matches!(item, Item::Meat(..));
        }
        let any =
            matches!(item, Item::Fiber | Item::Grain | Item::DriedGrain | Item::Berries(_) | Item::DriedBerries(_));
        let browses = matches!(item, Item::Mushroom | Item::DriedMushroom | Item::BirchBark);
        self.is_tamable() && any || matches!(self, Kind::Deer | Kind::Moose) && browses
    }
}

/// From how far off a tame animal that's this hungry goes to a crate with fodder. In harness, it doesn't go far with its
/// sled.
fn goes_for_fodder(food: f32, in_harness: bool) -> f32 {
    if food < GOES_BACK && !in_harness { f32::INFINITY } else { FINDS_FODDER }
}

impl Animal {
    /// Whether it's tame and very hungry, or on the way to that and hungry. A tame one that eats from a crate
    /// near it stops well above that.
    pub fn wants_food(&self) -> bool {
        let wants = if self.life.tame { self.food < GOES_BACK } else { self.life.hearts > 0.0 && self.takes_food() };
        wants && !self.is_dead()
    }

    /// How near it comes to who holds out something to eat, from its middle to theirs, in blocks: its nose mustn't touch
    /// them, but they have to reach it.
    pub fn comes_to(&self) -> f32 {
        COMES_TO.max(self.kind.nose() * self.life.size(self.kind) + NOSE_OFF)
    }

    /// Whether it keeps away from fires and torches. Tame ones live with people who have those, and dead miners fear nothing.
    pub(crate) fn fears_fires(&self) -> bool {
        self.fights() && !self.life.tame && self.kind != Kind::Skeleton
    }

    /// Those that are tame, or on the way to that, aren't in a herd, so they don't run or travel with one.
    pub(crate) fn leave_herd_if_tame(&mut self) {
        self.herd = self.herd.filter(|_| !self.life.is_kept());
    }
}

/// What a click does with one of `entities.animals`, by which it is. See `Sim::click_on_animal`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum AnimalClick {
    /// Tie a sled to it, or else take its rope back: which one, and whether it's the former.
    Harness(usize, usize, bool),
    Feed(usize, Item),
    Milk(usize, Vessel),
    Shear(usize),
    PutSaddleOn(usize),
    TakeSaddleOff(usize),
    Mount(usize),
}

impl Sim {
    /// The animal that's looked at and a sled, if the player would tie that to it, or else take its rope back, and whether
    /// it's the former.
    pub(crate) fn to_harness(&self) -> Option<(usize, usize, bool)> {
        // Nobody pulls a sled from up on another, or from where they sit in one.
        let is_afoot = self.entities.me.player.rides.is_none() && self.cart_seat().is_none();
        let i = self.animal_in_reach().filter(|&i| self.entities.animals[i].can_pull() && is_afoot)?;
        let animal = &self.entities.animals[i];
        let has_rope = |who: Puller| self.entities.sleds.iter().position(|s| s.is_pulled_by(who));
        let (pulls, held) = (has_rope(Puller::Animal(animal.life.id)), has_rope(Puller::Player(self.entities.me.id)));
        let tends =
            self.entities.me.inventory.held().is_some_and(|item| animal.kind.likes(item) || item.vessel().is_some());
        let tends = tends || self.to_shear().is_some();
        // Or else they mean to get on it.
        let tends = tends || self.could_mount(animal) && !self.entities.me.player.is_crouched();
        match (pulls, held) {
            // In a crouch, they mean to take its saddle off.
            (None, Some(sled)) if !(self.entities.me.player.is_crouched() && self.could_mount(animal)) => {
                Some((i, sled, true))
            }
            (Some(sled), _) if !tends => Some((i, sled, false)),
            _ => None,
        }
    }

    /// The animal that's looked at, if it eats what's in hand, and that.
    fn to_feed(&self) -> Option<(usize, Item)> {
        let item = self.entities.me.inventory.held()?;
        self.animal_in_reach().filter(|&i| self.entities.animals[i].kind.likes(item)).map(|i| (i, item))
    }

    /// Have a tame animal be there, grown or half grown, and well fed. Returns which of `entities.animals` it is.
    pub fn add_tame(&mut self, kind: Kind, at: impl Into<Point>, young: bool) -> usize {
        let mut animal = Animal::at(kind, at);
        animal.life = Life { tame: true, ..Life::aged(if young { 0.5 } else { 1.0 }) };
        (animal.food, animal.health) = (WELL_FED, animal.life.health(kind));
        self.entities.animals.push(animal);
        self.keep_loaded();
        self.entities.animals.len() - 1
    }

    /// Add a grown wild animal, with this much food, 0 to 1.
    pub fn add_wild(&mut self, kind: Kind, at: impl Into<Point>, food: f32) {
        let mut animal = Animal::at(kind, at);
        animal.life = Life::aged(2.0);
        (animal.food, animal.health) = (food, animal.life.health(kind));
        self.entities.animals.push(animal);
    }

    /// What a click does with the animal that's looked at, if anything. The first of these that there is comes first.
    pub(crate) fn click_on_animal(&self) -> Option<AnimalClick> {
        // Whoever has a saddle in hand means that, whatever it pulls.
        let saddle = self.to_saddle().filter(|click| matches!(click, AnimalClick::PutSaddleOn(_)));
        let harness = self.to_harness().map(|(i, sled, ties)| AnimalClick::Harness(i, sled, ties));
        saddle
            .or(harness)
            .or_else(|| self.to_feed().map(|(i, item)| AnimalClick::Feed(i, item)))
            .or_else(|| self.to_milk().map(|(i, vessel)| AnimalClick::Milk(i, vessel)))
            .or_else(|| self.to_shear().map(AnimalClick::Shear))
            .or_else(|| self.to_saddle())
    }

    /// Put the saddle in hand on the animal that's looked at, get on it if it has one, or in a crouch, take that off.
    fn to_saddle(&self) -> Option<AnimalClick> {
        let i = self.animal_in_reach().filter(|&i| self.entities.animals[i].takes_saddle())?;
        let animal = &self.entities.animals[i];
        match () {
            _ if !animal.life.saddled => {
                (self.entities.me.inventory.held() == Some(Item::Saddle)).then_some(AnimalClick::PutSaddleOn(i))
            }
            _ if !self.could_mount(animal) => None,
            _ if self.entities.me.player.is_crouched() => Some(AnimalClick::TakeSaddleOff(i)),
            _ => Some(AnimalClick::Mount(i)),
        }
    }

    pub(crate) fn use_animal(&mut self, click: AnimalClick, pressed: bool) {
        match click {
            AnimalClick::Feed(i, item) => self.feed(i, item, pressed),
            _ if !pressed => {}
            AnimalClick::Harness(i, sled, ties) => self.harness(i, sled, ties),
            AnimalClick::Milk(i, vessel) => self.milk(i, vessel),
            AnimalClick::Shear(i) => self.shear(i),
            AnimalClick::PutSaddleOn(i) => self.put_saddle_on(i),
            AnimalClick::TakeSaddleOff(i) => self.take_saddle_off(i),
            AnimalClick::Mount(i) => self.get_on(i),
        }
    }

    /// Tie a sled that the player pulls to an animal, or take its rope back.
    fn harness(&mut self, i: usize, sled: usize, ties: bool) {
        self.turn().let_go();
        let (all, Animals { ecology, .. }) = (&mut self.entities.animals, &mut self.around.animals);
        let animal = Puller::Animal(ecology.name(&mut all[i].life));
        if ties {
            self.entities.sleds[sled].ropes.push(animal);
        } else {
            self.entities.sleds[sled].lose_rope(animal);
            self.entities.sleds[sled].ropes.push(Puller::Player(self.entities.me.id));
        }
        self.entities.me.hands.swing = Some(0.0);
    }

    /// Feed what's in hand to an animal that likes it, which makes it tame in time: see `taming`. A wild one takes it only if it's
    /// hungry. It gets a bite at a time, but at least a piece, and more as long as the button is held.
    fn feed(&mut self, i: usize, item: Item, pressed: bool) {
        let animal = &self.entities.animals[i];
        let fills = animal.kind.filled_by_piece(item.feeds());
        let is_full = |animal: &Animal| {
            if animal.life.tame { animal.food + fills > 1.0 } else { !animal.takes_food() }
        };
        let (was_tame, was_kept) = (animal.life.tame, animal.life.is_kept());
        self.entities.me.hands.feeding |= pressed;
        if !self.entities.me.hands.feeding {
            return;
        }
        let animal = &mut self.entities.animals[i];
        let pieces = (animal.kind.bite_of_fodder() / item.feeds()).max(1.0) as u32;
        let mut has_eaten = false;
        for _ in 0..pieces {
            let eaten =
                if is_full(animal) { Mouthful::NOTHING } else { eat_from_hand(&mut self.entities.me.inventory, item) };
            if eaten == Mouthful::NOTHING {
                break;
            }
            animal.eats_piece(eaten);
            animal.trust(fills);
            has_eaten = true;
        }
        if has_eaten {
            animal.leave_herd_if_tame();
            // One that fights is only backing off for its next bite.
            animal.fear = if animal.fights() { animal.fear } else { 0.0 };
            // So that it's seen that it's tame now, or full.
            let is_tame = animal.life.tame;
            if is_tame {
                // Nobody owned it if it was just tamed, or was before animals had owners.
                animal.life.owner.get_or_insert(self.entities.me.id);
            }
            if is_tame && (!was_tame || animal.food + fills > 1.0) {
                animal.jump_for_joy(&self.around.world);
            }
            let (kind, at) = (animal.kind, animal.middle());
            if is_tame && !was_tame {
                self.entities.me.stats.add_of(Stat::Tamed, kind.name(), 1.0);
            }
            if !was_kept && animal.life.is_kept() {
                // It isn't led off only to go back to its old burrow, or on to where it was bound.
                (animal.home, animal.until_home, animal.bound) = (None, 0.0, None);
                self.animals.ecology.tally.note(kind, Why::Tamed);
            }
            self.entities.me.hands.swing = Some(0.0);
            self.make_noise(Sound::Eat, at);
            self.keep_loaded();
        }
    }
}

impl Setting {
    /// Whether what's around an animal is loaded, as it always is around tame ones.
    pub(crate) fn is_home_loaded(&self, animal: &Animal) -> bool {
        crate::crops::kept_around(animal.pos.floor().as_ivec3()).all(|pos| self.world.chunk(pos).is_some())
    }
}

impl Turn<'_> {
    /// Go to whoever holds out something to eat, if it's tame, and rather to its owner than others: how it moves.
    pub(crate) fn follow_feeder(&self, animal: &mut Animal, others: &[Creature]) -> Option<Vec3> {
        if !animal.life.tame {
            return None;
        }
        let near = |c: &Creature| c.offers_to(animal.kind) && c.pos.distance(animal.pos) < COMES_FROM;
        let owns = |c: &Creature| animal.life.owner.is_some() && c.as_player() == animal.life.owner;
        let feeder = animal.nearest(others, |c| owns(c) && near(c)).or_else(|| animal.nearest(others, near))?;
        let (feeder, seen_at) = (feeder.pos, feeder.seen_at);
        let to = (feeder - animal.pos).with_y(0.0);
        // Farther off, only where they can feed it: not behind a wall. They look straight across, as under
        // a low ceiling, or down at its back, which sticks out of deep snow.
        let side = animal.pos + Vec3::Y * (seen_at.y - animal.pos.y).min(animal.size().1 - 0.1);
        let is_there = |far: f32| far < COMES_TO || is_clear(&self.world, seen_at, side);
        if to.length() < animal.comes_to() && is_there(to.length()) && (feeder.y - animal.pos.y).abs() < 2.0 {
            animal.turn_to(to);
            return Some(Vec3::ZERO);
        }
        if !self.gets_to(animal, Aim::Player, feeder) {
            return None;
        }
        Some(animal.walk(&self.world, if animal.pull.is_some() { animal.trots() } else { COMES }))
    }

    /// How far off the nearest fodder is that a tame animal would go to now, if it's hungry.
    pub(crate) fn nearest_fodder(&self, animal: &Animal) -> Option<f32> {
        if animal.food >= HUNGRY {
            return None;
        }
        let kind = animal.kind;
        let lying = self.entities.drops.iter().filter(|d| d.is_at_rest() && kind.likes(d.item)).map(|d| d.cell());
        let stored = self.crates.iter().filter(|(_, s)| kind.likes(s.item)).map(|(p, _)| *p);
        let far = goes_for_fodder(animal.food, animal.pull.is_some());
        let away = lying.chain(stored).map(|p| animal.pos.distance(paths::center(p)));
        away.filter(|away| *away < far).min_by(f32::total_cmp)
    }

    /// Get to fodder and eat it, if it's hungry and there's a way: how a tame animal moves.
    pub(crate) fn eat_fodder(&mut self, animal: &mut Animal) -> Option<Vec3> {
        // Others also graze. A wolf has nothing else to get fuller by, and heals only then.
        if animal.food >= if animal.kind.fights() { PECKISH } else { HUNGRY } {
            (animal.store, animal.no_store_until) = (None, 0);
            return None;
        }
        let (kind, pos) = (animal.kind, animal.pos);
        let far = |at: Point| (at - pos).with_y(0.0).length();
        let in_reach = |at: Point| far(at) < EATS_FROM && (at.y - pos.y).abs() < 2.0;
        let lying = self.entities.drops.iter().position(|d| d.is_at_rest() && kind.likes(d.item) && in_reach(d.pos));
        if let Some(i) = lying {
            animal.turn_to((self.entities.drops[i].pos - pos).with_y(0.0));
            self.eat_from(animal, Larder::Lying(i));
            return Some(Vec3::ZERO);
        }
        let middle = |p: IVec3| p.as_vec3() + 0.5;
        let holds = |p: &IVec3| self.crates.get(p).is_some_and(|s| kind.likes(s.item));
        let stores = || self.crates.keys().copied().filter(holds);
        let nearest = stores().filter(|p| in_reach(middle(*p).into()));
        let nearest = nearest.min_by(|a, b| far(middle(*a).into()).total_cmp(&far(middle(*b).into())));
        if let Some(p) = nearest {
            animal.turn_to((middle(p) - pos).with_y(0.0));
            self.eat_from(animal, Larder::Stored(Holder::Block(p)));
            return Some(Vec3::ZERO);
        }
        if goes_for_fodder(animal.food, animal.pull.is_some()) <= FINDS_FODDER {
            (animal.store, animal.no_store_until) = (None, 0);
        }
        animal.store = animal.store.filter(holds);
        if animal.store.is_none() && !self.finds_fodder_near(animal)? {
            return None;
        }
        let Some(store) = animal.store else {
            return Some(animal.walk(&self.world, animal.heads_on(&self.world)));
        };
        // It can't look all the way there at once, so it gets closer, and looks again.
        let looks = animal.looks_again(Aim::Store, self.ticks);
        if self.finds_way(animal, Aim::Store, (Through::Nothing, true), || paths::beside(store))? {
            return Some(animal.walk(&self.world, animal.heads_on(&self.world)));
        }
        if looks {
            (animal.store, animal.no_store_until) = (None, self.ticks + GIVES_UP);
        }
        None
    }

    /// Whether a tame animal is on its way to fodder: some near it, or if it gets to none of that and is very hungry, a
    /// crate farther off, which is then its `store`. `None` if it can't look now.
    fn finds_fodder_near(&self, animal: &mut Animal) -> Option<bool> {
        let (kind, pos) = (animal.kind, animal.pos);
        let away = |p: &IVec3| pos.distance(p.as_vec3() + 0.5);
        let stores = || self.crates.iter().filter(|(_, s)| kind.likes(s.item)).map(|(p, _)| *p);
        let looks = animal.looks_again(Aim::Store, self.ticks);
        let goals = || {
            let near = |d: &&Drop| d.is_at_rest() && kind.likes(d.item) && d.pos.distance(pos) < FINDS_FODDER;
            let crates = stores().filter(|p| away(p) < FINDS_FODDER).flat_map(paths::beside);
            self.entities.drops.iter().filter(near).map(|d| d.cell()).chain(crates).collect()
        };
        if self.finds_way(animal, Aim::Store, (Through::Nothing, false), goals)? {
            animal.no_store_until = 0;
            return Some(true);
        }
        let goes = goes_for_fodder(animal.food, animal.pull.is_some());
        if !looks || goes <= FINDS_FODDER || self.ticks < animal.no_store_until {
            return Some(false);
        }
        let farther = stores().filter(|p| away(p) >= FINDS_FODDER);
        animal.store = farther.min_by(|a, b| away(a).total_cmp(&away(b)));
        if animal.store.is_none() {
            animal.no_store_until = self.ticks + GIVES_UP;
            return Some(false);
        }
        // It looks for the way there right away.
        animal.looked[Aim::Store as usize] = self.ticks;
        Some(true)
    }

    /// It takes a bite of fodder, which takes a while: several pieces if it's big, and a small one may leave the piece.
    fn eat_from(&mut self, animal: &mut Animal, larder: Larder) {
        if self.finishes(animal, EATS_PLANT) {
            self.make_noise(Sound::Eat, animal.middle());
            let mut left = animal.kind.bite_of_fodder();
            // Once those that lie there are gone, others may have their number.
            let pieces = if let Larder::Lying(i) = larder { self.entities.drops[i].batch.count } else { u32::MAX };
            for _ in 0..pieces {
                let Some(item) = self.piece_in(larder).filter(|_| left > 0.0) else { break };
                let gone = self.animals.random.next() < left / item.feeds();
                let eaten = self.eat_piece(larder, gone).up_to(left);
                left -= eaten.kcal();
                animal.eats_piece(eaten);
            }
            // It looks for what's nearest again.
            animal.route = None;
        }
    }

    /// Tame geese stay on land, and for the winter, and lay all year.
    pub(crate) fn tick_tame_goose(&mut self, goose: &mut Animal, threats: &[Creature]) {
        if goose.may_have_young() && self.is_home_loaded(goose) {
            self.lay(goose);
        }
        if !goose.asleep && !goose.is_tired(self.hour()) {
            self.speak_idly(goose, Sound::Honk, HONKS * TICK / goose.since_it_decided());
        }
        if self.tend_nest(goose, threats) {
            return;
        }
        goose.until_flight = 0.0;
        self.tick_prey(goose, threats);
    }
}

impl Setting {
    /// Lay an egg in its bed, or without one in its nest, which it makes where it is if it has none near, unless that's
    /// full. That takes food.
    fn lay(&mut self, goose: &mut Animal) {
        let bed = goose.bed.filter(|p| self.world.at(*p).is_some_and(Block::is_small_bed));
        let laid = match bed {
            Some(bed) => self.lay_in_bed(goose, bed),
            None => self.lay_in_nest(goose),
        };
        if laid {
            goose.had_young();
        }
    }

    /// Returns whether it did. It has to be near, and first sees to the eggs that it has elsewhere.
    fn lay_in_bed(&mut self, goose: &mut Animal, bed: IVec3) -> bool {
        if goose.pos.distance(bed.as_vec3() + 0.5) >= NEST_LEFT {
            return false;
        }
        let ecology = &mut self.animals.ecology;
        let id = ecology.name(&mut goose.life);
        let is_there = |n: &Nest| n.place.is_some_and(|p| same(p, bed));
        if ecology.nests.iter().any(|n| n.mother == id && !is_there(n) && !n.eggs.is_empty()) {
            return false;
        }
        let left = ecology.nests.extract_if(.., |n| n.mother == id && !is_there(n));
        ecology.old_nests.extend(left.filter_map(|n| n.place));
        let nest = match ecology.nests.iter().position(is_there) {
            Some(i) => &mut ecology.nests[i],
            None => {
                let nest = Nest::new(goose.kind, id, paths::center(bed).xz());
                ecology.nests.push_mut(Nest { place: Some(bed), built: true, ..nest })
            }
        };
        nest.mother = id;
        let has_room = nest.eggs.len() < CLUTCH.into();
        if has_room {
            nest.eggs.push(Egg::tame(goose.life.owner));
        }
        has_room
    }

    /// Returns whether it did.
    fn lay_in_nest(&mut self, goose: &mut Animal) -> bool {
        let p = (goose.pos + Vec3::Y * 0.1).floor().as_ivec3();
        let fits = self.world.at(p) == Some(Block::Air) && self.world.at(p - IVec3::Y).is_some_and(Block::is_level);
        let ecology = &mut self.animals.ecology;
        ecology.name(&mut goose.life);
        let old = ecology.nests.iter().position(|n| n.mother == goose.life.id);
        let is_near = |n: &Nest| n.place.is_some_and(|p| goose.pos.distance(p.as_vec3() + 0.5) < NEST_LEFT);
        if let Some(i) = old.filter(|&i| is_near(&ecology.nests[i])) {
            let eggs = &mut ecology.nests[i].eggs;
            if eggs.len() >= CLUTCH.into() {
                return false;
            }
            eggs.push(Egg::tame(goose.life.owner));
        } else if fits {
            if let Some(i) = old {
                // What's in it stays there.
                if ecology.nests[i].eggs.is_empty() {
                    ecology.old_nests.extend(ecology.nests.remove(i).place);
                } else {
                    ecology.nests[i].mother = 0;
                }
            }
            let nest = Nest::new(goose.kind, goose.life.id, Flat::from(goose.pos.floor().xz() + 0.5));
            ecology.nests.push(Nest { place: Some(p), built: true, eggs: vec![Egg::tame(goose.life.owner)], ..nest });
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::birds::Alarm;
    use crate::damage::{Actor, Harm};
    use crate::ecology::Newborn;
    use crate::food::{Batch, Stored};
    use crate::made;
    use crate::{PlayerId, senses::Who};

    /// Someone's tame animal, next to where the player starts.
    fn with(kind: Kind, food: f32) -> (Sim, Animal) {
        let sim = made::sim(1, 1);
        let mut animal = Animal::at(kind, sim.entities.me.player.pos);
        (animal.life.tame, animal.food) = (true, food);
        (sim, animal)
    }

    #[test]
    fn a_tame_wolf_only_hunts_when_it_is_very_hungry_and_gets_to_no_meat() {
        let meat = Kind::Wolf.fodder();
        let none: &[i32] = &[];
        for (food, crates, bites) in
            [(0.6, none, false), (0.4, &[20], false), (0.4, &[-6], true), (0.4, &[-6, 20], false), (0.4, none, true)]
        {
            let mut sim = made::sim(1, 2);
            sim.animals.spawning = false;
            let mut wolf = Animal::at(Kind::Wolf, sim.entities.me.player.pos);
            (wolf.life.tame, wolf.food) = (true, food);
            let sheep = Animal::at(Kind::Sheep, wolf.pos + Vec3::Z * 5.0);
            for &away in crates {
                let mut stored = Stored::new(meat);
                stored.pile.add(Batch { rot: 0.0, count: 60 });
                let at = wolf.pos.floor().as_ivec3() + IVec3::X * away;
                sim.crates.insert(at, stored);
                // Those behind it are walled in.
                for (x, y, z) in (-2..=2).flat_map(|x| (-1..=3).flat_map(move |y| (-2..=2).map(move |z| (x, y, z)))) {
                    if away < 0 && (x, y, z) != (0, 0, 0) {
                        sim.world.set(at + IVec3::new(x, y, z), Block::Stone);
                    }
                }
            }
            sim.entities.animals = vec![wolf, sheep].into();
            let eats = !bites && food < GOES_BACK;
            for _ in 0..if eats { 60 * TICK_RATE as u32 } else { 30 } {
                sim.tick_animals();
                sim.ticks += 1;
                if sim.entities.animals[0].food > food {
                    break;
                }
                assert!(bites || sim.entities.animals[0].hunts.is_none(), "{food}, with meat {crates:?} away");
            }
            assert_eq!(sim.entities.animals[0].hunts.is_some(), bites, "{food}, with meat {crates:?} away");
            assert_eq!(sim.entities.animals[0].food > food, eats, "{food}, with meat {crates:?} away");
        }
    }

    #[test]
    fn a_starving_tame_wolf_hunts_wild_sheep_but_never_tame_ones() {
        for tame in [false, true] {
            let mut sim = made::sim(1, 2);
            sim.animals.spawning = false;
            let mut wolf = Animal::at(Kind::Wolf, sim.entities.me.player.pos);
            (wolf.life.tame, wolf.food) = (true, 0.1);
            let mut sheep = Animal::at(Kind::Sheep, wolf.pos + Vec3::Z * 5.0);
            sheep.life.tame = tame;
            sim.entities.animals = vec![wolf, sheep].into();
            for _ in 0..30 {
                sim.tick_animals();
                sim.ticks += 1;
            }
            assert_eq!(sim.entities.animals[0].hunts.is_some(), !tame);
        }
    }

    #[test]
    fn one_that_got_to_no_meat_goes_to_what_is_thrown_near_it() {
        let (mut sim, mut wolf) = with(Kind::Wolf, 0.4);
        wolf.on_ground = true;
        assert_eq!(sim.turn().eat_fodder(&mut wolf), None);
        assert!(sim.ticks < wolf.no_store_until, "it hunts");
        let batch = Batch { rot: 0.0, count: 1 };
        sim.entities.drops.push(Drop::at(Kind::Wolf.fodder(), batch, wolf.pos + Vec3::X * 4.0));
        sim.ticks += 2 * TICK_RATE as u32;
        assert!(sim.turn().eat_fodder(&mut wolf).is_some());
        assert_eq!(wolf.no_store_until, 0);
    }

    #[test]
    fn a_tame_cub_eats_until_it_heals() {
        for young in [false, true] {
            let (mut sim, mut wolf) = with(Kind::Wolf, 0.8);
            wolf.life.age = if young { 1.0 } else { 1000.0 };
            let mut stored = Stored::new(Kind::Wolf.fodder());
            stored.pile.add(Batch { rot: 0.0, count: 5 });
            sim.crates.insert(wolf.pos.floor().as_ivec3() + IVec3::X, stored);
            assert_eq!((wolf.is_young(), sim.turn().eat_fodder(&mut wolf)), (young, Some(Vec3::ZERO)));
        }
    }

    #[test]
    fn only_wild_wolves_run_from_who_has_a_torch() {
        for tame in [true, false] {
            let (_, mut wolf) = with(Kind::Wolf, 0.8);
            wolf.life.tame = tame;
            assert_eq!(wolf.fears_fires(), !tame);
        }
    }

    #[test]
    fn wild_sheep_climb_but_a_fence_keeps_tame_ones() {
        let leaps = |kind: Kind, tame: bool| {
            let mut animal = Animal::at(kind, Vec3::ZERO);
            animal.life.tame = tame;
            animal.leaps()
        };
        assert!(leaps(Kind::Sheep, false) > 2.0);
        assert!([leaps(Kind::Sheep, true), leaps(Kind::Deer, false)].iter().all(|up| (1.0..1.5).contains(up)));
    }

    #[test]
    fn only_those_that_get_tame_are_fed() {
        let is_fed = |kind: &Kind| Item::all().any(|item| kind.likes(item));
        let fed: Vec<_> = Kind::ALL.into_iter().filter(is_fed).collect();
        assert_eq!(fed, [Kind::Hare, Kind::Deer, Kind::Wolf, Kind::Goose, Kind::Sheep, Kind::Moose]);
        assert!(fed.iter().all(|kind| kind.is_tamable() && kind.likes(kind.fodder())));
        assert!(!Kind::Wolf.likes(Item::Fiber) && !Kind::Deer.likes(Kind::Wolf.fodder()));
    }

    #[test]
    fn one_that_lies_down_to_sleep_stays_down_when_its_fed() {
        for kind in [Kind::Deer, Kind::Moose] {
            let (mut sim, mut animal) = with(kind, 0.5);
            sim.animals.spawning = false;
            sim.time = 2.0 * crate::DAY;
            (animal.asleep, animal.on_ground) = (true, true);
            sim.entities.animals = vec![animal].into();
            sim.entities.me.inventory.add(Item::Fiber, 180);
            for tick in 0..TICK_RATE as u32 {
                let food = sim.entities.animals[0].food;
                if tick % 10 == 5 {
                    sim.feed(0, Item::Fiber, true);
                    assert!(sim.entities.animals[0].food > food, "{kind:?} ate");
                }
                assert!(sim.entities.animals[0].asleep, "{kind:?} got up in tick {tick}");
                sim.tick_animals();
                sim.ticks += 1;
            }
        }
    }

    #[test]
    fn one_that_is_fed_leaves_its_herd() {
        let (mut sim, mut deer) = with(Kind::Deer, 0.5);
        (deer.life.tame, deer.herd) = (false, Some(3));
        sim.entities.animals = vec![deer.clone(), deer].into();
        sim.entities.me.inventory.add(Item::Fiber, 60);
        (0..60).for_each(|_| sim.feed(0, Item::Fiber, true));
        let [fed, wild] = &mut sim.entities.animals[..] else { panic!("there are two") };
        assert!(fed.life.tame);
        assert_eq!((fed.herd, wild.herd), (None, Some(3)));
        // The wild one notices a wolf.
        let alarm = wild.warns(wild.pos + Vec3::X * 10.0).unwrap();
        [&mut *fed, &mut *wild].into_iter().for_each(|a| a.hear_alarm(&sim.around.world, &alarm));
        assert!(fed.fear <= 0.0 && wild.fear > 0.0);
        // So does the tame one.
        let mut wolf = Animal::at(Kind::Wolf, fed.pos + Vec3::X * 3.0);
        wolf.velocity = Vec3::X * 5.0;
        assert!(fed.hears_any(&[Creature::animal(&wolf)]).is_some());
    }

    #[test]
    fn a_jay_that_warns_of_a_friend_does_not_scare_tame_ones() {
        let (sim, hare) = with(Kind::Hare, 0.9);
        for (tame, spares_tame, runs) in [(true, true, false), (true, false, true), (false, true, true)] {
            let mut hare = hare.clone();
            hare.life.tame = tame;
            hare.hear_alarm(
                &sim.world,
                &Alarm { at: hare.pos, danger: hare.pos + Vec3::X * 3.0, spares_tame, herd: None },
            );
            assert_eq!(hare.fear > 0.0, runs, "tame: {tame}, of a friend: {spares_tame}");
        }
    }

    #[test]
    fn one_that_a_player_hits_is_hurt_and_runs_but_stays_tame_with_its_owner_sled_and_saddle() {
        let (mut sim, mut moose) = with(Kind::Moose, 0.6);
        (moose.life.id, moose.life.owner, moose.life.saddled) = (1, Some(sim.entities.me.id), true);
        sim.entities.sleds.push(crate::Sled::at(moose.pos, 0.0));
        sim.entities.sleds[0].ropes = vec![Puller::Animal(1)];
        let (life, health) = (moose.life, moose.health);
        sim.entities.animals = vec![moose].into();
        let (by, harm) = (sim.entities.me.id, Harm::weapon(0.1, sim.entities.me.player.pos, Vec3::X));
        let animal = Who::Animal(sim.entities.animals[0].id);
        sim.turn().hurt(Actor::Player(by), animal, harm);
        sim.tick_sleds();
        let moose = &sim.entities.animals[0];
        assert!(moose.health < health && moose.fear > 0.0);
        assert_eq!((moose.life, sim.entities.sleds[0].ropes.len()), (life, 1));
    }

    #[test]
    fn a_tame_wolf_that_a_player_hits_runs_from_them_and_never_bites() {
        let (mut sim, mut wolf) = with(Kind::Wolf, 0.9);
        sim.animals.spawning = false;
        wolf.pos += Vec3::X * 1.5;
        sim.entities.animals = vec![wolf].into();
        let (by, harm) = (sim.entities.me.id, Harm::weapon(0.1, sim.entities.me.player.pos, Vec3::X));
        let animal = Who::Animal(sim.entities.animals[0].id);
        sim.turn().hurt(Actor::Player(by), animal, harm);
        let health = sim.entities.me.player.health;
        for _ in 0..2 * TICK_RATE as u32 {
            sim.tick_animals();
            sim.ticks += 1;
        }
        let wolf = &sim.entities.animals[0];
        assert!(wolf.life.tame && wolf.pos.distance(sim.entities.me.player.pos) > 4.0, "{}", wolf.pos);
        assert_eq!(sim.entities.me.player.health, health);
    }

    #[test]
    fn it_goes_to_its_owner_if_several_hold_out_food_and_to_nobody_without() {
        let (mut sim, mut deer) = with(Kind::Deer, 0.9);
        deer.on_ground = true;
        let [owner, other] = [PlayerId(4), PlayerId(5)];
        let someone = Creature::player(sim.everyone().next().unwrap());
        let there =
            |id, x: f32, offers| Creature { who: Who::Player(id), pos: deer.pos + Vec3::X * x, offers, ..someone };
        let hay = Some(Item::Fiber);
        // Which way it goes, if any, with the other one nearer.
        let mut goes = |whose, has, others_have| {
            let mut deer = deer.clone();
            deer.life.owner = whose;
            let all = [there(owner, 6.0, has), there(other, -4.0, others_have)];
            sim.turn().follow_feeder(&mut deer, &all).map(|v| v.x.signum())
        };
        assert_eq!(goes(Some(owner), hay, hay), Some(1.0));
        assert_eq!(goes(Some(owner), None, hay), Some(-1.0), "only the other one has some");
        assert_eq!(goes(Some(owner), Some(Item::Rock), None), None);
        assert_eq!(goes(None, hay, hay), Some(-1.0), "to the nearest, if it's nobody's");
    }

    #[test]
    fn one_that_came_for_food_is_close_enough_to_be_fed() {
        for kind in Kind::ALL.into_iter().filter(|kind| kind.is_tamable()) {
            let (mut sim, mut animal) = with(kind, 0.5);
            animal.pos = sim.entities.me.player.pos + Vec3::NEG_Z * animal.comes_to();
            let to = animal.middle() - sim.entities.me.player.eye(1.0);
            let far = animal.hit(&sim.world, sim.entities.me.player.eye(1.0), to.normalize()).unwrap();
            sim.entities.me.inventory = Default::default();
            assert!(far < sim.weapon().reach - 0.2, "{kind:?} is {far} away");
        }
    }

    #[test]
    fn a_moose_stops_early_only_where_it_can_be_fed() {
        // Whether it does, with something in front of the player from one height to another, and its feet so far up.
        let stops = |block, high: std::ops::Range<i32>, up| {
            let (mut sim, mut moose) = with(Kind::Moose, 0.5);
            let feet = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Y * 20;
            (sim.entities.me.player.pos, moose.pos) =
                (paths::center(feet), paths::center(feet) + Vec3::new(0.0, up, -3.0));
            high.for_each(|y| sim.world.set(feet + IVec3::new(0, y, -1), block));
            let feeder = Creature { offers: Some(Item::Fiber), ..Creature::player(sim.everyone().next().unwrap()) };
            sim.turn().follow_feeder(&mut moose, &[feeder]) == Some(Vec3::ZERO)
        };
        assert!(stops(Block::Air, 0..1, 0.0));
        assert!(!stops(Block::Stone, 0..3, 0.0), "it goes around a wall");
        assert!(stops(Block::Stone, 2..3, 0.0), "they're under a low ceiling");
        assert!(stops(Block::Snow, 0..1, -1.0), "it stands deep in snow, with only its back out of it");
        assert!(!stops(Block::Snow, 0..3, 1.0), "they're in a pit in the snow");
    }

    #[test]
    fn it_belongs_to_who_tamed_it_whoever_feeds_it_then() {
        let (mut sim, mut deer) = with(Kind::Deer, 0.5);
        deer.life.tame = false;
        sim.entities.animals = vec![deer].into();
        sim.entities.me.inventory.add(Item::Fiber, 60);
        sim.entities.me.id = PlayerId(4);
        while !sim.entities.animals[0].life.tame {
            assert_eq!(sim.entities.animals[0].life.owner, None);
            sim.feed(0, Item::Fiber, true);
        }
        sim.entities.me.id = PlayerId(5);
        sim.feed(0, Item::Fiber, true);
        assert_eq!(sim.entities.animals[0].life.owner, Some(PlayerId(4)));
        // One from before they had owners.
        sim.entities.animals[0].life.owner = None;
        sim.feed(0, Item::Fiber, true);
        assert_eq!(sim.entities.animals[0].life.owner, Some(PlayerId(5)));
    }

    #[test]
    fn a_goose_lays_into_its_nest_until_that_is_full() {
        let (mut sim, mut goose) = with(Kind::Goose, 0.6);
        let eggs = |sim: &Sim| sim.animals.ecology.nests.iter().map(|n| n.eggs.len()).collect::<Vec<_>>();
        sim.animals.ecology.nests.clear();
        (goose.food, goose.life.tame) = (0.8, true);
        assert!(goose.may_have_young());
        sim.lay(&mut goose);
        assert!(!goose.may_have_young(), "it has to eat");
        goose.food = 0.8;
        assert!(goose.may_have_young(), "it doesn't have to rest");
        goose.life.tame = false;
        assert!(!goose.may_have_young(), "wild ones do");
        (goose.life.tame, goose.food) = (true, 0.45);
        assert_eq!(eggs(&sim), [1]);
        assert!((goose.food - 0.45).abs() < 1e-3, "as much as it costs wild ones: {}", goose.food);
        goose.pos.x += NEST_LEFT / 2.0;
        (0..CLUTCH - 1).for_each(|_| sim.lay(&mut goose));
        goose.food = 0.8;
        sim.lay(&mut goose);
        assert_eq!((eggs(&sim), goose.food), (vec![usize::from(CLUTCH)], 0.8), "it's full");
    }

    #[test]
    fn a_goose_with_a_bed_lays_there_once_nothing_is_in_its_nest() {
        let (mut sim, mut goose) = with(Kind::Goose, 0.8);
        sim.animals.ecology.nests.clear();
        let bed = goose.pos.floor().as_ivec3() + IVec3::X * 3;
        sim.world.set(bed, Block::SmallBed);
        let nests = |sim: &Sim| sim.animals.ecology.nests.iter().map(|n| (n.place, n.eggs.len())).collect::<Vec<_>>();
        sim.lay(&mut goose);
        let first = sim.animals.ecology.nests[0].place;
        goose.bed = Some(bed);
        sim.lay(&mut goose);
        assert_eq!(nests(&sim), [(first, 1)], "it sees to that first");
        sim.animals.ecology.nests[0].eggs.clear();
        (0..=CLUTCH).for_each(|_| sim.lay(&mut goose));
        assert_eq!(nests(&sim), [(Some(bed), usize::from(CLUTCH))]);
        assert_eq!(sim.animals.ecology.old_nests, [first.unwrap()]);
        // Not from far off.
        sim.animals.ecology.nests[0].eggs.clear();
        goose.pos.x += NEST_LEFT + 4.0;
        sim.lay(&mut goose);
        assert_eq!(nests(&sim), [(Some(bed), 0)]);
    }

    #[test]
    fn a_chick_of_a_tame_goose_starts_in_the_nest() {
        let (mut sim, mut goose) = with(Kind::Goose, 0.8);
        sim.animals.ecology.nests.clear();
        sim.lay(&mut goose);
        let p = sim.animals.ecology.nests[0].place.expect("it laid here");
        sim.world.set(p, Block::Nest);
        // She has gone off a bit since.
        goose.pos.x += 5.0;
        let life = Life { age: 0.0, id: 0, mother: goose.life.id, ..goose.life };
        let chick = Newborn { kind: goose.kind, pos: goose.pos.xz(), life, bed: None };
        sim.entities.animals = vec![goose].into();
        sim.bear(&chick);
        let chick = &sim.entities.animals[1];
        assert!(chick.life.tame && chick.is_chick() && chick.pos.floor().as_ivec3() == p, "{}", chick.pos);
    }

    #[test]
    fn a_chick_starts_in_the_nest_that_its_egg_was_in_also_if_another_goose_takes_it() {
        let (mut sim, _) = with(Kind::Goose, 0.8);
        let p = sim.entities.me.player.pos.floor().as_ivec3();
        let [hers, left] = [p, p + IVec3::X * 5];
        [hers, left].into_iter().for_each(|p| sim.world.set(p, Block::Nest));
        sim.animals.ecology.nests = vec![Nest::at(Kind::Goose, 7, hers), Nest::at(Kind::Goose, 0, left)];
        let life = Life { age: 0.0, mother: 7, tame: true, ..Life::default() };
        let chick = Newborn { kind: Kind::Goose, pos: paths::center(left).xz(), life, bed: None };
        assert_eq!(sim.in_nest(&chick).map(|at| at.floor().as_ivec3()), Some(left));
    }

    #[test]
    fn a_hare_leaves_its_burrow_for_good_once_it_is_tamed() {
        let (mut sim, mut hare) = with(Kind::Hare, 0.5);
        (hare.life.tame, hare.home) = (false, Some(hare.pos.floor().as_ivec3()));
        sim.entities.animals = vec![hare].into();
        sim.entities.me.inventory.add(Item::Fiber, 60);
        (0..60).for_each(|_| sim.feed(0, Item::Fiber, true));
        let hare = &sim.entities.animals[0];
        assert!(hare.life.tame);
        assert_eq!(hare.home, None);
    }

    #[test]
    fn small_animals_need_less_hay() {
        // What each needs in a day, in fibers.
        for (kind, fibers) in [(Kind::Deer, 104.0), (Kind::Goose, 8.3), (Kind::Hare, 26.7)] {
            let a_day = 1.0 / kind.species().endures;
            assert!((a_day / kind.filled_by_piece(Item::Fiber.feeds()) - fibers).abs() < 0.1, "{kind:?}");
        }
    }

    #[test]
    fn a_bite_out_of_a_crate_lasts_big_and_small_animals_as_long() {
        for kind in [Kind::Hare, Kind::Goose, Kind::Deer, Kind::Moose] {
            let (mut sim, mut animal) = with(kind, 0.1);
            let p = animal.pos.floor().as_ivec3() + IVec3::X;
            let mut stored = Stored::new(Item::Fiber);
            stored.pile.add(Batch { rot: 0.0, count: 60 });
            sim.crates.insert(p, stored);
            while animal.food <= 0.1 {
                sim.turn().eat_from(&mut animal, Larder::Stored(Holder::Block(p)));
            }
            let lasts = (animal.food - 0.1) * kind.species().endures;
            assert!((lasts - 0.05).abs() < 0.001, "{kind:?}: {lasts} days");
            let taken = (60 - sim.crates[&p].pile.count()) as f32;
            assert!((taken - kind.bite_of_fodder() / Item::Fiber.feeds()).abs() < 1.0, "{kind:?} took {taken}");
        }
    }

    #[test]
    fn a_goose_that_left_its_nest_makes_another() {
        let (mut sim, mut goose) = with(Kind::Goose, 0.6);
        sim.animals.ecology.nests.clear();
        sim.lay(&mut goose);
        let first = sim.animals.ecology.nests[0].place;
        let to = goose.pos + Vec3::X * (NEST_LEFT + 2.0);
        let p = to.floor().as_ivec3();
        sim.world.set(p, Block::Air);
        sim.world.set(p - IVec3::Y, Block::Dirt);
        goose.pos = to;
        sim.lay(&mut goose);
        let nests = &sim.animals.ecology.nests;
        let all: Vec<_> = nests.iter().map(|n| (n.place, n.mother, n.eggs.len())).collect();
        assert_eq!(all, [(first, 0, 1), (Some(p), goose.life.id, 1)]);
        assert_ne!(first, Some(p));
    }

    #[test]
    fn hungry_ones_eat_fodder_out_of_a_crate() {
        for (item, food, eats) in [(Item::Fiber, 0.3, true), (Item::Fiber, 0.95, false), (Item::Rock, 0.3, false)] {
            let (mut sim, mut deer) = with(Kind::Deer, food);
            let p = deer.pos.floor().as_ivec3() + IVec3::X;
            sim.world.set(p, Block::Crate);
            let mut stored = Stored::new(item);
            stored.pile.add(Batch { rot: 0.0, count: 60 });
            sim.crates.insert(p, stored);
            // It takes a while to take a bite.
            for _ in 0..10_000 {
                if sim.crates[&p].pile.count() < 60 {
                    break;
                }
                sim.turn().eat_fodder(&mut deer);
            }
            assert_eq!(sim.crates[&p].pile.count() < 60, eats, "{item:?}, {food}");
            assert_eq!(deer.food > food, eats);
        }
    }

    #[test]
    fn only_the_very_hungry_go_far_for_fodder() {
        assert_eq!(goes_for_fodder(GOES_BACK + 0.1, false), FINDS_FODDER);
        assert_eq!(goes_for_fodder(GOES_BACK - 0.1, false), f32::INFINITY);
        assert_eq!(goes_for_fodder(GOES_BACK - 0.1, true), FINDS_FODDER, "it pulls a sled");
    }

    #[test]
    fn a_very_hungry_one_sets_off_for_a_crate_that_is_far_away() {
        for (food, goes) in [(0.3, true), (0.6, false)] {
            let (mut sim, mut goose) = with(Kind::Goose, food);
            let p = goose.pos.floor().as_ivec3() + IVec3::X * 200;
            let mut stored = Stored::new(Item::Fiber);
            stored.pile.add(Batch { rot: 0.0, count: 60 });
            sim.crates.insert(p, stored);
            let moves = sim.turn().eat_fodder(&mut goose);
            assert_eq!(moves.is_some_and(|v| v.x > 0.0), goes, "{food}: {moves:?}");
        }
    }

    #[test]
    fn land_is_loaded_for_one_that_walks_while_the_players_stand_still() {
        let (mut sim, mut goose) = with(Kind::Goose, 0.3);
        let here = crate::ChunkPos::of_block(goose.pos.floor().as_ivec3().x, goose.pos.floor().as_ivec3().z);
        sim.world.stream(&[here]);
        goose.pos += Vec3::X * 100.0;
        assert!(!sim.is_home_loaded(&goose));
        sim.entities.animals = vec![goose.clone()].into();
        sim.keep_loaded();
        for _ in 0..1000 {
            sim.world.stream(&[here]);
            if sim.is_home_loaded(&goose) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the land around it isn't loaded");
    }
}
