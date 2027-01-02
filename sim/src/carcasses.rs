//! What dead animals leave: they lie where they died until they're cut up, best with a knife, or are gone. Miners fall apart by
//! themselves.

use crate::animals::{Animal, Kind, is_clear};
use crate::body::{Body, InSnow};
use crate::item::Item;
use crate::metal::Tool;
use crate::{DAY, Point, Sim, Sound, Stack, TICK, World};
use glam::Vec3;

/// Seconds from an animal's death until it's gone: 12 hours, or if a predator ate it, only until it has fallen over.
const LASTS: f32 = DAY as f32 / 2.0;
pub(crate) const EATEN: f32 = 2.0;
/// The same of a miner, which leaves all it has then.
const CRUMBLES: f32 = 1.5;
/// From how far off they're cut up, in blocks.
const REACH: f32 = 3.0;
/// Seconds that it takes with a stone knife: some for any animal, and more for each health that it has when it's well,
/// as bigger ones have more.
const ANY: f32 = 0.5;
const PER_HEALTH: f32 = 0.1;
/// How many times longer it takes without a knife.
const BARE: f32 = 3.0;

/// How long it takes to cut up an animal that has this much health when it's well, in seconds, with what's in hand.
fn cut_time(health: f32, held: Option<Item>) -> f32 {
    let with_stone = ANY + PER_HEALTH * health;
    match held.filter(|item| item.tool() == Some(Tool::Knife)) {
        Some(knife) => with_stone / knife.speed(),
        None => with_stone * BARE,
    }
}

impl World {
    /// The top of the snow at a point, or the point if it's higher: the dead lie on snow that the living sink into.
    pub fn on_snow(&self, pos: Point) -> f32 {
        let mut cell = pos.floor().as_ivec3();
        let mut top = pos.y;
        while let Some((layers, _)) = self.snow_at(cell) {
            top = top.max(cell.y as f32 + f32::from(layers) / 8.0);
            if layers < 8 {
                break;
            }
            cell.y += 1;
        }
        top
    }
}

impl Animal {
    /// How many seconds are left until it's gone, if it's dead. Nothing is left of a frost walker, which is only snow.
    pub fn gone_in(&self) -> f32 {
        let lasts = match self.kind {
            Kind::FrostWalker => 0.0,
            Kind::Skeleton => CRUMBLES,
            // It sinks.
            Kind::MagmaWorm => CRUMBLES,
            _ if self.eaten => EATEN,
            _ => LASTS,
        };
        lasts - self.dead_for
    }

    /// Where it lies, once it's dead.
    fn lying(&self, world: &World) -> Body {
        let (width, height) = self.size();
        Body {
            pos: self.pos.with_y(world.on_snow(self.pos)),
            width: width.max(height),
            height: width,
            in_snow: InSnow::Solid,
            fits_flaps: false,
        }
    }
}

impl Sim {
    /// The carcass that the player looks at, if they can reach it: where it is in `entities.animals`. Not a miner, which falls
    /// apart before it could be cut up.
    pub fn carcass_in_reach(&self) -> Option<usize> {
        let (eye, direction) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
        let is_there = |a: &Animal| a.is_dead() && !a.eaten && !matches!(a.kind, Kind::Skeleton | Kind::MagmaWorm);
        let dead = self.entities.animals.iter().enumerate().filter(|(_, a)| is_there(a));
        let hits = dead.filter_map(|(i, a)| Some((i, a.lying(&self.world).hit(eye, direction)?)));
        let (i, distance) = hits.min_by(|a, b| a.1.total_cmp(&b.1))?;
        (distance <= REACH && is_clear(&self.world, eye, eye + direction * distance)).then_some(i)
    }

    /// Go on cutting up a carcass for a tick. `slices` is whether a stroke begins, which is heard, and wears a knife.
    pub(crate) fn cut_up(&mut self, i: usize, slices: bool) {
        let held = self.entities.me.inventory.held();
        let animal = &mut self.entities.animals[i];
        animal.cut += TICK / cut_time(animal.life.health(animal.kind), held);
        let (is_done, at) = (animal.cut >= 1.0, animal.pos.with_y(animal.lying(&self.around.world).pos.y));
        if slices {
            self.make_noise(Sound::Cut, at);
            if let Some(knife) = held.filter(|item| item.tool() == Some(Tool::Knife)) {
                self.wear_tool(knife, 1);
            }
        }
        if !is_done {
            return;
        }
        let animal = self.entities.animals.remove(i);
        self.leave(&animal);
    }

