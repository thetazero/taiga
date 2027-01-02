//! Gloson, a ghost sow with a saw for a back. At night she runs at players, to get between their legs and saw them apart.
//! Once she's close, she can't turn anymore, so they can step aside. In a crouch, their legs are closed, and she turns away.
//! She has a rune stick in her mouth, and only as she runs does she hold it so loosely that it can be snatched. Without it,
//! she's only shy. Whoever breaks the stick clears the sky around them.

use crate::animals::{Animal, bites_through};
use crate::climate::is_night;
use crate::damage::{Actor, Harm};
use crate::hindsight;
use crate::paths::{Aim, Through};
use crate::places::PlaceSet;
use crate::senses::{Creature, Who};
use crate::{Block, Item, Material, PlayerId, Point, Sim, Sound, TICK, Turn, World};
use glam::{IVec3, Mat3, Vec3};

/// Blocks per second as she charges. Players run at 7.
pub(crate) const SPEED: f32 = 9.5;
/// How fast she goes to where she charges from, in blocks per second.
const TROTS: f32 = 4.0;
/// How far off she charges from, in blocks, and for how many seconds she tries to get that far off before she charges anyway.
const RUN_UP: [f32; 2] = [8.0, 17.0];
const TRIES: f32 = 5.0;
/// How close she comes to who she can't run at from there, in blocks.
const KEEPS_OFF: f32 = 4.0;
/// How high over her feet nothing may be in her way, in blocks: she hops over what's lower.
const CLEARS: f32 = 1.3;
/// Seconds that she scrapes the ground before she runs, how often that's heard, and how long she rests after a run.
const SCRAPES: f32 = 1.1;
const SCRAPE_EVERY: f32 = 0.35;
const RESTS: f32 = 2.5;
/// How long she's dazed if she ran into something, and for how many seconds she has to be stuck for that.
const DAZED: f32 = 5.0;
const STUCK: f32 = 0.35;
/// Closer than this, she can't turn after them anymore, in blocks.
const COMMITS: f32 = 6.0;
/// How near and far someone who crouches is as she turns away from them, in blocks, and by how much, in radians: she passes
/// too far off for them to get at her.
const TURNS_AWAY: [f32; 2] = [5.0, 10.0];
const AWAY_BY: f32 = 0.9;
/// For how many seconds she runs after someone at most: long enough to catch up with who runs away on foot.
const LASTS: f32 = 7.0;
/// How far she runs on past them, in blocks.
const PAST: f32 = 7.0;
/// How far apart their feet are in height at most for her back to get at someone, in blocks.
const SAW_UP: f32 = 1.3;
/// How hard she throws them: along, and up, in blocks per second.
const THROWS: (f32, f32) = (6.0, 5.0);
/// For how many seconds a stick that was just snatched doesn't break: whoever clicks fast to get it would break it at once.
const HOLDS: f32 = 1.0;
/// Seconds that she runs away once her stick is gone.
const FLEES: f32 = 12.0;

/// Her run at someone.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Charge {
    /// Seconds until she runs.
    scrapes: f32,
    /// Which way she runs.
    way: Vec3,
    /// How many seconds she still runs.
    left: f32,
    /// How many seconds she runs at most from now on, however far off they still are.
    lasts: f32,
    /// Whether she can't turn anymore.
    committed: bool,
    /// For how many seconds something has been in her way.
    stuck: f32,
    /// Whom she has met in this run.
    met: Vec<Who>,
}

impl Charge {
    fn new() -> Self {
        let left = (RUN_UP[1] + PAST) / SPEED;
        Self { scrapes: SCRAPES, way: Vec3::ZERO, left, lasts: LASTS, committed: false, stuck: 0.0, met: Vec::new() }
    }

    fn runs(&self) -> bool {
        self.scrapes <= 0.0
    }

    /// Whether she still runs after another tick.
    fn goes_on(&mut self) -> bool {
        (self.left, self.lasts) = (self.left - TICK, self.lasts - TICK);
        self.left > 0.0 && self.lasts > 0.0
    }

