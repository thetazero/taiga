//! Miners that magic went wrong with, long dead, that it still holds together: it glows in their ribs. They lie as heaps of
//! bones. One rises when anything alive gets near enough to be heard, and goes for it with its pickaxe, through walls too. Once
//! it has lost everyone, it falls apart where it stands, and waits for the next. That heals it: who backs off to rest has to
//! start over. Once it's killed, it's gone for good.
//!
//! In the forges under volcanoes, they're smiths. Those rise from ashes and strike with hammers, slower and harder. Fire and lava do
//! nothing to them.
//!
//! They have the body of an animal, but not its ways: they don't eat, sleep, breed or fear anything, and never back off. A blow
//! of theirs takes a while to come down, and then a while until the next, which is when to hit them.

use crate::animals::{Animal, Kind, bites_through};
use crate::chunk::{Chunk, ChunkPos};
use crate::damage::{Actor, Harm};
use crate::dragons::{Attack, Strike};
use crate::hands::march;
use crate::paths::{Aim, Through};
use crate::places::PlaceSet;
use crate::senses::{Creature, Foe, Who};
use crate::{Block, Material, Point, Setting, Sim, Sound, TICK, Turn, World};
use glam::{IVec3, Vec3};

pub const TALL: f32 = 1.8;
/// How tall its heap of bones is.
pub(crate) const LIES: f32 = 0.3;
pub(crate) const SIZE: (f32, f32) = (0.6, TALL);
/// Blocks per second. The player walks at 4.5, and runs at 7.
pub(crate) const SPEED: f32 = 4.8;
/// One can walk away from those.
pub(crate) const SMITH_SPEED: f32 = 3.4;
/// How much health its pickaxe takes, how far that reaches from its middle, in blocks, and how near it gets before it strikes.
/// See `Strike::times` for how long that takes.
pub(crate) const PICK: f32 = 28.0;
pub(crate) const HAMMER: f32 = 48.0;
pub(crate) const REACH: f32 = 2.1;
const STRIKES_FROM: f32 = 2.2;
/// How fast it steps into a blow, in blocks per second, for as long as it turns after someone.
const STEPS_IN: f32 = 2.2;
/// For how much of the time until a blow comes down it still turns after someone, 0 to 1.
const AIMS: f32 = 0.6;
/// For how many seconds it reels when it's hit, and in how many it doesn't again: or hitting fast would keep it from ever striking.
const REELS: f32 = 0.35;
const STEADIES: f32 = 3.5;
/// How close it comes to whom it's after.
const BESIDE: f32 = 0.8;
/// How far off a heap of bones hears someone, of how far they're heard. So those who sneak by don't wake it.
const HEARS: f32 = 0.8;
/// How far it can be from whom it's after, in blocks.
const FOLLOWS: f32 = 32.0;
/// How many seconds it takes to rise, and for how many it waits for someone to come back.
const RISES: f32 = 1.8;
const WAITS: f32 = 8.0;

/// Whether someone who makes this much noise, in blocks, wakes a heap that's this far off.
fn wakes(distance: f32, noise: f32) -> bool {
    distance < noise * HEARS
}

/// Whether it reels, if it's this many seconds until it may again.
fn reels(until: f32) -> bool {
    until > STEADIES - REELS
}

/// Whether a blow lands on what's off by this from the middle of it, once it has stepped in as close as it gets.
fn can_land(off: Vec3) -> bool {
    let near = off.with_y(0.0).length().min(BESIDE - SIZE.0 / 2.0);
    near.hypot(off.y) < REACH
}

/// Whether they don't go for someone, as those are over all that a blow reaches from where it stands: spiders on a ceiling, or
/// squirrels up a tree. They go for players wherever those are.
fn is_overhead(stands: Point, who: &Creature) -> bool {
    who.kind.is_some() && (who.seen_at - stands).y > TALL / 2.0 + REACH
}

/// Whether someone who's off by this is in front of a blow that goes this way.
fn is_ahead(way: Vec3, off: Vec3) -> bool {
    off.with_y(0.0).normalize_or_zero().dot(way) > 0.5
}

