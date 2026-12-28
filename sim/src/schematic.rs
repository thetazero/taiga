//! A part of a world by itself, to paste into this or another one: its blocks, and what's in and on them. Also bringing
//! players from one world to another. For `taiga edit`: see `docs/editing-worlds.md`.

use crate::bees::Hive;
use crate::block::Torch;
use crate::chunk::HEIGHT;
use crate::engines::Engine;
use crate::hash::{HashMap, HashSet};
use crate::nests::Nest;
use crate::places::same;
use crate::save::{self, Name, Schematic, State};
use crate::torus::{near, settle};
use crate::young::Life;
use crate::{Animal, Block, Boat, Drop, Person, Player, PlayerId, Point, Sim, Sled, World};
use glam::{DVec3, IVec3, Vec3, Vec3Swizzles};
use std::f32::consts::FRAC_PI_2;

impl Block {
    /// The same after some quarter turns to the right, seen from above.
    fn spun(self, turns: u8) -> Self {
        if let Some(bed) = self.bed() {
            return Block::of_bed(bed.is_head, spin(bed.way, turns));
        }
        if let Some(to_other) = self.large_bed() {
            return Block::of_large_bed(spin(to_other, turns));
        }
        if let Some(stairs) = self.stairs() {
            return self.up_to(spin(stairs.way, turns));
        }
        if let Some(axis) = self.rails() {
            return self.rails_along(spin(axis, turns));
        }
        if let Some(on) = self.ladder() {
            return self.hung_on(spin(on, turns));
        }
        if let Some(trapdoor) = self.trapdoor() {
            return self.hinged_on(spin(trapdoor.hinge, turns));
        }
        if let Some(back) = self.chair() {
            return self.backed_to(spin(back, turns));
        }
        if let Some(back) = self.shelf() {
            return self.shelf_on(spin(back, turns));
        }
        if let Some(on) = self.antlers() {
            return Block::antlers_on(spin(on, turns));
        }
        if self.is_sign() {
            return self.sign_spun(turns);
        }
        let torch = self.torch().and_then(|t| Torch { on: spin(t.on, turns), ..t }.block());
        torch.unwrap_or_else(|| self.turned(spin(self.axis(), turns)))
    }
}

/// Turn a direction to the right, seen from above.
pub(crate) fn spin(d: IVec3, turns: u8) -> IVec3 {
    (0..turns % 4).fold(d, |d, _| IVec3::new(-d.z, d.y, d.x))
}

/// Some of a world, from its lowest corner. Everything in a schematic is from there.
struct Part {
    corner: IVec3,
    size: IVec3,
}

impl Part {
    fn holds(&self, cell: IVec3) -> bool {
        cell.cmpge(IVec3::ZERO).all() && cell.cmplt(self.size).all()
    }

    /// Where a block is in it, if it is.
    fn cell(&self, p: IVec3) -> Option<IVec3> {
        Some(near(p, self.corner) - self.corner).filter(|&cell| self.holds(cell))
    }

    /// The same for what isn't a block.
    fn point(&self, p: DVec3) -> Option<DVec3> {
        let floor = p.floor();
        let within = p - floor;
        let from_corner = near(floor.as_ivec3(), self.corner) - self.corner;
        // What stands on a block may be a bit lower than its top.
        let stands_in = (from_corner.as_dvec3() + within + DVec3::Y * 0.01).floor().as_ivec3();
        self.holds(stands_in).then(|| from_corner.as_dvec3() + within)
    }

    /// Only what's in it, from its corner.
    fn keep<T>(&self, all: Vec<T>, at: impl Fn(&mut T) -> &mut IVec3) -> Vec<T> {
        let here = |mut thing: T| {
            let at = at(&mut thing);
            *at = self.cell(*at)?;
            Some(thing)
        };
        all.into_iter().filter_map(here).collect()
    }

