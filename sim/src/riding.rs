//! Riding: a grown tame moose with a saddle on carries one player. It goes where they walk, by where they look, and gets over
//! what's low by itself. When they run, it gallops, until it's out of breath. When they jump, it leaps, also over a fence,
//! which it doesn't by itself. It wades through snow that slows those on foot, swims, and pulls its sled along. `Action::GetOut`
//! gets them off, as from any seat.
//!
//! `Player::rides` is whose back they're on. The saddle is in `Life::saddled`, and comes off when the moose dies.

use crate::animals::{Animal, Kind};
use crate::body::{Body, GAP};
use crate::senses::Mount;
use crate::sound::Material;
use crate::{Input, Item, Player, PlayerId, Point, Sim, Sound, TICK, Turn, heading, load};
use glam::{IVec3, Vec3};

/// How many seconds of breath a second of galloping takes, as it paces itself, and how many come back in one otherwise.
pub(crate) const TIRES: f32 = 0.3;
pub(crate) const RESTS: f32 = 0.3;
/// How much faster than in harness it goes with a rider, unless it's in harness too: the rest of its team has to keep up.
const URGED: f32 = 1.3;
/// How fast it leaves the ground when it leaps, in blocks per second: over a fence, but not 2 blocks up.
const LEAPS: f32 = 10.0;
/// Where who rides it is, over its feet, of how tall it is. Their hips are higher, on its back.
const SADDLE: f32 = 0.68;
/// How far behind its middle that is, in blocks.
const BACK: f32 = 0.2;
/// How wide the room is that they need, around its middle, and how far over the saddle their head reaches, in blocks. It's wide
/// enough for them however it turns, but no wider than the animal, or they'd hold on to walls.
const RIDER: (f32, f32) = (0.9, 1.25);
/// Who gets off isn't put any nearer to its middle than that, if there's room elsewhere.
const ASIDE: f32 = 0.9;

/// Whoever gets off one that goes down faster than this falls on as fast, in blocks per second.
const FALLS: f32 = 2.0;

impl Animal {
    /// Whether it can have a saddle.
    pub(crate) fn takes_saddle(&self) -> bool {
        self.kind == Kind::Moose && self.life.tame && !self.is_young() && !self.is_dead()
    }

    /// Whether it lets someone ride it.
    fn is_rideable(&self) -> bool {
        self.takes_saddle() && self.life.saddled
    }

    /// Where who rides it is.
    pub(crate) fn saddle(&self) -> Point {
        self.pos + (Vec3::Y * SADDLE * self.size().1 - heading::ahead(self.yaw) * BACK)
    }

    /// The room that all of who rides it needs but their legs, whichever way it faces: or it couldn't turn around under
    /// something low.
    fn rider(&self) -> Body {
        let up = SADDLE * self.size().1 + 0.4;
        Body { pos: self.pos + Vec3::Y * up, width: RIDER.0, height: RIDER.1 - 0.4, ..self.body() }
    }
}

/// How fast one goes that's ridden, in blocks per second, before what it carries slows it.
fn goes(animal: &Animal, gallops: bool) -> f32 {
    let urged = if animal.pull.is_some() { 1.0 } else { URGED };
    urged * if gallops && animal.stamina > 0.0 { animal.gallops() } else { animal.trots() }
}

impl Sim {
    /// Which of `entities.animals` the player rides, if they do and it still lets them.
    pub(crate) fn mount(&self) -> Option<usize> {
        self.mount_of(self.entities.me.id)
    }

    /// The animal that the player rides.
    pub fn ridden(&self) -> Option<&Animal> {
        self.mount().map(|i| &self.entities.animals[i])
    }

    /// Which of `entities.animals` someone rides.
    pub(crate) fn mount_of(&self, who: PlayerId) -> Option<usize> {
        let id = self.someone(who)?.player.rides?;
        self.entities.animals.iter().position(|a| a.life.id == id && a.is_rideable())
    }

    /// What someone rides, as those who hunt them see it.
    pub(crate) fn mount_seen(&self, who: PlayerId) -> Option<Mount> {
        let animal = &self.entities.animals[self.mount_of(who)?];
        Some(Mount { id: animal.id, pos: animal.pos, middle: animal.middle() })
    }

    /// Whether someone rides an animal.
    pub fn is_ridden(&self, animal: &Animal) -> bool {
        animal.life.saddled && self.everyone().any(|p| p.player.rides == Some(animal.life.id))
    }

