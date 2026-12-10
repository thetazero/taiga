//! Fishing with a rod. Nothing is left to chance: a real fish has to see the bait, swim to it and bite.

use crate::animals::{Animal, Kind, is_clear};
use crate::body::GAP;
use crate::food::Batch;
use crate::item::{Item, SLOTS};
use crate::species::Food;
use crate::{Block, Sim, Sound, TICK, World};
use glam::{IVec3, Vec3};

/// How fast the float is cast, how fast it falls, in blocks per second and per second squared, and how much of the former
/// is upward, so that up close it lands where one looks.
const SPEED: f32 = 14.0;
const FALL: f32 = 10.0;
const LOB: f32 = 1.0;
/// How far out it gets, and how far away from it the player can go until it comes out, in blocks.
const CASTS: f32 = 20.0;
const LENGTH: f32 = 24.0;
/// How far a current carries it.
const DRIFTS: f32 = 23.0;
/// How far under its middle a current carries the float, in blocks.
const DRAFT: f32 = 0.1;
/// How far under the float the bait hangs, and how far over the bottom at least.
const HANGS: f32 = 1.2;
const OVER_BOTTOM: f32 = 0.4;
/// How far fish see bait, even behind them, and how near they bite: at least, and of how wide they are,
/// since big ones don't fit close to a bank.
const SEES: f32 = 9.0;
const NOTICES: f32 = 2.0;
const BITES: f32 = 0.35;
const BITES_OF_WIDTH: f32 = 0.9;
/// How fast they swim to it, in blocks per second.
const COMES: f32 = 1.5;
/// Seconds from a bite until the bait is gone.
const EATS: f32 = 1.2;
/// How full that makes a fish.
const FEEDS: f32 = 0.1;
/// Seconds that pulling it out takes.
const PULL: f32 = 0.45;

/// The line of a rod that's been cast, with a float on it.
pub struct Line {
    /// Where the float is.
    pub pos: Vec3,
    /// Where it was a tick ago, for drawing in between.
    pub previous_pos: Vec3,
    velocity: Vec3,
    /// The bait, or the fish that was caught.
    pub on: Option<(Item, Batch)>,
    pub caught: bool,
    /// Whether it's in water.
    pub floats: bool,
    /// Seconds since a fish bit, if one has.
    pub bitten: Option<f32>,
    /// Where it's being pulled out from, if it is, and for how many seconds.
    pulled: Option<(Vec3, f32)>,
}

impl Item {
    pub fn is_bait(self) -> bool {
        matches!(self, Item::Berries | Item::DriedBerries | Item::Meat(..))
    }
}

impl Kind {
    /// Whether it bites at this.
    fn takes(self, bait: Item) -> bool {
        let is_meat = matches!(bait, Item::Meat(..));
        (self.eats(Food::Bait) && bait.is_bait()) || (self.eats(Food::MeatBait) && is_meat)
    }
}

impl Sound {
    /// How far off it scares fish, in blocks.
    pub(crate) fn scares_fish(self) -> f32 {
        match self {
            Sound::TreeFalls => 20.0,
            Sound::Break(_) | Sound::Land(_) => 10.0,
            Sound::Dig(_) | Sound::Place(_) | Sound::Door => 8.0,
            // Cast right at it.
            Sound::Plop => 1.2,
            _ => 0.0,
        }
    }
}

impl Line {
    pub(crate) fn hold_still(&mut self) {
        self.previous_pos = self.pos;
    }

    /// Where the bait is, if it's in water.
    fn bait(&self, world: &World) -> Option<(Item, Vec3)> {
        let (item, _) = self.on.filter(|_| self.floats && self.pulled.is_none())?;
        let cell = self.pos.floor().as_ivec3();
        let wet = |y: &i32| world.at(cell.with_y(*y)).is_some_and(Block::is_water);
        let bottom = (0..=cell.y).rev().take_while(wet).last()? as f32;
        let y = (cell.y as f32 + world.fill(cell) - HANGS).max(bottom + OVER_BOTTOM);
        Some((item, self.pos.with_y(y)))
    }

    /// Have a fish that isn't scared go for the bait, or bite. Returns which way it swims then.
    pub(crate) fn tempt(&mut self, world: &World, fish: &mut Animal, middle: Vec3) -> Option<Vec3> {
        // Those too small to have any meat leave it alone.
        let big = fish.gives()[0].1 > 0;
        let (_, at) = self.bait(world).filter(|(item, _)| big && fish.kind.takes(*item))?;
        let to = at - middle;
        // A current may carry the bait along.
        let drift = (self.pos - self.previous_pos).with_y(0.0) / TICK;
        if fish.bites {
            return Some(to * 3.0 + drift);
        }
        let ahead = Vec3::new(fish.yaw.sin(), 0.0, -fish.yaw.cos());
        let seen = to.length() < NOTICES || (to.length() < SEES && to.dot(ahead) > 0.0);
        if self.bitten.is_some() || !seen || !is_clear(world, middle, at) {
            return None;
        }
        if to.length() < BITES.max(fish.size().0 * BITES_OF_WIDTH) {
            fish.bites = true;
            self.bitten = Some(0.0);
        }
        Some((to * 3.0).clamp_length_max(COMES) + drift)
    }

