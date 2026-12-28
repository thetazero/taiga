//! A bot that keeps a farm for a year, to see what of farming works: `farm_year SEED OUT [FIRST_DAY DAYS [walls] [shovel]]`, where days are
//! counted from 0, and 0 is the first of late summer. It builds the farm right away, but tills, sows, harvests, feeds,
//! stokes, milks and takes eggs as a player does, by looking at things and clicking, at 7:30 and at 17:30. It never
//! starves or freezes.
//!
//! OUT gets `hours.csv`, `events.txt`, `sown.csv` and a save of each day at noon.

use glam::{IVec3, Vec3};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use taiga_sim::animals::Kind;
use taiga_sim::climate::DAYS_IN_YEAR;
use taiga_sim::food::{Batch, Stored};
use taiga_sim::overview::Progress;
use taiga_sim::worlds::Saver;
use taiga_sim::{Animal, Block, DAY, Input, Item, Player, Sim, Sown, Vessel, Vitals, worlds};

const RADIUS: i32 = 8;
/// What's harvested.
const CROPS: [Item; 8] = [
    Item::Grain,
    Item::Fiber,
    Item::Turnip,
    Item::TurnipSeeds,
    Item::Cabbage,
    Item::CabbageSeeds,
    Item::Flax,
    Item::FlaxSeeds,
];
const LOG: Item = Item::Block(Block::SpruceLog);
const POT: Item = Item::Block(Block::Pot);
/// Greenhouses: what they're called, where, and whether their walls are glass, and they have a fire.
const HOUSES: [(&str, i32, bool, bool); 4] = [
    ("glass", -20, true, false),
    ("wood", -10, false, false),
    ("glass+fire", 0, true, true),
    ("wood+fire", 10, false, true),
];
const HOUSE_Z: i32 = 4;
/// Crates with fodder. A deer eats about 100 fiber a day, so two need several.
const DEER_CRATES: [[i32; 3]; 5] = [[32, 0, -18], [32, 0, -17], [32, 0, -16], [32, 0, -15], [32, 0, -14]];
const GOOSE_CRATES: [[i32; 3]; 2] = [[32, 0, 11], [31, 0, 11]];

fn v(x: i32, y: i32, z: i32) -> IVec3 {
    IVec3::new(x, y, z)
}

fn seed_of(sown: Sown) -> Item {
    match sown {
        Sown::Barley => Item::Grain,
        Sown::Turnip => Item::TurnipSeeds,
        Sown::Cabbage => Item::CabbageSeeds,
        Sown::Flax => Item::FlaxSeeds,
    }
}

/// Something that was sown.
struct Plot {
    group: String,
    sown: Sown,
    at: f64,
    last: Block,
}

struct Farm {
    sim: Sim,
    o: IVec3,
    out: PathBuf,
    events: File,
    hours: File,
    sown: File,
    plots: HashMap<IVec3, Plot>,
    /// All the places to sow, in which group and what.
    fields: BTreeMap<String, Vec<(IVec3, Sown)>>,
    known: BTreeMap<u32, (Kind, String)>,
    harvests: BTreeMap<(String, &'static str), u32>,
    logs: u32,
    fodder: BTreeMap<&'static str, u32>,
    /// Whether fields and pens have walls two blocks high, and not a fence.
    walled: bool,
    /// Whether snow is taken off fields before sowing.
    shovels: bool,
}

impl Farm {
    fn when(&self) -> String {
        let t = self.sim.time / DAY;
        format!("day {:2} {:05.2}h", t.floor() as i32 + 1, t.fract() * 24.0)
    }

    fn tell(&mut self, what: &str) {
        let line = format!("{}: {what}", self.when());
        println!("{line}");
        writeln!(self.events, "{line}").unwrap();
    }

    fn set(&mut self, p: IVec3, b: Block) {
        let p = self.o + p;
        self.sim.world.set(p, b);
    }

    fn fill(&mut self, a: IVec3, b: IVec3, block: Block) {
        for x in a.x..=b.x {
            for y in a.y..=b.y {
                for z in a.z..=b.z {
                    self.set(v(x, y, z), block);
                }
            }
        }
    }

