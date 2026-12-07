//! Animals near the player: deer and hares to hunt, rats, and wolves that hunt deer, hares and the player.
//! `ecology` has those farther away.

use crate::body::{Body, GAP, STEP};
use crate::ecology::{EATS_BARK as HUNGRY_FOR_BARK, Ecology, HUNGRY, PECKISH, PLANT, Roamer, TREE, feast};
use crate::food::Batch;
use crate::generate;
use crate::hands::march;
use crate::item::{Cure, Item, Meat};
use crate::noise::hash01;
use crate::paths::{FEARS_FIRE, Paths, chew_time};
use crate::player::{GRAVITY, Input};
use crate::{Block, ChunkPos, Material, Sim, Sound, TICK, World};
use glam::{IVec3, Vec2, Vec3, Vec3Swizzles};
use std::collections::{HashMap, HashSet, VecDeque};

pub const KILLED_BY_WOLVES: &str = "Wolves killed you.";

/// How much health a bite takes, and how long a wolf backs off after one, in seconds.
const BITE: f32 = 11.0;
const BACK_OFF: f32 = 1.3;
/// How far a wolf bites, from its middle.
const BITE_REACH: f32 = 1.15;
/// How far it bites prey, from middle to middle.
const PREY_REACH: f32 = 1.5;
/// Below this much health, a wolf gives up.
const WOLF_GIVES_UP: f32 = 18.0;
/// How far a wolf sees prey, and the player by day, in blocks; how much health it bites off prey; and within how far
/// of it the pack eats what it kills.
const SEES_PREY: f32 = 26.0;
const SHUNS_PLAYER: f32 = 30.0;
const PREY_BITE: f32 = 16.0;
const SHARES: f32 = 16.0;
/// Animals farther than this from the player aren't simulated closely, and closer than that they are.
const GONE: f32 = 90.0;
const COMES: f32 = 80.0;
/// But they don't turn up closer than this.
const TURNS_UP: f32 = 24.0;
/// Ticks between looking for those that came close.
const COMES_TICKS: u32 = 30;
/// Ticks between bringing what they ate elsewhere up to date, in a few chunks.
const FORAGE_TICKS: u32 = 8;
/// How well fed animals are if nothing else is known.
const FED: f32 = 0.45;
/// How far off prey smells crops, and about how long it takes to eat one, in seconds.
const SMELLS_CROPS: f32 = 10.0;
const EATS_CROP: f32 = 4.0;
/// How full that makes it.
const CROP_FEEDS: f32 = 0.1;
/// The same for a plant and for the bark of a tree.
const EATS_PLANT: f32 = 2.5;
const EATS_BARK: f32 = 8.0;
/// With this much food in it, an animal doesn't eat.
const FULL: f32 = 0.97;
/// Seconds that it tries to get to something to eat, and after it ate, until it looks for more.
const MEAL: f32 = 20.0;
const LOOKS: f32 = 1.5;
/// Seconds that prey can run before it tires.
const STAMINA: f32 = 6.0;
/// A wolf this close to the player growls; farther off, it howls.
const GROWLS: f32 = 18.0;
/// Seconds between growls of a wolf, and between howls: the least and the most.
const GROWL_INTERVAL: (f32, f32) = (2.5, 6.0);
const HOWL_INTERVAL: (f32, f32) = (12.0, 30.0);
/// How far a wolf gets with a step that's heard, in blocks.
const WOLF_STRIDE: f32 = 1.5;
/// Seconds between the sounds of a wolf gnawing.
const GNAW_SOUND: f32 = 0.35;
/// Ticks between looking for a way to the player.
const PATH_TICKS: u32 = 40;
/// Seconds from an animal's death until only its meat is left.
pub const DYING: f32 = 2.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Hare,
    Rat,
    Deer,
    Wolf,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Hare, Kind::Rat, Kind::Deer, Kind::Wolf];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Hare => "hare",
            Kind::Rat => "rat",
            Kind::Deer => "deer",
            Kind::Wolf => "wolf",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    /// Width and height.
    pub fn size(self) -> (f32, f32) {
        match self {
            Kind::Hare => (0.4, 0.5),
            // Taller than it looks, so that it can be hit, also on top of snow.
            Kind::Rat => (0.4, 0.5),
            Kind::Deer => (0.8, 1.5),
            Kind::Wolf => (0.6, 0.9),
        }
    }

    pub fn health(self) -> f32 {
        match self {
            Kind::Hare => 8.0,
            Kind::Rat => 4.0,
            Kind::Deer => 45.0,
            Kind::Wolf => 50.0,
        }
    }

    fn meat(self) -> (Item, u32) {
        let (meat, count) = match self {
            Kind::Hare => (Meat::Game, 1),
            Kind::Rat => (Meat::Rat, 1),
            Kind::Deer => (Meat::Game, 4),
            Kind::Wolf => (Meat::Game, 2),
        };
        (Item::Meat(meat, Cure::Raw), count)
    }

    /// Blocks per second, at most. The player runs at 7.
    fn speed(self) -> f32 {
        match self {
            Kind::Hare => 8.5,
            Kind::Rat => 6.5,
            Kind::Deer => 8.0,
            Kind::Wolf => 7.6,
        }
    }

    /// A wolf gets two blocks up; others one, but not over a fence.
    fn jump_speed(self) -> f32 {
        if self == Kind::Wolf { 11.0 } else { 8.6 }
    }

    /// How much each layer of loose snow slows it down.
    fn slowed(self) -> f32 {
        match self {
            Kind::Hare => 0.02,
            Kind::Rat => 0.02,
            Kind::Deer => 0.06,
            Kind::Wolf => 0.035,
        }
    }
}