    fn keep_loose<T>(&self, all: Vec<T>, pos: impl Fn(&mut T) -> &mut DVec3) -> Vec<T> {
        let here = |mut thing: T| {
            let pos = pos(&mut thing);
            *pos = self.point(*pos)?;
            Some(thing)
        };
        all.into_iter().filter_map(here).collect()
    }
}

/// Where a schematic goes.
struct Spot {
    /// Of the lowest corner, once it's turned.
    corner: IVec3,
    /// Quarter turns to the right, seen from above.
    turns: u8,
    size: IVec3,
}

impl Spot {
    fn cell(&self, p: IVec3) -> IVec3 {
        let far = spin(self.size - 1, self.turns);
        self.corner + spin(p, self.turns) - far.min(IVec3::ZERO)
    }

    fn place(&self, p: Point) -> Vec3 {
        let cell = p.floor();
        let half = Vec3::new(0.5, 0.0, 0.5);
        let within = (0..self.turns % 4).fold(p - cell.into() - half, |d, _| Vec3::new(-d.z, d.y, d.x));
        self.cell(cell.as_ivec3()).as_vec3() + within + half
    }

    fn yaw(&self, yaw: f32) -> f32 {
        yaw + f32::from(self.turns) * FRAC_PI_2
    }
}

/// Whether a block is left out if this one is. All loose snow is the same, however deep.
fn is_skipped(block: Block, skip: &[Block]) -> bool {
    let is_loose_snow = block.lying_snow().is_some_and(|(_, packed)| !packed);
    skip.contains(&block) || (is_loose_snow && skip.contains(&Block::Snow))
}

/// All cells of something this big, from the bottom up.
fn cells(size: IVec3) -> impl Iterator<Item = IVec3> {
    (0..size.y).flat_map(move |y| (0..size.z).flat_map(move |z| (0..size.x).map(move |x| IVec3::new(x, y, z))))
}

impl Schematic {
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        save::to_bytes(self)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let all: Self = save::from_bytes(bytes)?;
        let is_whole = all.runs.iter().map(|r| i64::from(r.1)).sum::<i64>() == all.size.as_i64vec3().element_product();
        if all.size.cmpgt(IVec3::ZERO).all() && is_whole { Ok(all) } else { Err("it's incomplete".into()) }
    }

    /// How big it is once it's turned.
    pub fn size(&self, turns: u8) -> IVec3 {
        spin(self.size, turns).abs()
    }
}

impl World {
    /// Load all from one corner to another right now.
    pub fn prepare_all(&mut self, a: IVec3, b: IVec3) {
        for x in (a.x..=b.x).step_by(16).chain([b.x]) {
            for z in (a.z..=b.z).step_by(16).chain([b.z]) {
                self.prepare(x, z);
            }
        }
    }
}

impl Sim {
    /// What's between two corners, the lowest and the highest: blocks, what's in and on them, what lies and stands there,
    /// and tame animals. Not wild ones or players, nor how warm it is.
    pub fn export(&mut self, a: IVec3, b: IVec3) -> Schematic {
        self.world.prepare_all(a, b);
        let part = Part { corner: a, size: b - a + 1 };
        let mut all = Schematic { size: part.size, ..Schematic::default() };
        for cell in cells(part.size) {
            let name: Name = self.world.at(a + cell).unwrap_or_default().name().into();
            let number = all.names.iter().position(|n| *n == name).unwrap_or_else(|| {
                all.names.push(name);
                all.names.len() - 1
            }) as u16;
            match all.runs.last_mut().filter(|run| run.0 == number) {
                Some(run) => run.1 += 1,
                None => all.runs.push((number, 1)),
            }
            all.soaked.extend(self.world.soaked_by(a + cell).map(|fill| (cell, fill)));
        }
        all.things = self.things_in(&part);
        all
    }

