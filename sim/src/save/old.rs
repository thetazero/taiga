//! Worlds as they were saved before: as lines of text, with the land in another file.

use crate::animals::{Animal, KILLED_BY_BEAR, KILLED_BY_WOLVES, Kind};
use crate::bees::{Hive, STUNG};
use crate::boats::{Boat, Dragged, Fitting, Hull, Section, WIDEST};
use crate::burrows::Burrow;
use crate::chests::CHEST_SLOTS;
use crate::chunk::SIZE;
use crate::drops::Drop;
use crate::ecology::AreaPos;
use crate::food::{Batch, Hung, Stored};
use crate::generate::Species;
use crate::hash::HashSet;
use crate::heat::Water;
use crate::ice::Melting;
use crate::item::Item;
use crate::lodges::Lodge;
use crate::nests::{Egg, Nest};
use crate::saplings::{Growing, Stage};
use crate::sleds::{Loaded, Puller};
use crate::torches::{Placed, TorchKind};
use crate::vitals::{BURNED, CHOKED, CRUSHED, FELL, FROZE, STARVED};
use crate::waypoints::Waypoint;
use crate::{Block, ChunkPos, Crop, Originals, Player, Sim, Sled, UNNAMED, World};
use glam::{IVec2, IVec3, Vec2, Vec3};

const VERSION: &str = "taiga 1";

/// The day that a save is on, without loading it.
pub fn old_day(save: &str) -> Option<u32> {
    let mut lines = save.lines();
    if lines.next() != Some(VERSION) {
        return None;
    }
    Some(crate::day(lines.find_map(|l| l.strip_prefix("time "))?.parse().ok()?))
}

/// Add to what's kept somewhere, which is all of one item.
fn store(stored: &mut Stored, item: Item, batch: Batch) -> Option<()> {
    if stored.item != item {
        return None;
    }
    stored.pile.add(batch);
    Some(())
}

/// Read how worn one of them is.
fn store_worn(stored: &mut Stored, worn: &str) -> Option<()> {
    let durability = stored.item.durability()?;
    stored.worn.push(worn.parse().ok().filter(|&n| n < durability)?);
    Some(())
}

impl Sim {
    /// Also returns what's in it that doesn't make sense to this version of the game, and is left out.
    pub fn load_old(save: &str, load_radius: i32, land: Option<&Originals>) -> Result<(Self, Vec<String>), String> {
        let mut lines = save.lines();
        if lines.next() != Some(VERSION) {
            return Err("not a save of this version".into());
        }
        let seed = lines.next().and_then(|l| l.strip_prefix("seed ")?.parse().ok()).ok_or("no seed")?;
        if land.is_some_and(|l| l.seed != seed) {
            return Err("the land has another seed".into());
        }
        let none = Originals::new(seed);
        let originals = land.unwrap_or(&none);
        let mut sim = Self::empty(World::new(seed, load_radius), Player::at(Vec3::ZERO));
        originals.places().for_each(|pos| sim.world.add_original(originals, pos));
        let mut ended = false;
        let mut unclear = Vec::new();
        // What goes by how land was generated comes before what changed there.
        let is_first = |line: &&str| line.starts_with("tree ") || line.starts_with("eaten ");
        for line in lines.clone().filter(is_first).chain(lines.filter(|line| !is_first(line))) {
            if sim.load_line(line, &mut ended).is_none() {
                unclear.push(line.to_string());
            }
        }
        if !ended {
            return Err("it's incomplete".into());
        }
        let all: HashSet<_> = sim.world.chunks.all().copied().collect();
        all.iter().for_each(|pos| sim.world.forget_felled(*pos));
        sim.world.unsurveyed.extend(&all);
        sim.loaded(&all);
        Ok((sim, unclear))
    }