/// What a blow does that goes this way. It shoves whoever it hits, whether or not they ever hit it.
fn blow(skeleton: &Animal, way: Vec3) -> Harm {
    Harm::bite(skeleton.kind.bite(), way * 5.0 + Vec3::Y * 3.0)
}

impl Kind {
    /// Whether it's alive, unlike the undead and what's only snow.
    pub(crate) fn lives(self) -> bool {
        !self.rises() && self != Kind::FrostWalker
    }

    /// Whether it's undead, and rises from what's left of it.
    pub fn rises(self) -> bool {
        matches!(self, Kind::Skeleton | Kind::Smith)
    }

    /// Whether fire and lava do nothing to it.
    pub(crate) fn is_fireproof(self) -> bool {
        self == Kind::Smith
    }

    /// What it strikes with.
    fn strikes(self) -> Strike {
        if self == Kind::Smith { Strike::Hammer } else { Strike::Pick }
    }

    /// Who rises from a heap.
    fn risen_from(heap: Block) -> Self {
        if heap == Block::AshHeap { Kind::Smith } else { Kind::Skeleton }
    }
}

impl Animal {
    /// Whether skeletons go for it: not what's out of their reach, in a burrow or in the water, or what flies off or hangs from
    /// the ceiling.
    pub(crate) fn is_hunted_by_undead(&self) -> bool {
        self.kind.lives() && !self.is_dead() && !self.is_underground() && !self.kind.swims() && !self.kind.flies()
    }

    /// Get over being hit, by a tick, whoever it's after meanwhile.
    fn calms_down(&mut self) {
        self.foe = self.foe.map(|foe| Foe { left: foe.left - TICK, ..foe }).filter(|foe| foe.left > 0.0);
    }

    /// Who hit it last, from however far off, for as long as it's angry about that.
    fn who_hit_it<'a>(&self, mut all: impl Iterator<Item = &'a Creature>) -> Option<Creature> {
        let who = self.foe?.who;
        all.find(|c| c.who == who && c.pos.distance(self.pos) < FOLLOWS).copied()
    }

    /// What's left of it, if it's undead.
    fn heap(&self) -> Block {
        match self.kind {
            Kind::Smith => Block::AshHeap,
            _ if self.helmet => Block::BonesWithHelmet,
            _ => Block::BoneHeap,
        }
    }

    /// One that's about to rise from a heap of bones.
    fn from_bones(p: IVec3, bones: Block) -> Self {
        let pos = Point::from(p.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        let mut skeleton = Self::at(Kind::risen_from(bones), pos);
        skeleton.helmet = bones == Block::BonesWithHelmet;
        skeleton.begin_to_rise();
        skeleton
    }

    /// Have it be only bones, that are about to rise.
    pub(crate) fn begin_to_rise(&mut self) {
        (self.stands, self.until_turn) = (0.0, WAITS);
    }
}

impl World {
    pub(crate) fn change_bones(&mut self, p: IVec3, before: Block, after: Block) {
        if after.is_bone_heap() {
            self.bones.insert(p);
        } else if before.is_bone_heap() {
            self.bones.remove(&p);
        }
    }

    /// Something happened to a heap of bones, so the miner has to rise: once all animals have had their turn, as this may be in
    /// that of one.
    pub(crate) fn disturb_bones(&mut self, p: IVec3) {
        let bones = self.at(p).unwrap_or(Block::BoneHeap);
        let left = self.left_without(p);
        self.set(p, left);
        self.broken.push((p, bones));
    }

    /// Whether a heap of bones can lie there.
    pub(crate) fn fits_bones(&self, p: IVec3) -> bool {
        self.at(p - IVec3::Y).is_some_and(Block::is_level) && self.at(p).is_some_and(Block::has_room)
    }

    pub(crate) fn find_bones(&mut self, pos: ChunkPos, chunk: &Chunk) {
        let bones = chunk.filled().filter(|(_, block)| block.is_bone_heap());
        self.bones.extend(bones.map(|(i, _)| Chunk::cell(pos, i)));
    }
}

