//! Ravens: they find meat that lies or hangs in the open, circle over it for all to see, and come down to eat it.

use crate::animals::{Animal, FEARS_WOLF, Kind, RESTLESS};
use crate::birds::Flight;
use crate::chunk::HEIGHT;
use crate::food::{Batch, Holder};
use crate::item::{Cure, Item, Meat};
use crate::{Block, Drop, Sim, Sound, TICK, World};
use glam::{IVec3, Vec2, Vec3, Vec3Swizzles};

/// Ticks between looking for meat.
const LOOK_TICKS: u32 = 60;
/// How far off a raven finds meat, in blocks.
const FINDS: f32 = 160.0;
/// Meat this close together is circled over as one.
const SAME: f32 = 6.0;
/// How far around and over the meat it circles, in blocks, and how fast.
const AROUND: f32 = 10.0;
const OVER: f32 = 42.0;
const SOARS: f32 = 8.0;
/// Seconds that it circles before it comes down, and after the meat is gone.
const CIRCLES: f32 = 40.0;
const LINGERS: f32 = 90.0;
/// It doesn't come down with the player this close to the meat, and flies up if they get this close, in blocks.
const SHY: f32 = 16.0;
const FLEES: f32 = 10.0;
/// From how far off it eats, about how many seconds a piece takes, and how full that makes it.
const REACH: f32 = 1.5;
const EATS: f32 = 20.0;
const FEEDS: f32 = 0.15;

/// Meat that a raven found.
#[derive(Clone, Copy)]
pub(crate) struct Find {
    at: Vec3,
    /// Seconds that it's been circling over it, and since there was any.
    circled: f32,
    gone: f32,
    /// Whether it has come down to it, or is about to.
    down: bool,
}

impl Kind {
    /// What's left of it when wolves or a bear have eaten it.
    pub(crate) fn scraps(self) -> (Item, u32) {
        let count = if matches!(self, Kind::Deer | Kind::Beaver) { 1 } else { 0 };
        (Item::Meat(Meat::Game, Cure::Raw), count)
    }
}

impl World {
    /// Whether nothing but branches is over a cell. Where it isn't loaded, that isn't known.
    fn is_open_to_birds(&self, p: IVec3) -> bool {
        let covers = |b: Block, p| b.is_open_door() || (!b.is_snow() && self.stops_birds(p));
        let over = (p.y + 1..HEIGHT).map(|y| p.with_y(y));
        self.at(p).is_some_and(|b| !b.is_water()) && !over.into_iter().any(|p| self.at(p).is_none_or(|b| covers(b, p)))
    }
}

impl Sim {
    /// Where meat is that ravens get at: what lies in the open, and what hangs there.
    fn open_meat(&self) -> Vec<Vec3> {
        let is_meat = |item| matches!(item, Item::Meat(..));
        let lying = self.drops.iter().filter(|d| is_meat(d.item) && d.is_food()).map(|d| (d.cell(), d.pos));
        let racks = self.crates.iter().filter(|(p, s)| is_meat(s.item) && self.world.at(**p) == Some(Block::Rack));
        let hanging = racks.map(|(&p, _)| {
            let height = self.world.standing_height(p.x, p.y, p.z);
            (p, p.as_vec3() + Vec3::new(0.5, height, 0.5))
        });
        lying.chain(hanging).filter(|(p, _)| self.world.is_open_to_birds(*p)).map(|m| m.1).collect()
    }

    pub(crate) fn look_for_meat(&mut self) {
        if self.ticks.is_multiple_of(LOOK_TICKS) {
            self.animals.open_meat = self.open_meat();
        }
    }

    /// Eat a piece of the meat that's here. It may be gone by now.
    fn eat_meat(&mut self, at: Vec3) {
        let here = |d: &Drop| matches!(d.item, Item::Meat(..)) && d.pos.distance(at) < REACH;
        if let Some(i) = self.drops.iter().position(here) {
            self.drops[i].batch.count -= 1;
            if self.drops[i].batch.count == 0 {
                self.drops.remove(i);
            }
        } else {
            let rack = (at - Vec3::Y * 0.05).floor().as_ivec3();
            if self.world.at(rack) == Some(Block::Rack) {
                self.lose_stored(Holder::Block(rack));
            }
        }
        self.animals.open_meat = self.open_meat();
    }

