//! Raróg, the fire falcon. Its egg only hatches if it's kept hot for days: in a heated room, right by a fire. What hatches
//! belongs to whoever is the nearest then. It burns, and gives light and heat without smoke: the better it's fed, the more. It
//! flies after its owner, unless they told it to stay, as by the hearth, where it eats what meat there is for it.

use crate::animals::{Animal, Kind};
use crate::ecology::HUNGRY;
use crate::fires::{Burns, Fire};
use crate::heat::FIRE_HEAT;
use crate::paths::Aim;
use crate::senses::Creature;
use crate::young::Life;
use crate::{Block, DAY, Item, Point, Setting, Sim, Sound, TICK_RATE, Turn, World};
use glam::{IVec3, Vec3};

/// How hot it has to be around an egg, in °C, and for how many seconds until it hatches.
const HOT: f32 = 45.0;
const HATCHES: f32 = 3.0 * DAY as f32;
/// How much heat a grown one gives off per second if it's well fed, and how high its flames are at least, of that.
const HEAT: f32 = 0.5 * FIRE_HEAT;
const LOWEST: f32 = 0.3;
/// How far its owner gets before it flies after them, and how far from them it comes down at most, in blocks.
const LEFT_BEHIND: f32 = 5.0;
const BESIDE: i32 = 3;
/// How many ticks it waits if there's nowhere to come down.
const TRIES_AGAIN: u32 = TICK_RATE as u32;

/// For how long an egg has been hot, after some more seconds. What it got is lost again in the cold.
fn heated(before: f32, warmth: f32, seconds: f32) -> f32 {
    (before + if warmth >= HOT { seconds } else { -seconds }).max(0.0)
}

/// How high its flames are, 0 to 1, with so much food in it.
fn flames(food: f32) -> f32 {
    (food / HUNGRY).clamp(LOWEST, 1.0)
}

impl Setting {
    /// Where the flames of an animal are, from where it is, and how high, if it's a raróg that burns. Water puts them out for as
    /// long as it's in there.
    pub fn rarog_flames(&self, animal: &Animal) -> Option<(Vec3, f32)> {
        let burns = animal.kind == Kind::Rarog
            && !animal.is_dead()
            && !self.world.has_water(animal.middle().floor().as_ivec3());
        burns.then(|| (Vec3::Y * animal.size().1 * 0.6, flames(animal.food)))
    }

    pub(crate) fn burning_rarog(&self, rarog: &Animal) -> Option<Fire> {
        let (up, flames) = self.rarog_flames(rarog)?;
        let at = rarog.pos + up;
        let heat = HEAT * flames * rarog.life.size(rarog.kind);
        Some(Fire { at, bottom: rarog.pos, flames, heat, ..Self::fire_in(Burns::Rarog, at.floor().as_ivec3()) })
    }
}

impl World {
    /// Where a bird comes down beside someone who looks this way: ahead of them, where they see it, if there's room.
    fn place_beside(&self, feet: Point, looks: Vec3) -> Option<Point> {
        let ahead = feet + looks.with_y(0.0).normalize_or_zero() * BESIDE as f32;
        let middle = feet.floor().as_ivec3();
        let ways =
            (-BESIDE..=BESIDE).flat_map(|x| (-BESIDE..=BESIDE).map(move |z| (x, z))).filter(|&way| way != (0, 0));
        let cells = ways.flat_map(|(x, z)| (-2..=1).map(move |y| middle + IVec3::new(x, y, z)));
        let fits = |p: &IVec3| {
            let is_free = |p: IVec3| self.at(p).is_some_and(|b| b.has_room() && !b.is_wet()) && !self.stops_birds(p);
            is_free(*p) && self.at(p - IVec3::Y).is_some_and(|b| b.is_solid() && !b.is_fence())
        };
        let places = cells
            .filter(fits)
            .map(|p| Point::from(p.as_vec3() + Vec3::new(0.5, self.standing_height(p.x, p.y, p.z), 0.5)));
        places.min_by(|a, b| a.distance(ahead).total_cmp(&b.distance(ahead)))
    }
}