    /// Drop all that a dead animal gives where it lies.
    pub(crate) fn leave(&mut self, animal: &Animal) {
        let at = animal.lying(&self.world).pos;
        let temperature = self.world.temperature(&self.weather(), at.floor().as_ivec3());
        for (item, count) in animal.gives() {
            // It has been going bad since it died.
            let mut stack = Stack::new(item, count);
            stack.spoil(temperature, animal.dead_for);
            self.turn().drop_stack(stack, at + Vec3::Y * 0.2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Block;
    use crate::metal::Metal;

    #[test]
    fn bigger_animals_take_longer_and_better_knives_are_faster() {
        let stone = Some(Item::Knife);
        let sizes = [Kind::Robin, Kind::Perch, Kind::Hare, Kind::Goose, Kind::Deer, Kind::Bear];
        assert!(sizes.map(|kind| cut_time(kind.health(), stone)).is_sorted_by(|a, b| a < b));
        let knives = [Item::Knife].into_iter().chain(Metal::ALL.map(|metal| Item::Tool(Tool::Knife, metal)));
        assert!(knives.map(|knife| cut_time(45.0, Some(knife))).is_sorted_by(|a, b| a > b));
    }

    #[test]
    fn without_a_knife_it_takes_three_times_as_long() {
        for held in [None, Some(Item::Hatchet), Some(Item::Stick)] {
            assert_eq!(cut_time(45.0, held), 3.0 * cut_time(45.0, Some(Item::Knife)));
        }
    }

    #[test]
    fn carcasses_last_twelve_hours_but_not_what_was_eaten() {
        let mut animal = Animal::at(Kind::Hare, Vec3::ZERO);
        assert_eq!(f64::from(animal.gone_in()), DAY / 24.0 * 12.0);
        animal.eaten = true;
        assert_eq!(animal.gone_in(), EATEN);
    }

    #[test]
    fn a_dead_miner_falls_apart_and_leaves_its_bones() {
        let mut sim = crate::made::sim(1, 1);
        sim.animals.spawning = false;
        let mut miner = Animal::at(Kind::Skeleton, sim.entities.me.player.pos + Vec3::X * 20.0);
        miner.health = 0.0;
        sim.entities.animals = [miner].into();
        (0..(2.0 * CRUMBLES / TICK) as u32).for_each(|_| sim.tick(&crate::Input::default()));
        assert!(sim.entities.animals.is_empty());
        let bones = sim.entities.drops.iter().filter(|d| d.item() == Item::Bone).count();
        assert!(bones > 0);
    }

    #[test]
    fn a_dead_miner_is_not_there_to_cut_up() {
        let mut sim = crate::made::sim(1, 1);
        sim.entities.me.player.pitch = -1.5;
        for (kind, is_there) in [(Kind::Hare, true), (Kind::Skeleton, false)] {
            let mut dead = Animal::at(kind, sim.entities.me.player.pos);
            dead.health = 0.0;
            sim.entities.animals = [dead].into();
            assert_eq!(sim.carcass_in_reach().is_some(), is_there, "{kind:?}");
        }
    }

    #[test]
    fn every_animal_leaves_something() {
        for kind in Kind::ALL.into_iter().filter(|k| ![Kind::FrostWalker, Kind::MagmaWorm].contains(k)) {
            for age in [0.0, 1000.0] {
                let mut animal = Animal::at(kind, Vec3::ZERO);
                animal.life.age = age;
                // Spiders and crabs have no bones.
                let leaves =
                    |g: &(Item, u32)| matches!(g.0, Item::Bone | Item::Fiber | Item::Block(Block::Obsidian)) && g.1 > 0;
                assert!(animal.gives().iter().any(leaves), "{kind:?}");
            }
        }
    }
}