    /// Whether the player could get on an animal.
    pub(crate) fn could_mount(&self, animal: &Animal) -> bool {
        animal.is_rideable() && !self.entities.me.player.seated && !self.is_ridden(animal)
    }

    /// Get on one of `entities.animals`, if there's room over it.
    pub fn get_on(&mut self, i: usize) {
        if !self.could_mount(&self.entities.animals[i]) || self.is_cramped(&self.entities.animals[i]) {
            return;
        }
        // It has its sled to pull, and they've no hand for theirs.
        self.turn().let_go();
        self.turn().give_up_seat();
        let animal = &mut self.entities.animals[i];
        let id = self.around.animals.ecology.name(&mut animal.life);
        (animal.asleep, animal.fear) = (false, 0.0);
        (self.entities.me.player.seated, self.entities.me.player.rides) = (true, Some(id));
        self.entities.me.player.yaw = animal.yaw.rem_euclid(std::f32::consts::TAU);
        self.entities.me.hands.swing = Some(0.0);
    }

    /// What's in the way of who rides it: which cells. They brush past leaves.
    fn in_way(&self, animal: &Animal) -> Vec<IVec3> {
        let is_hard = |p: &IVec3| self.world.at(*p).is_some_and(|b| b.is_solid() && !b.is_leaves());
        animal.rider().touched(&self.world.chunks).into_iter().filter(is_hard).collect()
    }

    /// Whether who rides it would have their head in something.
    fn is_cramped(&self, animal: &Animal) -> bool {
        !self.in_way(animal).is_empty()
    }

    /// Where the player sits, if it's on an animal.
    pub(crate) fn saddle_seat(&self) -> Option<Point> {
        Some(self.entities.animals[self.mount()?].saddle())
    }

    /// Whether what the player rode is gone, or won't have them any longer.
    pub(crate) fn lost_mount(&self) -> bool {
        self.entities.me.player.rides.is_some() && self.mount().is_none()
    }

    /// Get off, beside it if there's room. Returns whether they rode one.
    pub(crate) fn dismount(&mut self) -> bool {
        if self.entities.me.player.rides.is_none() {
            return false;
        }
        let mount = self.mount().map(|i| &self.entities.animals[i]);
        let at = mount.map_or(self.entities.me.player.pos, |a| a.pos);
        let falls = mount.filter(|a| !a.on_ground && a.velocity.y < -FALLS).map(|a| a.velocity);
        self.turn().give_up_seat();
        // A fall that they rode through hurt them already.
        (self.entities.me.player.velocity, self.entities.me.player.fell) = (falls.unwrap_or(Vec3::ZERO), 0.0);
        if falls.is_some() {
            // But not the one that they're in: they fall on beside it.
            return true;
        }
        let far = |p: &Point| (p.distance(at) - ASIDE).abs();
        let beside = self.dry_ground(at).filter(|p| (*p - at).with_y(0.0).length() >= ASIDE);
        // Otherwise they slide down where they are, as into water.
        if let Some(to) = beside.min_by(|a, b| far(a).total_cmp(&far(b))) {
            self.entities.me.player.pos = to + Vec3::Y * GAP;
        } else if Player::at(self.entities.me.player.pos).is_stuck(&self.world) {
            self.entities.me.player.pos = at + Vec3::Y * GAP;
        }
        true
    }

