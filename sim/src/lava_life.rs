//! What lives in lava: open lava near a player makes them, the more there is the more of them, up to a few. They aren't animals:
//! they don't eat, sleep or breed, and are gone once nobody is near. Before one comes up, the lava glows and bubbles there for a
//! moment. When the lava around one turns to rock, that's its end.
//!
//! Magma worms never leave the lava. They swim to whoever is by it, rear up, and lunge. They're too thick for channels that are one
//! block wide, and don't get under a roof.
//!
//! Obsidian crabs climb out, and go for whoever is near. They chew through what lava turns into, and so may let it out, but not
//! through brick or anything else that's built.

use crate::animals::{Animal, Biter, Kind, bites_through};
use crate::damage::{Harm, Victim};
use crate::dragons::{Attack, Strike};
use crate::jobs::Job;
use crate::noise::hash01;
use crate::senses::Creature;
use crate::{Block, Material, Point, Sim, Sound, TICK, World};
use glam::{IVec3, Vec3};

pub(crate) const KILLED_BY_WORM: &str = "A magma worm killed you.";
pub(crate) const KILLED_BY_CRAB: &str = "An obsidian crab killed you.";

/// How many blocks of open lava there are for each that comes, and how many come at most to one player.
const LAVA_FOR_EACH: usize = 40;
const MOST: usize = 8;
/// How far lava counts for a player, to each side and up or down, in blocks.
const AROUND: IVec3 = IVec3::new(16, 8, 16);
/// How near to one they come up at least, and how far off they're gone again.
const NOT_NEAR: f32 = 4.0;
const GONE: f32 = 40.0;
/// About every how many seconds one comes, while there are too few, and how many of them are worms.
const EVERY: f32 = 5.0;
const WORMS: f32 = 0.6;
/// How many seconds it bubbles until one is up.
pub const RISES: f32 = 2.2;

/// How far they notice players, in blocks.
const NOTICES: f32 = 18.0;
/// How fast a worm swims, in blocks per second, and how far under the top of the lava its belly is.
pub(crate) const SWIMS: f32 = 4.2;
const DRAFT: f32 = 0.45;
/// How much health a lunge takes, how far it reaches from the worm's middle, from how far off it rears up for one, and how many
/// seconds it stays away after that. Rearing up takes as long as a skeleton's blow does to come down.
pub(crate) const LUNGE: f32 = 24.0;
const LUNGES: f32 = 2.9;
const LUNGES_FROM: f32 = 2.6;
const BACKS_OFF: f32 = 2.4;
/// The same for a crab, which only pinches.
pub(crate) const PINCH: f32 = 12.0;
const PINCHES: f32 = 1.4;
const PINCHES_EVERY: f32 = 1.1;
/// How many seconds it takes a crab to chew through a block.
const CHEWS: f32 = 1.6;

/// How many there may be around a player with so many blocks of open lava.
fn how_many(open: usize) -> usize {
    (open / LAVA_FOR_EACH).min(MOST)
}

/// Whether crabs chew through it: what lava turns into, and what's left of that.
fn is_chewed(block: Block) -> bool {
    matches!(block, Block::Basalt | Block::Obsidian | Block::Scoria | Block::BlackSand)
}

impl Kind {
    pub fn is_of_lava(self) -> bool {
        matches!(self, Kind::MagmaWorm | Kind::ObsidianCrab)
    }
}

impl World {
    /// Whether it's lava with nothing solid over it.
    fn is_open_lava(&self, p: IVec3) -> bool {
        self.at(p) == Some(Block::Lava) && self.at(p + IVec3::Y).is_some_and(Block::lets_lava_in)
    }

    /// Whether a worm fits there: in open lava that's two blocks wide both ways.
    fn fits_worm(&self, p: IVec3) -> bool {
        let is_square = |(x, z): (i32, i32)| {
            [(0, 0), (x, 0), (0, z), (x, z)].into_iter().all(|(x, z)| self.is_open_lava(p + IVec3::new(x, 0, z)))
        };
        [(1, 1), (1, -1), (-1, 1), (-1, -1)].into_iter().any(is_square)
    }