pub struct Animal {
    pub kind: Kind,
    /// The middle of its bottom.
    pub pos: Vec3,
    /// Where it was a tick ago, for drawing in between.
    pub previous_pos: Vec3,
    pub velocity: Vec3,
    /// Radians, like the player's.
    pub yaw: f32,
    pub health: f32,
    /// How far it has walked, for moving its legs.
    pub walked: f32,
    /// How long ago it was hit, in seconds.
    pub since_hit: f32,
    /// How long it has been dead, in seconds, if it is.
    pub dead_for: f32,
    /// How well fed it is, 0 to 1. At 0 it starves.
    pub food: f32,
    /// Whether wolves killed it, and left nothing.
    eaten: bool,
    on_ground: bool,
    /// Whether something was in its way last tick.
    blocked: bool,
    /// Where it's going, if it isn't after or away from something.
    heading: f32,
    /// Seconds until it picks another heading.
    until_turn: f32,
    /// Seconds that it keeps running away, or for a wolf, backs off.
    fear: f32,
    stamina: f32,
    /// What it's about to eat, and whether that's a tree.
    meal: Option<(IVec3, bool)>,
    /// Seconds until it looks for something else to eat.
    until_meal: f32,
    /// Where a wolf goes next on its way to the player, and for how many seconds it has.
    next: Option<(IVec3, f32)>,
    /// Seconds until a wolf howls or growls.
    until_voice: f32,
}

impl Animal {
    pub fn at(kind: Kind, pos: Vec3) -> Self {
        let pos = pos + Vec3::Y * GAP;
        Self {
            kind,
            pos,
            previous_pos: pos,
            velocity: Vec3::ZERO,
            yaw: 0.0,
            health: kind.health(),
            walked: 0.0,
            since_hit: f32::MAX,
            dead_for: 0.0,
            food: FED,
            eaten: false,
            on_ground: false,
            blocked: false,
            heading: 0.0,
            until_turn: 0.0,
            fear: 0.0,
            stamina: STAMINA,
            meal: None,
            until_meal: 0.0,
            next: None,
            until_voice: 0.0,
        }
    }

    /// What it's like from afar.
    fn roamer(&self) -> Roamer {
        Roamer { kind: self.kind, pos: self.pos.xz(), food: self.food, health: self.health, near: None }
    }

    pub fn is_dead(&self) -> bool {
        self.health <= 0.0
    }

    pub(crate) fn body(&self) -> Body {
        let (width, height) = self.kind.size();
        Body { pos: self.pos, width, height }
    }

    fn middle(&self) -> Vec3 {
        self.pos + Vec3::Y * self.kind.size().1 / 2.0
    }