    fn load_line(&mut self, line: &str, ended: &mut bool) -> Option<()> {
        let (kind, rest) = line.split_once(' ').unwrap_or((line, ""));
        let numbers =
            |s: &str| s.split(' ').map(|n| n.parse().ok().filter(|n: &f32| n.is_finite())).collect::<Option<Vec<_>>>();
        let place = |s: &str| {
            let mut parts = s.splitn(4, ' ');
            let mut number = || parts.next()?.parse::<i32>().ok();
            let p = IVec3::new(number()?, number()?, number()?);
            Some((p, parts.next()?.to_string()))
        };
        let batch = |s: &str| {
            let [rot, count, name] = s.splitn(3, ' ').collect::<Vec<_>>()[..] else { return None };
            let rot = rot.parse().ok().filter(|r| (0.0..=1.0).contains(r))?;
            let item = Item::named(name)?;
            Some((Batch { rot, count: count.parse().ok().filter(|&n| n > 0)? }, item))
        };
        // How warm the room was that something's kept in, if it was in one.
        let warmth_of = |s: &str| if s == "-" { Some(None) } else { Some(Some(*numbers(s)?.first()?)) };
        let saved =
            |age, id: f32, mother: f32| super::Life { age, id: id as u32, mother: mother as u32, ..Default::default() };
        match kind {
            "time" => self.time = rest.parse().ok()?,
            "player" => {
                let [x, y, z, yaw, pitch] = numbers(rest)?[..] else { return None };
                let pos = Vec3::new(x, y, z);
                self.player = Player { pos: pos.into(), previous_pos: pos.into(), yaw, pitch, ..Player::at(pos) };
            }
            "falling" => self.player.velocity.y = rest.parse().ok().filter(|v: &f32| v.is_finite())?,
            "vitals" => {
                let [health, warmth, food] = numbers(rest)?[..] else { return None };
                (self.vitals.health, self.vitals.warmth, self.vitals.food) = (health, warmth, food);
            }
            "bed" => {
                let parts: Option<Vec<i32>> = rest.split(' ').map(|n| n.parse().ok()).collect();
                let [x, y, z] = parts?[..] else { return None };
                self.bed = Some(IVec3::new(x, y, z));
            }
            "waypoint" => self.waypoints.push(Waypoint::parse(rest)?),
            "died" => {
                let (x, z) = rest.split_once(' ')?;
                self.deaths.push(IVec2::new(x.parse().ok()?, z.parse().ok()?));
            }
            "altered" => {
                let (x, z) = rest.split_once(' ')?;
                self.world.courses.alter(IVec2::new(x.parse().ok()?, z.parse().ok()?), self.time);
            }
            "dead" => {
                self.vitals.health = 0.0;
                let deaths = [FROZE, BURNED, CHOKED, STARVED, FELL, CRUSHED, KILLED_BY_WOLVES, KILLED_BY_BEAR, STUNG];
                self.death = deaths.into_iter().find(|&d| d == rest);
                self.death?;
            }
            "animal" => {
                let (name, rest) = rest.split_once(' ')?;
                let [x, y, z, yaw, health, food, hibernating, asleep, age, id, mother] = numbers(rest)?[..] else {
                    return None;
                };
                let pos = Vec3::new(x, y, z);
                let mut animal = Animal::at(Kind::named(name)?, pos);
                (animal.food, animal.hibernating, animal.asleep) = (food, hibernating > 0.0, asleep > 0.0);
                animal.life = self.load_life(&saved(age, id, mother));
                (animal.pos, animal.previous_pos, animal.yaw, animal.health) = (pos.into(), pos.into(), yaw, health);
                self.animals.all.push(animal);
            }
            "roamer" => {
                let (name, rest) = rest.split_once(' ')?;
                let [x, z, food, health, hibernating, age, id, mother] = numbers(rest)?[..] else { return None };
                let life = self.load_life(&saved(age, id, mother));
                let mut animal = Animal::at(Kind::named(name)?, Vec3::new(x, 0.0, z));
                (animal.food, animal.health, animal.hibernating, animal.life) = (food, health, hibernating > 0.0, life);
                self.load_roamer(animal);
            }
            "burrow" => {
                let mut parts = rest.split(' ');
                let kind = Kind::named(parts.next()?)?;
                let way: Vec<i32> = parts.map(|n| n.parse().ok()).collect::<Option<_>>()?;
                let way = way.chunks(3).map(|p| Some(IVec3::new(p[0], *p.get(1)?, *p.get(2)?)));
                self.animals.burrows.push(Burrow::new(kind, way.collect::<Option<_>>()?));
            }
            // For the last burrow.
            "dug" => {
                let (p, name) = place(rest)?;
                let last = self.animals.burrows.len().checked_sub(1)?;
                self.animals.burrows.dug_mut(last).push((p, Block::named(&name)?));
            }
            "area" => {
                let [x, z, ..] = numbers(rest)?[..] else { return None };
                self.animals.ecology.known.insert(AreaPos::new(x as i32, z as i32));
            }
            "moss" => {}
            "lodge" => {
                let [x, y, z, out_x, out_z, pile] = numbers(rest)?[..] else { return None };
                let (middle, out) =
                    (IVec3::new(x as i32, y as i32, z as i32), IVec3::new(out_x as i32, 0, out_z as i32));
                if out.length_squared() != 1 {
                    return None;
                }
                let mut lodge = Lodge::new(middle, out);
                lodge.pile = pile;
                let lodges = &mut self.animals.ecology.lodges;
                lodges.all.push(lodge);
                lodges.dirty.insert(middle);
            }
            // Of the last lodge.
            "felled" => {
                let (x, z) = rest.split_once(' ')?;
                let tree = IVec2::new(x.parse().ok()?, z.parse().ok()?);
                self.animals.ecology.lodges.all.last_mut()?.felled.push(tree);
            }
            "nest" => {
                let [kind, x, z, y, mother, built, ref eggs @ ..] = rest.split(' ').collect::<Vec<_>>()[..] else {
                    return None;
                };
                let pos = Vec2::new(numbers(x)?[0], numbers(z)?[0]);
                let mother = mother.parse().ok()?;
                let mut nest = Nest::new(Kind::named(kind).filter(|k| k.nests().is_some())?, mother, pos.into());
                if y != "-" {
                    nest.place = Some(IVec3::new(pos.x.floor() as i32, y.parse().ok()?, pos.y.floor() as i32));
                }
                nest.built = built == "1";
                let laid = eggs.iter().map(|t| t.parse().ok().filter(|t: &f64| t.is_finite()));
                let laid = laid.collect::<Option<Vec<_>>>()?;
                nest.eggs = laid.into_iter().map(|laid| Egg::warmed(self.time - laid)).collect();
                let ecology = &mut self.animals.ecology;
                ecology.last_id = ecology.last_id.max(mother);
                ecology.nests.push(nest);
            }
            "hive" => {
                let (p, rest) = place(rest)?;
                let [x, z, honey, bees, gone, flowers] = numbers(&rest)?[..] else { return None };
                let side = IVec3::new(x as i32, 0, z as i32);
                if side.length_squared() != 1 {
                    return None;
                }
                let (bees, gone) = (bees > 0.0, gone > 0.0);
                self.hives.push(Hive { bees, gone, flowers, ..Hive::new(p, side, honey) });
            }
            "ecology" => self.animals.ecology.time = Some(rest.parse().ok().filter(|t: &f64| t.is_finite())?),
            // What was eaten is gone, and others come up.
            "eaten" => {}
            "tree" => {
                let (ground, rest) = place(rest)?;
                let [stage, age, name] = rest.splitn(3, ' ').collect::<Vec<_>>()[..] else { return None };
                let stage = [Stage::Sapling, Stage::Young, Stage::Full].get(stage.parse::<usize>().ok()?).copied()?;
                let age = age.parse().ok().filter(|a: &f64| a.is_finite())?;
                let species = Species::grown_named(name)?;
                self.world.make_chunk(ChunkPos::of_block(ground.x, ground.z));
                self.world.regrow(Growing { ground, species, stage, age, height: 0, most: 0 });
            }
            "tended" => {
                // By steps of only spring and summer.
                let [x, z, _] = rest.splitn(3, ' ').collect::<Vec<_>>()[..] else { return None };
                let pos = ChunkPos::new(x.parse().ok()?, z.parse().ok()?);
                self.world.tended.insert(pos, crate::saplings::steps(self.time));
            }
            "slot" => {
                let (slot, rest) = rest.split_once(' ')?;
                let (count, name) = rest.split_once(' ')?;
                let put = self.inventory.put(slot.parse().ok()?, Item::named(name)?, count.parse().ok()?);
                return put.then_some(());
            }
            "worn_slot" => {
                let (slot, uses) = rest.split_once(' ')?;
                return self.inventory.set_worn_in(slot.parse().ok()?, uses.parse().ok()?).then_some(());
            }
            "old" => {
                let (batch, item) = batch(rest)?;
                return self.inventory.set_old(item, batch).then_some(());
            }
            "stored" => {
                let (p, rest) = place(rest)?;
                let (room, rest) = rest.split_once(' ')?;
                let room = warmth_of(room)?;
                let (batch, item) = batch(rest)?;
                store(self.crates.entry(p).or_insert(Stored { room, ..Stored::new(item) }), item, batch)?;
            }
            "stored_worn" => {
                let (p, worn) = place(rest)?;
                store_worn(self.crates.get_mut(&p)?, &worn)?;
            }
            "smoked" => {
                let (p, smoked) = place(rest)?;
                let smoked = smoked.parse().ok().filter(|s| (0.0..=1.0).contains(s))?;
                self.crates.get_mut(&p)?.smoked = smoked;
            }
            "hung" => {
                let (p, rest) = place(rest)?;
                let [dried, covered] = numbers(&rest)?[..] else { return None };
                let stored = self.crates.get_mut(&p)?;
                stored.dried = Some(dried).filter(|d| (0.0..=1.0).contains(d))?;
                stored.hung = Some(if covered > 0.0 { Hung::UnderRoof } else { Hung::InTheOpen });
            }
            "chest_slot" => {
                let (p, rest) = place(rest)?;
                let [slot, count, name] = rest.splitn(3, ' ').collect::<Vec<_>>()[..] else { return None };
                let slot = slot.parse().ok().filter(|&i| i < CHEST_SLOTS)?;
                let (item, count) = (Item::named(name)?, count.parse().ok().filter(|&n| n > 0)?);
                return self.chests.entry(p).or_default().items.put(slot, item, count).then_some(());
            }
            "chest_worn" => {
                let (p, rest) = place(rest)?;
                let (slot, uses) = rest.split_once(' ')?;
                let items = &mut self.chests.get_mut(&p)?.items;
                return items.set_worn_in(slot.parse().ok()?, uses.parse().ok()?).then_some(());
            }
            "chest_old" => {
                let (p, rest) = place(rest)?;
                let (batch, item) = batch(&rest)?;
                return self.chests.get_mut(&p)?.items.set_old(item, batch).then_some(());
            }
            "chest_room" => {
                let (p, room) = place(rest)?;
                self.chests.get_mut(&p)?.room = Some(*numbers(&room)?.first()?);
            }
            "sled" => {
                let [x, y, z, yaw, pulled] = numbers(rest)?[..] else { return None };
                let sled = Sled::at(Vec3::new(x, y, z), yaw);
                self.sleds.push(Sled { pulled: (pulled > 0.0).then_some(Puller::Player(UNNAMED)), ..sled });
            }
            // Of the last sled.
            "sled_crate" => {
                let i: usize = rest.parse().ok()?;
                *self.sleds.last_mut()?.crates.get_mut(i)? = Some(Loaded::default());
            }
            "sled_stored" => {
                let [i, room, rest] = rest.splitn(3, ' ').collect::<Vec<_>>()[..] else { return None };
                let room = warmth_of(room)?;
                let (batch, item) = batch(rest)?;
                let loaded = self.sleds.last_mut()?.crates.get_mut(i.parse::<usize>().ok()?)?.as_mut()?;
                store(loaded.stored.get_or_insert_with(|| Stored { room, ..Stored::new(item) }), item, batch)?;
            }
            "sled_worn" => {
                let (i, worn) = rest.split_once(' ')?;
                let loaded = self.sleds.last_mut()?.crates.get_mut(i.parse::<usize>().ok()?)?.as_mut()?;
                store_worn(loaded.stored.as_mut()?, worn)?;
            }
            "boat" => {
                let [x, y, z, yaw, dragged, water] = numbers(rest)?[..] else { return None };
                let dragged = match dragged as u8 {
                    0 => None,
                    1 => Some((UNNAMED, Dragged::ByBow)),
                    _ => Some((UNNAMED, Dragged::ByStern)),
                };
                self.boats.push(Boat { dragged, water, ..Boat::at(Vec3::new(x, y, z), yaw) });
            }
            // Of the last boat.
            "boat_section" => {
                let (width, hull) = rest.split_once(' ')?;
                let width = width.parse().ok().filter(|&w| w <= WIDEST)?;
                let hull = if hull == "-" { None } else { Some(Hull::ALL.into_iter().find(|h| h.name() == hull)?) };
                self.boats.last_mut()?.sections.push(Section { width, hull, ..Section::default() });
            }
            // In its last section.
            "boat_seat" | "boat_crate" => {
                let n: usize = rest.parse().ok()?;
                let fitting = if kind == "boat_seat" { Fitting::Seat } else { Fitting::Crate(Loaded::default()) };
                *self.boats.last_mut()?.sections.last_mut()?.room.get_mut(n)? = Some(fitting);
            }
            "boat_stored" => {
                let [n, room, rest] = rest.splitn(3, ' ').collect::<Vec<_>>()[..] else { return None };
                let room = warmth_of(room)?;
                let (batch, item) = batch(rest)?;
                let boat = self.boats.last_mut()?;
                let loaded = boat.loaded_mut(boat.len().checked_sub(1)?, n.parse().ok()?)?;
                store(loaded.stored.get_or_insert_with(|| Stored { room, ..Stored::new(item) }), item, batch)?;
            }
            "boat_worn" => {
                let (n, worn) = rest.split_once(' ')?;
                let boat = self.boats.last_mut()?;
                let loaded = boat.loaded_mut(boat.len().checked_sub(1)?, n.parse().ok()?)?;
                store_worn(loaded.stored.as_mut()?, worn)?;
            }
            "boat_rower" => {
                let (s, n) = rest.split_once(' ')?;
                let seat: (usize, usize) = (s.parse().ok()?, n.parse().ok()?);
                let boat = self.boats.last_mut()?;
                if boat.sections.get(seat.0)?.room.get(seat.1)? != &Some(Fitting::Seat) {
                    return None;
                }
                boat.rowers = vec![(UNNAMED, seat)];
                self.player.seated = true;
            }
            "dropped" => {
                let [x, y, z, rot, count, name] = rest.splitn(6, ' ').collect::<Vec<_>>()[..] else { return None };
                let number = |s: &str| s.parse().ok().filter(|n: &f32| n.is_finite());
                let pos = Vec3::new(number(x)?, number(y)?, number(z)?);
                let batch = Batch { rot: number(rot)?, count: count.parse().ok().filter(|&n| n > 0)? };
                let item = Item::named(name)?;
                // Tools that there was no room for are saved as one heap.
                let (heaps, count) = if item.is_single() { (batch.count, 1) } else { (1, batch.count) };
                for i in 0..heaps {
                    let mut drop = Drop::at(item, Batch { count, ..batch }, pos);
                    drop.yaw += i as f32;
                    self.drops.push(drop);
                }
            }
            // Of the last one dropped.
            "dropped_worn" => {
                let drop = self.drops.last_mut()?;
                let durability = drop.item.durability()?;
                drop.worn = rest.parse().ok().filter(|&n| n < durability)?;
            }
            "dropped_age" => {
                self.drops.last_mut()?.age = rest.parse().ok().filter(|age: &f32| age.is_finite())?;
            }
            "dropped_points" => {
                let [x, y, z] = numbers(rest)?[..] else { return None };
                self.drops.last_mut()?.points = Some(Vec3::new(x, y, z).try_normalize()?);
            }
            "selected" => self.inventory.select(rest.parse().ok()?),
            "fire" => {
                let (p, fuel) = place(rest)?;
                self.fires.insert(p, fuel.parse().ok()?);
            }
            "torch" => {
                let (p, state) = place(rest)?;
                let [left, lit] = numbers(&state)?[..] else { return None };
                self.torches.insert(p, Placed { kind: TorchKind::Torch, left, lit: lit > 0.0 });
            }
            "heat" => {
                let (s, temperatures) = place(rest)?;
                let mut all = Vec::new();
                for run in temperatures.split(' ') {
                    let (temperature, count) = run.split_once('*')?;
                    all.extend(std::iter::repeat_n::<u32>(
                        temperature.parse().ok()?,
                        count.parse::<u16>().ok()?.into(),
                    ));
                }
                return self.heat.restore(s, all).then_some(());
            }
            "crop" => {
                let (p, state) = place(rest)?;
                let [growth, chill, indoors] = numbers(&state)?[..] else { return None };
                self.crops.insert(
                    p,
                    Crop {
                        growth: crate::Sown::Barley.grown(growth, chill),
                        indoors: indoors > 0.0,
                        sky: Some(1.0),
                        ..Crop::default()
                    },
                );
            }
            "winters" => self.winters = rest.parse().ok()?,
            "won" => self.won = true,
            // Saved by an older version.
            "geese" => {}
            // How long plants had been growing. By now, all that was cut or eaten has grown back.
            "grass" | "cut" | "bitten" => {}
            "block" => {
                let (p, name) = place(rest)?;
                self.world.set(p, Block::named(&name)?);
            }
            "caught_up" => {
                let [x, z, time] = rest.split(' ').collect::<Vec<_>>()[..] else { return None };
                let time = time.parse().ok().filter(|t: &f64| t.is_finite())?;
                self.world.snowed.insert(ChunkPos::new(x.parse().ok()?, z.parse().ok()?), time);
            }
            // How far trees were chopped, which isn't kept.
            "notch" => {}
            // Saved by an older version, which only knew its heat. The weather so far makes up for it.
            "water" => {}
            "waters" => {
                let [x, z, runs] = rest.splitn(3, ' ').collect::<Vec<_>>()[..] else { return None };
                let mut waters = Vec::new();
                for run in runs.split(' ') {
                    let (water, count) = run.split_once('*')?;
                    let water: Vec<f32> = water.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?;
                    let [top, bottom, ice] = water[..] else { return None };
                    if ![top, bottom, ice].iter().all(|n| n.is_finite()) {
                        return None;
                    }
                    waters.extend(std::iter::repeat_n(
                        Water { top, bottom, ice, warm: 0.0 },
                        count.parse::<u16>().ok()?.into(),
                    ));
                }
                if waters.len() != (SIZE * SIZE) as usize {
                    return None;
                }
                self.world.waters.insert(ChunkPos::new(x.parse().ok()?, z.parse().ok()?), waters);
            }
            "melting" => {
                let (p, ice) = place(rest)?;
                let (heat, until) = ice.split_once(' ')?;
                let heat = heat.parse().ok().filter(|h: &f32| h.is_finite())?;
                let until = until.parse().ok().filter(|t: &f64| t.is_finite())?;
                *self.world.melting.get_mut(&p)? = Melting { heat, until };
            }
            "buried" => {
                let (p, layers) = place(rest)?;
                self.world.bury(p, layers.parse().ok().filter(|n| *n <= 8)?);
            }
            "fill" => {
                let (p, fill) = place(rest)?;
                self.world.set_fill(p, Some(fill.parse().ok().filter(|n| *n <= 16)?));
            }
            "end" => *ended = true,
            _ => return None,
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_worlds_are_on_their_own_land() {
        let column = "60*stone,1*no such block\n";
        let land = format!("land 1\nchunk 0 0\n{}", column.repeat((SIZE * SIZE) as usize));
        let land = Originals::parse(&land).unwrap();
        assert_eq!(land.unknown.len(), 1);
        let save = "taiga 1\nseed 1\nplayer 0 70 0 0 0\nblock 3 61 3 planks\nblock 4 61 3 plonks\nend\n";
        let (mut sim, unclear) = Sim::load_old(save, 2, Some(&land)).unwrap();
        assert_eq!(unclear, ["block 4 61 3 plonks"]);
        sim.world.prepare(0, 0);
        assert_eq!([60, 61].map(|y| sim.world.block(3, y, 3)), [Block::Dirt, Block::Planks].map(Some));
        assert!(Sim::load_old("taiga 1\nseed 2\nend\n", 2, Some(&land)).is_err());
        assert!(Sim::load_old("taiga 1\nseed 1\n", 2, Some(&land)).is_err(), "it's incomplete");
    }
}
