//! Saving: the player, and what they changed in the world, as lines of text.

use crate::animals::{Animal, KILLED_BY_BEAR, KILLED_BY_WOLVES, Kind};
use crate::bees::{Hive, STUNG};
use crate::boats::{Boat, Dragged, Fitting, Hull, Section, WIDEST};
use crate::burrows::Burrow;
use crate::chests::CHEST_SLOTS;
use crate::chunk::SIZE;
use crate::climate::YEAR;
use crate::drops::Drop;
use crate::ecology::{Eaten, Roamer};
use crate::food::{Batch, Hung, Stored};
use crate::generate::Species;
use crate::ice::{Melting, Water};
use crate::item::Item;
use crate::lodges::Lodge;
use crate::nests::Nest;
use crate::saplings::{Growing, Stage};
use crate::sleds::Loaded;
use crate::torches::Placed;
use crate::vitals::{BURNED, CHOKED, CRUSHED, FELL, FROZE, STARVED};
use crate::waypoints::Waypoint;
use crate::young::Life;
use crate::{Block, ChunkPos, Crop, FallingTree, Land, Notch, Player, Sim, Sled, World, day};
use glam::{IVec2, IVec3, Vec2, Vec3};
use std::fmt::Write;
use std::sync::Arc;

const VERSION: &str = "taiga 1";

/// The day that a save is on, without loading it.
pub fn saved_day(save: &str) -> Option<u32> {
    let mut lines = save.lines();
    if lines.next() != Some(VERSION) {
        return None;
    }
    let time: f64 = lines.find_map(|l| l.strip_prefix("time "))?.parse().ok()?;
    Some(day(time))
}