    /// The open lava around somewhere.
    fn open_lava(&self, at: IVec3) -> Vec<IVec3> {
        let columns = (-AROUND.x..=AROUND.x).flat_map(|x| (-AROUND.z..=AROUND.z).map(move |z| (x, z)));
        let cells = columns.flat_map(|(x, z)| (-AROUND.y..=AROUND.y).map(move |y| at + IVec3::new(x, y, z)));
        cells.filter(|&p| self.is_open_lava(p)).collect()
    }
}

impl Animal {
    /// One that's about to come up out of a cell of lava.
    fn of_lava(kind: Kind, p: IVec3) -> Self {
        let mut animal = Self::at(kind, Point::from(p.as_vec3() + Vec3::new(0.5, 1.0 - DRAFT, 0.5)));
        (animal.stands, animal.until_turn) = (0.0, CHEWS);
        animal
    }
}

impl Sim {
    /// Have some come where there's lava around players, and those go that nobody is near.
    pub(crate) fn spawn_from_lava(&mut self) {
        let players: Vec<_> = self.those_up().map(|p| p.player.pos).collect();
        let is_near = |a: &Animal, far: f32| players.iter().any(|p| p.distance(a.pos) < far);
        for animal in self.animals.all.iter_mut().filter(|a| a.kind.is_of_lava() && !a.is_dead()) {
            animal.fell_apart = !is_near(animal, GONE);
        }
        // Lava is only by hearts, or where they were.
        let by_heart = |p: &Point| self.world.hearts_of(true).iter().any(|h| p.distance(h.as_vec3()) < 90.0);
        let by_lava: Vec<_> = players.iter().copied().enumerate().filter(|(_, p)| by_heart(p)).collect();
        for (i, player) in by_lava {
            let random = |salt: u32| hash01(self.world.seed() ^ 0x1A7A ^ salt, self.ticks as i32, i as i32);
            if random(0) > Job::LavaLife.seconds() / EVERY {
                continue;
            }
            let open = self.world.open_lava(player.floor().as_ivec3());
            let is_one = |a: &&Animal| a.kind.is_of_lava() && a.pos.distance(player) < NOTICES + 6.0;
            if self.animals.living().filter(is_one).count() >= how_many(open.len()) {
                continue;
            }
            let kind = if random(1) < WORMS { Kind::MagmaWorm } else { Kind::ObsidianCrab };
            let fits = |p: &&IVec3| {
                player.distance(p.as_vec3() + 0.5) > NOT_NEAR && (kind != Kind::MagmaWorm || self.world.fits_worm(**p))
            };
            let places: Vec<_> = open.iter().filter(fits).collect();
            if let Some(&&p) = places.get((random(2) * places.len() as f32) as usize) {
                self.animals.all.push(Animal::of_lava(kind, p));
                self.make_noise(Sound::Hiss, Point::from(p.as_vec3() + 0.5));
            }
        }
    }

    pub(crate) fn tick_lava_creature(&mut self, animal: &mut Animal, players: &[Creature]) {
        animal.stands = (animal.stands + TICK / RISES).min(1.0);
        animal.until_attack = (animal.until_attack - TICK).max(0.0);
        let cell = animal.middle().floor().as_ivec3();
        let is_worm = animal.kind == Kind::MagmaWorm;
        // Rock formed around it. Crabs also walk on slabs, and wade through snow.
        let set = if is_worm {
            self.world.lava_by(cell).is_none()
        } else {
            self.world.has_no_air(animal.middle(), &animal.body())
        };
        if set && self.world.at(cell).is_some() {
            animal.health = 0.0;
            self.make_noise(Sound::Creak(Material::Stone), animal.middle());
            return;
        }
        let far = |c: &&Creature| c.pos.distance(animal.pos);
        let near = players.iter().filter(|c| far(c) < NOTICES).min_by(|a, b| far(a).total_cmp(&far(b)));
        let foe = near.copied().filter(|_| animal.stands >= 1.0);
        if is_worm { self.tick_worm(animal, foe) } else { self.tick_crab(animal, foe) }
    }