    fn things_in(&self, part: &Part) -> State {
        let all = self.state();
        let mut sleds = part.keep_loose(all.sleds, |s| &mut s.pos);
        sleds.iter_mut().for_each(|s| (s.pulled, s.puller, s.ridden) = (false, 0, false));
        let mut boats = part.keep_loose(all.boats, |b| &mut b.pos);
        boats.iter_mut().for_each(|b| (b.dragged_by_bow, b.rower) = (None, None));
        let mut animals = all.animals;
        animals.retain(|a| a.life.tame && a.health > 0.0);
        let mut animals = part.keep_loose(animals, |a| &mut a.pos);
        for animal in &mut animals {
            animal.bed = animal.bed.and_then(|p| part.cell(p));
            (animal.kill, animal.lair, animal.herd) = (None, None, None);
        }
        // Those with eggs that someone made a bed for.
        let nests = all.nests.into_iter().filter_map(|mut nest| {
            let p = DVec3::new(nest.pos.x, nest.y?.into(), nest.pos.y).floor().as_ivec3();
            let is_bed = self.world.at(p).is_some_and(Block::is_small_bed);
            let cell = part.cell(p).filter(|_| is_bed)?;
            (nest.pos, nest.y, nest.mother) = (cell.as_dvec3().xz() + 0.5, Some(cell.y), 0);
            Some(nest)
        });
        let mut hives = all.hives;
        hives.retain(|h| h.side == IVec3::ZERO && !h.gone);
        State {
            version: all.version,
            nests: nests.collect(),
            fires: part.keep(all.fires, |f| &mut f.at),
            engines: part.keep(all.engines, |e| &mut e.at),
            torches: part.keep(all.torches, |t| &mut t.at),
            crops: part.keep(all.crops, |c| &mut c.at),
            crates: part.keep(all.crates, |c| &mut c.at),
            chests: part.keep(all.chests, |c| &mut c.at),
            tables: part.keep(all.tables, |l| &mut l.at),
            signs: part.keep(all.signs, |s| &mut s.at),
            hives: part.keep(hives, |h| &mut h.place),
            drops: part.keep_loose(all.drops, |d| &mut d.pos),
            sleds,
            boats,
            animals,
            ..State::default()
        }
    }

    /// Put a schematic into the world, with its lowest corner there once it's had some quarter turns to the right, seen
    /// from above. Where it has any of the blocks to skip, what's there stays. Returns what's no longer in the game, and is
    /// left out.
    pub fn paste(&mut self, all: &Schematic, corner: IVec3, turns: u8, skip: &[Block]) -> Result<Vec<String>, String> {
        if corner.y < 0 || corner.y + all.size.y > HEIGHT {
            return Err(format!("it's {} high, and the world only goes from 0 to {}", all.size.y, HEIGHT - 1));
        }
        self.world.prepare_all(corner, corner + all.size(turns) - 1);
        let spot = Spot { corner, turns, size: all.size };
        let mut things = Self::empty(World::on_land(self.world.land.clone(), 1), Player::at(Vec3::ZERO));
        let mut unclear = things.load_things(&all.things)?;
        let blocks: Vec<_> = all.names.iter().map(|name| Block::named(name)).collect();
        for (name, _) in all.names.iter().zip(&blocks).filter(|(_, block)| block.is_none()) {
            unclear.push(name.to_string());
        }
        let numbers = all.runs.iter().flat_map(|&(number, count)| std::iter::repeat_n(number, count as usize));
        let soaked: HashMap<_, _> = all.soaked.iter().copied().collect();
        // Without its air, it's put into what's there, as a jetty into a lake.
        let stays_wet = is_skipped(Block::Air, skip);
        let mut skipped = HashSet::default();
        for (cell, number) in cells(all.size).zip(numbers) {
            let block = blocks.get(usize::from(number)).copied().flatten().unwrap_or_default();
            if is_skipped(block, skip) {
                skipped.insert(cell);
                continue;
            }
            self.forget_things(spot.cell(cell));
            let to = spot.cell(cell);
            let was_wet = stays_wet && self.world.is_wet_at(to);
            let fill = soaked.get(&cell).copied().or_else(|| was_wet.then(|| (self.world.fill(to) * 16.0) as u8));
            self.world.set_soaked(to, block.spun(turns), fill);
            // Snow that was there isn't around it now.
            self.world.bury(spot.cell(cell), 0);
        }
        self.put_things(things, &spot, |p| !skipped.contains(&p));
        Ok(unclear)
    }