impl Sim {
    pub fn save(&self) -> String {
        let mut out = format!("{VERSION}\nseed {}\ntime {}\n", self.world.seed(), self.time);
        let (p, v) = (&self.player, &self.vitals);
        let mut line = |args: std::fmt::Arguments| writeln!(out, "{args}").expect("strings don't fail");
        line(format_args!("player {} {} {} {} {}", p.pos.x, p.pos.y, p.pos.z, p.yaw, p.pitch));
        // So that loading doesn't break a fall.
        if p.velocity.y < 0.0 {
            line(format_args!("falling {}", p.velocity.y));
        }
        if let Some(p) = self.bed {
            line(format_args!("bed {} {} {}", p.x, p.y, p.z));
        }
        for waypoint in &self.waypoints {
            line(format_args!("waypoint {waypoint}"));
        }
        for p in &self.deaths {
            line(format_args!("died {} {}", p.x, p.y));
        }
        line(format_args!("vitals {} {} {}", v.health, v.warmth, v.food));
        if let Some(death) = self.death {
            line(format_args!("dead {death}"));
        }
        for (i, slot) in self.inventory.slots().iter().enumerate() {
            if let Some((item, count)) = slot {
                line(format_args!("slot {i} {count} {}", item.name()));
            }
        }
        for (i, uses) in self.inventory.worn().iter().enumerate().filter(|(_, uses)| **uses > 0) {
            line(format_args!("worn_slot {i} {uses}"));
        }
        // What's on a fishing line too.
        let on_line = self.line.as_ref().and_then(|line| line.on.as_ref());
        for (item, b) in self.inventory.spilled().iter().chain(on_line) {
            line(format_args!("dropped {} {} {} {} {} {}", p.pos.x, p.pos.y, p.pos.z, b.rot, b.count, item.name()));
        }
        for (item, b) in self.inventory.old_food() {
            line(format_args!("old {} {} {}", b.rot, b.count, item.name()));
        }
        line(format_args!("selected {}", self.inventory.selected()));
        for (p, fuel) in &self.fires {
            line(format_args!("fire {} {} {} {fuel}", p.x, p.y, p.z));
        }
        for (p, t) in &self.torches {
            line(format_args!("torch {} {} {} {} {}", p.x, p.y, p.z, t.left, u8::from(t.lit)));
        }
        for (p, c) in &self.crops {
            let indoors = u8::from(c.indoors);
            line(format_args!("crop {} {} {} {} {} {indoors}", p.x, p.y, p.z, c.growth, c.chill));
        }
        for (p, s) in &self.crates {
            let (name, room) = (s.item.name(), s.room.map_or("-".into(), |t| t.to_string()));
            for b in s.pile.batches() {
                line(format_args!("stored {} {} {} {room} {} {} {name}", p.x, p.y, p.z, b.rot, b.count));
            }
            for worn in &s.worn {
                line(format_args!("stored_worn {} {} {} {worn}", p.x, p.y, p.z));
            }
            if s.smoked > 0.0 {
                line(format_args!("smoked {} {} {} {}", p.x, p.y, p.z, s.smoked));
            }
            if let Some(hung) = s.hung {
                let covered = u8::from(hung == Hung::UnderRoof);
                line(format_args!("hung {} {} {} {} {covered}", p.x, p.y, p.z, s.dried));
            }
        }
        for (p, chest) in &self.chests {
            let (at, items) = (format!("{} {} {}", p.x, p.y, p.z), &chest.items);
            for (i, (item, count)) in items.slots().iter().enumerate().filter_map(|(i, s)| Some((i, (*s)?))) {
                line(format_args!("chest_slot {at} {i} {count} {}", item.name()));
            }
            for (i, uses) in items.worn().iter().enumerate().filter(|(_, uses)| **uses > 0) {
                line(format_args!("chest_worn {at} {i} {uses}"));
            }
            for (item, b) in items.old_food() {
                line(format_args!("chest_old {at} {} {} {}", b.rot, b.count, item.name()));
            }
            if let Some(room) = chest.room {
                line(format_args!("chest_room {at} {room}"));
            }
        }
        for s in &self.sleds {
            let p = s.pos;
            line(format_args!("sled {} {} {} {} {}", p.x, p.y, p.z, s.yaw, u8::from(s.pulled)));
            for (i, loaded) in s.crates.iter().enumerate() {
                let Some(loaded) = loaded else { continue };
                line(format_args!("sled_crate {i}"));
                let Some(stored) = &loaded.stored else { continue };
                let room = stored.room.map_or("-".into(), |t| t.to_string());
                for b in stored.pile.batches() {
                    line(format_args!("sled_stored {i} {room} {} {} {}", b.rot, b.count, stored.item.name()));
                }
                for worn in &stored.worn {
                    line(format_args!("sled_worn {i} {worn}"));
                }
            }
        }
        for b in &self.boats {
            let (p, dragged) = (b.pos, b.dragged.map_or(0, |d| if d == Dragged::ByBow { 1 } else { 2 }));
            line(format_args!("boat {} {} {} {} {dragged} {}", p.x, p.y, p.z, b.yaw, b.water));
            for s in &b.sections {
                line(format_args!("boat_section {} {}", s.width, s.hull.map_or("-", Hull::name)));
                for (n, fitting) in s.room.iter().enumerate() {
                    let loaded = match fitting {
                        None => continue,
                        Some(Fitting::Seat) => {
                            line(format_args!("boat_seat {n}"));
                            continue;
                        }
                        Some(Fitting::Crate(loaded)) => loaded,
                    };
                    line(format_args!("boat_crate {n}"));
                    let Some(stored) = &loaded.stored else { continue };
                    let room = stored.room.map_or("-".into(), |t| t.to_string());
                    for b in stored.pile.batches() {
                        line(format_args!("boat_stored {n} {room} {} {} {}", b.rot, b.count, stored.item.name()));
                    }
                    for worn in &stored.worn {
                        line(format_args!("boat_worn {n} {worn}"));
                    }
                }
            }
            if let Some((s, n)) = b.rower {
                line(format_args!("boat_rower {s} {n}"));
            }
        }
        for d in &self.drops {
            let (p, b, name) = (d.pos, d.batch, d.item.name());
            line(format_args!("dropped {} {} {} {} {} {name}", p.x, p.y, p.z, b.rot, b.count));
            if d.age > 0.0 {
                line(format_args!("dropped_age {}", d.age));
            }
            if d.worn > 0 {
                line(format_args!("dropped_worn {}", d.worn));
            }
            if let Some(way) = d.points.filter(|_| !d.flying) {
                line(format_args!("dropped_points {} {} {}", way.x, way.y, way.z));
            }
        }
        // What trees that are falling will give.
        for (item, p) in self.falling_trees.iter().flat_map(FallingTree::items) {
            line(format_args!("dropped {} {} {} 0 1 {}", p.x, p.y, p.z, item.name()));
        }
        // And blocks that are.
        for (f, (item, b)) in self.falling_blocks.iter().flat_map(|f| f.gives.iter().map(move |g| (f, g))) {
            // Leaves may give no sticks.
            if b.count == 0 {
                continue;
            }
            let p = f.middle();
            line(format_args!("dropped {} {} {} {} {} {}", p.x, p.y, p.z, b.rot, b.count, item.name()));
        }
        for (s, temperatures) in self.heat.saved() {
            line(format_args!("heat {} {} {} {temperatures}", s.x, s.y, s.z));
        }
        line(format_args!("winters {}", self.winters));
        if self.won {
            line(format_args!("won"));
        }
        for a in &self.animals.all {
            let (p, name) = (a.pos, a.kind.name());
            let (hibernating, asleep) = (u8::from(a.hibernating), u8::from(a.asleep));
            let (yaw, health, food) = (a.yaw, a.health, a.food);
            let Life { age, id, mother } = a.life;
            line(format_args!(
                "animal {name} {} {} {} {yaw} {health} {food} {hibernating} {asleep} {age} {id} {mother}",
                p.x, p.y, p.z
            ));
        }
        let ecology = &self.animals.ecology;
        for r in &ecology.roamers {
            let (name, hibernating) = (r.kind.name(), u8::from(r.hibernating));
            let (Vec2 { x, y: z }, food, health) = (r.pos, r.food, r.health);
            let Life { age, id, mother } = r.life;
            line(format_args!("roamer {name} {x} {z} {food} {health} {hibernating} {age} {id} {mother}"));
        }
        // Those on their way are there.
        for flock in &self.animals.flocks {
            for (at, g) in flock.lands().into_iter().flat_map(|at| flock.geese.iter().map(move |g| (at, g))) {
                let (name, Life { age, id, mother }) = (g.kind.name(), g.life);
                let (x, z, food, health) = (at.x, at.y, g.food, g.health);
                line(format_args!("roamer {name} {x} {z} {food} {health} 0 {age} {id} {mother}"));
            }
        }
        for b in &self.animals.burrows {
            let way: String = b.way.iter().map(|p| format!(" {} {} {}", p.x, p.y, p.z)).collect();
            line(format_args!("burrow {}{way}", b.kind.name()));
            for (p, was) in &b.dug {
                line(format_args!("dug {} {} {} {}", p.x, p.y, p.z, was.name()));
            }
        }
        for ((x, z), area) in &ecology.areas {
            let tidbits = area.tidbits.eaten;
            let [greens, berries, moss] = area.plants;
            line(format_args!(
                "area {x} {z} {} {} {} {} {} {} {tidbits}",
                greens.eaten, area.trees.eaten, area.snow, area.water.eaten, area.shore, berries.eaten
            ));
            line(format_args!("moss {x} {z} {}", moss.eaten));
        }
        for l in &ecology.lodges.all {
            let (p, out) = (l.middle, l.out);
            line(format_args!("lodge {} {} {} {} {} {}", p.x, p.y, p.z, out.x, out.z, l.pile));
            for tree in &l.felled {
                line(format_args!("felled {} {}", tree.x, tree.y));
            }
        }
        for n in &ecology.nests {
            let (kind, built) = (n.kind.name(), u8::from(n.built));
            let y = n.place.map_or("-".to_string(), |p| p.y.to_string());
            let eggs: String = n.eggs.iter().map(|laid| format!(" {laid}")).collect();
            line(format_args!("nest {kind} {} {} {y} {} {built}{eggs}", n.pos.x, n.pos.y, n.mother));
        }
        for h in &self.hives {
            let (p, side, bees, gone) = (h.place, h.side, u8::from(h.bees), u8::from(h.gone));
            line(format_args!(
                "hive {} {} {} {} {} {} {bees} {gone} {}",
                p.x, p.y, p.z, side.x, side.z, h.honey, h.flowers
            ));
        }
        if let Some(time) = ecology.time {
            line(format_args!("ecology {time}"));
        }
        for (p, (is_tree, age)) in &self.world.forage.bitten {
            line(format_args!("bitten {} {} {} {} {age}", p.x, p.y, p.z, u8::from(*is_tree)));
        }
        for (_, taken) in self.world.forage.taken.iter().filter(|(pos, _)| self.world.changes.contains_key(pos)) {
            for p in taken {
                line(format_args!("eaten {} {} {} -", p.x, p.y, p.z));
            }
        }
        for g in self.world.growing() {
            let (p, stage, name) = (g.ground, g.stage as u8, g.species.grown_name());
            line(format_args!("tree {} {} {} {stage} {} {name}", p.x, p.y, p.z, g.age));
        }
        for (pos, step) in &self.world.tended {
            if self.world.changes.contains_key(pos) || self.world.growing.contains_key(pos) {
                line(format_args!("tended {} {} {step}", pos.x, pos.z));
            }
        }
        line(format_args!("grass {}", self.world.grass_age));
        for (i, age) in self.world.warm_age.iter().enumerate().filter(|(_, age)| **age > 0.0) {
            line(format_args!("warm {i} {age}"));
        }
        let changed = |p: &IVec3| self.world.changes.contains_key(&ChunkPos::of_block(p.x, p.z));
        for (p, age) in self.world.cut_grass.iter().filter(|(p, _)| changed(p)) {
            line(format_args!("cut {} {} {} {age}", p.x, p.y, p.z));
        }
        for (p, block) in self.world.changes() {
            line(format_args!("block {} {} {} {}", p.x, p.y, p.z, block.name()));
        }
        for (p, n) in &self.world.notches {
            line(format_args!("notch {} {} {} {} {} {}", p.x, p.y, p.z, n.side.x, n.side.z, n.progress));
        }
        for pos in self.world.changes.keys() {
            // Where it never was, a year makes up for it.
            let time = self.world.snowed(*pos).unwrap_or(self.time - YEAR);
            line(format_args!("caught_up {} {} {time}", pos.x, pos.z));
        }
        for (pos, waters) in self.world.waters.iter().filter(|(pos, _)| self.world.changes.contains_key(pos)) {
            let runs = waters.chunk_by(|a, b| a == b);
            let runs = runs.map(|run| format!("{},{},{}*{}", run[0].top, run[0].bottom, run[0].ice, run.len()));
            line(format_args!("waters {} {} {}", pos.x, pos.z, runs.collect::<Vec<_>>().join(" ")));
        }
        for (p, ice) in &self.world.melting {
            line(format_args!("melting {} {} {} {} {}", p.x, p.y, p.z, ice.heat, ice.until));
        }
        // After the blocks that it's around.
        for pos in self.world.changes.keys() {
            for (p, layers) in self.world.buried.get(pos).into_iter().flatten() {
                line(format_args!("buried {} {} {} {layers}", p.x, p.y, p.z));
            }
        }
        for pos in self.world.changes.keys() {
            for (p, fill) in self.world.fills.get(pos).into_iter().flatten() {
                line(format_args!("fill {} {} {} {fill}", p.x, p.y, p.z));
            }
        }
        for p in &self.world.courses.altered {
            line(format_args!("altered {} {}", p.x, p.y));
        }
        // So that a file that was cut short is noticed.
        line(format_args!("end"));
        out
    }