    /// Turn to someone who's that way, or away from them if they crouch.
    fn aim(&mut self, to: Vec3, crouches: bool) {
        let far = to.length();
        if self.committed || far <= 0.0 {
            return;
        }
        self.way = to / far;
        self.left = (far + PAST) / SPEED;
        if crouches && (TURNS_AWAY[0]..TURNS_AWAY[1]).contains(&far) {
            self.way = Mat3::from_rotation_y(AWAY_BY) * self.way;
            self.committed = true;
        }
        self.committed |= far < COMMITS;
    }
}

/// Whether she'd start to run at someone this far off, having tried to get farther off for so many seconds.
fn charges_from(far: f32, tried: f32) -> bool {
    far < RUN_UP[1] && (far >= RUN_UP[0] || tried > TRIES)
}

impl Animal {
    /// Whether her stick can be snatched now.
    fn holds_stick_loosely(&self) -> bool {
        self.rune_stick && self.charge.as_ref().is_some_and(Charge::runs)
    }
}

impl World {
    /// Whether she can run straight from one point to another: there's nothing in the way that she can't hop over or go
    /// through, as loose snow, and ground all along.
    fn has_clear_run(&self, from: Point, to: Point) -> bool {
        let (over_step, way) = (Vec3::Y * CLEARS, to - from);
        let steps = way.length().ceil().max(1.0);
        let holds = |p: IVec3| self.at(p).is_some_and(Block::is_solid) || self.snow_on(p) > 0;
        let has_ground = |i: i32| {
            let p = (from + way * (i as f32 / steps)).floor().as_ivec3();
            (0..=2).any(|down| holds(p - IVec3::Y * down))
        };
        (0..=steps as i32).all(has_ground) && bites_through(self, from + over_step, to + over_step)
    }
}