    /// Move for a tick, with the horizontal velocity it wants.
    fn step(&mut self, world: &World, wanted: Vec3, may_jump: bool) {
        self.previous_pos = self.pos;
        self.since_hit += TICK;
        let cell = (self.pos + Vec3::Y * 0.3).floor().as_ivec3();
        // Where it isn't loaded yet, it waits.
        if world.at(cell).is_none() {
            return;
        }
        self.climb_out(world);
        let swimming = world.at(cell).is_some_and(Block::is_water);
        let layers = [self.pos, self.pos - Vec3::Y * 0.1]
            .iter()
            .find_map(|p| world.snow_at(p.floor().as_ivec3()).filter(|s| !s.1))
            .map_or(0.0, |s| f32::from(s.0));
        let slow = if swimming { 0.35 } else { 1.0 - self.kind.slowed() * layers };
        let blend = 1.0 - (-TICK * if self.on_ground { 12.0 } else { 6.0 }).exp();
        let change = (wanted * slow - self.velocity) * blend;
        self.velocity += change.with_y(0.0);
        if self.blocked && may_jump && (self.on_ground || swimming) {
            self.velocity.y = self.kind.jump_speed();
        } else if swimming {
            self.velocity.y += (1.5 - self.velocity.y) * (1.0 - (-8.0 * TICK).exp());
        } else {
            self.velocity.y = (self.velocity.y - GRAVITY * TICK).max(-50.0);
        }

        let moving = self.velocity * TICK;
        self.on_ground = false;
        self.blocked = false;
        for axis in [1, 0, 2] {
            let mut free = self.body().free_distance(world, axis, moving[axis]);
            if axis != 1 && free != moving[axis] && self.on_ground {
                free = self.step_up(world, axis, moving[axis], free);
            }
            self.pos[axis] += free;
            if free != moving[axis] {
                self.on_ground |= axis == 1 && moving.y < 0.0;
                // Not for brushing along something.
                self.blocked |= axis != 1 && wanted[axis].abs() > 0.4 * wanted.length();
                self.velocity[axis] = 0.0;
            }
        }
        let moved = (self.pos - self.previous_pos).with_y(0.0);
        self.walked += moved.length();
        if wanted.length() > 0.1 {
            self.turn_to(wanted);
        }
    }

    fn step_up(&mut self, world: &World, axis: usize, wanted: f32, moved: f32) -> f32 {
        let start = self.pos;
        self.pos.y += self.body().free_distance(world, 1, STEP);
        let further = self.body().free_distance(world, axis, wanted);
        if further.abs() <= moved.abs() {
            self.pos = start;
            return moved;
        }
        self.pos[axis] += further;
        self.pos.y += self.body().free_distance(world, 1, start.y - self.pos.y);
        self.pos[axis] = start[axis];
        further
    }

    /// Out of snow that fell on it, or anything else it ended up in.
    fn climb_out(&mut self, world: &World) {
        let start = self.pos.y;
        for i in 0..=24 {
            if i > 0 {
                self.pos.y = ((start * 8.0).floor() + i as f32) / 8.0 + GAP;
            }
            if self.body().touched(world).is_empty() {
                return;
            }
        }
        self.pos.y = start;
    }

    fn turn_to(&mut self, direction: Vec3) {
        let to = direction.x.atan2(-direction.z);
        let pi = std::f32::consts::PI;
        let turn = (to - self.yaw + pi).rem_euclid(2.0 * pi) - pi;
        self.yaw += turn * (1.0 - (-10.0 * TICK).exp());
    }

    /// What it goes to eat, if anything.
    fn meal(&mut self, world: &World) -> Option<(IVec3, bool)> {
        self.until_meal -= TICK;
        // Also if it can't get there.
        if self.until_meal <= 0.0 || (self.meal.is_none() && self.until_meal < MEAL - LOOKS) {
            let was = self.meal.take();
            self.until_meal = MEAL;
            if self.food < FULL {
                let deepest = (self.kind.digs() / 2.0) as u8;
                self.meal = world.forage_near(self.pos, deepest, self.food < HUNGRY_FOR_BARK);
            }
            // It gives up on it for a while.
            if was.is_some() && was == self.meal {
                self.meal = None;
            }
        }
        self.meal
    }

    /// Go the way it's heading, turning where it can't go on or at water.
    fn wander(&mut self, world: &World, speed: f32, random: &mut Random) -> Vec3 {
        let ahead = |heading: f32| Vec3::new(heading.sin(), 0.0, -heading.cos());
        let next = (self.pos + ahead(self.heading) * 1.2).floor().as_ivec3();
        let wet = (-1..=0).any(|dy| world.at(next + IVec3::Y * dy).is_some_and(Block::is_water));
        self.until_turn -= TICK;
        if self.until_turn <= 0.0 || ((self.blocked && self.on_ground) || wet) && self.until_turn < 2.0 {
            self.heading += if self.until_turn <= 0.0 { random.between(-1.5, 1.5) } else { random.between(1.0, 2.5) };
            self.until_turn = random.between(2.2, 5.0);
        }
        ahead(self.heading) * speed
    }

    /// Run from a point.
    fn flee(&mut self, world: &World, from: Vec3, speed: f32, random: &mut Random) -> Vec3 {
        let away = self.pos - from;
        // Something in the way has priority for a moment.
        if self.until_turn <= 2.0 || self.until_turn > 2.8 {
            self.heading = away.x.atan2(-away.z) + random.between(-0.3, 0.3);
            self.until_turn = 2.0;
        }
        if self.blocked && self.velocity.y < 1.0 && self.until_turn <= 2.0 {
            self.heading += if random.next() < 0.5 { 1.3 } else { -1.3 };
            self.until_turn = 2.8;
        }
        let until_turn = self.until_turn - TICK;
        let wanted = self.wander(world, speed, random);
        self.until_turn = until_turn;
        wanted
    }
}