    pub fn load(save: &str, load_radius: i32) -> Result<Self, String> {
        Self::load_on(save, load_radius, None)
    }

    /// The same, with the world's land. Without it, the land is generated anew.
    pub fn load_on(save: &str, load_radius: i32, land: Option<Arc<Land>>) -> Result<Self, String> {
        let (sim, unclear) = Self::load_old(save, load_radius, land)?;
        match unclear.first() {
            Some(line) => Err(format!("can't make sense of \"{line}\"")),
            None => Ok(sim),
        }
    }

    /// The same for a save of an older version of the game. Also returns what's in it that doesn't
    /// make sense to this one, and is left out.
    pub fn load_old(save: &str, load_radius: i32, land: Option<Arc<Land>>) -> Result<(Self, Vec<String>), String> {
        let mut lines = save.lines();
        if lines.next() != Some(VERSION) {
            return Err("not a save of this version".into());
        }
        let seed = lines.next().and_then(|l| l.strip_prefix("seed ")?.parse().ok()).ok_or("no seed")?;
        if land.as_ref().is_some_and(|l| l.seed != seed) {
            return Err("the land has another seed".into());
        }
        let land = land.unwrap_or_else(|| Arc::new(Land::new(seed)));
        let mut sim = Self::empty(World::on_land(land, load_radius), Player::at(Vec3::ZERO));
        let mut ended = false;
        let mut unclear = Vec::new();
        for line in lines {
            if sim.load_line(line, &mut ended).is_none() {
                unclear.push(line.to_string());
            }
        }
        if !ended {
            return Err("it's incomplete".into());
        }
        sim.world.time = sim.time;
        sim.turn_to_player();
        sim.clear_cursor();
        sim.keep_crops_loaded();
        // First what's been generated. The rest takes longer.
        let land = sim.world.land.clone();
        let later = sim.world.unsurveyed.extract_if(|pos| !land.has(*pos)).collect::<Vec<_>>();
        sim.world.survey(usize::MAX);
        sim.world.unsurveyed.extend(later);
        sim.animals.ecology.lodges.all.iter_mut().for_each(|l| l.look_around(&land));
        sim.show_lodges(false);
        sim.world.forage.shares = sim.animals.ecology.eaten();
        let p = sim.player.pos;
        sim.world.prepare(p.x.floor() as i32, p.z.floor() as i32);
        Ok((sim, unclear))
    }