impl Sim {
    /// Have those rise that hear someone.
    pub(crate) fn wake_bones(&mut self, players: &[Creature]) {
        if self.world.bones.is_empty() {
            return;
        }
        let animals = self.entities.animals.iter().filter(|a| a.is_hunted_by_undead());
        let living: Vec<_> = players.iter().copied().chain(animals.map(Creature::animal)).collect();
        let hears = |p: &IVec3| {
            let at = Point::from(p.as_vec3() + 0.5);
            let stands = at + Vec3::NEG_Y * 0.5;
            living.iter().any(|c| wakes(c.pos.distance(at), c.noise) && !is_overhead(stands, c))
        };
        let mut woken: Vec<_> = self.world.bones.iter().copied().filter(hears).collect();
        woken.sort_unstable_by_key(|p| p.to_array());
        woken.into_iter().for_each(|p| self.raise(p));
    }

    /// Have a miner rise from its bones.
    pub(crate) fn raise(&mut self, p: IVec3) {
        let bones = self.world.at(p).unwrap_or(Block::BoneHeap);
        let left = self.world.left_without(p);
        self.world.set(p, left);
        self.rise_from(p, bones);
    }

    /// The same, if the bones are gone already.
    pub(crate) fn rise_from(&mut self, p: IVec3, bones: Block) {
        let skeleton = Animal::from_bones(p, bones);
        self.make_noise(Sound::Creak(Material::Stone), skeleton.middle());
        self.entities.animals.push(skeleton);
    }
}