    fn tick_worm(&mut self, worm: &mut Animal, foe: Option<Creature>) {
        let off = foe.map(|foe| foe.pos - worm.pos);
        let mut wanted = Vec3::ZERO;
        if let Some(attack) = worm.attack {
            wanted = self.lunge(worm, attack, foe);
        } else if let Some(off) = off {
            let to = off.with_y(0.0).normalize_or_zero();
            if worm.until_attack > 0.0 {
                wanted = -to * SWIMS * 0.6;
            } else if off.length() < LUNGES_FROM {
                worm.attack = Some(Attack { strike: Strike::Pick, time: 0.0, way: to });
                self.make_noise(Sound::Hiss, worm.middle());
            } else {
                wanted = to * SWIMS;
            }
        } else {
            // It swims in wide circles.
            let turn = worm.yaw + 0.5 * TICK + if worm.blocked { 0.1 } else { 0.0 };
            wanted = Vec3::new(turn.sin(), 0.0, -turn.cos()) * SWIMS * 0.3;
        }
        worm.swim_lava(&self.world, wanted);
    }

    /// Go on with a lunge. It turns after whom it's for until shortly before. Returns how it moves.
    fn lunge(&mut self, worm: &mut Animal, attack: Attack, foe: Option<Creature>) -> Vec3 {
        let (lasts, lands, _) = attack.strike.times();
        let mut now = Attack { time: attack.time + TICK, ..attack };
        let off = foe.map(|foe| foe.pos - worm.pos);
        if let Some(off) = off.filter(|_| now.time < lands * 0.6) {
            now.way = off.with_y(0.0).normalize_or(now.way);
        }
        worm.turn_to(now.way);
        worm.attack = Some(now).filter(|a| a.time < lasts);
        if worm.attack.is_none() {
            worm.until_attack = BACKS_OFF;
        }
        if attack.time < lands && now.time >= lands {
            self.make_noise(Sound::Throw, worm.middle());
            let is_hit = |foe: &Creature| {
                off.is_some_and(|off| off.normalize_or_zero().dot(now.way) > 0.4) && self.strikes_at(worm, foe, LUNGES)
            };
            if let Some(foe) = foe.filter(is_hit) {
                self.hurt_by_lava_creature(worm, &foe, now.way * 5.0 + Vec3::Y * 3.0);
            }
        }
        if (lands..lands + 0.15).contains(&now.time) { now.way * SWIMS * 2.0 } else { Vec3::ZERO }
    }

    fn tick_crab(&mut self, crab: &mut Animal, foe: Option<Creature>) {
        let cell = (crab.pos + Vec3::Y * 0.2).floor().as_ivec3();
        let in_lava = self.world.at(cell) == Some(Block::Lava);
        if in_lava {
            // It climbs out where it can.
            crab.velocity.y = if crab.blocked { 6.0 } else { 1.2 };
        }
        let Some(foe) = foe else { return crab.step(&self.world, Vec3::ZERO, false) };
        let to = (foe.pos - crab.pos).with_y(0.0);
        let way = to.normalize_or(crab.facing());
        crab.turn_to(way);
        let reaches = self.strikes_at(crab, &foe, PINCHES);
        if let Some(attack) = crab.attack {
            let (lasts, lands, _) = attack.strike.times();
            let now = Attack { time: attack.time + TICK, ..attack };
            crab.attack = Some(now).filter(|a| a.time < lasts);
            if attack.time < lands && now.time >= lands && reaches {
                self.hurt_by_lava_creature(crab, &foe, way * 2.0);
            }
        } else if reaches && crab.until_attack <= 0.0 {
            crab.until_attack = PINCHES_EVERY;
            crab.attack = Some(Attack { strike: Strike::Claws, time: 0.0, way });
        }
        if reaches || crab.attack.is_some() {
            return crab.step(&self.world, Vec3::ZERO, false);
        }
        // Along the side that it would be stuck at.
        let ahead = if way.x.abs() > way.z.abs() { Vec3::X * way.x.signum() } else { Vec3::Z * way.z.signum() };
        let ahead = (crab.middle() + ahead * 0.9).floor().as_ivec3();
        if crab.blocked {
            self.chew(crab, ahead, foe.pos);
        }
        // It doesn't hop at walls that it can't get over.
        let gets_over = self.world.at(ahead + IVec3::Y).is_some_and(|b| !b.is_solid());
        crab.step(&self.world, way * crab.kind.speed(), gets_over);
    }

