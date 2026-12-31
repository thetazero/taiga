//! Skis glide over snow and ice: whoever is on them keeps going, turns in curves, and crashes into what's in the way. Each
//! block that they come down makes them faster, and each that they get up slower. How they're drawn, and what they see, goes
//! along a plane through the steps around them.

use crate::falling::GRAVITY;
use crate::load::CARRIES;
use crate::sound::Sound;
use crate::{Block, Player, Point, Sim, TICK, World};
use glam::{IVec3, Vec2, Vec3};

/// How much of the weight it takes to slide, and how much the air slows someone at a speed, for each block per second of it
/// squared, also while they make themselves small.
const RUBS: f32 = 0.05;
const DRAG: f32 = 0.035;
const TUCKED_DRAG: f32 = 0.022;
/// How hard one pushes off, in blocks per second squared, which gets one no faster than this, walking and running. However
/// steep it is, they get up at `CLIMBS`.
const PUSHES: f32 = 14.0;
const PUSHED: f32 = 6.0;
const PUSHED_RUNNING: f32 = 8.5;
const CLIMBS: f32 = 1.2;
/// How hard edges grip in a curve and to brake, in blocks per second squared, and how fast one turns at most, in radians per
/// second. How much of what a curve takes slows them.
const GRIPS: f32 = 22.0;
const BRAKES: f32 = 16.0;
const TURNS: f32 = 3.5;
const SCRUBS: f32 = 0.25;
/// How much less than on snow all of that is on ice, where they get this much faster by pushing off.
const ICE_SLOWS: f32 = 0.3;
const ICE_GRIPS: f32 = 0.45;
const ICE_PUSHED: f32 = 1.7;
/// How much of a height becomes speed, how quickly, per second, and how many blocks at most: a fall does hardly more than a
/// step.
const KEEPS: f32 = 0.5;
const SPEEDS_UP: f32 = 6.0;
const MOST: f32 = 1.5;
/// Someone who goes slower than this can turn on the spot, in blocks per second.
const SLOW: f32 = 1.5;
/// From how far off their way they'd rather go they brake, in radians, instead of turning there.
const TURNS_AROUND: f32 = 1.75;
/// The fastest that anyone gets, in blocks per second.
const FASTEST: f32 = 30.0;
/// From how fast on those who crouch only make themselves small.
const TUCKS: f32 = 3.0;
/// The load with which skis start to drag in the snow, and that with which they don't glide at all.
const STARTS_TO_DRAG: f32 = 10.0 * CARRIES;
const ALL_DRAG: f32 = 32.0 * CARRIES;
/// How fast they go then, next to someone with such a load on foot.
pub(crate) const TRUDGES: f32 = 0.75;
/// How fast the ground other than snow slows them, in blocks per second squared, and how much of their speed is left on it.
const DRY_RUBS: f32 = 22.0;
pub(crate) const DRY: f32 = 0.5;
/// How many times as fast it wears skis.
const DRY_WEARS: u32 = 5;
/// How high a step they stay on the ground over, up or down, in blocks. They fly off higher ones.
pub(crate) const RIDES_OVER: f32 = 1.05;
/// How high a step they get up, whatever it's of, like a low shrub or a ledge. Only what's higher stops them.
pub(crate) const RIDES_UP: f32 = 1.3;

/// How far around them the slope is measured, and how far up and down it's looked for, in blocks.
const AROUND: f32 = 2.5;
const UP: i32 = 2;
const DOWN: i32 = 6;

/// What skis glide over.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Glides {
    Snow,
    Ice,
}

/// A plane through the ground around someone.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Slope {
    /// How far it goes up in a block along x and z.
    pub up: Vec2,
    /// How far it's above their feet.
    pub over: f32,
}

/// Someone on skis, and what they mean to do.
#[derive(Clone, Copy)]
pub(crate) struct Skier {
    /// Where to, at most 1 long.
    pub wants: Vec2,
    pub runs: bool,
    pub tucks: bool,
    pub on_ice: bool,
    /// What they carry and pull, as in `load`.
    pub load: f32,
}

/// How much harder it is to turn, stop and push someone with a load, who the air slows less.
fn heft(load: f32) -> f32 {
    (1.0 / crate::load::speed(load)).sqrt()
}