    /// What's in or on a block, or keeps it going, is gone.
    pub fn forget_things(&mut self, p: IVec3) {
        self.fires.remove(&p);
        self.torches.remove(&p);
        self.chests.remove(&p);
        self.crates.remove(&p);
        self.tables.remove(&p);
        self.signs.remove(&p);
        self.crops.remove(&p);
        self.engines.remove(&p);
        self.hives.retain(|hive| !(hive.is_built() && same(hive.place, p)));
        if self.world.at(p).is_some_and(Block::is_small_bed) {
            self.animals.ecology.nests.retain(|nest| !nest.place.is_some_and(|place| same(place, p)));
        }
    }

    /// `is_put` is whether the block there is.
    fn put_things(&mut self, from: Self, spot: &Spot, is_put: impl Fn(IVec3) -> bool) {
        let to = |p: IVec3| is_put(p).then(|| spot.cell(p));
        self.fires.extend(from.fires.into_iter().filter_map(|(p, fuel)| Some((to(p)?, fuel))));
        self.torches.extend(from.torches.into_iter().filter_map(|(p, torch)| Some((to(p)?, torch))));
        self.crops.extend(from.crops.into_iter().filter_map(|(p, crop)| Some((to(p)?, crop))));
        self.crates.extend(from.crates.into_iter().filter_map(|(p, food)| Some((to(p)?, food))));
        self.chests.extend(from.chests.into_iter().filter_map(|(p, chest)| Some((to(p)?, chest))));
        self.signs.extend(from.signs.into_iter().filter_map(|(p, text)| Some((to(p)?, text))));
        let turned = |e: Engine| Engine::new(spin(e.way, spot.turns), e.fuel);
        self.engines.extend(from.engines.into_iter().filter_map(|(p, engine)| Some((to(p)?, turned(engine)))));
        for (p, laid) in from.tables {
            let Some(p) = to(p) else { continue };
            // The slots of a shelf go by where its back is.
            let is_shelf = self.world.at(p).is_some_and(|b| b.shelf().is_some());
            self.tables.insert(p, laid.turned(if is_shelf { 0 } else { spot.turns }));
        }
        let hives = from.hives.into_iter().filter_map(|h| Some(Hive { place: to(h.place)?, ..h }));
        self.hives.extend(hives);
        for nest in from.animals.ecology.nests {
            let Some(p) = nest.place.and_then(to) else { continue };
            let pos = crate::paths::center(p).xz();
            // Whoever has the bed there sees to them.
            self.animals.ecology.nests.push(Nest { mother: 0, pos, place: Some(p), shown: false, ..nest });
        }

        for drop in from.drops {
            let mut new = Drop::at(drop.item, drop.batch, spot.place(drop.pos));
            new.worn = drop.worn;
            self.drops.push(new);
        }
        for sled in from.sleds {
            let Sled { crates, kind, links, motor, .. } = sled;
            self.sleds.push(Sled { crates, kind, links, motor, ..Sled::at(spot.place(sled.pos), spot.yaw(sled.yaw)) });
        }
        for boat in from.boats {
            let Boat { sections, water, .. } = boat;
            self.boats.push(Boat { sections, water, ..Boat::at(spot.place(boat.pos), spot.yaw(boat.yaw)) });
        }
        for animal in from.animals.all {
            let mut new = Animal::at(animal.kind, spot.place(animal.pos));
            (new.food, new.health, new.yaw) = (animal.food, animal.health, spot.yaw(animal.yaw));
            // What its young know it by may be another's here.
            new.life = Life { id: 0, mother: 0, ..animal.life };
            if let Some(name) = from.names.get(&animal.life.id) {
                self.names.insert(self.animals.ecology.name(&mut new.life), name.clone());
            }
            new.bed = animal.bed.and_then(to);
            self.animals.all.push(new);
        }
        self.keep_loaded();
    }