pub(crate) struct Random(pub u32);

impl Random {
    /// From 0 up to 1.
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(1);
        hash01(0xA11, self.0 as i32, 5)
    }

    pub fn between(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.next()
    }
}

pub struct Animals {
    pub all: Vec<Animal>,
    /// Whether there are others than these, and they live as populations.
    pub spawning: bool,
    /// Those far from the player.
    pub ecology: Ecology,
    random: Random,
    /// For sounds, so that they change nothing else.
    voices: Random,
    paths: Paths,
    until_paths: u32,
    until_comes: u32,
    /// How far through blocks wolves are, 0 to 1.
    chewed: HashMap<IVec3, f32>,
}

impl Animals {
    pub(crate) fn new(seed: u32) -> Self {
        Self {
            all: Vec::new(),
            spawning: true,
            ecology: Ecology::new(seed),
            random: Random(0),
            voices: Random(0),
            paths: Paths::default(),
            until_paths: 0,
            until_comes: 0,
            chewed: HashMap::new(),
        }
    }

    fn living(&self) -> impl Iterator<Item = &Animal> {
        self.all.iter().filter(|a| !a.is_dead())
    }

    /// Nothing moves: for drawing while time stands still.
    pub fn hold_still(&mut self) {
        for animal in &mut self.all {
            animal.previous_pos = animal.pos;
        }
    }

    pub(crate) fn overlap(&self, cell: IVec3) -> bool {
        self.living().any(|a| a.body().overlaps(cell))
    }
}

/// Whether nothing solid is between two points.
fn is_clear(world: &World, from: Vec3, to: Vec3) -> bool {
    let (direction, distance) = ((to - from).normalize_or_zero(), from.distance(to));
    !march(from, direction, distance).any(|s| world.at(s.pos).is_none_or(Block::is_solid))
}

/// How much a hit hurts, and how far it reaches.
fn hit_with(weapon: Option<Item>) -> (f32, f32) {
    match weapon {
        Some(Item::Spear) => (20.0, 4.0),
        Some(Item::Hatchet) => (14.0, 3.0),
        _ => (5.0, 3.0),
    }
}

impl Sim {
    /// Whether wolves hunt now: at night, and in storms.
    pub fn wolves_hunt(&self) -> bool {
        self.is_night() || self.snowfall() > 0.6
    }