    /// What the player rides goes where they want, before they're put on its back. It stands still for one who isn't up, like at
    /// the end of the winter.
    pub(crate) fn ride(&mut self) {
        let Some(i) = self.mount() else { return };
        let input = if self.is_up() { self.entities.me.doing } else { Input::default() };
        let load = self.entities.me.inventory.load();
        let way = self.entities.me.player.heads(input.walk);
        let animal = &mut self.entities.animals[i];
        let gallops = input.run && way != Vec3::ZERO;
        let speed = goes(animal, gallops) * load::hauling_speed(animal.strength(), load);
        let was_in_way = self.in_way(&self.entities.animals[i]);
        let animal = &mut self.entities.animals[i];
        animal.breathe(if gallops { -TIRES } else { RESTS } * TICK);
        let (before, walked) = (animal.pos, animal.walked);
        animal.be_led();
        let leaps = input.jump && animal.on_ground && !self.around.world.is_webbed(&animal.body());
        if leaps {
            animal.velocity.y = LEAPS;
        }
        // Or it'd only hop up what's in front of it.
        animal.step(&self.around.world, way * speed, way != Vec3::ZERO && !leaps);
        // It decides again once nobody rides it.
        animal.goes_on = None;
        // If something got in the way meanwhile, it can still go out from under that, but not on into more.
        let gets_in_way = |sim: &Self, a: &Animal| sim.in_way(a).iter().any(|p| !was_in_way.contains(p));
        if gets_in_way(self, &self.entities.animals[i]) {
            let went = &self.entities.animals[i];
            let (moved, velocity) = (went.pos - before, went.velocity);
            let level = |v: Vec3| v.with_y(v.y.min(0.0));
            // Under a ceiling, it goes on without the leap. Otherwise it slides along what's there, the way that it gets further.
            let ways = if moved.x.abs() > moved.z.abs() { [Vec3::X, Vec3::Z] } else { [Vec3::Z, Vec3::X] };
            let along = ways.into_iter().filter(|way| moved.dot(*way) != 0.0).map(|way| way + Vec3::Y);
            let slid = along.clone().map(|only| (moved * only, velocity * only));
            let slid_level = along.map(|only| (level(moved * only), level(velocity * only)));
            let mut tries = std::iter::once((level(moved), level(velocity))).chain(slid).chain(slid_level);
            let slides = tries.find_map(|(moved, velocity)| {
                let mut slid = went.clone();
                (slid.pos, slid.velocity) = (before + moved, velocity);
                (!gets_in_way(self, &slid) && slid.body().touched(&self.world.chunks).is_empty()).then_some(slid)
            });
            let animal = &mut self.entities.animals[i];
            (animal.pos, animal.velocity) = match slides {
                Some(slid) => (slid.pos, slid.velocity),
                // Down is fine, but not on, or up.
                None => (before.with_y(before.y + moved.y.min(0.0)), Vec3::Y * velocity.y.min(0.0)),
            };
            animal.walked = walked + (animal.pos - before).with_y(0.0).length();
        }
        let animal = self.entities.animals[i].clone();
        // They land as hard as it does.
        self.entities.me.player.fell = animal.fell;
        self.hear_steps_of(&animal, walked);
    }

    /// Put the saddle in hand on one of `entities.animals`.
    pub(crate) fn put_saddle_on(&mut self, i: usize) {
        if self.entities.me.inventory.take(Item::Saddle, 1) {
            let animal = &mut self.entities.animals[i];
            animal.life.saddled = true;
            let at = animal.middle();
            self.entities.me.hands.swing = Some(0.0);
            self.make_noise(Sound::Place(Material::Grass), at);
        }
    }

    /// Take it off again.
    pub(crate) fn take_saddle_off(&mut self, i: usize) {
        self.entities.animals[i].life.saddled = false;
        self.entities.me.inventory.add(Item::Saddle, 1);
        self.entities.me.hands.swing = Some(0.0);
    }
}