    /// How old an animal is, and whose young.
    fn load_life(&mut self, [age, id, mother]: [f32; 3]) -> Life {
        let life = Life { age, id: id as u32, mother: mother as u32 };
        let last = &mut self.animals.ecology.last_id;
        *last = life.id.max(life.mother).max(*last);
        life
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
        match kind {
            "time" => self.time = rest.parse().ok()?,
            "player" => {
                let [x, y, z, yaw, pitch] = numbers(rest)?[..] else { return None };
                let pos = Vec3::new(x, y, z);
                self.player = Player { pos, previous_pos: pos, yaw, pitch, ..Player::at(pos) };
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
                animal.life = self.load_life([age, id, mother]);
                (animal.pos, animal.previous_pos, animal.yaw, animal.health) = (pos, pos, yaw, health);
                self.animals.all.push(animal);
            }
            "roamer" => {
                let (name, rest) = rest.split_once(' ')?;
                let [x, z, food, health, hibernating, age, id, mother] = numbers(rest)?[..] else { return None };
                let (kind, pos, hibernating) = (Kind::named(name)?, Vec2::new(x, z), hibernating > 0.0);
                let life = self.load_life([age, id, mother]);
                let roamer = Roamer { kind, pos, food, health, hibernating, life, near: None };
                self.animals.ecology.roamers.push(roamer);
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
                self.animals.burrows.last_mut()?.dug.push((p, Block::named(&name)?));
            }
            "area" => {
                let [x, z, greens, trees, snow, water, _, berries, tidbits] = numbers(rest)?[..] else { return None };
                let eaten = Eaten { greens, berries, trees, water, tidbits };
                self.animals.ecology.add_area((x as i32, z as i32), snow, eaten);
            }
            "moss" => {
                let [x, z, eaten] = numbers(rest)?[..] else { return None };
                self.animals.ecology.add_moss((x as i32, z as i32), eaten);
            }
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
                lodges.known = true;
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
                let mut nest = Nest::new(Kind::named(kind).filter(|k| k.nests().is_some())?, mother, pos);
                if y != "-" {
                    nest.place = Some(IVec3::new(pos.x.floor() as i32, y.parse().ok()?, pos.y.floor() as i32));
                }
                nest.built = built == "1";
                let laid = eggs.iter().map(|t| t.parse().ok().filter(|t: &f64| t.is_finite()));
                nest.eggs = laid.collect::<Option<_>>()?;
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
            "bitten" => {
                let (p, rest) = place(rest)?;
                let (is_tree, age) = rest.split_once(' ')?;
                let age = age.parse().ok().filter(|a: &f64| a.is_finite())?;
                self.world.forage.bitten.insert(p, (is_tree == "1", age));
            }
            "eaten" => {
                let (p, _) = place(rest)?;
                self.world.forage.taken.entry(ChunkPos::of_block(p.x, p.z)).or_default().insert(p);
            }
            "tree" => {
                let (ground, rest) = place(rest)?;
                let [stage, age, name] = rest.splitn(3, ' ').collect::<Vec<_>>()[..] else { return None };
                let stage = [Stage::Sapling, Stage::Young, Stage::Full].get(stage.parse::<usize>().ok()?).copied()?;
                let age = age.parse().ok().filter(|a: &f64| a.is_finite())?;
                let species = Species::grown_named(name)?;
                self.world.add_growing(Growing { ground, species, stage, age });
            }
            "tended" => {
                let [x, z, step] = rest.splitn(3, ' ').collect::<Vec<_>>()[..] else { return None };
                let pos = ChunkPos::new(x.parse().ok()?, z.parse().ok()?);
                self.world.tended.insert(pos, step.parse().ok()?);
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
                let room = if room == "-" { None } else { Some(numbers(room)?[0]) };
                let (batch, item) = batch(rest)?;
                let stored = self.crates.entry(p).or_insert(Stored { room, ..Stored::new(item) });
                if stored.item != item {
                    return None;
                }
                stored.pile.add(batch);
            }
            "stored_worn" => {
                let (p, worn) = place(rest)?;
                let stored = self.crates.get_mut(&p)?;
                let durability = stored.item.durability()?;
                stored.worn.push(worn.parse().ok().filter(|&n| n < durability)?);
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
                self.sleds.push(Sled { pulled: pulled > 0.0, ..sled });
            }
            // Of the last sled.
            "sled_crate" => {
                let i: usize = rest.parse().ok()?;
                *self.sleds.last_mut()?.crates.get_mut(i)? = Some(Loaded::default());
            }
            "sled_stored" => {
                let [i, room, rest] = rest.splitn(3, ' ').collect::<Vec<_>>()[..] else { return None };
                let room = if room == "-" { None } else { Some(numbers(room)?[0]) };
                let (batch, item) = batch(rest)?;
                let loaded = self.sleds.last_mut()?.crates.get_mut(i.parse::<usize>().ok()?)?.as_mut()?;
                let stored = loaded.stored.get_or_insert_with(|| Stored { room, ..Stored::new(item) });
                if stored.item != item {
                    return None;
                }
                stored.pile.add(batch);
            }
            "sled_worn" => {
                let (i, worn) = rest.split_once(' ')?;
                let loaded = self.sleds.last_mut()?.crates.get_mut(i.parse::<usize>().ok()?)?.as_mut()?;
                let stored = loaded.stored.as_mut()?;
                let durability = stored.item.durability()?;
                stored.worn.push(worn.parse().ok().filter(|&n| n < durability)?);
            }
            "boat" => {
                let [x, y, z, yaw, dragged, water] = numbers(rest)?[..] else { return None };
                let dragged = match dragged as u8 {
                    0 => None,
                    1 => Some(Dragged::ByBow),
                    _ => Some(Dragged::ByStern),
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
                let room = if room == "-" { None } else { Some(numbers(room)?[0]) };
                let (batch, item) = batch(rest)?;
                let boat = self.boats.last_mut()?;
                let loaded = boat.loaded_mut(boat.len().checked_sub(1)?, n.parse().ok()?)?;
                let stored = loaded.stored.get_or_insert_with(|| Stored { room, ..Stored::new(item) });
                if stored.item != item {
                    return None;
                }
                stored.pile.add(batch);
            }
            "boat_worn" => {
                let (n, worn) = rest.split_once(' ')?;
                let boat = self.boats.last_mut()?;
                let loaded = boat.loaded_mut(boat.len().checked_sub(1)?, n.parse().ok()?)?;
                let stored = loaded.stored.as_mut()?;
                let durability = stored.item.durability()?;
                stored.worn.push(worn.parse().ok().filter(|&n| n < durability)?);
            }
            "boat_rower" => {
                let (s, n) = rest.split_once(' ')?;
                let seat: (usize, usize) = (s.parse().ok()?, n.parse().ok()?);
                let boat = self.boats.last_mut()?;
                if boat.sections.get(seat.0)?.room.get(seat.1)? != &Some(Fitting::Seat) {
                    return None;
                }
                boat.rower = Some(seat);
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
                self.torches.insert(p, Placed { left, lit: lit > 0.0 });
            }
            "heat" => {
                let (s, temperatures) = place(rest)?;
                return self.heat.restore(s, &temperatures).then_some(());
            }
            "crop" => {
                let (p, state) = place(rest)?;
                let [growth, chill, indoors] = numbers(&state)?[..] else { return None };
                self.crops.insert(p, Crop { growth, chill, indoors: indoors > 0.0 });
            }
            "winters" => self.winters = rest.parse().ok()?,
            "won" => self.won = true,
            // Saved by the last version.
            "geese" => {}
            "grass" => self.world.grass_age = rest.parse().ok().filter(|a: &f64| a.is_finite())?,
            "warm" => {
                let (i, age) = rest.split_once(' ')?;
                let age = age.parse().ok().filter(|a: &f64| a.is_finite())?;
                *self.world.warm_age.get_mut(i.parse::<usize>().ok()?)? = age;
            }
            "cut" => {
                let (p, age) = place(rest)?;
                self.world.cut_grass.insert(p, age.parse().ok()?);
            }
            "block" => {
                let (p, name) = place(rest)?;
                self.world.set(p, Block::named(&name)?);
            }
            "caught_up" => {
                let [x, z, time] = rest.split(' ').collect::<Vec<_>>()[..] else { return None };
                let time = time.parse().ok().filter(|t: &f64| t.is_finite())?;
                self.world.snowed.insert(ChunkPos::new(x.parse().ok()?, z.parse().ok()?), time);
            }
            "notch" => {
                let (p, notch) = place(rest)?;
                let [x, z, progress] = numbers(&notch)?[..] else { return None };
                let side = IVec3::new(x as i32, 0, z as i32);
                if side.length_squared() != 1 {
                    return None;
                }
                self.world.notches.insert(p, Notch { side, progress });
            }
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
                    waters.extend(std::iter::repeat_n(Water { top, bottom, ice }, count.parse::<u16>().ok()?.into()));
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