    /// The bottoms of the fires that wolves fear. Coals aren't.
    fn burning(&self) -> impl Iterator<Item = Vec3> {
        self.fires.iter().filter(|f| *f.1 > 0.0).map(|(f, _)| f.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
    }

    pub(crate) fn tick_animals(&mut self, input: &Input) {
        if self.animals.spawning {
            self.tick_populations();
        }
        let player = self.player.pos;
        let hunting = self.wolves_hunt();
        if self.animals.until_paths == 0 {
            self.animals.until_paths = PATH_TICKS;
            let near = |a: &&Animal| a.kind == Kind::Wolf && a.pos.distance(player) < 24.0;
            let wolves: Vec<_> = self.animals.living().filter(near).map(|a| a.pos).collect();
            let fires: Vec<_> = self.burning().collect();
            self.animals.paths =
                if wolves.is_empty() { Paths::default() } else { Paths::to(&self.world, player, &wolves, &fires) };
        }
        self.animals.until_paths -= 1;

        // Prey hears running from farther.
        let noise = match () {
            _ if input.walk == glam::Vec2::ZERO => 5.0,
            _ if input.run => 14.0,
            _ => 9.0,
        };
        let wolves: Vec<_> = self.animals.living().filter(|a| a.kind == Kind::Wolf).map(|a| a.pos).collect();
        let living = self.animals.all.iter().enumerate().filter(|(_, a)| !a.is_dead() && a.kind.is_game());
        let prey: Vec<_> = living.map(|(i, a)| (i, a.middle())).collect();
        let mut bitten = Vec::new();
        let mut all = std::mem::take(&mut self.animals.all);
        for animal in &mut all {
            if animal.is_dead() {
                animal.dead_for += TICK;
                // It slides to a stop.
                animal.step(&self.world, Vec3::ZERO, false);
                if animal.dead_for >= DYING && !animal.eaten {
                    let (meat, count) = animal.kind.meat();
                    self.drop_item(meat, Batch { rot: 0.0, count }, animal.pos + Vec3::Y * 0.2);
                }
            } else if animal.kind == Kind::Wolf {
                let walked = animal.walked;
                bitten.extend(self.tick_wolf(animal, hunting, &wolves, &prey));
                if (walked / WOLF_STRIDE).floor() != (animal.walked / WOLF_STRIDE).floor()
                    && let Some(material) = Material::underfoot(&self.world, animal.pos)
                {
                    self.make_noise(Sound::Paw(material), animal.pos);
                }
            } else {
                self.tick_prey(animal, noise, &wolves);
            }
        }
        for i in bitten {
            let prey = &mut all[i];
            if prey.is_dead() {
                continue;
            }
            prey.health -= PREY_BITE;
            prey.since_hit = 0.0;
            prey.eaten = prey.is_dead();
            let (kind, pos, killed) = (prey.kind, prey.middle(), prey.eaten);
            self.make_noise(Sound::Bite, pos);
            if killed {
                let pack = |a: &&mut Animal| a.kind == Kind::Wolf && !a.is_dead() && a.pos.distance(pos) < SHARES;
                let mut pack: Vec<_> = all.iter_mut().filter(pack).collect();
                // Those who need it most first.
                pack.sort_by(|a, b| a.food.total_cmp(&b.food));
                feast(kind, pack.into_iter().map(|a| &mut a.food));
            }
        }
        let far = &mut self.animals.ecology.roamers;
        let spawning = self.animals.spawning;
        all.retain(|a| {
            // However far it is, so that its meat isn't lost.
            if a.is_dead() {
                return a.dead_for < DYING;
            }
            let stays = a.pos.xz().distance(player.xz()) < GONE;
            if !stays && spawning {
                far.push(a.roamer());
            }
            stays
        });
        self.animals.all = all;
    }

    fn tick_prey(&mut self, animal: &mut Animal, noise: f32, wolves: &[Vec3]) {
        let crop = self.crop_near(animal.pos, SMELLS_CROPS).filter(|_| animal.fear <= 0.0);
        let random = &mut self.animals.random;
        let player = self.player.pos;
        let noise = match animal.kind {
            Kind::Hare => noise * 0.7,
            Kind::Rat => noise * 0.4,
            _ => noise,
        };
        let wolf = wolves.iter().copied().find(|w| w.distance(animal.pos) < 9.0);
        if wolf.is_some() || player.distance(animal.pos) < noise {
            animal.fear = animal.fear.max(3.0);
        }
        animal.fear -= TICK;
        let meal = if animal.fear <= 0.0 && crop.is_none() { animal.meal(&self.world) } else { None };
        let wanted = if animal.fear > 0.0 {
            animal.stamina = (animal.stamina - TICK).max(0.0);
            let speed = if animal.stamina > 0.0 { animal.kind.speed() } else { 4.6 };
            animal.flee(&self.world, wolf.unwrap_or(player), speed, random)
        } else if let Some(crop) = crop {
            animal.stamina = (animal.stamina + 0.3 * TICK).min(STAMINA);
            let to = crop.as_vec3() + Vec3::new(0.5, 0.0, 0.5) - animal.pos;
            if to.length() > 0.9 {
                to.with_y(0.0).normalize_or_zero() * 1.2
            } else {
                if random.next() < TICK / EATS_CROP {
                    self.world.set(crop, self.world.left_without(crop));
                    animal.food = (animal.food + CROP_FEEDS).min(1.0);
                }
                Vec3::ZERO
            }
        } else if let Some((p, is_tree)) = meal {
            animal.stamina = (animal.stamina + 0.3 * TICK).min(STAMINA);
            let to = (p.as_vec3() + Vec3::new(0.5, 0.0, 0.5) - animal.pos).with_y(0.0);
            let (reach, time, feeds) = if is_tree { (1.4, EATS_BARK, TREE) } else { (0.8, EATS_PLANT, PLANT) };
            if to.length() > reach {
                to.normalize_or_zero() * 1.2
            } else {
                animal.turn_to(to);
                if random.next() < TICK / time {
                    self.world.eat(p, is_tree);
                    let needs = animal.kind.grazes() * animal.kind.endures();
                    animal.food = (animal.food + feeds / needs).min(1.0);
                    animal.meal = None;
                }
                Vec3::ZERO
            }
        } else {
            animal.stamina = (animal.stamina + 0.3 * TICK).min(STAMINA);
            // It grazes about half of the time.
            let grazing = (animal.heading * 7.0).sin() > 0.0;
            let wanted = animal.wander(&self.world, 1.2, random);
            if grazing { Vec3::ZERO } else { wanted }
        };
        animal.step(&self.world, wanted, true);
    }

    /// Returns which prey it bit, if it did.
    fn tick_wolf(&mut self, wolf: &mut Animal, hunting: bool, pack: &[Vec3], prey: &[(usize, Vec3)]) -> Option<usize> {
        let player = self.player.pos;
        let to = (player - wolf.pos).with_y(0.0);
        let distance = to.length();
        let speed = wolf.kind.speed();
        wolf.fear -= TICK;
        let fire = self.burning().min_by(|a, b| a.distance(wolf.pos).total_cmp(&b.distance(wolf.pos)));
        if let Some(fire) = fire.filter(|f| f.distance(wolf.pos) < FEARS_FIRE) {
            let wanted = wolf.flee(&self.world, fire, speed, &mut self.animals.random);
            wolf.step(&self.world, wanted, true);
            return None;
        }
        // Even by day, or when they're fed, those that were just hurt fight back.
        let provoked = wolf.since_hit <= 20.0 || distance <= 4.0;
        let gives_up = wolf.health < WOLF_GIVES_UP;
        if !gives_up && !provoked && wolf.food < PECKISH {
            let from = wolf.middle();
            let nearest = prey.iter().min_by(|a, b| a.1.distance(from).total_cmp(&b.1.distance(from)));
            // Those by a fire are safe too.
            let safe = |p: Vec3| self.burning().any(|f| f.distance(p) < FEARS_FIRE);
            let nearest = nearest.filter(|p| p.1.distance(from) < distance.min(SEES_PREY) && !safe(p.1));
            if let Some(&(i, at)) = nearest {
                return self.chase(wolf, at).then_some(i);
            }
        }
        if gives_up || !(provoked || hunting && wolf.food < HUNGRY) {
            let random = &mut self.animals.random;
            let wanted = if distance < SHUNS_PLAYER || gives_up {
                wolf.flee(&self.world, player, speed * 0.8, random)
            } else if wolf.food < PECKISH {
                // There's nothing to hunt here.
                wolf.flee(&self.world, player, 3.0, random)
            } else {
                wolf.wander(&self.world, 1.8, random)
            };
            wolf.step(&self.world, wanted, true);
            return None;
        }
        self.speak(wolf, distance);
        if wolf.fear <= 0.0 && self.bite(wolf) {
            wolf.fear = BACK_OFF;
        }
        let direction = to.normalize_or_zero();
        let around = Vec3::new(-direction.z, 0.0, direction.x);
        let around = if wolf.heading.sin() > 0.0 { around } else { -around };
        let mut may_jump = true;
        // In the middle of a jump, or over an edge, it goes on to where it was going.
        wolf.next = match self.animals.paths.next(wolf.pos) {
            Some(next) => Some((next, 0.0)),
            None => wolf.next.map(|(next, time)| (next, time + TICK)).filter(|n| n.1 < 1.5),
        };
        let mut wanted = match wolf.next.map(|n| n.0) {
            _ if wolf.fear > 0.0 => (around - direction * 0.8) * speed * 0.6,
            Some(next) => {
                let center = next.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
                if self.world.at(next).is_some_and(Block::is_solid) {
                    may_jump = next.y as f32 > wolf.pos.y + 0.9;
                    if wolf.middle().distance(center + Vec3::Y * 0.5) < 1.9 {
                        self.chew(next);
                    }
                }
                let to = (center - wolf.pos).with_y(0.0);
                // Right up.
                wolf.blocked |= to.length() < 0.5 && center.y > wolf.pos.y + 0.9;
                // All the way to the player, not the middle of where they stand.
                if to.length() < 0.3 && distance < 1.5 { direction * speed } else { to.normalize_or_zero() * speed }
            }
            // It can't get there, so it prowls around, waiting.
            None if distance < 9.0 => {
                (around + direction * (distance - 6.0).clamp(-1.0, 1.0) * 0.5).normalize_or_zero() * 2.5
            }
            None => {
                if wolf.blocked && wolf.on_ground {
                    wolf.until_turn = 1.0;
                }
                wolf.until_turn -= TICK;
                if wolf.until_turn > 0.0 { (around + direction * 0.3) * speed } else { direction * speed }
            }
        };
        if distance < 0.8 && (player.y - wolf.pos.y).abs() < 1.0 && wolf.fear <= 0.0 {
            wanted = Vec3::ZERO;
            wolf.turn_to(to);
        }
        for other in pack {
            let apart = (wolf.pos - *other).with_y(0.0);
            if apart.length() < 0.9 {
                wanted += apart.normalize_or_zero() * 2.0;
            }
        }
        // Along the edge of where a fire scares it, but not in.
        if let Some(fire) = fire.filter(|f| f.distance(wolf.pos) < FEARS_FIRE + 0.5) {
            let inward = (fire - wolf.pos).with_y(0.0).normalize_or_zero();
            wanted -= inward * wanted.dot(inward).max(0.0);
        }
        wolf.step(&self.world, wanted, may_jump);
        None
    }

    /// Run after prey whose middle is here. Returns whether it got to bite it.
    fn chase(&mut self, wolf: &mut Animal, prey: Vec3) -> bool {
        let to = prey - wolf.middle();
        let direction = to.with_y(0.0).normalize_or_zero();
        let around = Vec3::new(-direction.z, 0.0, direction.x) * wolf.heading.sin().signum();
        // Around what it can't get over.
        if wolf.blocked && wolf.on_ground {
            wolf.until_turn = 0.6;
        }
        wolf.until_turn -= TICK;
        let way = if wolf.until_turn > 0.0 { (around + direction * 0.5).normalize_or_zero() } else { direction };
        wolf.step(&self.world, way * wolf.kind.speed(), true);
        let bites = wolf.fear <= 0.0 && to.length() < PREY_REACH && is_clear(&self.world, wolf.middle(), prey);
        if bites {
            wolf.fear = BACK_OFF;
        }
        bites
    }

    /// Now and then. Nothing keeps a wolf from sneaking up on the player.
    fn speak(&mut self, wolf: &mut Animal, distance: f32) {
        wolf.until_voice -= TICK;
        if wolf.until_voice > 0.0 {
            return;
        }
        let near = distance < GROWLS;
        let (sound, (least, most)) = if near { (Sound::Growl, GROWL_INTERVAL) } else { (Sound::Howl, HOWL_INTERVAL) };
        wolf.until_voice = self.animals.voices.between(least, most);
        self.make_noise(sound, wolf.middle());
    }

    /// Bite the player, if they're in reach. Returns whether they were.
    fn bite(&mut self, wolf: &Animal) -> bool {
        let (body, from) = (self.player.body(), wolf.middle());
        let nearest = from.clamp(body.min(), body.max());
        if from.distance(nearest) > BITE_REACH || !is_clear(&self.world, from, nearest) {
            return false;
        }
        self.vitals.health = (self.vitals.health - BITE).max(0.0);
        self.since_hurt = 0.0;
        self.make_noise(Sound::Bite, from);
        self.player.velocity += (self.player.pos - wolf.pos).with_y(0.0).normalize_or_zero() * 4.0;
        true
    }

    /// Dig or gnaw through a block.
    fn chew(&mut self, p: IVec3) {
        let Some(time) = chew_time(&self.world, p) else { return };
        let progress = self.animals.chewed.entry(p).or_default();
        let before = *progress;
        *progress += TICK / time;
        let after = *progress;
        let gnaws = |progress: f32| (progress * time / GNAW_SOUND).floor();
        let block = self.world.at(p).unwrap_or_default();
        if after >= 1.0 {
            self.block_noise(Sound::Break, block, p);
        } else if gnaws(before) != gnaws(after) {
            self.block_noise(Sound::Dig, block, p);
        }
        if after >= 1.0 {
            self.animals.chewed.remove(&p);
            self.animals.until_paths = 0;
            let above = self.world.break_block(p);
            self.fires.remove(&p);
            self.world.topple(above);
        }
    }

    /// The animal the player is looking at, if they can reach it: where it is in `animals.all`.
    pub fn animal_in_reach(&self) -> Option<usize> {
        let (eye, direction) = (self.player.eye(1.0), self.player.look_direction());
        let alive = self.animals.all.iter().enumerate().filter(|(_, a)| !a.is_dead());
        let hits = alive.filter_map(|(i, a)| Some((i, a.body().hit(eye, direction)?)));
        let (i, distance) = hits.min_by(|a, b| a.1.total_cmp(&b.1))?;
        let (_, reach) = hit_with(self.inventory.weapon());
        (distance <= reach && is_clear(&self.world, eye, eye + direction * distance)).then_some(i)
    }

    /// Hit an animal.
    pub(crate) fn strike(&mut self, i: usize) {
        let weapon = self.inventory.weapon();
        let (damage, _) = hit_with(weapon);
        if let Some(weapon) = weapon {
            self.inventory.wear(weapon, 1);
        }
        let away = self.player.look_direction().with_y(0.0).normalize_or_zero();
        let animal = &mut self.animals.all[i];
        animal.health -= damage;
        animal.since_hit = 0.0;
        animal.velocity += away * 5.0 + Vec3::Y * 3.0;
        animal.fear = if animal.kind == Kind::Wolf { 0.4 } else { 6.0 };
        let (kind, at) = (animal.kind, animal.middle());
        self.make_noise(Sound::Strike, at);
        if kind == Kind::Wolf {
            self.make_noise(Sound::Yelp, at);
        }
    }

    /// Let animals everywhere live on, and bring those that came close.
    fn tick_populations(&mut self) {
        let player = self.player.pos.xz();
        let hunted = self.wolves_hunt();
        let Animals { all, ecology, .. } = &mut self.animals;
        if ecology.is_due(self.time) {
            // Those nearby eat and breed like any others.
            let living: Vec<usize> = (0..all.len()).filter(|&i| !all[i].is_dead()).collect();
            let near = living.iter().map(|&i| Roamer { near: Some(i), ..all[i].roamer() });
            ecology.roamers.extend(near);
            for (p, is_tree) in self.world.forage.left_behind.drain(..) {
                ecology.count_eaten(p, is_tree);
            }
            ecology.advance(player, self.time, hunted);
            self.world.forage.shares = ecology.eaten();
            ecology.roamers.retain(|r| {
                let Some(i) = r.near else { return true };
                all[i].food = r.food;
                all[i].health = if r.food > 0.0 { r.health } else { 0.0 };
                false
            });
        }
        if self.ticks.is_multiple_of(FORAGE_TICKS) {
            self.world.tick_forage();
        }
        self.animals.until_comes = self.animals.until_comes.saturating_sub(1);
        if self.animals.until_comes > 0 {
            return;
        }
        self.animals.until_comes = COMES_TICKS;
        let mut far = std::mem::take(&mut self.animals.ecology.roamers);
        far.retain(|r| !self.comes(r, player));
        self.animals.ecology.roamers = far;
    }

    /// Put an animal where it is, if it's close to the player, and there's room. Returns whether it was.
    fn comes(&mut self, r: &Roamer, player: Vec2) -> bool {
        if r.pos.distance(player) > COMES {
            return false;
        }
        let random = &mut self.animals.random;
        let offset = Vec2::new(random.between(-5.0, 5.0), random.between(-5.0, 5.0));
        let heading = random.between(0.0, std::f32::consts::TAU);
        let at = r.pos + offset;
        let distance = at.distance(player);
        if !(TURNS_UP..GONE).contains(&distance) {
            return false;
        }
        let Some(pos) = self.world.place_to_stand(Vec3::new(at.x, 0.0, at.y)) else { return false };
        let until_voice = self.animals.voices.between(0.0, HOWL_INTERVAL.1);
        let animal =
            Animal { heading, yaw: heading, until_voice, food: r.food, health: r.health, ..Animal::at(r.kind, pos) };
        self.animals.all.push(animal);
        true
    }
}

impl World {
    /// Somewhere natural for an animal to be, in a column.
    fn place_to_stand(&self, at: Vec3) -> Option<Vec3> {
        let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
        self.chunk(ChunkPos::of_block(x, z))?;
        let ground = generate::ground(self.seed(), x, z);
        let free = |y: i32| self.block(x, y, z).is_some_and(|b| !b.is_solid() && !b.is_water());
        let y = (ground + 1..ground + 8).find(|&y| free(y) && free(y + 1))?;
        let on = self.block(x, y - 1, z)?;
        let natural = on.is_solid() && !on.is_leaves() && !on.is_log() && !self.is_placed(IVec3::new(x, y - 1, z));
        let height = self.standing_height(x, y, z);
        natural.then(|| Vec3::new(x as f32 + 0.5, y as f32 + height, z as f32 + 0.5))
    }