impl Turn<'_> {
    /// `feared` are all that prey fears, players too.
    pub(crate) fn tick_gloson(&mut self, sow: &mut Animal, feared: &[Creature]) {
        sow.until_attack -= TICK;
        let players = || feared.iter().filter(|c| c.as_player().is_some());
        let is_out = sow.rune_stick && is_night(self.time);
        let hunted = sow.hunts;
        if !is_out && sow.charge.is_none() && sow.foe.take().is_some() {
            // `blame` has set whom she runs from.
            (sow.fear, sow.is_idle, sow.skipped) = (sow.fear.max(FLEES), false, 0);
        }
        // So that she forgets them after a while.
        self.watch_foe(sow, feared);
        let noticed = sow.nearest(feared, |c| c.as_player().is_some() && sow.tracks(c, hunted)).filter(|_| is_out);
        // Whoever she runs at, she still does if she doesn't hear them anymore, and she knows who hurt her.
        let target = noticed.or_else(|| players().find(|c| Some(c.who) == sow.foe.map(|f| f.who)).copied());
        sow.hunts = noticed.map(|c| c.who);
        if let Some(charge) = sow.charge.take() {
            return self.charge_on(sow, charge, target);
        }
        let target = target.filter(|_| is_out);
        let Some(target) = target else {
            sow.until_attack = sow.until_attack.max(0.0);
            // At night, as long as she has her stick, she's afraid of nobody.
            return self.tick_prey(sow, if is_out { &[] } else { feared });
        };
        (sow.asleep, sow.doing, sow.is_idle, sow.skipped) = (false, None, false, 0);
        let to = (target.pos - sow.pos).with_y(0.0);
        let is_clear = self.world.has_clear_run(sow.pos, target.pos);
        let rested = sow.until_attack <= 0.0;
        if !is_clear || to.length() >= RUN_UP[0] {
            // Only the time that she's been backing off counts.
            sow.until_attack = sow.until_attack.max(0.0);
        }
        if rested && is_clear && charges_from(to.length(), -sow.until_attack) {
            sow.route = None;
            sow.anger_at(target.who, target.pos, SCRAPES + LASTS);
            sow.charge = Some(Charge::new());
            self.make_noise(Sound::Grunt, sow.middle());
            sow.step(&self.world, Vec3::ZERO, false);
        } else if rested && to.length() < if is_clear { RUN_UP[0] } else { KEEPS_OFF } {
            let way = sow.flee(&self.around.world, target.pos, TROTS, &mut self.around.animals.random);
            sow.step(&self.world, way, sow.hops);
        } else if rested && is_clear {
            sow.step(&self.world, to.normalize_or_zero() * TROTS, true);
        } else if rested {
            // To where she sees them from.
            let goal = || PlaceSet::from_iter([self.world.cell_under(target.pos)]);
            self.finds_way(sow, Aim::Foe, (Through::Nothing, true), goal);
            let way = sow.walk(&self.world, TROTS);
            sow.step(&self.world, way, sow.hops);
        } else {
            sow.step(&self.world, Vec3::ZERO, false);
            sow.turn_to(to);
        }
    }

    fn charge_on(&mut self, sow: &mut Animal, mut charge: Charge, at: Option<Creature>) {
        (sow.asleep, sow.doing, sow.is_idle, sow.skipped) = (false, None, false, 0);
        let to = at.map(|c| (c.pos - sow.pos).with_y(0.0));
        if !charge.runs() {
            let before = charge.scrapes;
            charge.scrapes -= TICK;
            if (before / SCRAPE_EVERY).ceil() != (charge.scrapes / SCRAPE_EVERY).ceil()
                && let Some(material) = Material::underfoot(&self.world, sow.pos)
            {
                self.make_noise(Sound::Dig(material), sow.pos);
            }
            sow.step(&self.world, Vec3::ZERO, false);
            if let Some(to) = to {
                sow.turn_to(to);
                charge.way = to.normalize_or_zero();
            }
            sow.charge = Some(charge);
            return;
        }
        if let (Some(to), Some(at)) = (to, at) {
            let crouches = at.as_player().is_some_and(|id| self.has_legs_closed(id));
            charge.aim(to, crouches);
        }
        let goes_on = charge.goes_on();
        let (walked, before) = (sow.walked, sow.pos);
        sow.step(&self.world, charge.way * SPEED, true);
        self.hear_steps_of(sow, walked);
        self.saw(sow, &mut charge);
        // However she hops at it.
        let is_stuck = (sow.pos - before).with_y(0.0).length() < 0.2 * SPEED * TICK;
        charge.stuck = if is_stuck { charge.stuck + TICK } else { 0.0 };
        // She has to get going first.
        let hit_something = charge.stuck > STUCK;
        if hit_something {
            self.make_noise(Sound::Strike, sow.middle());
        }
        if hit_something || !goes_on {
            sow.until_attack = if hit_something { DAZED } else { RESTS };
            sow.foe = None;
        } else {
            sow.charge = Some(charge);
        }
    }

    fn has_legs_closed(&self, id: PlayerId) -> bool {
        self.entities.me.someone(id).is_some_and(|p| p.player.is_crouched())
    }

    /// Saw whoever she runs into, animals too, each once in a run.
    fn saw(&mut self, sow: &mut Animal, charge: &mut Charge) {
        let wide = sow.size().0;
        let meets = |pos: Point, other: f32| {
            (pos - sow.pos).with_y(0.0).length() < (wide + other) / 2.0 + 0.15 && (pos.y - sow.pos.y).abs() < SAW_UP
        };
        let animals = self.entities.animals.iter().filter(|a| !a.is_dead() && meets(a.pos, a.size().0));
        let mut met: Vec<_> = animals.map(|a| Who::Animal(a.id)).collect();
        let players = self.entities.me.those_up().filter(|p| {
            // Where they lie, if they're in bed.
            let body = p.body();
            meets(body.pos, body.width)
        });
        met.extend(players.map(|p| Who::Player(p.id)));
        for who in met {
            if charge.met.contains(&who) {
                continue;
            }
            charge.met.push(who);
            // She doesn't get between their legs.
            if matches!(who, Who::Player(id) if self.has_legs_closed(id)) {
                continue;
            }
            let hurts = sow.kind.species().bite.map_or(0.0, |bite| bite.hurts);
            let push = charge.way * THROWS.0 + Vec3::Y * THROWS.1;
            self.hurt(Actor::Animal(&mut *sow), who, Harm::bite(hurts, push));
        }
    }
}

impl Sim {
    /// The gloson that's looked at, if she has her stick, by where she was so many ticks ago.
    pub(crate) fn to_snatch(&self, ago: u32) -> Option<usize> {
        self.animal_seen(ago.min(hindsight::MOST)).filter(|&i| self.entities.animals[i].rune_stick)
    }