impl Turn<'_> {
    /// What it does in a tick. `others` are where all of them are.
    pub(crate) fn tick_skeleton(
        &mut self,
        skeleton: &mut Animal,
        players: &[Creature],
        living: &[Creature],
        others: &[(u32, Point)],
    ) {
        skeleton.calms_down();
        let stands = skeleton.pos;
        let gets_at = |c: &Creature| !is_overhead(stands, c);
        let noticed = skeleton.picks(players.iter().chain(living), FOLLOWS, gets_at).copied();
        let foe = noticed.or_else(|| skeleton.who_hit_it(players.iter().chain(living)));
        let sinks = foe.is_none() && skeleton.until_turn <= 0.0 && self.room_for_bones(skeleton).is_some();
        let rises = if sinks { -TICK } else { TICK } * TALL / RISES;
        let was = skeleton.stands;
        skeleton.stands = (was + rises).clamp(0.0, TALL);
        if skeleton.stands > was
            && let Some(over) = skeleton.body().touched(&self.world.chunks).into_iter().max_by_key(|p| p.y)
        {
            skeleton.stands = was;
            self.dig_through(skeleton, over);
        }
        if sinks && skeleton.stands <= 0.0 {
            self.fall_apart(skeleton);
        }
        skeleton.until_attack = (skeleton.until_attack - TICK).max(0.0);
        if skeleton.since_hit <= 0.0 && skeleton.until_attack <= 0.0 {
            (skeleton.until_attack, skeleton.attack) = (STEADIES, None);
        }
        if skeleton.stands < TALL || reels(skeleton.until_attack) {
            skeleton.step(&self.world, Vec3::ZERO, false);
            return;
        }
        if let Some(attack) = skeleton.attack {
            self.swing(skeleton, attack, foe, players.iter().chain(living));
            return;
        }
        let Some(foe) = foe else {
            skeleton.step(&self.world, Vec3::ZERO, false);
            skeleton.until_turn -= TICK;
            return;
        };
        skeleton.until_turn = WAITS;
        let off = self.within_blow(skeleton.middle(), &foe, STRIKES_FROM).filter(|off| can_land(*off));
        if off.is_some_and(|off| off.length() < REACH || self.can_step_in(skeleton, off)) {
            let way = (foe.pos - skeleton.pos).with_y(0.0).normalize_or(skeleton.facing());
            skeleton.attack = Some(Attack { strike: skeleton.kind.strikes(), time: 0.0, way });
            skeleton.step(&self.world, Vec3::ZERO, false);
        } else {
            self.go_at(skeleton, &foe, others);
        }
    }

    /// Whether nothing keeps it from getting close enough for a blow to someone who's off by this. Or it would strike at them
    /// through a hole in a wall forever, rather than dig.
    fn can_step_in(&self, skeleton: &Animal, off: Vec3) -> bool {
        let by = off.with_y(0.0).normalize_or_zero() * (STRIKES_FROM - REACH + 0.05);
        [0, 2].into_iter().all(|axis| skeleton.body().free_distance(&self.world.chunks, axis, by[axis]) == by[axis])
    }

    /// How far off someone is from the middle of a skeleton, if that's within reach, with nothing in between.
    fn within_blow(&self, from: Point, who: &Creature, reach: f32) -> Option<Vec3> {
        let at = match who.who {
            Who::Player(id) => self.entities.me.someone(id).map(|p| p.nearest(from)),
            Who::Animal(_) => Some(who.seen_at),
        };
        let at = at.filter(|&at| from.distance(at) < reach && bites_through(&self.world, from, at))?;
        Some(at - from)
    }

    /// Go on with a blow: whoever is in front of it once it comes down is struck, whoever it was meant for. It turns after them
    /// only until shortly before.
    fn swing<'a>(
        &mut self,
        skeleton: &mut Animal,
        attack: Attack,
        foe: Option<Creature>,
        all: impl Iterator<Item = &'a Creature>,
    ) {
        let (lasts, lands, _) = attack.strike.times();
        let mut now = Attack { time: attack.time + TICK, ..attack };
        let mut on = Vec3::ZERO;
        if let Some(foe) = foe.filter(|_| now.time < lands * AIMS) {
            let to = (foe.pos - skeleton.pos).with_y(0.0);
            now.way = to.normalize_or(now.way);
            on = if to.length() > BESIDE { now.way * STEPS_IN } else { Vec3::ZERO };
        }
        skeleton.turn_to(now.way);
        skeleton.step(&self.world, on, false);
        skeleton.attack = Some(now).filter(|a| a.time < lasts);
        if !(attack.time < lands && now.time >= lands) {
            return;
        }
        let from = skeleton.middle();
        self.make_noise(Sound::Throw, from);
        let hit: Vec<_> = all
            .filter(|c| {
                is_ahead(now.way, c.pos - skeleton.pos)
                    && self.within_blow(from, c, skeleton.kind.bite_reach()).is_some()
            })
            .map(|c| c.who)
            .collect();
        let harm = blow(skeleton, now.way);
        hit.into_iter().for_each(|who| self.hurt(Actor::Animal(skeleton), who, harm.clone()));
    }

    /// Walk straight up to someone, through whatever is in the way: it has a pickaxe.
    fn go_at(&mut self, skeleton: &mut Animal, foe: &Creature, others: &[(u32, Point)]) {
        let goal = || PlaceSet::from_iter([self.world.cell_under(foe.pos)]);
        self.finds_way(skeleton, Aim::Foe, (Through::Soft, true), goal);
        let to = (foe.pos - skeleton.pos).with_y(0.0);
        let on = self.work_along(skeleton, Aim::Foe, foe.pos, skeleton.kind.speed());
        let wanted = on.unwrap_or_else(|| {
            // It gets no closer, so it digs away what they stand on, or are behind.
            let ahead = Point::from(foe.pos.raw().with_y(skeleton.middle().y));
            self.hew(skeleton, ahead);
            skeleton.turn_to(to);
            if to.length() < BESIDE { Vec3::ZERO } else { to.normalize_or_zero() * skeleton.kind.speed() }
        });
        let apart = skeleton.keeps_apart(others);
        skeleton.step(&self.world, wanted + apart, skeleton.hops);
    }

    /// Dig at the first thing in the way to somewhere, if that's in reach.
    fn hew(&mut self, skeleton: &mut Animal, to: Point) {
        let from = skeleton.middle();
        let (way, far) = ((to - from).normalize_or_zero(), from.distance(to) + 0.5);
        let is_in_the_way = |p: IVec3| self.world.at(p).is_some_and(Block::is_solid);
        let first = march(from, way, far.min(REACH)).map(|s| s.pos).find(|&p| is_in_the_way(p));
        if let Some(p) = first {
            self.dig_through(skeleton, p);
        }
    }
}