    /// Have someone from another world be here too, with what they have and how they are. If they've been here before,
    /// that's forgotten. `look` is their yaw and pitch, if those are to change. What they marked on the map stays behind, and so does which bed is theirs.
    pub fn bring_player(
        &mut self,
        from: &Self,
        id: PlayerId,
        to: Vec3,
        look: Option<(f32, f32)>,
    ) -> Result<(), String> {
        let me = from.as_person();
        let was = [&me].into_iter().chain(&from.others).chain(&from.away).find(|p| p.id == id);
        let was = was.ok_or("they never played there")?;
        let cell = to.floor().as_ivec3();
        self.world.prepare(cell.x, cell.z);
        let mut person = Person::new(id, to);
        let (yaw, pitch) = look.unwrap_or((was.player.yaw, was.player.pitch));
        person.player.look(yaw, pitch);
        (person.vitals, person.inventory) = (was.vitals, was.inventory.clone());
        (person.winters, person.won, person.death, person.died_at) = (was.winters, was.won, was.death, was.died_at);
        person.killer = was.killer.clone();
        if self.id == id {
            self.trade(&mut person);
        } else {
            self.others.retain(|p| p.id != id);
            self.away.retain(|p| p.id != id);
            self.away.push(person);
        }
        Ok(())
    }