    /// Snatch the stick of the one that the player saw before them so many ticks ago, if there was one: she's so fast that
    /// she's out of reach by now if they see the world late. Returns whether they tried.
    pub(crate) fn snatch_seen(&mut self, ago: u32) -> bool {
        let seen = self.to_snatch(ago);
        seen.inspect(|&i| self.snatch(i)).is_some()
    }

    /// Snatch the stick out of her mouth, if she's running and the player stands. Otherwise, she growls.
    pub(crate) fn snatch(&mut self, i: usize) {
        self.entities.me.hands.swing = Some(0.0);
        let stands = !self.entities.me.player.is_crouched();
        let sow = &mut self.entities.animals[i];
        let at = sow.middle();
        if !(stands && sow.holds_stick_loosely()) {
            self.make_noise(Sound::BearGrowl, at);
            return;
        }
        (sow.rune_stick, sow.charge, sow.foe, sow.hunts) = (false, None, None, None);
        (sow.fear, sow.flees_from) = (FLEES, self.entities.me.player.pos);
        self.entities.me.inventory.add(Item::RuneStick, 1);
        self.entities.me.hands.until_breaks = HOLDS;
        self.make_noise(Sound::Bellow, at);
        self.make_noise(Sound::PickUp(Material::Wood), at);
    }