impl Setting {
    /// Where its bones would lie, if there's room for them. If not, it stays up.
    fn room_for_bones(&self, skeleton: &Animal) -> Option<IVec3> {
        let p = (skeleton.pos + Vec3::Y * 0.1).floor().as_ivec3();
        self.world.fits_bones(p).then_some(p)
    }

    /// Become a heap of bones again.
    fn fall_apart(&mut self, skeleton: &mut Animal) {
        if let Some(p) = self.room_for_bones(skeleton) {
            self.world.set(p, skeleton.heap());
            self.make_noise(Sound::Creak(Material::Stone), skeleton.middle());
            skeleton.fell_apart = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::hits_to_kill;
    use crate::body::cells_between;
    use crate::metal::{Metal, Tool};
    use crate::senses::{RUN_NOISE, WALK_NOISE};
    use crate::{Input, Item, made};

    #[test]
    fn who_walks_by_wakes_them_and_who_sneaks_does_not() {
        assert!(wakes(6.0, WALK_NOISE) && wakes(10.0, RUN_NOISE) && !wakes(4.0, WALK_NOISE * 0.5));
        assert!(!wakes(16.0, RUN_NOISE), "not those in the next room");
    }

    #[test]
    fn one_that_was_saved_while_it_rose_goes_on_from_its_bones() {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        sim.rise_from(sim.entities.me.player.pos.floor().as_ivec3() + IVec3::X * 3, Block::BoneHeap);
        let again = Sim::load(&sim.save(), 1).unwrap();
        let stands: Vec<_> =
            again.entities.animals.iter().filter(|a| a.kind == Kind::Skeleton).map(|a| a.stands).collect();
        assert_eq!(stands, [0.0], "or it would stand up through what's over it");
    }

    #[test]
    fn it_takes_a_few_blows_either_way() {
        let hits = |metal| hits_to_kill(Kind::Skeleton, Item::Tool(Tool::Sword, metal));
        assert!((4..=9).contains(&hits(Metal::Copper)) && hits(Metal::Iron) <= hits(Metal::Copper));
        assert!((4..=6).contains(&((100.0 / PICK).ceil() as u32)));
        assert_eq!((100.0 / HAMMER).ceil() as u32, 3, "of a smith");
    }

    #[test]
    fn who_rises_leaves_the_heap_that_it_rose_from() {
        for heap in [Block::BoneHeap, Block::BonesWithHelmet, Block::AshHeap] {
            assert_eq!(Animal::from_bones(IVec3::ZERO, heap).heap(), heap);
        }
    }

    #[test]
    fn smiths_are_slower_and_show_their_blows_for_longer() {
        let lands = |strike: Strike| strike.times().1;
        assert!(SMITH_SPEED < 4.5, "one can walk away");
        assert!(lands(Strike::Hammer) > lands(Strike::Pick) + 0.2);
        assert!(STRIKES_FROM + 4.5 * lands(Strike::Hammer) * (1.0 - AIMS) > REACH + 0.5);
    }

    #[test]
    fn whoever_steps_aside_or_back_is_not_struck() {
        assert!(is_ahead(Vec3::X, Vec3::new(1.0, 0.5, 0.3)));
        assert!(!is_ahead(Vec3::X, Vec3::Z) && !is_ahead(Vec3::X, Vec3::NEG_X));
        let (lasts, lands, _) = Strike::Pick.times();
        // Walking backward.
        assert!(STRIKES_FROM + 4.5 * lands - STEPS_IN * lands * AIMS > REACH + 0.5);
        assert!(lasts - lands > 0.5, "that's when to hit it");
    }

    #[test]
    fn it_only_strikes_at_what_it_can_hit() {
        assert!(can_land(Vec3::X * STRIKES_FROM) && can_land(Vec3::new(1.5, 1.6, 0.0)));
        // Someone at the edge of a ledge 3 blocks up.
        assert!(!can_land(Vec3::new(0.3, 3.0 - TALL / 2.0, 0.0)));
    }

    #[test]
    fn it_fears_no_fire_and_is_only_hit_as_far_as_it_has_risen() {
        let mut skeleton = Animal::from_bones(IVec3::ZERO, Block::BoneHeap);
        let tall = |skeleton: &Animal| skeleton.upright().height;
        assert!(!skeleton.fears_fires() && (0.1..0.5).contains(&tall(&skeleton)), "{}", tall(&skeleton));
        skeleton.stands = TALL;
        assert_eq!(tall(&skeleton), TALL);
    }

    #[test]
    fn it_does_not_reel_from_each_hit() {
        assert!(reels(STEADIES) && !reels(STEADIES - REELS - 0.01) && !reels(0.0));
        let (lasts, ..) = Strike::Pick.times();
        assert!(STEADIES - REELS > lasts, "there's time for a blow in between");
    }

    /// A closed room of stone, with a heap of bones in its middle.
    fn crypt() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 3);
        sim.animals.spawning = false;
        (sim.collapses, sim.flows) = (false, false);
        made::settle(&mut sim);
        let middle = sim.entities.me.player.pos.floor().as_ivec3().with_y(20);
        for p in cells_between(middle - 8, middle + 8) {
            let off = p - middle;
            let is_open = off.x.abs() <= 6 && off.z.abs() <= 6 && (0..4).contains(&off.y);
            sim.world.set(p, if is_open { Block::Air } else { Block::Stone });
        }
        sim.world.set(middle, Block::BoneHeap);
        sim.entities.me.player.pos = Point::from(middle.as_vec3() + Vec3::Y * 60.0);
        (sim, middle)
    }