    /// Have the bed that has a half there be theirs.
    pub fn give_bed(&mut self, id: PlayerId, p: IVec3) -> Result<(), String> {
        self.world.prepare(p.x, p.z);
        let bed = self.world.at(p).and_then(Block::bed).ok_or("there's no bed there")?;
        let other = self.world.bed_at(p).ok_or("that's only half a bed")?;
        let head = if bed.is_head { p } else { other };
        let head = IVec3::new(settle(head.x), head.y, settle(head.z));
        // One that was there before isn't this one.
        self.lose_beds();
        let mine = (self.id == id).then_some(&mut self.bed);
        let theirs = self.others.iter_mut().chain(&mut self.away).filter(|p| p.id == id).map(|p| &mut p.bed);
        *mine.into_iter().chain(theirs).next().ok_or("they never played here")? = Some(head);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::EngineSize;
    use crate::food::{Batch, Hung, Stored};
    use crate::torches::{Placed, TorchKind};
    use crate::{Crop, Item, made};

    /// How big the hut is, with what's on its roof.
    const HUT: IVec3 = IVec3::new(6, 7, 5);

    /// A world with a furnished hut on its land, and the corner of that.
    fn furnished() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        let spawn = sim.player.pos.floor().as_ivec3();
        let floor = IVec3::new(spawn.x, sim.world.land.ground(spawn.x, spawn.z), spawn.z);
        for x in 0..6 {
            for z in 0..5 {
                sim.world.set(floor + IVec3::new(x, 0, z), Block::Planks);
                let wall = x == 0 || x == 5 || z == 0 || z == 4;
                for y in 1..4 {
                    let block = if wall { Block::SpruceLogX } else { Block::Air };
                    sim.world.set(floor + IVec3::new(x, y, z), block);
                }
                sim.world.set(floor + IVec3::new(x, 4, z), Block::Planks);
            }
        }
        let mut put = |x, y, z, block| sim.world.set(floor + IVec3::new(x, y, z), block);
        put(5, 1, 2, Block::Door);
        put(5, 2, 2, Block::DoorTop);
        put(1, 1, 1, Block::of_bed(false, IVec3::X));
        put(2, 1, 1, Block::of_bed(true, IVec3::X));
        put(1, 1, 3, Block::Rack);
        put(2, 1, 3, Block::Crate);
        put(3, 1, 3, Block::LitCampfire);
        put(4, 1, 3, Block::BirchShelf.shelf_on(IVec3::Z));
        put(3, 2, 1, Block::LitTorchNorth);
        put(4, 0, 1, Block::Soil);
        put(4, 1, 1, Block::Barley2);
        put(3, 0, 1, Block::Dirt);
        put(3, 1, 1, crate::Berry::Raspberry.bush(crate::Bush::Bare));
        sim.torches.insert(floor + IVec3::new(3, 2, 1), Placed { kind: TorchKind::Torch, left: 99.0, lit: true });
        sim.fires.insert(floor + IVec3::new(3, 1, 3), 500.0);
        sim.put_engine(floor + IVec3::new(1, 5, 1), EngineSize::Large, Engine::new(IVec3::Z, 70.0));
        sim.crops.insert(
            floor + IVec3::new(4, 1, 1),
            Crop { growth: crate::Sown::Barley.grown(700.0, 0.0), sky: Some(1.0), ..Crop::default() },
        );
        for (x, item) in [(1, Item::Mushroom), (2, Item::Berries(crate::Berry::Blueberry))] {
            let mut stored = Stored::new(item);
            stored.pile.add(Batch { rot: 0.25, count: 7 });
            if x == 1 {
                (stored.smoked, stored.dried, stored.hung) = (0.5, 0.25, Some(Hung::UnderRoof));
            }
            sim.crates.insert(floor + IVec3::new(x, 1, 3), stored);
        }
        assert!(sim.lay_on_table(floor + IVec3::new(4, 1, 3), 1, Item::Rock, Batch { rot: 0.0, count: 1 }, 0));
        sim.bed = Some(floor + IVec3::new(2, 1, 1));
        sim.drops.push(Drop::at(
            Item::Stick,
            Batch { rot: 0.0, count: 3 },
            floor.as_vec3() + Vec3::new(3.25, 1.0, 2.5),
        ));
        let mut goose = Animal::at(crate::animals::Kind::Goose, floor.as_vec3() + Vec3::new(3.5, 1.0, 2.5));
        goose.life.tame = true;
        sim.animals.all.push(goose);
        sim.give_name(sim.animals.all.len() - 1, "Ada");
        sim.player = Player::at(floor.as_vec3() + Vec3::new(3.5, 1.0, 2.5));
        (sim, floor)
    }

    fn reread(all: &Schematic) -> Schematic {
        Schematic::from_bytes(&all.to_bytes().unwrap()).unwrap()
    }