impl Turn<'_> {
    /// An animal that died loses its saddle.
    pub(crate) fn shed_saddle(&mut self, animal: &mut Animal) {
        if std::mem::take(&mut animal.life.saddled) {
            self.drop_item(Item::Saddle, 1, animal.middle());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::{Actor, Harm};
    use crate::death::Hazard;
    use crate::made;
    use crate::player::RUN_SPEED;
    use crate::senses::Who;
    use crate::sleds::Puller;
    use crate::tame::AnimalClick;
    use crate::{Action, Block, TICK_RATE};
    use glam::Vec2;

    /// Someone who looks at a tame moose, on open ground.
    fn before() -> Sim {
        let mut sim = made::sim(1, 3);
        let mut moose = Animal::at(Kind::Moose, sim.entities.me.player.pos + Vec3::NEG_Z * 2.0);
        (moose.life.tame, moose.life.id, moose.food) = (true, 77, 1.0);
        sim.entities.animals = vec![moose].into();
        sim.entities.me.player.look_at(sim.entities.animals[0].middle());
        sim
    }

    fn riding() -> Sim {
        let mut sim = before();
        sim.entities.animals[0].life.saddled = true;
        sim.get_on(0);
        assert_eq!((sim.entities.me.player.rides, sim.entities.me.player.seated), (Some(77), true));
        sim
    }

    fn goes_at(input: Input, seconds: f32, deep: bool, mounted: bool) -> f32 {
        let mut sim = if mounted { riding() } else { before() };
        if !mounted {
            sim.entities.animals.clear();
        }
        let start = sim.entities.me.player.pos;
        if deep {
            let p = start.floor().as_ivec3();
            for (x, z) in (-2..=2).flat_map(|x| (-40..=4).map(move |z| (x, z))) {
                sim.world.set(p + IVec3::new(x, 0, z), Block::Snow);
            }
        }
        (0..(seconds * TICK_RATE) as u32).for_each(|_| sim.tick(&input));
        (sim.entities.me.player.pos - start).with_y(0.0).length() / seconds
    }

    fn walk() -> Input {
        Input { walk: Vec2::Y, ..Input::default() }
    }

    #[test]
    fn it_gallops_until_it_is_out_of_breath() {
        let mut moose = Animal::at(Kind::Moose, Vec3::ZERO);
        (moose.life.age, moose.stamina) = (1000.0, 1.0);
        let (trots, fast) = (goes(&moose, false), goes(&moose, true));
        assert!(trots > 1.2 * RUN_SPEED && fast > 1.2 * trots, "{trots} {fast}");
        moose.stamina = 0.0;
        assert_eq!(goes(&moose, true), trots);
        moose.pull = Some(0.0);
        assert_eq!(goes(&moose, false), moose.trots(), "its team keeps up");
    }

    #[test]
    fn it_leaps_over_a_fence_only_when_its_rider_jumps() {
        for (block, high, jump, gets_over) in
            [(Block::Fence, 1, false, false), (Block::Fence, 1, true, true), (Block::Planks, 2, true, false)]
        {
            let mut sim = riding();
            let p = sim.entities.animals[0].pos.floor().as_ivec3() + IVec3::NEG_Z * 4;
            for (x, y) in (-9..=9).flat_map(|x| (0..high).map(move |y| (x, y))) {
                sim.world.set(p + IVec3::new(x, y, 0), block);
            }
            (0..2 * TICK_RATE as u32).for_each(|_| sim.tick(&Input { jump, ..walk() }));
            let went = (sim.entities.animals[0].pos - Point::from(p.as_vec3())).z < 0.0;
            assert_eq!(went, gets_over, "{block:?}, {high} high, {jump}: {}", sim.entities.animals[0].pos);
            assert!(sim.entities.me.player.rides.is_some());
        }
    }

    #[test]
    fn it_trots_on_under_a_ceiling_while_its_rider_jumps() {
        let went = |jump| {
            let mut sim = riding();
            let start = sim.entities.animals[0].pos;
            let p = start.floor().as_ivec3();
            for (x, z) in (-2..=2).flat_map(|x| (-20..=2).map(move |z| (x, z))) {
                sim.world.set(p + IVec3::new(x, 4, z), Block::Planks);
            }
            assert!(!sim.is_cramped(&sim.entities.animals[0]));
            (0..2 * TICK_RATE as u32).for_each(|_| sim.tick(&Input { jump, ..walk() }));
            (sim.entities.animals[0].pos - start).with_y(0.0).length()
        };
        let (trots, jumps) = (went(false), went(true));
        assert!(trots > 8.0 && jumps > 0.8 * trots, "{trots} {jumps}");
    }

    #[test]
    fn who_cannot_reach_the_rider_bites_what_they_ride() {
        for (kind, bites_rider) in [(Kind::Wolf, false), (Kind::Bear, true)] {
            let mut sim = riding();
            let mut hunter = Animal::at(kind, sim.entities.animals[0].pos + Vec3::X * 4.0);
            hunter.anger_at(Who::Player(sim.entities.me.id), sim.entities.me.player.pos, 60.0);
            sim.entities.animals.push(hunter);
            let full = (sim.entities.me.player.health, sim.entities.animals[0].health);
            let hurt = |sim: &Sim| {
                (sim.entities.me.player.health < full.0 - 3.0, sim.entities.animals[0].health < full.1 - 3.0)
            };
            let bit = (0..10 * TICK_RATE as u32).find_map(|_| {
                sim.tick(&Input::default());
                Some(hurt(&sim)).filter(|h| h.0 || h.1)
            });
            assert_eq!(bit, Some((bites_rider, !bites_rider)), "{kind:?}");
        }
    }

    #[test]
    fn it_leaps_from_where_it_stood_and_comes_down_unhurt() {
        let mut sim = riding();
        (0..TICK_RATE as u32).for_each(|_| sim.tick(&Input::default()));
        let (low, full) =
            (sim.entities.animals[0].pos.y, (sim.entities.me.player.health, sim.entities.animals[0].health));
        sim.tick(&Input { jump: true, ..Input::default() });
        let highs = (0..TICK_RATE as u32).map(|_| {
            sim.tick(&Input::default());
            sim.entities.animals[0].pos.y - low
        });
        let high = highs.fold(0.0, f32::max);
        assert!((1.5..2.0).contains(&high), "{high}");
        assert!(sim.entities.animals[0].on_ground);
        assert!(sim.entities.me.player.health > full.0 - 1.0 && sim.entities.animals[0].health > full.1 - 1.0);
    }

    #[test]
    fn only_grown_tame_ones_take_a_saddle() {
        let takes = |kind, tame, age| {
            let mut animal = Animal::at(kind, Vec3::ZERO);
            (animal.life.tame, animal.life.age) = (tame, age);
            animal.takes_saddle()
        };
        assert!(takes(Kind::Moose, true, 1000.0));
        assert!(
            !takes(Kind::Moose, false, 1000.0) && !takes(Kind::Moose, true, 1.0) && !takes(Kind::Deer, true, 1000.0)
        );
    }

    #[test]
    fn clicks_put_the_saddle_on_and_take_it_off_and_get_on() {
        let mut sim = before();
        assert_eq!(sim.click_on_animal(), None, "it can be named");
        sim.entities.me.inventory.add(Item::Saddle, 1);
        assert_eq!(sim.click_on_animal(), Some(AnimalClick::PutSaddleOn(0)));
        sim.put_saddle_on(0);
        assert_eq!((sim.entities.animals[0].life.saddled, sim.entities.me.inventory.count(Item::Saddle)), (true, 0));
        assert_eq!(sim.click_on_animal(), Some(AnimalClick::Mount(0)));
        sim.entities.me.player.crouched = 1.0;
        sim.entities.me.player.look_at(sim.entities.animals[0].middle());
        assert_eq!(sim.click_on_animal(), Some(AnimalClick::TakeSaddleOff(0)));
        sim.take_saddle_off(0);
        assert_eq!((sim.entities.animals[0].life.saddled, sim.entities.me.inventory.count(Item::Saddle)), (false, 1));
    }

    #[test]
    fn it_goes_faster_than_who_walks_and_far_more_so_in_deep_snow() {
        let [ground, snow] = [false, true].map(|deep| [true, false].map(|on| goes_at(walk(), 2.0, deep, on)));
        assert!(ground[0] > 1.2 * ground[1], "{ground:?}");
        assert!(snow[0] > 2.0 * snow[1] && snow[0] > 0.75 * ground[0], "{snow:?} {ground:?}");
    }

    #[test]
    fn who_rides_sees_the_ground_past_its_head() {
        let mut sim = riding();
        sim.tick(&Input::default());
        let moose = &sim.entities.animals[0];
        let (eye, ground) = (sim.entities.me.player.eye(1.0), moose.pos + moose.facing() * 5.0 + Vec3::NEG_Y * 0.5);
        assert!(moose.hit(&sim.world, eye, (ground - eye).normalize()).is_some(), "its head is in between");
        sim.entities.me.player.look_at(ground);
        assert!(sim.looked_at(9.0).is_some());
    }

    #[test]
    fn whoever_gets_off_is_beside_it() {
        let mut sim = riding();
        sim.tick(&Input::default());
        let up = sim.entities.me.player.pos.y - sim.entities.animals[0].pos.y;
        assert!((1.4..1.8).contains(&up), "{up}");
        assert_eq!(sim.animal_in_reach(), None, "their own is never in the way");
        sim.act(&Action::GetOut);
        sim.tick(&Input::default());
        assert_eq!((sim.entities.me.player.rides, sim.entities.me.player.seated), (None, false));
        let far = (sim.entities.me.player.pos - sim.entities.animals[0].pos).with_y(0.0).length();
        assert!((ASIDE..2.5).contains(&far), "{far}");
    }

    #[test]
    fn it_stops_before_what_its_rider_would_hit() {
        let mut sim = riding();
        let p = sim.entities.animals[0].pos.floor().as_ivec3() + IVec3::new(0, 2, -5);
        (-3..=3).for_each(|x| sim.world.set(p + IVec3::X * x, Block::Planks));
        // It stands on posts, with room between them for the moose.
        [-3, 3].iter().flat_map(|&x| [1, 2].map(|y| IVec3::new(x, -y, 0))).for_each(|d| {
            sim.world.set(p + d, Block::Planks);
        });
        (0..2 * TICK_RATE as u32).for_each(|_| sim.tick(&walk()));
        assert!((sim.entities.animals[0].pos - Point::from(p.as_vec3())).z > 1.0, "{}", sim.entities.animals[0].pos);
        assert!(sim.entities.me.player.rides.is_some());
    }

    #[test]
    fn it_slides_along_what_its_rider_would_hit_and_stands_before_it() {
        for (aside, slides) in [(0.8, true), (0.0, false)] {
            let mut sim = riding();
            let p = sim.entities.animals[0].pos.floor().as_ivec3() + IVec3::new(0, 2, -3);
            // Eaves, with a wall behind that holds them.
            for x in -9..=9 {
                sim.world.set(p + IVec3::X * x, Block::Planks);
                (0..=2).for_each(|y| sim.world.set(p + IVec3::new(x, -y, -1), Block::Planks));
            }
            sim.entities.me.player.yaw = aside;
            (0..TICK_RATE as u32).for_each(|_| sim.tick(&walk()));
            let (before, walked) = (sim.entities.animals[0].pos, sim.entities.animals[0].walked);
            (0..TICK_RATE as u32 / 2).for_each(|_| sim.tick(&walk()));
            let animal = &sim.entities.animals[0];
            let went = (animal.pos - before).with_y(0.0).length();
            assert_eq!(went > 1.0, slides, "{went}");
            assert!((animal.walked - walked - went).abs() < 0.1, "{} for {went}", animal.walked - walked);
            let off = animal.pos - Point::from(p.as_vec3());
            assert!(off.z > 1.0 && !sim.is_cramped(animal), "{off} {:?}", sim.in_way(animal));
        }
    }

    #[test]
    fn its_back_is_hit_too() {
        let moose = Animal::at(Kind::Moose, Vec3::ZERO);
        assert_eq!(moose.upright().height, moose.size().1);
        assert!(moose.body().height < 2.0);
    }

    #[test]
    fn it_brushes_through_leaves_that_are_as_low_as_its_rider() {
        let mut sim = riding();
        let p = sim.entities.animals[0].pos.floor().as_ivec3() + IVec3::new(0, 2, -4);
        for _ in 0..2 * TICK_RATE as u32 {
            // On no tree, they'd wither.
            (-3..=3).for_each(|x| sim.world.set(p + IVec3::X * x, Block::SpruceLeaves));
            sim.tick(&walk());
        }
        assert!((sim.entities.animals[0].pos - Point::from(p.as_vec3())).z < -1.0, "{}", sim.entities.animals[0].pos);
    }

    #[test]
    fn it_turns_around_under_something_low() {
        let mut sim = riding();
        let p = sim.entities.animals[0].pos.floor().as_ivec3() + IVec3::new(0, 2, -3);
        (-3..=3).for_each(|x| sim.world.set(p + IVec3::X * x, Block::Planks));
        [-3, 3].iter().flat_map(|&x| [1, 2].map(|y| IVec3::new(x, -y, 0))).for_each(|d| {
            sim.world.set(p + d, Block::Planks);
        });
        (0..TICK_RATE as u32).for_each(|_| sim.tick(&walk()));
        let before = sim.entities.animals[0].pos;
        sim.entities.me.player.yaw += std::f32::consts::PI;
        (0..TICK_RATE as u32).for_each(|_| sim.tick(&walk()));
        let went = (sim.entities.animals[0].pos - before).z;
        assert!(went > 2.0, "{went}");
    }

    #[test]
    fn it_stands_still_at_the_end_of_the_winter() {
        let mut sim = riding();
        // Someone else plays on, or it would all stop.
        sim.join(crate::PlayerId(9));
        (0..30).for_each(|_| sim.tick(&walk()));
        sim.entities.me.won = true;
        (0..TICK_RATE as u32).for_each(|_| sim.tick(&walk()));
        let moose = &sim.entities.animals[0];
        assert!(moose.previous_pos.distance(moose.pos) < 0.001 && sim.entities.me.player.rides.is_some());
        // It dies meanwhile.
        let animal = Who::Animal(sim.entities.animals[0].id);
        sim.turn().hurt(Actor::Hazard(Hazard::Fall), animal, Harm::new(1000.0, None));
        (0..3).for_each(|_| sim.tick(&Input::default()));
        assert_eq!((sim.entities.me.player.rides, sim.entities.me.player.seated), (None, false));
    }

    #[test]
    fn who_rides_through_a_flooded_passage_holds_their_breath() {
        let mut sim = riding();
        // Until they sit.
        (0..TICK_RATE as u32).for_each(|_| sim.tick(&Input::default()));
        assert_eq!(sim.entities.me.vitals.without_air, 0.0);
        let feet = sim.entities.animals[0].pos.floor().as_ivec3();
        for (x, y, z) in (-2..=2).flat_map(|x| (0..=3).flat_map(move |y| (-2..=2).map(move |z| (x, y, z)))) {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 3 { Block::Water } else { Block::Stone });
        }
        sim.live(false);
        assert!(sim.entities.me.vitals.without_air > 0.0);
    }

    #[test]
    fn one_that_pulls_a_sled_can_be_saddled() {
        let mut sim = before();
        sim.entities.sleds.push(crate::Sled::at(sim.entities.me.player.pos.raw() + Vec3::X * 3.0, 0.0));
        sim.entities.me.inventory.add(Item::Saddle, 1);
        for puller in [Puller::Animal(77), Puller::Player(sim.entities.me.id)] {
            sim.entities.sleds[0].ropes = vec![puller];
            assert_eq!(sim.click_on_animal(), Some(AnimalClick::PutSaddleOn(0)));
        }
    }

    #[test]
    fn whoever_crouches_gets_the_saddle_off_one_that_pulls_a_sled() {
        let mut sim = before();
        sim.entities.animals[0].life.saddled = true;
        sim.entities.sleds.push(crate::Sled::at(sim.entities.me.player.pos.raw() + Vec3::X * 3.0, 0.0));
        sim.entities.sleds[0].ropes = vec![Puller::Animal(77)];
        sim.entities.me.player.crouched = 1.0;
        sim.entities.me.player.look_at(sim.entities.animals[0].middle());
        assert_eq!(sim.click_on_animal(), Some(AnimalClick::Harness(0, 0, false)));
        sim.entities.sleds[0].ropes = vec![Puller::Player(sim.entities.me.id)];
        assert_eq!(sim.click_on_animal(), Some(AnimalClick::TakeSaddleOff(0)));
        sim.entities.me.player.crouched = 0.0;
        sim.entities.me.player.look_at(sim.entities.animals[0].middle());
        assert_eq!(sim.click_on_animal(), Some(AnimalClick::Harness(0, 0, true)));
    }

    #[test]
    fn a_fall_hurts_both() {
        for (high, hurts) in [(2.0, false), (8.0, true)] {
            let mut sim = riding();
            let full = (sim.entities.me.player.health, sim.entities.animals[0].health);
            sim.entities.animals[0].pos.y += high;
            (0..2 * TICK_RATE as u32).for_each(|_| sim.tick(&Input::default()));
            assert!(sim.entities.animals[0].on_ground);
            let hurt = (sim.entities.me.player.health < full.0 - 1.0, sim.entities.animals[0].health < full.1 - 1.0);
            assert_eq!(
                hurt,
                (hurts, hurts),
                "from {high}: {} {}",
                sim.entities.me.player.health,
                sim.entities.animals[0].health
            );
        }
    }

    #[test]
    fn it_gets_away_from_what_is_put_beside_its_rider() {
        let mut sim = riding();
        let p = sim.entities.animals[0].pos.floor().as_ivec3();
        (0..3).for_each(|y| sim.world.set(p + IVec3::new(1, y, 0), Block::Stone));
        sim.entities.animals[0].pos.x += 0.4;
        assert!(sim.is_cramped(&sim.entities.animals[0]));
        let before = sim.entities.animals[0].pos;
        sim.entities.me.player.yaw = std::f32::consts::FRAC_PI_2;
        (0..TICK_RATE as u32).for_each(|_| sim.tick(&walk()));
        let went = (sim.entities.animals[0].pos - before).with_y(0.0).length();
        assert!(went > 2.0, "{went}");
    }

    #[test]
    fn it_does_not_go_on_into_a_low_tunnel() {
        let mut sim = riding();
        let p = sim.entities.animals[0].pos.floor().as_ivec3();
        for (x, z) in (-1..=1).flat_map(|x| (-12..0).map(move |z| (x, z))) {
            (0..2).filter(|_| x != 0).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Stone));
            sim.world.set(p + IVec3::new(x, 2, z), Block::Stone);
        }
        // One is put at their head, too.
        sim.world.set(p + IVec3::Y * 2, Block::Stone);
        assert!(sim.is_cramped(&sim.entities.animals[0]));
        let before = sim.entities.animals[0].pos;
        sim.entities.me.player.yaw = 0.0;
        (0..TICK_RATE as u32).for_each(|_| sim.tick(&walk()));
        let went = (before - sim.entities.animals[0].pos).z;
        assert!(went < 1.0, "{went}");
    }

    #[test]
    fn a_fall_hurts_only_once() {
        let mut sim = riding();
        sim.entities.animals[0].pos.y += 8.0;
        let full = sim.entities.me.player.health;
        let mut landed = None;
        for _ in 0..2 * TICK_RATE as u32 {
            // They get off right after.
            if landed.is_some() {
                sim.act(&Action::GetOut);
            }
            sim.tick(&Input::default());
            landed = landed.or((sim.entities.me.player.health < full - 1.0).then_some(sim.entities.me.player.health));
        }
        assert_eq!(sim.entities.me.player.rides, None);
        assert!(
            sim.entities.me.player.health > landed.expect("it hurts") - 1.0,
            "{landed:?}, then {}",
            sim.entities.me.player.health
        );
    }

    #[test]
    fn getting_off_in_the_air_saves_nobody() {
        let hurt = |jumps: bool| {
            let mut sim = riding();
            sim.entities.animals[0].pos.y += 8.0;
            let full = sim.entities.me.player.health;
            for _ in 0..2 * TICK_RATE as u32 {
                let is_low = sim.entities.animals[0].velocity.y < -14.0;
                if jumps && is_low {
                    sim.act(&Action::GetOut);
                }
                sim.tick(&Input::default());
            }
            assert_eq!(sim.entities.me.player.rides.is_none(), jumps);
            full - sim.entities.me.player.health
        };
        let (rides, jumps) = (hurt(false), hurt(true));
        assert!(rides > 1.0 && jumps > 0.8 * rides, "{rides} {jumps}");
    }

    #[test]
    fn whoever_rides_takes_no_rope() {
        let mut sim = riding();
        sim.entities.sleds.push(crate::Sled::at(sim.entities.me.player.pos.raw() + Vec3::X * 2.0, 0.0));
        for puller in [None, Some(Puller::Animal(77))] {
            sim.entities.sleds[0].ropes = Vec::from_iter(puller);
            sim.use_sled(0, crate::sleds::SledPart::Frame, true);
            assert_eq!(sim.entities.sleds[0].ropes, Vec::from_iter(puller));
        }
    }

    #[test]
    fn a_spear_thrown_down_misses_what_its_thrower_rides() {
        let mut sim = riding();
        sim.tick(&Input::default());
        let eye = sim.entities.me.player.eye(1.0);
        let me = sim.entities.me.id;
        let mut hits = |by| {
            let mut spear = crate::drops::Drop::at(crate::Stack::new(Item::Spear, 1), eye);
            (spear.velocity, spear.flying, spear.thrown_by) = (Vec3::new(0.0, -20.0, -4.0), true, Some(by));
            (0..20).find_map(|_| spear.flying.then(|| sim.fly_on(&mut spear, 0))?)
        };
        assert_eq!(hits(me), None);
        assert!(hits(PlayerId(9)).is_some());
    }

    #[test]
    fn one_that_dies_drops_its_saddle_and_its_rider() {
        let mut sim = riding();
        let animal = Who::Animal(sim.entities.animals[0].id);
        sim.turn().hurt(Actor::Hazard(Hazard::Fall), animal, Harm::new(1000.0, None));
        (0..3).for_each(|_| sim.tick(&Input::default()));
        assert_eq!((sim.entities.me.player.rides, sim.entities.me.player.seated), (None, false));
        assert_eq!(sim.entities.drops.iter().filter(|d| d.item() == Item::Saddle).count(), 1);
        assert!(!sim.entities.animals[0].life.saddled);
    }

    #[test]
    fn nobody_else_gets_on_one_that_is_ridden() {
        let mut sim = riding();
        assert!(sim.is_ridden(&sim.entities.animals[0]));
        let friend = crate::PlayerId(9);
        sim.join(friend);
        sim.as_player(friend, |sim| {
            sim.get_on(0);
            assert_eq!(sim.entities.me.player.rides, None);
        });
    }

    #[test]
    fn riders_are_saved() {
        let sim = riding();
        let mut again = made::load(&sim.save(), 2).expect("it loads");
        again.tick(&Input::default());
        assert_eq!((again.entities.me.player.rides, again.entities.me.player.seated), (Some(77), true));
        assert!(again.entities.animals.iter().any(|a| a.life.id == 77 && a.life.saddled));
    }
}