    fn wait(sim: &mut Sim, seconds: f32, until: impl Fn(&Sim) -> bool) -> bool {
        (0..(seconds / TICK) as u32).any(|_| {
            (sim.entities.me.vitals.food, sim.entities.me.vitals.warmth) = (100.0, 100.0);
            sim.entities.me.player.velocity = Vec3::ZERO;
            sim.tick(&Input::default());
            until(sim)
        })
    }

    fn skeletons(sim: &Sim) -> usize {
        sim.entities.living().filter(|a| a.kind == Kind::Skeleton).count()
    }

    #[test]
    fn one_rises_kills_what_lives_and_lies_down_again() {
        let (mut sim, middle) = crypt();
        let hare = Animal::at(Kind::Hare, middle.as_vec3() + Vec3::new(3.5, 0.0, 0.5));
        sim.entities.animals = [hare].into();
        assert!(wait(&mut sim, 2.0, |sim| skeletons(sim) == 1), "it hears the hare");
        assert_eq!(sim.world.at(middle), Some(Block::Air));
        assert!(wait(&mut sim, 20.0, |sim| !sim.entities.living().any(|a| a.kind == Kind::Hare)), "it kills it");
        assert!(wait(&mut sim, 2.0 * WAITS, |sim| skeletons(sim) == 0 && sim.world.bones.len() == 1));
    }

    #[test]
    fn it_rises_when_its_floor_or_its_bones_are_dug_away_and_leaves_the_snow() {
        for (dug, snow) in [(IVec3::NEG_Y, 0), (IVec3::ZERO, 3)] {
            let (mut sim, middle) = crypt();
            sim.world.bury(middle, snow);
            let block = sim.world.at(middle + dug).unwrap();
            let given = sim.turn().gather(middle + dug, block);
            assert!(given.iter().all(|stack| stack.item() != Item::Bone), "{given:?}");
            sim.drop_broken();
            assert_eq!((skeletons(&sim), sim.world.bones.len()), (1, 0), "{dug}");
            assert_eq!(sim.world.at(middle), Some(Block::of_snow(snow)));
            assert!(sim.entities.drops.iter().all(|i| i.item() != Item::Bone));
        }
    }

    #[test]
    fn it_lies_down_in_thin_snow_and_stays_up_where_there_is_no_room() {
        let (mut sim, middle) = crypt();
        for (block, lies) in [(Block::of_snow(2), true), (Block::Rails, false)] {
            sim.entities.animals.clear();
            sim.world.set(middle, block);
            sim.rise_from(middle, Block::BoneHeap);
            (sim.entities.animals[0].stands, sim.entities.animals[0].until_turn) = (TALL, 0.0);
            assert_eq!(wait(&mut sim, 1.5 * RISES, |sim| skeletons(sim) == 0), lies, "{block:?}");
            assert!(lies || sim.entities.animals[0].stands == TALL);
            assert_eq!(sim.world.bones.len(), usize::from(lies));
        }
    }