    fn walls(&mut self, a: IVec3, b: IVec3, block: Block) {
        for x in a.x..=b.x {
            for z in a.z..=b.z {
                if x == a.x || x == b.x || z == a.z || z == b.z {
                    self.fill(v(x, a.y, z), v(x, b.y, z), block);
                }
            }
        }
    }

    fn at(&self, p: IVec3) -> Block {
        self.sim.world.at(self.o + p).unwrap_or(Block::Air)
    }

    fn home(&mut self) {
        let at = self.o.as_vec3() + Vec3::new(-14.5, 0.01, 18.5);
        self.sim.player = Player::at(at);
    }

    /// Stand near a block and look at some point of it. Returns whether nothing is in the way.
    fn look(&mut self, p: IVec3, point: Vec3) -> bool {
        let q = self.o + p;
        for d in [v(0, 0, 1), v(0, 0, -1), v(1, 0, 0), v(-1, 0, 0), v(1, 0, 1), v(-1, 0, 1), v(1, 0, -1), v(-1, 0, -1)]
        {
            for up in [0, 1, 2] {
                let stand = q + d + v(0, up, 0);
                let at = |y| self.sim.world.at(stand + v(0, y, 0)).unwrap_or(Block::Stone);
                let free = |b: Block| b == Block::Air || b.is_crop();
                if !free(at(0)) || !free(at(1)) {
                    continue;
                }
                self.sim.player = Player::at(stand.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
                self.sim.player.look_at(q.as_vec3() + point);
                if self.sim.looked_at(4.0) == Some(q) {
                    return true;
                }
            }
        }
        false
    }

    fn tick(&mut self, input: &Input) {
        self.sim.vitals = Vitals::default();
        self.sim.tick(input);
        if self.sim.won {
            self.sim.carry_on();
        }
        if self.sim.death.is_some() {
            let by = self.sim.death;
            self.tell(&format!("the player died: {by:?}"));
            self.sim.respawn();
            self.sim.player = Player::at(self.o.as_vec3() + Vec3::new(-14.5, 0.01, 18.5));
        }
        // Also during chores, which take a while.
        let ticks = (self.sim.time * 60.0).round() as u64;
        if ticks.is_multiple_of(60) {
            self.watch();
        }
        if ticks.is_multiple_of(2400) {
            self.hourly();
        }
    }

    fn click(&mut self) {
        self.tick(&Input { use_held: true, ..Default::default() });
        self.tick(&Input::default());
    }

    /// Have at least that many of an item, and hold it.
    fn hold(&mut self, item: Item, count: u32) -> bool {
        let has = self.sim.inventory.count(item);
        if has < count {
            self.sim.inventory.add(item, count - has);
        }
        self.sim.inventory.take_in_hand(item)
    }

    /// Till if it has to be, and sow. Returns what kept it from that.
    fn sow(&mut self, group: &str, p: IVec3, sown: Sown) -> Result<(), String> {
        if self.at(p).is_crop() {
            return Err("there's a crop".into());
        }
        // What was here before may have just been eaten.
        self.watch();
        self.weed(p);
        let there = self.at(p);
        let ground = p - IVec3::Y;
        if !matches!(self.at(ground), Block::Soil | Block::DarkSoil) {
            // A hoe takes the grass along.
            let is_grassy = there.name().contains("grass");
            let sees = if is_grassy {
                self.look(p, Vec3::new(0.5, 0.1, 0.5))
            } else {
                self.look(ground, Vec3::new(0.5, 0.98, 0.5))
            };
            if !sees {
                return Err(format!("can't see the ground, there's {}", there.name()));
            }
            self.hold(Item::Hoe, 1);
            self.click();
            if !matches!(self.at(ground), Block::Soil | Block::DarkSoil) {
                return Err(format!("can't till {} under {}", self.at(ground).name(), self.at(p).name()));
            }
        }
        if !self.look(ground, Vec3::new(0.5, 0.9, 0.5)) {
            return Err(format!("can't see the soil, there's {}", there.name()));
        }
        let seed = seed_of(sown);
        self.hold(seed, 1);
        self.click();
        let now = self.at(p);
        if !now.is_crop() {
            return Err(format!("sowing did nothing, there's {} on {}", now.name(), self.at(ground).name()));
        }
        let at = self.sim.time;
        self.plots.insert(self.o + p, Plot { group: group.into(), sown, at, last: now });
        Ok(())
    }

    /// Pull out what came up by itself, but not grass, which a hoe takes along.
    fn weed(&mut self, p: IVec3) {
        while self.shovels && self.at(p).lying_snow().is_some() {
            (0..4).rev().for_each(|y| self.set(p + IVec3::Y * y, Block::Air));
        }
        let there = self.at(p);
        let is_weed = there != Block::Air && !there.is_crop() && !there.is_water() && !there.name().contains("grass");
        if is_weed && there.lying_snow().is_none() && self.look(p, Vec3::new(0.5, 0.2, 0.5)) {
            for _ in 0..90 {
                if self.at(p) != there {
                    break;
                }
                self.tick(&Input { dig: true, ..Default::default() });
            }
        }
    }

    fn soil(&self, p: IVec3) -> f32 {
        self.sim.heat.temperature(&self.sim.world, &self.sim.weather(), self.o + p)
    }

    /// Harvest what's ripe, or dig out what's frozen.
    fn clear(&mut self, p: IVec3) {
        let block = self.at(p);
        let is_frozen = block.is_crop() && self.sim.crops.get(&(self.o + p)).is_some_and(is_dead);
        if !block.is_ripe_crop() && !is_frozen {
            return;
        }
        if !self.look(p, Vec3::new(0.5, 0.2, 0.5)) {
            self.tell(&format!("can't get at {} at {p}", block.name()));
            return;
        }
        // What the bot digs up isn't eaten.
        let plot = self.plots.remove(&(self.o + p));
        let before: Vec<_> = CROPS.into_iter().map(|i| (i, self.sim.inventory.count(i))).collect();
        self.click();
        for _ in 0..90 {
            if !self.at(p).is_crop() {
                break;
            }
            self.tick(&Input { dig: true, ..Default::default() });
        }
        (0..20).for_each(|_| self.tick(&Input::default()));
        if let Some(plot) = plot {
            let how = if is_frozen { "frozen, dug out" } else { "harvested" };
            self.note(&plot, how);
            if !is_frozen {
                for (item, n) in before {
                    let more = self.sim.inventory.count(item).saturating_sub(n);
                    if more > 0 {
                        *self.harvests.entry((plot.group.clone(), item.name())).or_default() += more;
                    }
                }
            }
        }
    }

    fn note(&mut self, plot: &Plot, how: &str) {
        let now = self.sim.time / DAY;
        writeln!(self.sown, "{},{:?},{:.3},{:.3},{how}", plot.group, plot.sown, plot.at / DAY, now).unwrap();
    }

    /// What became of each plot since the last look.
    fn watch(&mut self) {
        let mut gone = Vec::new();
        let mut froze = BTreeMap::<String, u32>::new();
        for (p, plot) in &mut self.plots {
            let Some(now) = self.sim.world.at(*p) else { continue };
            if now == plot.last {
                continue;
            }
            if !now.is_crop() {
                gone.push((*p, now, plot.last));
            } else if self.sim.crops.get(p).is_some_and(is_dead) {
                let age = self.sim.time - plot.at;
                *froze
                    .entry(format!("{} {:?} sown {:.1}h ago", plot.group, plot.sown, age / DAY * 24.0))
                    .or_default() += 1;
            }
            plot.last = now;
        }
        for (what, n) in froze {
            self.tell(&format!("FROZE {n} x {what}"));
        }
        for (p, now, was) in gone {
            let plot = self.plots.remove(&p).unwrap();
            let near = self.sim.animals.all.iter().filter(|a| a.pos.distance(p.as_vec3() + 0.5) < 3.5);
            let near: Vec<_> =
                near.map(|a| format!("{}{}", if a.life.tame { "tame " } else { "" }, a.kind.name())).collect();
            self.tell(&format!("GONE {} {:?} {} -> {} near {near:?}", plot.group, plot.sown, was.name(), now.name()));
            self.note(&plot, &format!("gone near {}", near.join("+")));
        }
        // Tame animals.
        let mut now = BTreeMap::new();
        for a in self.sim.animals.all.iter().filter(|a| a.life.tame && !a.is_dead()) {
            let d = a.pos.near(self.o.as_vec3()) - self.o.as_vec3();
            let young = if a.is_young() { "young " } else { "" };
            now.insert(
                a.tag(),
                (
                    a.kind,
                    format!("{young}food {:.2} health {:.1} at {:.0},{:.0},{:.0}", a.food, a.health, d.x, d.y, d.z),
                ),
            );
        }
        let news: Vec<_> = now
            .iter()
            .filter(|(t, _)| !self.known.contains_key(t))
            .map(|(_, (k, s))| format!("NEW tame {} {s}", k.name()))
            .collect();
        let lost: Vec<_> = self
            .known
            .iter()
            .filter(|(t, _)| !now.contains_key(t))
            .map(|(_, (k, s))| format!("LOST tame {}, was {s}", k.name()))
            .collect();
        for line in news.into_iter().chain(lost) {
            self.tell(&line);
        }
        // Who hurts them.
        let tame: Vec<_> = self.sim.animals.all.iter().filter(|a| a.life.tame && !a.is_dead()).map(|a| a.pos).collect();
        let hunters = self
            .sim
            .animals
            .all
            .iter()
            .filter(|a| matches!(a.kind, Kind::Wolf | Kind::Bear | Kind::Eagle | Kind::IceDragon));
        let near: Vec<_> = hunters
            .filter(|a| !a.is_dead() && tame.iter().any(|t| t.distance(a.pos) < 4.0))
            .map(|a| {
                let d = a.pos.near(self.o.as_vec3()) - self.o.as_vec3();
                format!("{} at {:.0},{:.0},{:.0}", a.kind.name(), d.x, d.y, d.z)
            })
            .collect();
        if !near.is_empty() {
            self.tell(&format!("HUNTERS by tame animals: {near:?}"));
        }
        self.known = now;
    }

    fn hourly(&mut self) {
        let field = self.o + v(-29, 0, -19);
        let weather = self.sim.weather().at(field.as_vec3());
        let snow = (0..8).take_while(|&y| self.at(v(-15, y, -10)).lying_snow().is_some()).count();
        let mut line = format!(
            "{:.4},{:.2},{:.2},{:.2},{snow}",
            self.sim.time / DAY,
            weather.temperature,
            weather.sunshine,
            self.soil(v(-29, -1, -19))
        );
        for (_, x, ..) in HOUSES {
            let p = self.o + v(x, 0, HOUSE_Z);
            let air = self.sim.heat.room_temperature(p).unwrap_or(f32::NAN);
            line +=
                &format!(",{air:.1},{:.2},{:.2}", self.soil(v(x - 1, -1, HOUSE_Z)), self.soil(v(x + 2, -1, HOUSE_Z)));
        }
        for kind in [Kind::Deer, Kind::Goose] {
            let tame: Vec<_> =
                self.sim.animals.all.iter().filter(|a| a.kind == kind && a.life.tame && !a.is_dead()).collect();
            let least = tame.iter().map(|a| a.food).fold(f32::NAN, f32::min);
            let hungry = tame.iter().filter(|a| a.wants_food()).count();
            line += &format!(",{},{},{least:.2},{hungry}", tame.len(), tame.iter().filter(|a| a.is_young()).count());
        }
        let milk = self.sim.animals.all.iter().filter(|a| a.life.tame && !a.is_dead()).map(|a| a.life.milk);
        line += &format!(",{:.2}", milk.fold(0.0, f32::max));
        writeln!(self.hours, "{line}").unwrap();
    }

    fn enclose(&mut self, a: IVec3, b: IVec3) {
        if self.walled {
            // Down to where nothing digs.
            self.walls(a - IVec3::Y * 3, b + IVec3::Y, Block::StoneBricks);
        } else {
            self.walls(a, b, Block::Fence);
        }
    }

    fn build(&mut self) {
        for x in -36..=36 {
            for z in -28..=30 {
                self.fill(v(x, -4, z), v(x, -2, z), Block::Dirt);
                self.set(v(x, -1, z), Block::Grass);
                self.fill(v(x, 0, z), v(x, 24, z), Block::Air);
            }
        }
        // Where the player lives.
        self.walls(v(-18, 0, 15), v(-12, 2, 21), Block::Planks);
        self.fill(v(-18, 3, 15), v(-12, 3, 21), Block::Planks);
        // The field: half of it dirt, and half dark earth.
        self.enclose(v(-30, 0, -20), v(-16, 0, -11));
        self.fill(v(-22, -1, -19), v(-17, -1, -12), Block::DarkEarth);
        // One to sow a bit of on each day.
        self.enclose(v(-13, 0, -20), v(14, 0, -9));
        self.fill(v(-12, -1, -11), v(13, -1, -11), Block::DarkEarth);
        for (k, sown) in Sown::FIELD.into_iter().enumerate() {
            let z = -19 + 2 * k as i32;
            for (group, xs) in [("field dirt", -29..=-24), ("field dark", -22..=-17)] {
                self.fields.entry(group.into()).or_default().extend(xs.map(|x| (v(x, 0, z), sown)));
            }
            // Without a fence.
            let z = 3 + 2 * k as i32;
            self.fields.entry("unfenced".into()).or_default().extend((-34..=-27).map(|x| (v(x, 0, z), sown)));
        }
        for (name, x, glass, fire) in HOUSES {
            let c = v(x, 0, HOUSE_Z);
            let wall = if glass { Block::Glass } else { Block::Planks };
            self.walls(c + v(-3, 0, -3), c + v(3, 2, 3), wall);
            self.fill(c + v(-3, 3, -3), c + v(3, 3, 3), Block::Glass);
            self.fill(c + v(1, -1, -2), c + v(2, -1, 2), Block::DarkEarth);
            self.set(c + v(0, 0, 3), Block::Door);
            self.set(c + v(0, 1, 3), Block::DoorTop);
            if fire {
                self.set(c + v(0, 3, -2), Block::Air);
                self.set(c + v(0, -1, -2), Block::Stone);
                self.set(c + v(0, 0, -2), Block::LitCampfire);
                let p = self.o + c + v(0, 0, -2);
                self.sim.fires.insert(p, 900.0);
            }
            let rows = [Sown::Barley, Sown::Turnip, Sown::Cabbage, Sown::Flax, Sown::Barley];
            for (z, sown) in (-2..=2).zip(rows) {
                for (ground, xs) in [("dirt", [-2, -1]), ("dark", [2, 1])] {
                    let all = xs.map(|x| (c + v(x, 0, z), sown));
                    self.fields.entry(format!("{name} {ground}")).or_default().extend(all);
                }
            }
        }
        // Deer: a pen, and a shed with an open door.
        self.enclose(v(18, 0, -20), v(34, 0, -6));
        self.walls(v(26, 0, -19), v(33, 2, -13), Block::Planks);
        self.fill(v(26, 3, -19), v(33, 3, -13), Block::Planks);
        self.fill(v(29, 0, -13), v(29, 1, -13), Block::Air);
        for z in [-18, -16] {
            for x in [27, 30] {
                self.set(v(x, 0, z), Block::LargeBedEast);
                self.set(v(x + 1, 0, z), Block::LargeBedWest);
            }
        }
        DEER_CRATES.into_iter().for_each(|p| self.set(p.into(), Block::Crate));
        // Geese: the same with a flap.
        self.enclose(v(18, 0, 2), v(34, 0, 18));
        self.walls(v(26, 0, 10), v(33, 2, 17), Block::Planks);
        self.fill(v(26, 3, 10), v(33, 3, 17), Block::Planks);
        self.set(v(29, 0, 10), Block::Flap);
        for x in [27, 28, 30, 31] {
            for z in [14, 16] {
                self.set(v(x, 0, z), Block::SmallBed);
            }
        }
        GOOSE_CRATES.into_iter().for_each(|p| self.set(p.into(), Block::Crate));
    }

    /// Put wild ones in their pens, and feed them by hand.
    fn tame(&mut self) {
        for (kind, item, places) in [
            (Kind::Deer, Item::Fiber, &[(21, -9), (24, -9)][..]),
            (Kind::Goose, Item::Grain, &[(20, 5), (22, 5), (24, 5)][..]),
        ] {
            for &(x, z) in places {
                let at = self.o.as_vec3() + Vec3::new(x as f32 + 0.5, 0.01, z as f32 + 0.5);
                let mut animal = Animal::at(kind, at);
                animal.food = 0.7;
                self.sim.animals.all.push(animal);
                self.sim.player = Player::at(at + Vec3::Z * 1.6);
                self.sim.player.look_at(at + Vec3::Y * kind.size().1 / 2.0);
                self.hold(item, 5);
                self.click();
                let is_tame = self.sim.animals.all.iter().filter(|a| a.kind == kind && a.life.tame).count();
                self.tell(&format!("fed a {}: {is_tame} tame", kind.name()));
                self.sim.inventory = Default::default();
            }
        }
    }

    /// Far more than they need until the next time, so that nothing they do is for lack of food.
    fn restock(&mut self) {
        let tame =
            |kind| self.sim.animals.all.iter().filter(|a| a.kind == kind && a.life.tame && !a.is_dead()).count() as u32;
        let (deer, geese) = (100 * tame(Kind::Deer), 50 * tame(Kind::Goose));
        let deer = DEER_CRATES.map(|p| ("deer", p, Item::Fiber, deer));
        let geese = GOOSE_CRATES.map(|p| ("geese", p, Item::Grain, geese));
        for (name, p, item, full) in deer.into_iter().chain(geese) {
            let p = self.o + IVec3::from(p);
            let left = self.sim.crates.get(&p).map_or(0, |s| s.pile.count());
            if left < full {
                let stored = self.sim.crates.entry(p).or_insert_with(|| Stored::new(item));
                stored.pile.add(Batch { rot: 0.0, count: full - left });
                *self.fodder.entry(name).or_default() += full - left;
            }
        }
    }

    fn eggs_and_milk(&mut self) {
        // From half of the beds. What's in the others may hatch.
        for x in [27, 28] {
            for z in [14, 16] {
                let p = v(x, 0, z);
                let eggs = self.at(p).eggs().unwrap_or(0);
                if eggs > 0 {
                    self.sim.inventory = Default::default();
                    if self.look(p, Vec3::new(0.5, 0.15, 0.5)) {
                        self.click();
                    }
                    let got = self.sim.inventory.count(Item::Egg);
                    self.tell(&format!("took {got} of {eggs} eggs"));
                    *self.harvests.entry(("geese".into(), "egg")).or_default() += got;
                }
            }
        }
        for i in 0..self.sim.animals.all.len() {
            let Some(a) = self.sim.animals.all.get(i) else { break };
            if a.kind != Kind::Deer || !a.life.tame || a.is_dead() || a.is_young() || a.life.milk < 0.5 {
                continue;
            }
            let (at, middle, tag) = (a.pos, a.pos + Vec3::Y * a.size().1 * 0.5, a.tag());
            self.sim.inventory = Default::default();
            self.sim.inventory.add(POT, 2);
            self.sim.inventory.take_in_hand(POT);
            for side in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
                self.sim.player = Player::at(at + side * 1.6);
                self.sim.player.look_at(middle);
                for _ in 0..2 {
                    // Otherwise it would put the pot down.
                    let sees = self.sim.animal_in_reach().is_some_and(|i| self.sim.animals.all[i].tag() == tag);
                    if sees {
                        self.click();
                    }
                }
            }
            let got = self.sim.inventory.count(Item::Milk(Vessel::Pot));
            self.tell(&format!("milked {got} pots"));
            *self.harvests.entry(("deer".into(), "pot of milk")).or_default() += got;
        }
    }