impl Turn<'_> {
    pub(crate) fn tick_rarog(&mut self, bird: &mut Animal, players: &[Creature]) {
        // It fears nothing.
        (bird.fear, bird.warned_of) = (0.0, None);
        if bird.flight.is_some() {
            return bird.fly(&self.world);
        }
        // What it sat on is gone.
        if bird.airborne > 0.3 {
            return bird.step(&self.world, Vec3::ZERO, false);
        }
        let owner = players.iter().find(|c| bird.life.owner.is_some() && c.as_player() == bird.life.owner);
        let left_by = owner.filter(|c| !bird.life.stays && c.pos.distance(bird.pos) > LEFT_BEHIND);
        if let Some(owner) = left_by
            && self.ticks >= bird.looked[Aim::Perch as usize]
        {
            bird.looked[Aim::Perch as usize] = self.ticks + TRIES_AGAIN;
            if let Some(to) = bird
                .life
                .owner
                .and_then(|id| self.entities.me.someone(id))
                .map(|o| o.player.look_direction())
                .and_then(|looks| self.world.place_beside(owner.pos, looks))
                && self.fly_to(bird, to, 0.0, false)
            {
                return;
            }
        }
        let eats = if bird.life.stays { self.eat_fodder(bird) } else { None };
        bird.asleep = eats.is_none() && left_by.is_none() && bird.kind.sleeps(self.hour(), bird.habit);
        if !bird.asleep {
            self.call(bird);
        }
        bird.in_nest = bird.life.stays && eats.is_none();
        bird.step(&self.world, eats.unwrap_or(Vec3::ZERO), bird.hops);
    }
}

impl Sim {
    /// The raróg that's looked at, if a click tells it to stay or to come along: while its owner crouches.
    pub(crate) fn to_tell(&self) -> Option<usize> {
        let i = self.animal_in_reach().filter(|_| self.entities.me.player.is_crouched())?;
        let Animal { kind, life, .. } = &self.entities.animals[i];
        // Players aren't told whose it is, so the server decides.
        (*kind == Kind::Rarog && life.owner.is_none_or(|owner| owner == self.entities.me.id)).then_some(i)
    }

    pub(crate) fn tell_to_stay(&mut self, i: usize) {
        let stays = &mut self.entities.animals[i].life.stays;
        *stays = !*stays;
        let comes = !*stays;
        if comes {
            let at = self.entities.animals[i].middle();
            self.make_noise(Sound::Scream, at);
        }
        self.entities.me.hands.swing = Some(0.0);
    }

    /// Have an egg lie at the player's feet.
    pub(crate) fn spawn_rarog_egg(&mut self) {
        let at = self.entities.me.player.pos + Vec3::Y * 0.5;
        self.turn().drop_item(Item::Block(Block::RarogEgg), 1, at);
    }

    /// Eggs get hot or cold, and hatch.
    pub(crate) fn tick_rarog_eggs(&mut self, seconds: f32) {
        let eggs: Vec<_> = self.rarog_eggs.iter().map(|(&p, &heated)| (p, heated)).collect();
        for (p, before) in eggs {
            // Where it isn't loaded, it stays as it is.
            let Some(block) = self.world.at(p) else { continue };
            if !block.is_rarog_egg() {
                self.rarog_eggs.remove(&p);
                continue;
            }
            // The sun isn't enough, however hot it feels.
            let middle = p.as_vec3() + 0.5;
            let warmth = self.temperature(p) + self.heat.radiation_at(&self.world, middle);
            let heated = heated(before, warmth, seconds);
            if heated >= HATCHES {
                self.rarog_eggs.remove(&p);
                self.hatch_rarog(p);
                continue;
            }
            self.rarog_eggs.insert(p, heated);
            let shows = if warmth >= HOT { Block::HotRarogEgg } else { Block::RarogEgg };
            if block != shows {
                self.around.world.set(p, shows);
            }
        }
    }