    /// Have a crab that got stuck work on what's in front of it, if it can be chewed.
    fn chew(&mut self, crab: &mut Animal, first: IVec3, to: Point) {
        crab.until_turn -= TICK;
        if crab.until_turn > 0.0 {
            return;
        }
        crab.until_turn = CHEWS;
        // And one up if they're higher.
        let up = (to.y > crab.pos.y + 0.5).then_some(first + IVec3::Y);
        let chewed = [Some(first), up].into_iter().flatten().find(|&p| self.world.at(p).is_some_and(is_chewed));
        if let Some(p) = chewed {
            self.world.set(p, Block::Air);
            self.make_noise(Sound::Creak(Material::Stone), Point::from(p.as_vec3() + 0.5));
        }
    }

    /// Whether one reaches someone with nothing in between.
    fn strikes_at(&self, animal: &Animal, foe: &Creature, reach: f32) -> bool {
        let from = animal.middle() + Vec3::Y * 0.4;
        let at = foe.as_player().and_then(|id| self.someone(id)).map(|p| p.nearest(from));
        at.is_some_and(|at| from.distance(at) < reach && bites_through(&self.world, from, at))
    }

    fn hurt_by_lava_creature(&mut self, animal: &Animal, foe: &Creature, push: Vec3) {
        let harm = Harm { push, ..Harm::bite(Biter::of(animal, animal.kind.bite()), push) };
        self.harm(Victim::of(foe), harm);
    }
}

impl World {
    /// The open lava in a cell or in the one over or under it.
    fn lava_by(&self, p: IVec3) -> Option<IVec3> {
        [0, 1, -1].into_iter().map(|y| p + IVec3::Y * y).find(|&p| self.is_open_lava(p))
    }
}