    #[test]
    fn its_first_blow_shoves_too() {
        let (mut sim, _) = hunted(1.5);
        let mut miner = sim.entities.animals.remove(0);
        let (me, harm) = (Who::Player(sim.entities.me.id), blow(&miner, Vec3::X));
        assert!(miner.foe.is_none());
        sim.turn().hurt(Actor::Animal(&mut miner), me, harm);
        assert!(sim.entities.me.player.velocity.x > 1.0);
    }

    #[test]
    fn a_wall_with_a_hole_at_the_floor_does_not_keep_it_out_either() {
        let (mut sim, middle) = hunted(3.15);
        for p in cells_between(middle + IVec3::new(1, 1, -6), middle + IVec3::new(1, 3, 6)) {
            sim.world.set(p, Block::Stone);
        }
        assert!(wait(&mut sim, 20.0, |sim| sim.entities.me.player.health < 95.0));
    }

    #[test]
    fn one_with_a_helmet_keeps_it_until_it_is_killed_and_then_gives_it() {
        for bones in [Block::BoneHeap, Block::BonesWithHelmet] {
            let (mut sim, middle) = crypt();
            sim.world.set(middle, bones);
            sim.raise(middle);
            let gives = sim.entities.animals[0].gives().contains(&(Item::MinersHelmet, 1));
            assert_eq!(gives, bones == Block::BonesWithHelmet);
            (sim.entities.animals[0].stands, sim.entities.animals[0].until_turn) = (TALL, 0.0);
            assert!(wait(&mut sim, 1.5 * RISES, |sim| skeletons(sim) == 0));
            assert_eq!(sim.world.at(middle), Some(bones));
        }
    }

    #[test]
    fn once_killed_it_stays_dead() {
        let (mut sim, middle) = crypt();
        sim.raise(middle);
        sim.entities.animals[0].health = 0.0;
        assert!(!wait(&mut sim, 12.0, |sim| skeletons(sim) > 0) && sim.world.bones.is_empty());
        let bones = sim.entities.animals.first().map(|a| a.gives().into_iter().any(|g| g.0 == Item::Bone && g.1 > 0));
        assert_ne!(bones, Some(false));
    }

    /// The player stands this far from where the bones were, with a miner up and after them.
    fn hunted(x: f32) -> (Sim, IVec3) {
        let (mut sim, middle) = crypt();
        sim.raise(middle);
        sim.entities.animals[0].stands = TALL;
        sim.entities.me.player.pos = Point::from(middle.as_vec3() + Vec3::new(x, 0.01, 0.5));
        (sim, middle)
    }

    /// The player hits the miner.
    fn hit(sim: &mut Sim) {
        let (by, harm) = (sim.entities.me.id, Harm::weapon(1.0, sim.entities.me.player.pos, Vec3::NEG_X));
        let miner = Who::Animal(sim.entities.animals[0].id);
        sim.turn().hurt(Actor::Player(by), miner, harm);
    }

    #[test]
    fn it_never_backs_off_when_hit() {
        let (mut sim, _) = hunted(5.5);
        let far = |sim: &Sim| sim.entities.animals[0].pos.distance(sim.entities.me.player.pos);
        wait(&mut sim, 0.3, |_| false);
        hit(&mut sim);
        wait(&mut sim, 1.0, |_| false);
        let mut last = far(&sim);
        for _ in 0..20 {
            wait(&mut sim, 0.1, |_| false);
            assert!(far(&sim) < last + 0.05 || far(&sim) < 2.0, "{} after {last}", far(&sim));
            last = far(&sim);
        }
        assert!(last < 2.0, "{last}");
    }

    #[test]
    fn it_goes_for_whoever_shoots_it_though_it_does_not_hear_them() {
        let mut miner = Animal::from_bones(IVec3::ZERO, Block::BoneHeap);
        let archer = Creature { noise: 0.0, ..Creature::animal(&Animal::at(Kind::Hare, Point::from(Vec3::X * 20.0))) };
        assert!(miner.who_hit_it([archer].iter()).is_none());
        miner.blame(Some(archer.who), archer.pos);
        assert!(miner.who_hit_it([archer].iter()).is_some_and(|c| c.who == archer.who));
        let far = Creature { pos: Point::from(Vec3::X * (FOLLOWS + 2.0)), ..archer };
        assert!(miner.who_hit_it([far].iter()).is_none());
    }