    #[test]
    fn a_house_is_pasted_with_everything_in_it() {
        let (mut old, floor) = furnished();
        let hut = reread(&old.export(floor, floor + HUT - 1));
        for turns in 0..4 {
            let mut new = made::sim(7, 2);
            let corner = IVec3::new(new.player.pos.floor().x as i32 + 9, made::GROUND + 20, 3);
            assert!(new.paste(&hut, corner, turns, &[]).unwrap().is_empty());
            let spot = Spot { corner, turns, size: HUT };
            let to = |x, y, z| spot.cell(IVec3::new(x, y, z));
            new.give_bed(new.id, to(1, 1, 1)).unwrap();
            let new = made::load(&new.save(), 2).unwrap();
            let at = |x, y, z| new.world.known_block(to(x, y, z)).unwrap();

            let corners = [to(0, 0, 0), to(5, 6, 4)];
            assert_eq!(corners[0].min(corners[1]), corner, "that's its lowest corner");
            assert_eq!(new.names.values().collect::<Vec<_>>(), ["Ada"], "the goose keeps it");
            let log = if turns % 2 == 0 { Block::SpruceLogX } else { Block::SpruceLogZ };
            assert_eq!((at(0, 1, 0), at(3, 4, 2), at(3, 0, 2)), (log, Block::Planks, Block::Planks));
            assert_eq!((at(5, 1, 2), at(5, 2, 2)), (Block::Door, Block::DoorTop));
            assert!(new.bed.is_some_and(|bed| same(bed, to(2, 1, 1))));
            assert_eq!((at(1, 1, 3), at(2, 1, 3)), (Block::Rack, Block::Crate));
            for x in 1..3 {
                assert_eq!(new.crates[&to(x, 1, 3)], old.crates[&(floor + IVec3::new(x, 1, 3))]);
            }
            let way = spin(IVec3::Z, turns);
            assert_eq!(at(4, 1, 3), Block::BirchShelf.shelf_on(way));
            assert_eq!(new.tables[&to(4, 1, 3)], old.tables[&(floor + IVec3::new(4, 1, 3))]);
            assert_eq!(new.engines[&to(1, 5, 1)], Engine::new(way, 70.0));
            assert_eq!((at(3, 1, 3), new.fires[&to(3, 1, 3)]), (Block::LitCampfire, 500.0));
            let on = to(3, 2, 0) - to(3, 2, 1);
            assert_eq!(at(3, 2, 1).torch(), Some(Torch { kind: TorchKind::Torch, lit: true, on }));
            assert_eq!(new.torches[&to(3, 2, 1)].left, 99.0);
            let grown = crate::Sown::Barley.grown(700.0, 0.0);
            assert_eq!((at(4, 1, 1), new.crops[&to(4, 1, 1)].growth), (Block::Barley2, grown));
            assert_eq!(at(3, 1, 1), crate::Berry::Raspberry.bush(crate::Bush::Bare));
            assert!(same(new.drops[0].pos.floor().as_ivec3(), to(3, 1, 2)));
        }
    }

    #[test]
    fn what_is_skipped_leaves_what_is_there() {
        let mut sim = made::sim(1, 2);
        let (from, to) = (IVec3::new(4, made::GROUND + 20, 4), IVec3::new(4, made::GROUND + 30, 4));
        sim.world.prepare_all(from, to);
        for (x, block) in [(0, Block::Planks), (2, Block::Snow3), (3, Block::Chest)] {
            sim.world.set(from + IVec3::X * x, block);
        }
        (0..4).for_each(|x| sim.world.set(to + IVec3::X * x, Block::Glass));
        let mut chest = crate::Chest::default();
        chest.items.add(Item::Coal, 2);
        sim.chests.insert(from + IVec3::X * 3, chest);
        let all = sim.export(from, from + IVec3::X * 3);
        sim.paste(&all, to, 0, &[Block::Air, Block::Snow, Block::Chest]).unwrap();
        let now = [0, 1, 2, 3].map(|x| sim.world.at(to + IVec3::X * x).unwrap());
        assert_eq!(now, [Block::Planks, Block::Glass, Block::Glass, Block::Glass]);
        assert_eq!(sim.chests.len(), 1, "there's nothing in a chest that isn't there");
        // Over a chest, what was in it is gone.
        sim.paste(&all, from + IVec3::X * 3, 0, &[]).unwrap();
        assert!(!sim.chests.contains_key(&(from + IVec3::X * 3)));
    }

    #[test]
    fn snow_that_was_there_is_not_around_what_is_pasted() {
        let mut sim = made::sim(1, 2);
        let (from, to) = (IVec3::new(4, made::GROUND + 20, 4), IVec3::new(4, made::GROUND + 30, 4));
        sim.world.prepare_all(from, to);
        sim.world.set(from, Block::Rack);
        let all = sim.export(from, from);
        sim.world.set(to - IVec3::Y, Block::Planks);
        sim.world.set(to, Block::Snow3);
        sim.paste(&all, to, 0, &[]).unwrap();
        assert_eq!((sim.world.at(to), sim.world.buried(to)), (Some(Block::Rack), 0));
    }