    fn hatch_rarog(&mut self, p: IVec3) {
        self.around.world.set(p, Block::Air);
        let at = Point::from(p.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        let near = self.everyone().min_by(|a, b| a.player.pos.distance(at).total_cmp(&b.player.pos.distance(at)));
        let owner = near.map(|p| p.id);
        let mut rarog = Animal::at(Kind::Rarog, at);
        rarog.life = Life::born(0, true, owner);
        (rarog.health, rarog.food) = (rarog.life.health(Kind::Rarog), HUNGRY);
        self.entities.animals.push(rarog);
        self.make_noise(Sound::Scream, at);
        self.keep_loaded();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, made};

    #[test]
    fn an_egg_hatches_after_days_in_the_heat_and_what_it_got_is_lost_in_the_cold() {
        let day = DAY as f32;
        assert!(heated(0.0, 45.0, HATCHES) >= HATCHES);
        assert_eq!(heated(2.0 * day, HOT - 1.0, day), day);
        assert_eq!(heated(1.0, -20.0, day), 0.0);
    }

    #[test]
    fn the_hungrier_it_is_the_lower_it_burns_but_it_never_goes_out() {
        assert_eq!([1.0, HUNGRY, 0.0].map(flames), [1.0, 1.0, LOWEST]);
        assert!(flames(HUNGRY * 0.6) < flames(HUNGRY * 0.8));
    }

    /// A floor of stone in the air, and the player on its middle.
    fn on_floor() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        sim.animals.spawning = false;
        let middle = sim.world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 8;
        for (x, z) in (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z))) {
            (-1..5).for_each(|y| {
                sim.world.set(middle + IVec3::new(x, y, z), if y < 0 { Block::Stone } else { Block::Air })
            });
        }
        sim.entities.animals.clear();
        sim.entities.me.player.pos = Point::from(middle.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        (sim, middle)
    }

    #[test]
    fn it_flies_after_its_owner_and_stays_if_told_to() {
        for stays in [false, true] {
            let (mut sim, middle) = on_floor();
            sim.entities.me.player.pos = Point::from(middle.as_vec3() + Vec3::new(10.5, 0.0, 0.5));
            let at = Point::from(middle.as_vec3() + Vec3::new(-8.5, 0.0, 0.5));
            let mut rarog = Animal::at(Kind::Rarog, at);
            rarog.life = Life { tame: true, owner: Some(sim.entities.me.id), stays, ..Life::default() };
            sim.entities.animals = vec![rarog].into();
            for _ in 0..4 * TICK_RATE as u32 {
                sim.ticks += 1;
                sim.tick_animals();
            }
            let far = sim.entities.animals[0].pos.distance(sim.entities.me.player.pos);
            assert_eq!(far < LEFT_BEHIND, !stays, "{far}");
            let looks = sim.entities.me.player.look_direction();
            let beside = sim.entities.animals[0].pos - sim.entities.me.player.pos;
            assert!(stays || beside.dot(looks) > 1.0, "they see it: {beside}");
        }
    }

    #[test]
    fn a_hot_egg_glows_and_hatches_into_one_that_warms_whoever_is_there() {
        let (mut sim, middle) = on_floor();
        let egg = middle + IVec3::X * 2;
        sim.world.set(egg, Block::RarogEgg);
        sim.rarog_eggs.insert(egg, HATCHES - 2.0);
        sim.tick_rarog_eggs(1.0);
        assert_eq!((sim.world.at(egg), sim.rarog_eggs[&egg]), (Some(Block::RarogEgg), HATCHES - 3.0), "it's cold");
        // A fire, in the heat of a room.
        sim.world.set(egg + IVec3::X, Block::LitCampfire);
        sim.fires.insert(egg + IVec3::X, 500.0);
        sim.pass_heat(1.0);
        let fire = sim.heat.radiation_at(&sim.world, egg.as_vec3() + 0.5);
        assert!(fire > HOT - 18.0 && fire < HOT, "in a warm room, it's hot enough, but not in the cold: {fire}");
        // Outdoors, it takes more fires.
        for side in [IVec3::Z, IVec3::NEG_Z] {
            sim.world.set(egg + side, Block::LitCampfire);
            sim.fires.insert(egg + side, 500.0);
        }
        (0..4).for_each(|_| sim.pass_heat(1.0));
        sim.tick_rarog_eggs(4.0);
        let [rarog] = &sim.entities.animals[..] else { panic!("it hatched") };
        assert!(rarog.life.tame && rarog.is_young() && rarog.life.owner == Some(sim.entities.me.id));
        assert!(sim.world.at(egg) == Some(Block::Air) && sim.rarog_eggs.is_empty());
        assert!(sim.all_fires().any(|fire| fire.what == Burns::Rarog && fire.heat > 0.0 && fire.scares()));
        sim.tick(&Input::default());
    }
}