    fn stoke(&mut self) {
        for (name, x, _, fire) in HOUSES {
            if !fire {
                continue;
            }
            let p = v(x, 0, HOUSE_Z - 2);
            let left = self.sim.fires.get(&(self.o + p)).copied().unwrap_or(0.0);
            if left <= 0.0 {
                self.tell(&format!("the fire in {name} was out"));
                self.sim.fires.insert(self.o + p, 100.0);
                self.set(p, Block::LitCampfire);
            }
            if !self.look(p, Vec3::new(0.5, 0.15, 0.5)) {
                self.tell("can't see the fire");
                continue;
            }
            self.hold(LOG, 10);
            let before = self.sim.inventory.count(LOG);
            (0..6).for_each(|_| self.click());
            self.logs += before - self.sim.inventory.count(LOG);
        }
    }

    /// What's done twice a day.
    fn chores(&mut self, day: i32, morning: bool) {
        self.sim.inventory = Default::default();
        self.stoke();
        self.sim.inventory = Default::default();
        let mut wrong = BTreeMap::<String, u32>::new();
        for (group, places) in self.fields.clone() {
            let outdoors = group.starts_with("field") || group == "unfenced";
            // As a farmer would, not when it's nearly winter.
            let sows = morning && (!outdoors || !(7..19).contains(&day.rem_euclid(DAYS_IN_YEAR as i32)));
            for (p, sown) in places {
                self.clear(p);
                if sows
                    && !self.at(p).is_crop()
                    && let Err(why) = self.sow(&group, p, sown)
                {
                    *wrong.entry(format!("{group}: {why}")).or_default() += 1;
                }
            }
            self.sim.inventory = Default::default();
        }
        if morning && day < 26 {
            // A row for each day.
            let x = -12 + day;
            for (k, sown) in Sown::FIELD.into_iter().chain([Sown::Barley]).enumerate() {
                let p = v(x, 0, -19 + 2 * k as i32);
                if let Err(why) = self.sow(&format!("daily {day}"), p, sown) {
                    *wrong.entry(format!("daily: {why}")).or_default() += 1;
                }
            }
        }
        for (why, n) in wrong {
            self.tell(&format!("COULDN'T SOW {n} x {why}"));
        }
        self.restock();
        if morning {
            self.eggs_and_milk();
        }
        self.sim.inventory = Default::default();
        self.sim.drops.retain(|d| d.pos.distance(self.o.as_vec3()) > 60.0);
        self.home();
    }