impl Skier {
    /// How fast they go after another tick on snow. `down` is how many blocks they came down that are yet to become speed,
    /// or up if it's negative.
    pub(crate) fn glides(&self, velocity: Vec2, down: &mut f32) -> Vec2 {
        *down = down.min(MOST);
        let now = *down * (SPEEDS_UP * TICK);
        let (heft, mut speed) = (heft(self.load), velocity.length());
        let (drags, holds, pushed) = if self.on_ice { (ICE_SLOWS, ICE_GRIPS, ICE_PUSHED) } else { (1.0, 1.0, 1.0) };
        let wants = self.wants.try_normalize();
        let mut way = match wants {
            Some(wants) if speed < SLOW => wants,
            // Their edges hold them.
            None if speed < SLOW => {
                *down = 0.0;
                return velocity * (1.0 - BRAKES * TICK / speed.max(BRAKES * TICK));
            }
            _ => velocity / speed,
        };
        let drag = if self.tucks { TUCKED_DRAG } else { DRAG };
        let mut slows = drags * (RUBS * GRAVITY + drag * speed * speed / heft);
        if let Some(wants) = wants {
            let off = way.angle_to(wants);
            if off.abs() > TURNS_AROUND {
                // It's scraped away.
                *down = 0.0;
                return way * (speed - BRAKES * holds / heft * TICK).max(0.0);
            }
            let most = (GRIPS * holds / (speed.max(SLOW) * heft)).min(TURNS);
            let turned = off.clamp(-most * TICK, most * TICK);
            way = Vec2::from_angle(turned).rotate(way);
            slows += SCRUBS * speed * turned.abs() / TICK;
            if !self.tucks {
                let most = pushed * if self.runs { PUSHED_RUNNING } else { PUSHED };
                slows -= PUSHES / heft * (1.0 - speed / most).max(0.0) * off.cos().max(0.0);
            }
        }
        *down -= now;
        speed = (speed * speed + 2.0 * GRAVITY * KEEPS * now).max(0.0).sqrt() - slows * TICK;
        let least = if wants.is_some() && !self.tucks { CLIMBS / heft } else { 0.0 };
        way * speed.clamp(least, FASTEST)
    }
}

/// How fast they still go after a tick on dry ground, where they'd walk like that.
pub(crate) fn scrapes(velocity: Vec2, walks: Vec2) -> Vec2 {
    velocity + (walks - velocity).clamp_length_max(DRY_RUBS * TICK)
}

/// How much skis drag in the snow with such a load, from 0, where they glide, to 1, where they're worse than none.
pub(crate) fn drags(load: f32) -> f32 {
    ((load - STARTS_TO_DRAG) / (ALL_DRAG - STARTS_TO_DRAG)).clamp(0.0, 1.0)
}

/// How many layers they sink into it: half as many as feet.
pub(crate) fn sinks(load: f32) -> u8 {
    crate::load::sinks(load) / 2
}

impl World {
    /// How high the ground is in a column that this point is in, near there, and what it is if skis glide over it. None if it's
    /// too far down, or there's something in the way that isn't ground to them.
    fn ski_ground(&self, at: Point) -> Option<(f32, Option<Glides>)> {
        let from = at.floor().as_ivec3();
        let high = |p: IVec3| match self.snow_at(p) {
            Some((layers, _)) => f32::from(layers) / 8.0,
            None => self.standing_height(p.x, p.y, p.z),
        };
        for y in (from.y - DOWN..=from.y + UP).rev() {
            let p = IVec3::new(from.x, y, from.z);
            let block = self.at(p)?;
            let (snow, iced) = (self.snow_at(p), self.is_iced_with(p, block) || block.is_any_ice());
            let height = high(p);
            let glides = if snow.is_some() { Some(Glides::Snow) } else { iced.then_some(Glides::Ice) };
            // They pass under branches.
            let hangs = y > from.y && high(p - IVec3::Y) <= 0.0;
            if height > 0.0 && !hangs {
                let is_tree = |b: Block| b.is_leaves() || b.is_log();
                let on_tree = snow.is_some() && self.at(p - IVec3::Y).is_some_and(is_tree);
                let is_wall = y == from.y + UP || is_tree(block) || on_tree;
                return (!is_wall).then_some((y as f32 + height, glides));
            }
        }
        None
    }

    /// Whether skis glide over what's under there, or right below.
    pub(crate) fn is_skied(&self, feet: Point) -> bool {
        self.skied(feet).is_some()
    }

    fn skied(&self, feet: Point) -> Option<Glides> {
        let (top, glides) = self.ski_ground(feet)?;
        glides.filter(|_| feet.y - top < RIDES_OVER)
    }

