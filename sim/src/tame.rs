//! Tame deer and geese. One that someone feeds by hand is tame from then on: it isn't afraid of players, and comes to
//! those that hold out something to eat. It has to be looked after:
//!
//! - It eats what grows around it, and fodder that lies there or is in crates it gets to.
//! - It doesn't know where to shelter from the cold, so it has to be somewhere warm enough.
//! - A goose that's fed lays eggs in a nest wherever it's kept, also in winter.
//! - Nothing but walls and fences keeps it from walking off, and predators out.
//!
//! The land around tame animals stays loaded, so they live on where they are when the players are away.

use crate::animals::{Animal, FOOD_FEEDS, Kind, RESTLESS, SEES_PREY, is_clear};
use crate::ecology::{HUNGRY, Roamer};
use crate::food::Holder;
use crate::hash::HashSet;
use crate::nests::{CLUTCH, Nest};
use crate::paths::{self, Aim, Through};
use crate::senses::Creature;
use crate::{Block, DAY, Item, Sim, Sound, TICK, TICK_RATE};
use glam::{IVec3, Vec3, Vec3Swizzles};

/// Someone who holds out something to eat is followed from this near, until this near, and how fast, in blocks.
const COMES_FROM: f32 = 14.0;
const COMES_TO: f32 = 2.2;
const COMES: f32 = 3.2;
/// How far off fodder is found, and how far it's eaten from.
const FINDS_FODDER: f32 = 16.0;
const EATS_FROM: f32 = 1.5;
/// How many degrees too cold it is to die of it in a day.
const FREEZES: f32 = 8.0;
/// About how many days it is from one egg of a goose that's fed to the next.
const EGGS: f32 = 1.0;
/// A goose lays as long as it has at least this much food in it.
const LAYS: f32 = 0.5;
/// It makes another nest once it's this far from the one it has, in blocks.
const NEST_LEFT: f32 = 16.0;
/// How many seconds it is between its calls.
const HONKS: f32 = 60.0;

impl Kind {
    /// Whether it gets tame when it's fed.
    pub fn is_tamable(self) -> bool {
        matches!(self, Kind::Deer | Kind::Goose)
    }

    /// Whether it can be fed an item. Fiber is hay.
    pub fn likes(self, item: Item) -> bool {
        let any = matches!(item, Item::Fiber | Item::Grain | Item::DriedGrain | Item::Berries | Item::DriedBerries);
        let browses = matches!(item, Item::Mushroom | Item::DriedMushroom | Item::BirchBark);
        self.is_tamable() && any || self == Kind::Deer && browses
    }

    /// How cold a place can be for a tame one to stay well, in degrees.
    fn endures_cold(self) -> f32 {
        if self == Kind::Deer { -15.0 } else { -8.0 }
    }
}

impl Sim {
    /// Feed what's in hand to the animal that's looked at, which makes it tame. Returns whether it eats that at all.
    pub(crate) fn feed(&mut self, pressed: bool) -> bool {
        let Some(item) = self.inventory.held() else { return false };
        let Some(i) = self.animal_in_reach().filter(|&i| self.animals.all[i].kind.likes(item)) else { return false };
        let animal = &self.animals.all[i];
        let is_full = animal.life.tame && animal.food + FOOD_FEEDS > 1.0;
        if pressed && !is_full && self.inventory.take(item, 1) {
            let animal = &mut self.animals.all[i];
            animal.food = (animal.food + FOOD_FEEDS).min(1.0);
            (animal.life.tame, animal.fear, animal.asleep) = (true, 0.0, false);
            let at = animal.middle();
            self.hands.swing = Some(0.0);
            self.make_noise(Sound::Eat, at);
            self.keep_loaded();
        }
        true
    }

    /// A tame animal that's too cold gets weaker.
    pub(crate) fn chill_tame(&self, animal: &mut Animal) {
        let is_due = self.ticks.wrapping_add(animal.tag).is_multiple_of(TICK_RATE as u32);
        // What isn't loaded yet may be a warm room.
        if !is_due || !animal.life.tame || animal.is_dead() || !self.is_home_loaded(animal) {
            return;
        }
        let lacks = animal.kind.endures_cold() - self.feels(animal.middle());
        let seconds = TICK_RATE as f32 * TICK;
        animal.health -= animal.life.health(animal.kind) * (lacks / FREEZES).max(0.0) * seconds / DAY as f32;
    }

    /// Whether all that stays loaded around a tame animal already is.
    fn is_home_loaded(&self, animal: &Animal) -> bool {
        crate::crops::kept_around(animal.pos.floor().as_ivec3()).all(|pos| self.world.chunk(pos).is_some())
    }

    /// Go to whoever holds out something to eat, if it's tame: how it moves.
    pub(crate) fn follow_feeder(&self, animal: &mut Animal, others: &[Creature]) -> Option<Vec3> {
        if !animal.life.tame {
            return None;
        }
        let near = |c: &Creature| c.offers_to(animal.kind) && c.pos.distance(animal.pos) < COMES_FROM;
        let feeder = animal.nearest(others, near)?.pos;
        let to = (feeder - animal.pos).with_y(0.0);
        if to.length() < COMES_TO && (feeder.y - animal.pos.y).abs() < 2.0 {
            animal.turn_to(to);
            return Some(Vec3::ZERO);
        }
        let goal = || HashSet::from_iter([self.world.cell_under(feeder)]);
        if self.finds_way(animal, Aim::Player, (Through::Nothing, true), goal) != Some(true) {
            return None;
        }
        Some(animal.walk(&self.world, COMES))
    }