    fn save(&mut self, name: &str) {
        let path = self.out.join(format!("{name}.taiga"));
        let _ = std::fs::remove_file(&path);
        if let Err(why) = Saver::new(path, None).finish(&mut self.sim) {
            self.tell(&format!("couldn't save: {why}"));
        }
    }
}

fn is_dead(crop: &taiga_sim::Crop) -> bool {
    crop.growth.chill >= taiga_sim::plants::FREEZES
}

/// The most level dry land near the start, if there is any.
fn site(sim: &mut Sim) -> Result<IVec3, String> {
    let start = sim.player.pos.floor().as_ivec3();
    let mut best: Option<(f32, IVec3)> = None;
    for (dx, dz) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x * 48, z * 48))) {
        let mut ys = Vec::new();
        for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x * 16, z * 13))) {
            let (x, z) = (start.x + dx + x, start.z + dz + z);
            sim.world.prepare(x, z);
            // Not the top of what's there, which may be a tree.
            ys.push((sim.world.land.ground(x, z) + 1) as f32);
        }
        let mean = ys.iter().sum::<f32>() / ys.len() as f32;
        let rough = ys.iter().map(|y| (y - mean).abs()).sum::<f32>();
        // Rivers would run into where it's leveled.
        let base = mean.round() as i32;
        let has_water =
            |x: i32, z: i32| (base - 4..=base + 6).any(|y| sim.world.at(v(x, y, z)).is_some_and(Block::is_water));
        let around = (-12..=12).flat_map(|x| (-10..=10).map(move |z| (start.x + dx + x * 4, start.z + dz + z * 4)));
        let wet = around.into_iter().any(|(x, z)| has_water(x, z));
        if !wet && best.is_none_or(|(least, _)| rough < least) {
            best = Some((rough, v(start.x + dx, base, start.z + dz)));
        }
    }
    let (rough, at) = best.ok_or("there's water everywhere near the start: try another seed")?;
    println!("the farm is at {at}, {rough} rough; the start is {start}");
    Ok(at)
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let usage = "farm_year SEED OUT [FIRST_DAY DAYS [walls] [shovel]]";
    let seed: u32 = args.first().and_then(|s| s.parse().ok()).ok_or(usage)?;
    let out = Path::new(args.get(1).ok_or(usage)?).to_path_buf();
    let first: i32 = args.get(2).map_or(0, |s| s.parse().expect(usage));
    let days: i32 = args.get(3).map_or(26, |s| s.parse().expect(usage));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let base = out.join(format!("start-{seed}-{first}.taiga"));
    let place = base.with_extension("txt");
    if !base.exists() || !place.exists() {
        let mut sim = Sim::new(seed, RADIUS);
        let o = site(&mut sim)?;
        sim.time = (f64::from(first) + 7.0 / 24.0) * DAY;
        sim.player = Player::at(o.as_vec3() + Vec3::new(0.5, 1.0, 0.5));
        Saver::new(base.clone(), None).finish(&mut sim)?;
        std::fs::write(&place, format!("{} {} {}", o.x, o.y, o.z)).map_err(|e| e.to_string())?;
    }
    let mut sim = worlds::read(&base, RADIUS)?;
    // Loading may move the player out of a tree.
    let place = std::fs::read_to_string(&place).map_err(|e| e.to_string())?;
    let o: Vec<i32> = place.split(' ').map(|n| n.parse().expect("it was written above")).collect();
    let o = v(o[0], o[1], o[2]);
    println!("setting up animals");
    sim.set_up_animals(&Progress::default()).expect("nobody cancels it");
    sim.clear_trees(o.x, o.z, 48);
    let file = |name: &str| File::create(out.join(name)).unwrap();
    let mut farm = Farm {
        o,
        events: file("events.txt"),
        hours: file("hours.csv"),
        sown: file("sown.csv"),
        out: out.clone(),
        sim,
        plots: HashMap::new(),
        fields: BTreeMap::new(),
        known: BTreeMap::new(),
        harvests: BTreeMap::new(),
        logs: 0,
        fodder: BTreeMap::new(),
        walled: args.iter().any(|s| s == "walls"),
        shovels: args.iter().any(|s| s == "shovel"),
    };
    writeln!(
        farm.hours,
        "day,air,sunshine,soil,snow,{},deer,fawns,deerfood,deerhungry,geese,goslings,goosefood,geesehungry,milk",
        HOUSES.map(|h| format!("{0} air,{0} dirt,{0} dark", h.0)).join(",")
    )
    .unwrap();
    farm.build();
    farm.tell(&format!("the farm is at {o}"));
    farm.tame();
    farm.home();
    let start = std::time::Instant::now();
    for day in first..first + days {
        for (hour, what) in [(7.5, 0), (12.0, 1), (17.5, 2), (24.0, 3)] {
            let until = (f64::from(day) + hour / 24.0) * DAY;
            while farm.sim.time < until {
                farm.tick(&Input::default());
            }
            match what {
                0 => farm.chores(day, true),
                1 => farm.save(&format!("day{:02}", day + 1)),
                2 => farm.chores(day, false),
                _ => {}
            }
        }
        let (h, f, l) = (farm.harvests.clone(), farm.fodder.clone(), farm.logs);
        farm.tell(&format!("so far: {h:?}, fodder {f:?}, logs {l}, took {:.0} s", start.elapsed().as_secs_f32()));
    }
    let left: Vec<_> = farm.plots.drain().map(|p| p.1).collect();
    left.iter().for_each(|plot| farm.note(plot, &format!("still {}", plot.last.name())));
    farm.save("end");
    Ok(())
}