    /// Whether that's ice, with no snow on it.
    pub(crate) fn is_skied_ice(&self, feet: Point) -> bool {
        self.skied(feet) == Some(Glides::Ice)
    }

    /// The slope that someone whose feet are there is on. It changes smoothly as they move.
    pub fn slope(&self, feet: Point) -> Slope {
        let corner = feet.floor();
        let within = feet - Point::from(corner);
        // The middle of each column from the feet, and how much of the square around them it has, which is at most 6 wide.
        let share = |i: i32, within: f32| {
            let (lo, hi) = (i as f32 - within, i as f32 + 1.0 - within);
            ((lo + hi) / 2.0, hi.min(AROUND) - lo.max(-AROUND))
        };
        let mut found = Vec::with_capacity(36);
        for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
            let ((dx, wide), (dz, long)) = (share(x, within.x), share(z, within.z));
            if wide <= 0.0 || long <= 0.0 {
                continue;
            }
            if let Some((top, _)) = self.ski_ground(feet + Vec3::new(dx, 0.0, dz)) {
                found.push((Vec2::new(dx, dz), top - feet.y, wide * long));
            }
        }
        fit(&found)
    }
}

/// The plane that's the closest to points at some places, this far up, by how much each counts.
fn fit(points: &[(Vec2, f32, f32)]) -> Slope {
    let all: f32 = points.iter().map(|p| p.2).sum();
    if all <= 0.0 {
        return Slope::default();
    }
    let middle = points.iter().map(|p| p.0 * p.2).sum::<Vec2>() / all;
    let high = points.iter().map(|p| p.1 * p.2).sum::<f32>() / all;
    let (mut xx, mut xz, mut zz, mut h) = (0.0, 0.0, 0.0, Vec2::ZERO);
    for &(at, up, counts) in points {
        let off = at - middle;
        (xx, xz, zz) = (xx + off.x * off.x * counts, xz + off.x * off.y * counts, zz + off.y * off.y * counts);
        h += off * (up - high) * counts;
    }
    let det = xx * zz - xz * xz;
    // They're all in a row, as between walls.
    if det < 0.01 * all * all {
        return Slope { up: Vec2::ZERO, over: high };
    }
    let up = Vec2::new(h.x * zz - h.y * xz, h.y * xx - h.x * xz) / det;
    Slope { up, over: high - up.dot(middle) }
}

impl Player {
    /// Whether they glide over snow or ice, if they wear skis and stand.
    pub(crate) fn is_gliding(&self, world: &World) -> bool {
        self.skis && self.on_ground && world.is_skied(self.pos)
    }

    /// Whether they're too fast on skis for a crouch to do more than make them small.
    pub(crate) fn tucks(&self) -> bool {
        self.skis && self.velocity.with_y(0.0).length() > TUCKS
    }
}