    /// Remove a block, and what lay on it. Returns the cell above.
    fn break_block(&mut self, p: IVec3) -> IVec3 {
        self.set(p, self.left_without(p));
        let above = p + IVec3::Y;
        let mut lying = above;
        // Grass can be two blocks high.
        while self.at(lying).is_some_and(|b| b.is_plant() || b.is_thin_snow()) {
            self.set(lying, Block::Air);
            lying += IVec3::Y;
        }
        above
    }

    /// Let what was built from here up come down by a block, if too little is left under it.
    fn topple(&mut self, start: IVec3) {
        const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
        // Anything bigger is sturdy.
        const MOST: usize = 64;
        // How many blocks each one on the ground holds up.
        const CARRIES: usize = 5;
        if !self.is_placed(start) {
            return;
        }
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some(p) = queue.pop_front() {
            for next in SIDES.map(|side| p + side) {
                if next.y >= start.y && self.is_placed(next) && seen.insert(next) {
                    queue.push_back(next);
                }
            }
            if seen.len() > MOST {
                return;
            }
        }
        let stands = |p: &IVec3| {
            let below = *p - IVec3::Y;
            !seen.contains(&below) && self.at(below).is_none_or(Block::is_solid)
        };
        if seen.iter().filter(|p| stands(p)).count() * CARRIES >= seen.len() {
            return;
        }
        let mut falling: Vec<_> = seen.into_iter().collect();
        falling.sort_by_key(|p| p.y);
        for p in falling {
            let block = self.at(p).unwrap_or_default();
            // What's already on the ground is crushed.
            if !self.at(p - IVec3::Y).is_none_or(Block::is_solid) {
                self.set(p - IVec3::Y, block);
            }
            self.set(p, Block::Air);
        }
    }
}