    /// Get to fodder and eat it, if it's hungry and there's a way: how a tame animal moves.
    pub(crate) fn eat_fodder(&mut self, animal: &mut Animal) -> Option<Vec3> {
        if animal.food >= HUNGRY {
            return None;
        }
        let (kind, pos) = (animal.kind, animal.pos);
        let far = |at: Vec3| (at - pos).with_y(0.0).length();
        let in_reach = |at: Vec3| far(at) < EATS_FROM && (at.y - pos.y).abs() < 2.0;
        let lying = self.drops.iter().position(|d| d.is_at_rest() && kind.likes(d.item) && in_reach(d.pos));
        if let Some(i) = lying {
            animal.turn_to((self.drops[i].pos - pos).with_y(0.0));
            if self.finishes_piece(animal) {
                self.make_noise(Sound::Eat, animal.middle());
                self.drops[i].batch.count -= 1;
                if self.drops[i].batch.count == 0 {
                    self.drops.remove(i);
                }
            }
            return Some(Vec3::ZERO);
        }
        let middle = |p: IVec3| p.as_vec3() + 0.5;
        let holds = |p: &IVec3| self.crates.get(p).is_some_and(|s| kind.likes(s.item));
        let stores = || self.crates.keys().copied().filter(holds);
        let nearest = stores().filter(|p| in_reach(middle(*p)));
        let nearest = nearest.min_by(|a, b| far(middle(*a)).total_cmp(&far(middle(*b))));
        if let Some(p) = nearest {
            animal.turn_to((middle(p) - pos).with_y(0.0));
            if self.finishes_piece(animal) {
                self.make_noise(Sound::Eat, animal.middle());
                self.lose_stored(Holder::Block(p));
            }
            return Some(Vec3::ZERO);
        }
        let goals = || {
            let near = |at: Vec3| at.distance(pos) < FINDS_FODDER;
            let drops = self.drops.iter().filter(|d| d.is_at_rest() && kind.likes(d.item) && near(d.pos));
            let crates = stores().filter(|p| near(middle(*p))).flat_map(paths::beside);
            drops.map(|d| d.cell()).chain(crates).collect()
        };
        if self.finds_way(animal, Aim::Store, (Through::Nothing, false), goals) != Some(true) {
            return None;
        }
        Some(animal.walk(&self.world, 1.5))
    }

    /// The threats that a tame animal sees. It knows that it's safe behind walls.
    pub(crate) fn in_sight(&self, animal: &Animal, threats: &[Creature]) -> Vec<Creature> {
        let from = animal.middle();
        let near = threats.iter().filter(|c| c.seen_at.distance(from) < SEES_PREY);
        near.filter(|c| is_clear(&self.world, from, c.seen_at)).copied().collect()
    }

    /// Tame geese stay on land, and for the winter, and lay all year.
    pub(crate) fn tick_tame_goose(&mut self, goose: &mut Animal, threats: &[Creature]) {
        (goose.nest, goose.until_flight) = (None, 0.0);
        let lays = !goose.is_young() && goose.food > LAYS;
        if lays && self.animals.random.next() < TICK / (EGGS * DAY as f32) && self.is_home_loaded(goose) {
            self.lay(goose);
        }
        if !(goose.food > RESTLESS && goose.kind.sleeps(self.hour(), goose.habit)) {
            self.speak_idly(goose, Sound::Honk, HONKS);
        }
        self.tick_prey(goose, threats);
    }

    /// Lay an egg in its nest, which it makes where it is if it has none near, unless that's full.
    fn lay(&mut self, goose: &mut Animal) {
        let p = (goose.pos + Vec3::Y * 0.1).floor().as_ivec3();
        let fits = self.world.at(p) == Some(Block::Air) && self.world.at(p - IVec3::Y).is_some_and(Block::is_level);
        let (time, ecology) = (self.time, &mut self.animals.ecology);
        if goose.life.id == 0 {
            ecology.last_id += 1;
            goose.life.id = ecology.last_id;
        }
        let old = ecology.nests.iter().position(|n| n.mother == goose.life.id);
        let is_near = |n: &Nest| n.place.is_some_and(|p| (p.as_vec3() + 0.5).distance(goose.pos) < NEST_LEFT);
        if let Some(i) = old.filter(|&i| is_near(&ecology.nests[i])) {
            let eggs = &mut ecology.nests[i].eggs;
            if eggs.len() < CLUTCH.into() {
                eggs.push(time);
            }
        } else if fits {
            if let Some(i) = old {
                ecology.old_nests.extend(ecology.nests.remove(i).place);
            }
            let nest = Nest::new(goose.kind, goose.life.id, goose.pos.floor().xz() + 0.5);
            ecology.nests.push(Nest { place: Some(p), built: true, eggs: vec![time], ..nest });
        }
    }

    /// Put one that was just born to a tame animal next to its mother. Returns whether there's room.
    pub(crate) fn bear_tame(&mut self, r: &Roamer) -> bool {
        let is_mother = |a: &&Animal| a.life.id > 0 && a.life.id == r.life.mother && !a.is_dead();
        let mother = self.animals.all.iter().find(is_mother).map(|a| a.pos);
        let place = mother.or_else(|| self.world.place_to_stand(Vec3::new(r.pos.x, 0.0, r.pos.y)));
        let Some(pos) = place else { return false };
        let mut young = Animal::at(r.kind, pos);
        (young.food, young.health, young.life) = (r.food, r.health, r.life);
        self.animals.all.push(young);
        true
    }
}