    #[test]
    fn it_gets_over_a_hit_while_it_fights_too() {
        let (mut sim, _) = hunted(5.5);
        hit(&mut sim);
        let left = |sim: &Sim| sim.entities.animals[0].foe.unwrap().left;
        let before = left(&sim);
        wait(&mut sim, 0.5, |_| false);
        assert!(left(&sim) < before - 0.4, "{} after {before}", left(&sim));
    }

    #[test]
    fn what_flies_does_not_distract_it() {
        let hunted = |kind| Animal::at(kind, Point::from(Vec3::Y * 20.0)).is_hunted_by_undead();
        assert!(hunted(Kind::Hare) && !hunted(Kind::Bat) && !hunted(Kind::Grouse));
    }

    #[test]
    fn what_hangs_over_it_does_not_distract_it() {
        let up = |y: f32| Creature::animal(&Animal::at(Kind::CaveSpider, Point::from(Vec3::Y * y)));
        let player = Creature { kind: None, ..up(5.0) };
        let stands = Point::from(Vec3::ZERO);
        assert!(is_overhead(stands, &up(4.0)) && !is_overhead(stands, &up(0.0)) && !is_overhead(stands, &player));
    }

    #[test]
    fn it_digs_its_way_up_from_under_a_floor() {
        let (mut sim, middle) = crypt();
        sim.world.set(middle + IVec3::Y, Block::Stone);
        sim.raise(middle);
        wait(&mut sim, 1.0, |_| false);
        let it = &sim.entities.animals[0];
        assert!(it.pos.y < middle.y as f32 + 0.1 && it.stands < 1.1, "{} {}", it.pos.y, it.stands);
        assert!(wait(&mut sim, 30.0, |sim| sim.entities.animals[0].stands == TALL));
        assert_eq!(sim.world.at(middle + IVec3::Y), Some(Block::Air));
    }

    #[test]
    fn walls_do_not_keep_it_out() {
        let (mut sim, middle) = hunted(5.0);
        for p in cells_between(middle + IVec3::new(3, 0, -6), middle + IVec3::new(3, 3, 6)) {
            sim.world.set(p, Block::Stone);
        }
        assert!(wait(&mut sim, 30.0, |sim| sim.entities.me.player.health < 95.0));
    }

    #[test]
    fn it_strikes_players_too() {
        let (mut sim, middle) = crypt();
        sim.entities.me.player.pos = Point::from(middle.as_vec3() + Vec3::new(3.5, 0.01, 0.5));
        assert!(wait(&mut sim, 10.0, |sim| sim.entities.me.player.health < 95.0));
    }

    /// Swinging whenever they can is not enough: they have to step back too.
    #[test]
    fn standing_and_swinging_gets_one_hurt() {
        let (mut sim, _) = hunted(5.5);
        sim.entities.me.inventory.add(Item::Tool(Tool::Sword, Metal::Iron), 1);
        for _ in 0..(12.0 / TICK) as u32 {
            (sim.entities.me.vitals.food, sim.entities.me.vitals.warmth) = (100.0, 100.0);
            let Some(it) = sim.entities.animals.first().filter(|a| !a.is_dead()) else { break };
            let to = it.middle() - (sim.entities.me.player.pos + Vec3::Y * 1.6);
            (sim.entities.me.player.yaw, sim.entities.me.player.pitch) =
                (to.x.atan2(-to.z), (to.y / to.length()).asin());
            sim.tick(&Input { dig: true, ..Input::default() });
        }
        println!(
            "left {} of theirs, {} of its",
            sim.entities.me.player.health,
            sim.entities.animals.first().map_or(0.0, |a| a.health)
        );
        assert!((1.0..80.0).contains(&sim.entities.me.player.health), "{}", sim.entities.me.player.health);
    }
}