    /// Break the one in hand, which clears the sky.
    pub(crate) fn break_runes(&mut self) {
        if self.entities.me.hands.until_breaks <= 0.0 && self.entities.me.inventory.take(Item::RuneStick, 1) {
            self.entities.me.hands.swing = Some(0.0);
            self.conjure("clear");
            let at = self.entities.me.player.eye(1.0);
            self.make_noise(Sound::Snap, at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::{DAY, TICK_RATE, made};

    #[test]
    fn she_takes_a_run_up_unless_she_cant() {
        assert_eq!([3.0, 9.0, 30.0].map(|far| charges_from(far, 0.0)), [false, true, false]);
        assert!(charges_from(3.0, TRIES + 1.0));
    }

    #[test]
    fn who_hurts_her_from_afar_is_charged_at_night_and_run_from_by_day() {
        for is_day in [false, true] {
            let mut sim = beside(15.0);
            sim.time += if is_day { DAY / 2.0 } else { 0.0 };
            sim.entities.animals[0].asleep = is_day;
            let (me, at) = (sim.entities.me.id, sim.entities.me.player.pos);
            sim.entities.animals[0].blame(Some(Who::Player(me)), at);
            let far = |sim: &Sim| sim.entities.animals[0].pos.distance(at);
            let before = far(&sim);
            let charges = ticks(&mut sim, 2.0, |sim| sim.entities.animals[0].charge.is_some());
            assert_eq!((charges, far(&sim) > before + 2.0), (!is_day, is_day));
        }
    }

    #[test]
    fn she_gets_at_who_sleeps_where_they_lie() {
        let mut sim = beside(11.0);
        let at = sim.entities.me.player.pos;
        let foot = at.floor().as_ivec3();
        sim.world.set(foot, Block::Bed);
        sim.world.set(foot - IVec3::Z, Block::BedHead);
        sim.entities.me.player.pos = at + Vec3::Z * 3.0;
        sim.go_to_sleep(foot);
        assert!(sim.entities.me.sleep.is_some());
        assert!(ticks(&mut sim, 4.0, is_hurt));
    }

    #[test]
    fn she_forgets_who_hurt_her() {
        let mut sim = beside(40.0);
        let (me, at) = (sim.entities.me.id, sim.entities.me.player.pos);
        sim.entities.animals[0].anger_at(Who::Player(me), at, 1.0);
        ticks(&mut sim, 1.5, |_| false);
        assert!(sim.entities.animals[0].foe.is_none());
    }

    #[test]
    fn she_takes_a_run_up_after_she_was_alone_for_long() {
        let mut sim = beside(40.0);
        assert!(!ticks(&mut sim, TRIES + 2.0, |sim| sim.entities.animals[0].charge.is_some()));
        let sow = sim.entities.animals[0].pos;
        sim.entities.me.player.pos = sow + Vec3::X * 3.0;
        assert!(!ticks(&mut sim, 0.5, |sim| sim.entities.animals[0].charge.is_some()));
    }

    #[test]
    fn she_gives_up_on_who_stays_out_of_reach() {
        let mut charge = Charge::new();
        let ran = std::iter::repeat_with(|| {
            charge.aim(Vec3::X * 12.0, false);
            charge.goes_on()
        });
        let ran = ran.take(1000).take_while(|&goes_on| goes_on).count() as f32 * TICK;
        assert!((ran - LASTS).abs() < 0.1, "{ran}");
    }

    #[test]
    fn she_follows_who_steps_aside_only_until_shes_close() {
        let mut charge = Charge::new();
        charge.aim(Vec3::X * 12.0, false);
        charge.aim(Vec3::Z * 12.0, false);
        assert_eq!(charge.way, Vec3::Z);
        charge.aim(Vec3::Z * (COMMITS - 0.5), false);
        charge.aim(Vec3::X * 4.0, false);
        assert_eq!(charge.way, Vec3::Z);
    }

    #[test]
    fn she_passes_who_crouches_out_of_their_reach() {
        for far in [TURNS_AWAY[0] + 0.1, TURNS_AWAY[1] - 0.1] {
            let mut charge = Charge::new();
            charge.aim(Vec3::X * far, true);
            let passes = far * (1.0 - charge.way.x.powi(2)).sqrt();
            assert!(passes > 3.5, "{passes}");
        }
    }

    /// Her on level ground at night, and the player this far off.
    fn beside(far: f32) -> Sim {
        let mut sim = made::sim(1, 2);
        // At midnight.
        (sim.animals.spawning, sim.time) = (false, 1.0 * DAY);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        for (x, z) in (-22..=22).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
            sim.world.set(top + IVec3::new(x, -1, z), Block::Stone);
            (0..6).for_each(|y| sim.world.set(top + IVec3::new(x, y, z), Block::Air));
        }
        let at = Point::from(top.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        sim.entities.animals = vec![Animal::at(Kind::Gloson, at)].into();
        sim.entities.me.player.pos = at + Vec3::X * far;
        sim
    }

    fn ticks(sim: &mut Sim, seconds: f32, mut each: impl FnMut(&mut Sim) -> bool) -> bool {
        (0..(seconds * TICK_RATE) as u32).any(|_| {
            sim.ticks += 1;
            sim.entities.animals.iter_mut().for_each(|a| a.previous_pos = a.pos);
            sim.tick_animals();
            each(sim)
        })
    }

    #[test]
    fn she_runs_up_a_step_but_not_at_who_is_behind_a_wall() {
        for (high, gets_them) in [(1, true), (3, false)] {
            let mut sim = beside(9.0);
            let feet = sim.entities.animals[0].pos.floor().as_ivec3();
            // All of the ground from there on, or only a wall.
            let end = if high == 1 { 20 } else { 2 };
            for (x, z) in (2..=end).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
                (0..high).for_each(|y| _ = sim.world.set(feet + IVec3::new(x, y, z), Block::Stone));
            }
            sim.entities.me.player.pos.y += if high == 1 { 1.0 } else { 0.0 };
            assert_eq!(ticks(&mut sim, 4.0, is_hurt), gets_them, "{high}");
        }
    }

    #[test]
    fn she_runs_through_deep_snow_but_not_through_a_wall_in_it() {
        for (wall, is_clear) in [(Block::Snow, true), (Block::Stone, false)] {
            let mut sim = beside(9.0);
            let (from, to) = (sim.entities.animals[0].pos, sim.entities.me.player.pos);
            let feet = from.floor().as_ivec3();
            for (x, y) in (2..8).flat_map(|x| [(x, 0), (x, 1)]) {
                sim.world.set(feet + IVec3::new(x, y, 0), if x == 4 { wall } else { Block::Snow });
            }
            assert_eq!(sim.world.has_clear_run(from, to), is_clear, "{wall:?}");
        }
    }

    #[test]
    fn running_into_a_wall_dazes_her() {
        for has_wall in [true, false] {
            let mut sim = beside(9.0);
            let feet = sim.entities.animals[0].pos.floor().as_ivec3();
            for (y, z) in (0..4 * i32::from(has_wall)).flat_map(|y| (-6..=6).map(move |z| (y, z))) {
                sim.world.set(feet + IVec3::new(12, y, z), Block::Stone);
            }
            assert!(ticks(&mut sim, 1.0, |sim| sim.entities.animals[0].charge.is_some()));
            assert!(ticks(&mut sim, 5.0, |sim| sim.entities.animals[0].charge.is_none()));
            assert_eq!(sim.entities.animals[0].until_attack > RESTS, has_wall);
        }
    }

    #[test]
    fn the_stick_can_be_snatched_where_it_was_seen() {
        let mut sim = beside(9.0);
        sim.entities.animals[0].id = 7;
        let to_her = |sim: &Sim| sim.entities.animals[0].pos.distance(sim.entities.me.player.pos);
        let near = |sim: &mut Sim| {
            sim.remember();
            to_her(sim) < 2.5
        };
        sim.entities.me.player.look_along(Vec3::new(-2.5, -0.7, 0.0));
        assert!(ticks(&mut sim, 4.0, near));
        // She's past them by the time that the server hears of it.
        ticks(&mut sim, 0.5, |sim| {
            sim.remember();
            false
        });
        assert!(!sim.snatch_seen(0) && sim.snatch_seen((0.5 * TICK_RATE) as u32));
        assert_eq!(sim.entities.me.inventory.count(Item::RuneStick), 1);
    }

    fn is_hurt(sim: &mut Sim) -> bool {
        sim.entities.me.player.health < 100.0
    }

    #[test]
    fn she_saws_who_stands_but_not_who_crouches_or_by_day() {
        assert!(ticks(&mut beside(9.0), 4.0, is_hurt));
        let mut sim = beside(9.0);
        sim.entities.me.player.crouched = 1.0;
        let mut closest = f32::MAX;
        assert!(!ticks(&mut sim, 4.0, |sim| {
            closest = closest.min(sim.entities.animals[0].pos.distance(sim.entities.me.player.pos));
            is_hurt(sim)
        }));
        assert!(closest > 3.0, "{closest}");
        let mut sim = beside(9.0);
        sim.time += DAY / 2.0;
        assert!(!ticks(&mut sim, 4.0, is_hurt));
    }

    #[test]
    fn her_stick_can_only_be_snatched_as_she_runs_and_then_she_leaves_them_alone() {
        let mut sim = beside(9.0);
        let has = |sim: &Sim| sim.entities.me.inventory.count(Item::RuneStick);
        sim.snatch(0);
        assert_eq!(has(&sim), 0);
        assert!(ticks(&mut sim, 3.0, |sim| sim.entities.animals[0].holds_stick_loosely()));
        sim.snatch(0);
        assert!(has(&sim) == 1 && !sim.entities.animals[0].rune_stick);
        assert!(!ticks(&mut sim, 4.0, is_hurt));
        assert!(sim.entities.animals[0].pos.distance(sim.entities.me.player.pos) > 9.0);
    }

    #[test]
    fn a_stick_that_was_just_snatched_does_not_break() {
        let mut sim = beside(9.0);
        sim.entities.me.inventory = crate::Inventory::default();
        assert!(ticks(&mut sim, 3.0, |sim| sim.entities.animals[0].holds_stick_loosely()));
        sim.snatch(0);
        assert_eq!(sim.entities.me.inventory.held(), Some(Item::RuneStick));
        sim.entities.animals.clear();
        sim.entities.me.player.look_along(Vec3::Y);
        let has = |sim: &Sim| sim.entities.me.inventory.count(Item::RuneStick);
        let click = |sim: &mut Sim| {
            [true, false].map(|use_held| sim.use_hands(&crate::Input { use_held, ..Default::default() }));
        };
        click(&mut sim);
        assert_eq!(has(&sim), 1);
        (0..(HOLDS * TICK_RATE) as u32).for_each(|_| sim.use_hands(&crate::Input::default()));
        click(&mut sim);
        assert_eq!(has(&sim), 0);
    }

    #[test]
    fn breaking_the_stick_clears_the_sky() {
        let mut sim = made::sim(1, 1);
        sim.keep_weather();
        sim.conjure("storm");
        sim.entities.me.inventory.add(Item::RuneStick, 1);
        sim.break_runes();
        sim.time += 20.0;
        sim.world.time = sim.time;
        sim.world.keep_up_weather();
        assert_eq!(sim.entities.me.inventory.count(Item::RuneStick), 0);
        let clouds = sim.weather().at(sim.entities.me.player.pos).clouds;
        assert!(clouds < 0.1, "{clouds}");
    }
}