    /// Fly, float or lie there for a tick. Returns whether it just fell into water.
    fn step(&mut self, world: &World, eye: Vec3) -> bool {
        let cell = self.pos.floor().as_ivec3();
        let Some(block) = world.at(cell) else { return false };
        // Ice formed, or something was put there.
        if let Some(top) = world.top_of_item_holder(self.pos) {
            self.pos.y = top + GAP;
            (self.velocity, self.floats) = (Vec3::ZERO, false);
            return false;
        }
        if block.is_water() {
            let deep = world.at(cell + IVec3::Y).is_some_and(Block::is_water);
            let up = if deep { 1.0 } else { cell.y as f32 + world.fill(cell) - self.pos.y };
            self.pos.y += up * (8.0 * TICK);
            self.velocity = world.current(self.pos - Vec3::Y * DRAFT);
            for axis in [0, 2] {
                let mut to = self.pos;
                to[axis] += self.velocity[axis] * TICK;
                // At the end of the line, it stays there.
                let held = to.distance(eye) > DRIFTS.max(self.pos.distance(eye));
                if !held && world.top_of_item_holder(to).is_none() {
                    self.pos = to;
                }
            }
            return !std::mem::replace(&mut self.floats, true);
        }
        self.floats = false;
        self.velocity.y -= FALL * TICK;
        if (self.pos - eye).with_y(0.0).length() > CASTS {
            (self.velocity.x, self.velocity.z) = (0.0, 0.0);
        }
        // Less than a block each tick.
        self.velocity = self.velocity.clamp_length_max(40.0);
        for axis in [1, 0, 2] {
            let mut to = self.pos;
            to[axis] += self.velocity[axis] * TICK;
            match world.top_of_item_holder(to) {
                None => self.pos = to,
                // It landed.
                Some(_) if axis == 1 && self.velocity.y < 0.0 => self.velocity = Vec3::ZERO,
                Some(_) => self.velocity[axis] = 0.0,
            }
        }
        false
    }
}

impl Sim {
    /// Cast the rod that's in hand, with the bait that's in the other hand, or else what makes the smallest
    /// meal, roasted if it can be.
    pub(crate) fn cast(&mut self) {
        let in_hand = self.inventory.off_hand().filter(|item| item.is_bait());
        let carried = self.inventory.slots()[..SLOTS].iter().flatten().map(|s| s.0).filter(|item| item.is_bait());
        let filling = |item: &Item| item.roasted().unwrap_or(*item).food().unwrap_or(0.0);
        let bait = in_hand.or_else(|| carried.min_by(|a, b| filling(a).total_cmp(&filling(b))));
        let on = bait.and_then(|item| Some((item, self.inventory.take_food(item, 1).first().copied()?)));
        let (eye, look) = (self.player.eye(1.0), self.player.look_direction());
        self.line = Some(Line {
            pos: eye,
            previous_pos: eye,
            velocity: look * SPEED + Vec3::Y * LOB * look.with_y(0.0).length(),
            on,
            caught: false,
            floats: false,
            bitten: None,
            pulled: None,
        });
        self.hands.swing = Some(0.0);
        self.make_noise(Sound::Throw, eye);
    }

    /// Pull out the line, with the fish that's biting, if one is.
    pub(crate) fn pull_line(&mut self) {
        let Some(line) = self.line.as_mut().filter(|line| line.pulled.is_none()) else { return };
        line.pulled = Some((line.pos, 0.0));
        let (at, floats) = (line.pos, line.floats);
        if line.bitten.take().is_some()
            && let Some(i) = self.animals.all.iter().position(|a| a.bites && !a.is_dead())
        {
            let fish = self.animals.all.remove(i);
            let [(item, count), ..] = fish.gives();
            line.on = Some((item, Batch { rot: 0.0, count }));
            line.caught = true;
        }
        self.hands.swing = Some(0.0);
        if floats {
            self.make_noise(Sound::Plop, at);
        }
    }

    /// Have the line back, with what's on it.
    pub(crate) fn take_in_line(&mut self) {
        let Some(line) = self.line.take() else { return };
        if let Some((item, batch)) = line.on {
            self.inventory.add_food(item, batch);
        }
        if line.caught {
            self.inventory.wear(Item::FishingRod, 1);
        }
    }

    pub(crate) fn tick_fishing(&mut self) {
        let eye = self.player.eye(1.0);
        let holds_rod = self.inventory.held() == Some(Item::FishingRod) && self.sleep.is_none();
        let Some(line) = &mut self.line else { return };
        line.hold_still();
        if !holds_rod || line.pos.distance(eye) > LENGTH {
            return self.take_in_line();
        }
        if let Some((from, time)) = &mut line.pulled {
            *time += TICK;
            let along = *time / PULL;
            if along >= 1.0 {
                return self.take_in_line();
            }
            let hand = eye - Vec3::Y * 0.5;
            line.pos = from.lerp(hand, along) + Vec3::Y * 4.0 * along * (1.0 - along);
            return;
        }
        let fell_in = line.step(&self.world, eye);
        let at = line.pos;
        // It may have let go, or been speared.
        let biter = self.animals.all.iter_mut().find(|a| a.bites && !a.is_dead());
        if biter.is_none() || !line.floats {
            line.bitten = None;
        }
        let mut dips = false;
        if let Some(time) = &mut line.bitten {
            dips = *time == 0.0;
            *time += TICK;
            if *time >= EATS {
                (line.bitten, line.on) = (None, None);
                if let Some(fish) = biter {
                    fish.food = (fish.food + FEEDS).min(1.0);
                }
            }
        }
        if fell_in {
            self.make_noise(Sound::Plop, at);
        }
        if dips {
            self.make_noise(Sound::Dip, at);
        }
    }
}