    /// What wolves left of animals that they caught out of the player's sight, where there's land to see it on.
    pub(crate) fn leave_scraps(&mut self) {
        for (kind, at) in std::mem::take(&mut self.animals.ecology.kills) {
            let (item, count) = kind.scraps();
            if let Some(pos) = self.world.place_to_stand(Vec3::new(at.x, 0.0, at.y)) {
                self.drop_item(item, Batch { rot: 0.0, count }, pos + Vec3::Y * 0.2);
            }
        }
    }

    /// See to meat, if a raven knows of any. Returns whether that's what it did.
    pub(crate) fn scavenge(&mut self, raven: &mut Animal, wolves: &[Vec3]) -> bool {
        if raven.flight.is_some() {
            return false;
        }
        let tired = raven.food > RESTLESS && raven.kind.sleeps(self.hour(), raven.habit);
        let distance = |m: &Vec3| m.xz().distance(raven.pos.xz());
        let meat = self.animals.open_meat.iter().copied().filter(|m| distance(m) < FINDS && !tired);
        // It stays with what it found.
        let first = raven.find.map(|f| f.at);
        let rank = |m: &Vec3| first.map_or(distance(m), |at| m.distance(at));
        let meat = meat.min_by(|a, b| rank(a).total_cmp(&rank(b)));
        let mut find = match (raven.find, meat) {
            (None, None) => return false,
            (None, Some(at)) => Find { at, circled: 0.0, gone: 0.0, down: false },
            (Some(find), Some(at)) if find.at.distance(at) < SAME => Find { at, gone: 0.0, ..find },
            // First it shows where the last was.
            (Some(find), _) => Find { gone: find.gone + TICK, ..find },
        };
        if tired || find.gone > LINGERS {
            raven.find = None;
            return self.take_off(raven, None, true);
        }
        raven.asleep = false;
        self.call(raven);
        let player = self.player.pos;
        let wolf_near = |at: Vec3| wolves.iter().any(|w| w.distance(at) < FEARS_WOLF);
        let there = raven.pos.distance(find.at) < REACH;
        if find.down {
            let scared = raven.fear > 0.0 || player.distance(raven.pos) < FLEES || wolf_near(raven.pos);
            if there && !scared && find.gone == 0.0 {
                raven.turn_to(find.at - raven.pos);
                raven.step(&self.world, Vec3::ZERO, false);
                if self.animals.random.next() < TICK / EATS {
                    raven.food = (raven.food + FEEDS).min(1.0);
                    self.eat_meat(find.at);
                }
                raven.find = Some(find);
                return true;
            }
            (find.down, find.circled, raven.fear) = (false, 0.0, 0.0);
            raven.climb_out(&self.world);
            self.make_noise(Sound::Wings, raven.pos);
        }
        find.circled += TICK;
        if find.circled > CIRCLES && find.gone == 0.0 && player.distance(find.at) > SHY && !wolf_near(find.at) {
            // Next to it, or on it if there's no room.
            let aside = (raven.pos - find.at).with_y(0.0).normalize_or_zero() * 0.6;
            let free = !self.world.stops_birds((find.at + aside).floor().as_ivec3());
            let on_rack = self.world.at((find.at - Vec3::Y * 0.05).floor().as_ivec3()) == Some(Block::Rack);
            let to = if free && !on_rack { find.at + aside } else { find.at };
            (raven.flight, find.down) = (Some(Flight::to(to)), true);
        } else {
            raven.circle(&self.world, find.at);
        }
        raven.find = Some(find);
        true
    }
}

impl Animal {
    /// Fly around over a point for a tick.
    fn circle(&mut self, world: &World, at: Vec3) {
        let out = self.pos.xz() - at.xz();
        // Not all at the same height.
        let over = at.y + OVER + self.habit * 5.0;
        let next = Vec2::from_angle(out.to_angle() + 0.5) * AROUND + at.xz();
        let to = Vec3::new(next.x, over, next.y) - self.pos;
        // It's carried up before it gets there.
        let wanted = Vec3::new(to.x, 0.0, to.z).normalize_or_zero() * SOARS + Vec3::Y * (to.y * 0.5).clamp(-2.0, 4.0);
        self.fly_at(world, wanted);
    }
}