impl Animal {
    /// Swim through lava at this velocity, along its edges where that's in the way.
    fn swim_lava(&mut self, world: &World, wanted: Vec3) {
        self.previous_pos = self.pos;
        self.since_hit += TICK;
        // How high it is goes by the lava, whatever hits it.
        self.velocity = (self.velocity + (wanted - self.velocity) * (TICK * 5.0)).with_y(0.0);
        if self.attack.is_none() && self.velocity.length() > 0.2 {
            self.turn_to(self.velocity.normalize());
        }
        self.blocked = false;
        for by in [Vec3::X * self.velocity.x, Vec3::Z * self.velocity.z] {
            let to = self.pos + by * TICK;
            let lava = world.lava_by((to + Vec3::Y * DRAFT / 2.0).floor().as_ivec3());
            if lava.is_some_and(|p| world.fits_worm(p)) {
                self.pos = to;
            } else {
                self.blocked = true;
                self.velocity -= by;
            }
        }
        self.walked += self.velocity.length() * TICK;
        if let Some(lava) = world.lava_by((self.pos + Vec3::Y * DRAFT / 2.0).floor().as_ivec3()) {
            let level = lava.y as f32 + 1.0 - DRAFT;
            self.pos.y += (level - self.pos.y).clamp(-2.0 * TICK, 2.0 * TICK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    const Y: i32 = made::GROUND;

    /// Rock with lava in it this many blocks wide along x, and 13 long along z, with its middle at the origin.
    fn pool(half: i32) -> Sim {
        let mut sim = made::sim(1, 2);
        sim.animals.spawning = false;
        sim.world.prepare(0, 0);
        for (x, z) in (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
            let is_lava = (-half..half.max(1)).contains(&x) && i32::abs(z) <= 6;
            for y in -2..=4 {
                let block = match y {
                    -2 => Block::Basalt,
                    ..=0 if is_lava => Block::Lava,
                    ..=0 => Block::Basalt,
                    _ => Block::Air,
                };
                sim.world.put(IVec3::new(x, Y + y, z), block);
            }
        }
        sim
    }

    fn up(kind: Kind, x: i32, z: i32) -> Animal {
        let mut animal = Animal::of_lava(kind, IVec3::new(x, Y, z));
        animal.stands = 1.0;
        animal
    }

    fn put_player(sim: &mut Sim, x: f32, z: f32) -> Vec<Creature> {
        sim.player.pos = Point::from(Vec3::new(x, Y as f32 + 1.0, z));
        sim.those_up().map(Creature::player).collect()
    }

    fn go(sim: &mut Sim, animal: &mut Animal, seconds: f32) {
        let players: Vec<_> = sim.those_up().map(Creature::player).collect();
        (0..(seconds / TICK) as u32).for_each(|_| sim.tick_lava_creature(animal, &players));
    }

    #[test]
    fn the_more_open_lava_the_more_come_up_to_a_few() {
        assert_eq!([0, 39, 40, 200, 3000].map(how_many), [0, 0, 1, 5, MOST]);
    }

    #[test]
    fn lava_under_a_roof_is_not_open() {
        let mut sim = pool(3);
        let at = IVec3::Y * Y;
        assert_eq!(sim.world.open_lava(at).len(), 6 * 13);
        sim.world.put(at + IVec3::Y, Block::StoneBricks);
        assert_eq!(sim.world.open_lava(at).len(), 6 * 13 - 1);
    }

    #[test]
    fn worms_do_not_fit_through_narrow_channels() {
        assert!(!pool(0).world.fits_worm(IVec3::Y * Y) && pool(1).world.fits_worm(IVec3::Y * Y));
    }

    #[test]
    fn a_worm_swims_up_and_lunges_but_stays_in_the_lava() {
        let mut sim = pool(3);
        put_player(&mut sim, 4.0, 0.0);
        let mut worm = up(Kind::MagmaWorm, -2, 5);
        let health = sim.vitals.health;
        go(&mut sim, &mut worm, 5.0);
        assert!(sim.vitals.health < health);
        assert!(sim.world.lava_by(worm.middle().floor().as_ivec3()).is_some() && !worm.is_dead());
    }

    #[test]
    fn a_worm_dies_when_the_lava_around_it_is_rock() {
        let mut sim = pool(3);
        let mut worm = up(Kind::MagmaWorm, 0, 0);
        (-2..=1).for_each(|y| sim.world.put(IVec3::new(0, Y + y, 0), Block::Obsidian));
        go(&mut sim, &mut worm, 0.1);
        assert!(worm.is_dead());
    }

    #[test]
    fn a_worm_that_is_hit_does_not_fly_up() {
        let mut sim = pool(3);
        let mut worm = up(Kind::MagmaWorm, 0, 0);
        worm.velocity = Vec3::Y * 15.0;
        go(&mut sim, &mut worm, 0.1);
        assert_eq!(worm.velocity.y, 0.0);
    }

    #[test]
    fn a_crab_dies_in_rock_but_not_on_a_slab_or_in_snow() {
        for (block, dies) in [(Block::Obsidian, true), (Block::Slab, false), (Block::Snow, false)] {
            let mut sim = pool(3);
            let at = IVec3::new(6, Y + 1, 0);
            sim.world.put(at, block);
            let mut crab = up(Kind::ObsidianCrab, 0, 0);
            let high = if block == Block::Slab { 0.5 } else { 0.0 };
            crab.pos = Point::from(at.as_vec3() + Vec3::new(0.5, high, 0.5));
            go(&mut sim, &mut crab, 0.05);
            assert_eq!(crab.is_dead(), dies, "{block:?}");
        }
    }

    #[test]
    fn a_crab_climbs_out_and_pinches() {
        let mut sim = pool(3);
        put_player(&mut sim, 6.0, 0.5);
        let mut crab = up(Kind::ObsidianCrab, 0, 0);
        let health = sim.vitals.health;
        go(&mut sim, &mut crab, 6.0);
        assert!(sim.vitals.health < health, "{:?}", crab.pos.raw());
    }

    #[test]
    fn crabs_chew_through_rock_from_lava_but_not_through_brick() {
        for (wall, is_through) in [(Block::Basalt, true), (Block::StoneBricks, false)] {
            let mut sim = pool(3);
            for (y, z) in (1..=4).flat_map(|y| (-9..=9).map(move |z| (y, z))) {
                sim.world.put(IVec3::new(5, Y + y, z), wall);
            }
            put_player(&mut sim, 7.5, 0.5);
            let mut crab = up(Kind::ObsidianCrab, 0, 0);
            go(&mut sim, &mut crab, 9.0);
            assert_eq!(sim.world.at(IVec3::new(5, Y + 1, 0)) == Some(Block::Air), is_through, "{wall:?}");
        }
    }
}