impl Sim {
    /// Wear the skis that the player moves on, for a second.
    pub(crate) fn wear_skis(&mut self) {
        if !self.walks()
            || !self.entities.me.player.on_ground
            || self.entities.me.player.velocity.with_y(0.0).length() < 1.0
        {
            return;
        }
        let by = if self.world.is_skied(self.entities.me.player.pos) { 1 } else { DRY_WEARS };
        if self.entities.me.inventory.wear_skis(by) {
            self.around.make_noise(Sound::Snap, self.entities.me.player.pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, made};

    const NORTH: Vec2 = Vec2::NEG_Y;

    fn skier(wants: Vec2) -> Skier {
        Skier { wants, runs: false, tucks: false, on_ice: false, load: 0.0 }
    }

    /// How fast that gets someone in so many seconds, where each block of the way takes them this far down.
    fn after(skier: Skier, from: Vec2, steep: f32, seconds: f32) -> Vec2 {
        let mut down = 0.0;
        (0..(seconds / TICK) as u32).fold(from, |velocity, _| {
            down += steep * velocity.length() * TICK;
            skier.glides(velocity, &mut down)
        })
    }

    #[test]
    fn coming_down_makes_them_fast_and_tucking_and_loads_faster() {
        let speeds = [0.0, 0.2, 0.5, 1.0].map(|steep| after(skier(NORTH), Vec2::ZERO, steep, 20.0).length());
        assert!(
            (4.0..6.0).contains(&speeds[0]) && speeds.is_sorted() && (10.0..16.0).contains(&speeds[2]),
            "{speeds:?}"
        );
        let tucked = after(Skier { tucks: true, ..skier(NORTH) }, NORTH * 5.0, 0.5, 20.0).length();
        let loaded = after(Skier { load: 60.0 * CARRIES, ..skier(NORTH) }, Vec2::ZERO, 0.5, 20.0).length();
        assert!(tucked > speeds[2] + 2.0 && loaded > speeds[2] + 2.0, "{tucked} {loaded}");
        // Up is slow, and slower with a load.
        let climbs = |load| after(Skier { load: load * CARRIES, ..skier(NORTH) }, Vec2::ZERO, -1.0, 5.0).length();
        assert!(climbs(0.0) < 3.0 && 0.0 < climbs(60.0) && climbs(60.0) < climbs(0.0), "{}", climbs(0.0));
    }

    #[test]
    fn they_glide_on_and_can_brake_on_a_hill() {
        let coasts = |seconds| after(skier(Vec2::ZERO), NORTH * 15.0, 0.0, seconds).length();
        assert!(coasts(1.0) > 8.0 && coasts(15.0) == 0.0, "{} {}", coasts(1.0), coasts(15.0));
        assert!(after(skier(-NORTH), NORTH * 15.0, 0.5, 0.8).length() < 4.0);
        assert!(scrapes(NORTH * 15.0, Vec2::ZERO).length() < 15.0 && scrapes(NORTH, NORTH) == NORTH);
    }

    #[test]
    fn ice_is_fast_but_hard_to_turn_and_stop_on() {
        let after = |on_ice: bool, wants: Vec2, from: f32, seconds: f32| {
            after(Skier { on_ice, runs: true, ..skier(wants) }, NORTH * from, 0.0, seconds)
        };
        let [snow, ice] = [false, true].map(|on_ice| after(on_ice, NORTH, 0.0, 10.0).length());
        // Faster than anyone runs.
        assert!(snow < 7.0 && ice > 10.0, "{snow} {ice}");
        let [snow, ice] = [false, true].map(|on_ice| after(on_ice, Vec2::ZERO, 10.0, 2.0).length());
        assert!(ice > snow + 3.0, "{snow} {ice}");
        let [snow, ice] = [false, true].map(|on_ice| NORTH.angle_to(after(on_ice, Vec2::X, 10.0, 0.3)));
        assert!(0.0 < ice && ice < 0.7 * snow, "{snow} {ice}");
        let [snow, ice] = [false, true].map(|on_ice| after(on_ice, -NORTH, 10.0, 0.4).length());
        assert!(ice > snow + 2.0, "{snow} {ice}");
    }

    #[test]
    fn a_long_fall_gives_hardly_more_speed_than_a_step() {
        let landed = |down: f32| {
            let mut down = down;
            (0..60).fold(NORTH * 5.0, |velocity, _| skier(Vec2::ZERO).glides(velocity, &mut down)).length()
        };
        assert!(landed(1.0) > landed(0.0) && landed(30.0) == landed(MOST));
    }

    #[test]
    fn they_turn_in_curves_that_are_wider_the_faster_and_heavier_they_are() {
        let turns = |speed: f32, load: f32| {
            let velocity = after(Skier { load, ..skier(Vec2::X) }, NORTH * speed, 0.0, 0.2);
            NORTH.angle_to(velocity)
        };
        assert!(
            turns(6.0, 0.0) > turns(15.0, 0.0) && turns(15.0, 0.0) > turns(15.0, 100.0) && turns(15.0, 100.0) > 0.0
        );
    }

    #[test]
    fn a_plane_is_found() {
        let up = Vec2::new(0.3, -0.5);
        let at = |i: i32| Vec2::new((i % 5) as f32 - 1.0, (i / 5) as f32 - 2.0);
        let points: Vec<_> = (0..25).map(|i| (at(i), at(i).dot(up) + 2.0, 1.0 + i as f32)).collect();
        let slope = fit(&points);
        assert!((slope.up - up).length() < 1e-4 && (slope.over - 2.0).abs() < 1e-4, "{slope:?}");
        assert_eq!(fit(&[]), Slope::default());
        assert_eq!(fit(&points[..1]).up, Vec2::ZERO);
    }

    #[test]
    fn they_glide_under_branches_and_on_blocks_of_ice_but_not_on_stone() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let mut glides = |ground: Block, over: Block| {
            let floor = IVec3::new(0, made::GROUND + 3, 0);
            (0..5).for_each(|y| world.set(floor + IVec3::Y * y, Block::Air));
            world.set(floor, ground);
            world.set(floor + IVec3::Y * 3, over);
            // Also a bit over it, as after a step.
            let [on, over] =
                [0.01, 0.4].map(|up| world.skied(Point::from(Vec3::new(0.5, floor.y as f32 + 1.0 + up, 0.5))));
            assert_eq!(on, over);
            on
        };
        let (snow, ice) = (Some(Glides::Snow), Some(Glides::Ice));
        assert_eq!([Block::Air, Block::Stone].map(|over| glides(Block::Snow, over)), [snow; 2]);
        assert_eq!(
            [Block::PackedSnow, Block::IceBlock, Block::Stone].map(|b| glides(b, Block::Air)),
            [snow, ice, None]
        );
    }

    /// A hill that goes down a block in every two to the north, with this on top, and someone up there on skis.
    fn hill(top: Block) -> (World, Player) {
        let mut world = made::world(1, 2);
        world.prepare(0, 0);
        let high = |z: i32| made::GROUND + 12 + z.div_euclid(2);
        for (x, z) in (-4..=4).flat_map(|x| (-20..=14).map(move |z| (x, z))) {
            for y in made::GROUND - 2..made::GROUND + 40 {
                let block = match y - high(z) {
                    ..0 => Block::Stone,
                    0 => top,
                    _ => Block::Air,
                };
                world.set(IVec3::new(x, y, z), block);
            }
        }
        let feet = Vec3::new(0.5, high(12) as f32 + 1.0, 12.5);
        let mut player = Player { skis: true, ..Player::at(feet) };
        player.on_ground = true;
        (world, player)
    }

    #[test]
    fn news_from_the_server_makes_nobody_faster() {
        let (world, mut skier) = hill(Block::Snow);
        // The server only knows what it's told, and not how high they stand now.
        let (server, ahead) = (Player { stood: 1000.0, ..skier.clone() }, Input { walk: Vec2::Y, ..Input::default() });
        let mut alone = skier.clone();
        for _ in 0..60 {
            (skier.tick(&world, &ahead), alone.tick(&world, &ahead));
            let motion = crate::players::Motion::of(&skier);
            skier = Player { previous_rise: skier.previous_rise, ..server.clone() };
            motion.give(&mut skier);
        }
        assert_eq!((skier.pos, skier.velocity), (alone.pos, alone.velocity));
    }

    #[test]
    fn the_more_they_carry_the_less_they_glide_until_skis_are_worse_than_none() {
        let mut flat = made::world(1, 2);
        flat.prepare(0, 0);
        for (x, z) in (-4..=4).flat_map(|x| (-20..=14).map(move |z| (x, z))) {
            (0..6).for_each(|y| {
                flat.set(IVec3::new(x, made::GROUND + y, z), if y < 1 { Block::Snow } else { Block::Air })
            });
        }
        let start = Player::at(Vec3::new(0.5, made::GROUND as f32 + 1.0, 12.5));
        let gets = |world: &World, start: &Player, skis: bool, load: f32| {
            let mut player = Player { skis, load: load * CARRIES, ..start.clone() };
            player.on_ground = true;
            (0..150).for_each(|_| player.tick(world, &Input { walk: Vec2::Y, ..Input::default() }));
            ((start.pos - player.pos).z, player.pos.y)
        };
        let far = [0.0, 10.0, 20.0, 40.0, 100.0].map(|load| gets(&flat, &start, true, load).0);
        assert!(far.is_sorted_by(|a, b| a > b), "{far:?}");
        assert!(far[1] > 0.85 * far[0] && far[3] < 0.5 * far[0], "{far:?}");
        for load in [40.0, 100.0] {
            let (skis, none) = (gets(&flat, &start, true, load), gets(&flat, &start, false, load));
            assert!(skis.0 < none.0 && skis.1 >= none.1, "{skis:?} {none:?}");
        }
        // Down a hill too.
        let (hill, start) = hill(Block::Snow);
        assert!(gets(&hill, &start, true, 40.0).0 < 0.5 * gets(&hill, &start, true, 0.0).0);
        // That's not for being deeper in it than feet.
        assert!((0..50).map(|i| i as f32 * 5.0).all(|load| sinks(load) <= crate::load::sinks(load)));
    }

    #[test]
    fn they_ski_down_a_hill_of_steps_and_crash_into_a_tree() {
        let ahead = Input { walk: Vec2::Y, ..Input::default() };
        let (mut world, start) = hill(Block::Snow);
        let ski = |world: &World, mut player: Player, ticks: i32| {
            let (mut fell, mut crashed, mut in_air) = (0.0_f32, 0.0_f32, 0);
            for _ in 0..ticks {
                player.tick(world, &ahead);
                (fell, crashed) = (fell.max(player.fell), crashed.max(player.crashed));
                in_air += i32::from(!player.on_ground);
            }
            (player, fell, crashed, in_air)
        };
        let (skied, fell, crashed, in_air) = ski(&world, start.clone(), 90);
        assert!(skied.velocity.z < -7.5 && crashed == 0.0 && fell < 1.0 && in_air < 9, "{:?} {in_air}", skied.velocity);
        let (walked, ..) = ski(&world, Player { skis: false, ..start.clone() }, 90);
        assert!((start.pos - skied.pos).z > 1.4 * (start.pos - walked.pos).z);

        for y in 0..30 {
            world.set(IVec3::new(0, made::GROUND + y, -6), Block::SpruceLog);
        }
        let (stopped, _, crashed, _) = ski(&world, start.clone(), 150);
        assert!(crashed > 1.5 && (start.pos - stopped.pos).z < 17.6, "{crashed} {}", stopped.pos);

        // Low things don't stop them.
        let (mut shrubs, start) = hill(Block::Snow);
        for x in -4..=4 {
            let y = made::GROUND + 12 + 5;
            shrubs.set(IVec3::new(x, y + 1, 10), Block::Stone);
        }
        let (over, _, crashed, _) = ski(&shrubs, start.clone(), 90);
        assert!(crashed == 0.0 && (start.pos - over.pos).z > 3.5, "{crashed} {}", over.pos);

        // They keep their speed in a leap.
        let (mut leaps, from) = (skied.clone(), skied.velocity.with_y(0.0).length());
        for tick in 0..20 {
            leaps.tick(&world, &Input { jump: tick == 0, ..Input::default() });
            assert!(!leaps.on_ground && leaps.velocity.with_y(0.0).length() > from - 0.5, "{}", leaps.velocity);
        }

        // Snow breaks a fall more on skis, which sink more slowly, but nothing else does.
        let falls = |skis: bool, deep: i32| {
            let mut world = made::world(1, 1);
            world.prepare(0, 0);
            let floor = made::GROUND + 1;
            for (x, z) in (-6..=6).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
                world.set(IVec3::new(x, floor - 1, z), Block::Stone);
                (0..30).for_each(|y| {
                    world.set(IVec3::new(x, floor + y, z), if y < deep { Block::Snow } else { Block::Air })
                });
            }
            let feet = Vec3::new(0.5, (floor + deep) as f32 + 14.0, 0.5);
            let mut player = Player { skis, ..Player::at(feet) };
            (0..150).fold(0.0_f32, |fell, _| {
                player.tick(&world, &Input::default());
                fell.max(player.fell)
            })
        };
        assert!(falls(true, 1) < 4.0 && falls(false, 1) > 8.0, "{} {}", falls(true, 1), falls(false, 1));
        assert_eq!(falls(true, 0), falls(false, 0));

        let (dry, start) = hill(Block::Stone);
        let (scraped, ..) = ski(&dry, start.clone(), 90);
        let (walked, ..) = ski(&dry, Player { skis: false, ..start.clone() }, 90);
        assert!((start.pos - scraped.pos).z < 0.85 * (start.pos - walked.pos).z);

        // Nor do they get around that by running and jumping.
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        for (x, z) in (-6..=6).flat_map(|x| (-20..=6).map(move |z| (x, z))) {
            (0..6).for_each(|y| {
                world.set(IVec3::new(x, made::GROUND + y, z), if y == 0 { Block::Stone } else { Block::Air })
            });
        }
        let jumps = Input { jump: true, run: true, ..ahead };
        let gets = |skis: bool| {
            let start = Player { skis, ..Player::at(Vec3::new(0.5, made::GROUND as f32 + 1.0, 4.5)) };
            let mut player = start.clone();
            (0..120).for_each(|_| player.tick(&world, &jumps));
            (start.pos - player.pos).z
        };
        assert!(gets(true) < 0.7 * gets(false), "{} {}", gets(true), gets(false));
    }
}