    #[test]
    fn water_around_blocks_is_pasted_with_them_and_none_that_was_there() {
        let mut sim = made::sim(1, 2);
        let (from, to) = (IVec3::new(4, made::GROUND + 20, 4), IVec3::new(4, made::GROUND + 30, 4));
        sim.world.prepare_all(from, to);
        // Wet, dry, and nothing.
        sim.world.set(from, Block::Water);
        sim.world.set_fill(from, Some(9));
        (0..2).for_each(|x| sim.world.set(from + IVec3::X * x, Block::Fence));
        let all = reread(&sim.export(from, from + IVec3::X * 2));
        let soak = |sim: &mut Sim| {
            (0..3).for_each(|x| sim.world.set_soaked(to + IVec3::X * x, Block::Slab, Some(14)));
        };
        let now = |sim: &Sim| {
            [0, 1, 2].map(|x| to + IVec3::X * x).map(|p| (sim.world.at(p).unwrap(), sim.world.soaked_by(p)))
        };
        soak(&mut sim);
        sim.paste(&all, to, 0, &[]).unwrap();
        assert_eq!(now(&sim), [(Block::Fence, Some(9)), (Block::Fence, None), (Block::Air, None)]);
        for is_frozen in [false, true] {
            soak(&mut sim);
            if is_frozen {
                (0..3).for_each(|x| sim.world.freeze(to + IVec3::X * x, Block::Ice));
                assert!(sim.world.ice_in(to).is_some());
            }
            sim.paste(&all, to, 0, &[Block::Air]).unwrap();
            assert_eq!(now(&sim), [(Block::Fence, Some(9)), (Block::Fence, Some(14)), (Block::Slab, Some(14))]);
        }
    }

    #[test]
    fn a_part_across_the_seam_is_one_part() {
        let seam = crate::torus::AROUND / 2;
        let part = Part { corner: IVec3::new(seam - 2, 60, 0), size: IVec3::new(4, 2, 1) };
        let cells = [seam - 3, seam - 2, seam, -seam, 1 - seam, 2 - seam].map(|x| part.cell(IVec3::new(x, 61, 0)));
        assert_eq!(cells.map(|cell| cell.map(|c| c.x)), [None, Some(0), Some(2), Some(2), Some(3), None]);
        let stands = part.point(DVec3::new(0.25 - f64::from(seam), 59.995, 0.5)).unwrap();
        assert!(stands.distance(DVec3::new(2.25, -0.005, 0.5)) < 1e-6);
    }

    #[test]
    fn players_come_with_what_they_have() {
        let mut old = made::sim(1, 1);
        old.id = PlayerId(1);
        old.inventory.add(Item::Hatchet, 1);
        let mut guest = Person::new(PlayerId(2), Vec3::ZERO);
        guest.inventory.add(Item::Spear, 1);
        guest.vitals.health = 20.0;
        old.away.push(guest);
        let mut new = made::sim(7, 1);
        new.id = PlayerId(1);
        let to = Vec3::from(new.world.prepare(3, 3).raw());
        for _ in 0..2 {
            [1, 2].into_iter().for_each(|id| new.bring_player(&old, PlayerId(id), to, None).unwrap());
        }
        assert!(new.bring_player(&old, PlayerId(3), to, None).is_err());
        let new = made::load(&new.save(), 1).unwrap();
        assert_eq!((new.id, new.inventory.count(Item::Hatchet)), (PlayerId(1), 1));
        let away: Vec<_> = new.away.iter().map(|p| (p.id.0, p.inventory.count(Item::Spear), p.vitals.health)).collect();
        assert_eq!(away, [(2, 1, 20.0)]);
        assert!(new.away[0].player.pos.distance(to) < 0.1);
    }
}
