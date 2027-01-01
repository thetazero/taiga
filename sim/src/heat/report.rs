//! A report on how heat behaves, to see what a change to it does: `taiga heat`.

pub mod houses;

use super::{FIRE_HEAT, Heat, Here, Room, Warm};
use crate::bellows::BLOWN;
use crate::climate::YEAR;
use crate::{Block, DAY, Point, Weather, World};
use glam::IVec3;
use std::fmt::Write;
use taiga_matter::embers::{after, gives, settled};
use taiga_matter::passing::{AIR_RESISTANCE, material, passes};

/// How cold it is outdoors.
const OUTDOORS: f32 = -15.0;
/// How far around a building the land is made flat.
const FLAT: i32 = 20;
/// When rooms are looked at, in seconds.
const TIMES: [u32; 5] = [30, 120, 240, 600, 1200];
/// How long walls are warmed, in seconds, and how warm it's kept inside.
const WARMED: u32 = 8000;
const KEPT_AT: f32 = 20.0;

const PLANKS: Block = Block::Planks;
const WALLS: [(&str, &[Block]); 5] = [
    ("1 plank", &[PLANKS]),
    ("2 planks", &[PLANKS; 2]),
    ("3 planks", &[PLANKS; 3]),
    ("Plank, air, plank", &[PLANKS, Block::Air, PLANKS]),
    ("1 thatch", &[Block::Thatch]),
];

/// A world with flat land, and the lowest air in the middle of that.
fn flat() -> (World, IVec3) {
    let mut world = crate::made::world(1, 3);
    let ground = world.prepare(0, 0).floor().as_ivec3();
    for x in -FLAT..=FLAT {
        for z in -FLAT..=FLAT {
            for y in -FLAT..=FLAT * 2 {
                world.set(ground + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
            }
        }
    }
    (world, ground)
}

/// A building, and nothing else that's warm.
struct Site {
    world: World,
    weather: Weather,
    heat: Heat,
    here: Here,
    /// The corner of the air inside.
    corner: IVec3,
    size: IVec3,
    fires: Vec<IVec3>,
    /// How many times as fast as usual those burn, and how hot they are.
    burns: f32,
    embers: Option<f32>,
}

impl Site {
    /// All of it is as cold as outdoors. `wall` is from the inside out, and `cover` is what's above and below.
    fn new(size: IVec3, wall: &[Block], cover: &[Block]) -> Self {
        let (mut world, ground) = flat();
        let corner = ground - IVec3::new(size.x / 2, 0, size.z / 2);
        let thick = IVec3::new(wall.len() as i32, cover.len() as i32, wall.len() as i32);
        let (from, to) = (-thick, size + thick);
        let mut built = Vec::new();
        for x in from.x..to.x {
            for y in from.y..to.y {
                for z in from.z..to.z {
                    let p = IVec3::new(x, y, z);
                    let outside = (-p).max(p - size + 1);
                    let block = if outside.y > 0 {
                        cover[outside.y as usize - 1]
                    } else if outside.max_element() > 0 {
                        wall[outside.max_element() as usize - 1]
                    } else {
                        Block::Air
                    };
                    world.set(corner + p, block);
                    built.push(corner + p);
                }
            }
        }
        Self::built(world, corner, size, built)
    }

    /// `built` is all that was built, which gets as cold as outdoors.
    fn built(world: World, corner: IVec3, size: IVec3, built: Vec<IVec3>) -> Self {
        let hours = (0..(YEAR / DAY) as u32 * 24).map(|h| f64::from(h) / 24.0 * DAY);
        let off = |w: &Weather| (w.outdoors(corner.as_vec3()) - OUTDOORS).abs();
        // The sun would warm it too.
        let dark = |w: &Weather| w.at(corner.as_vec3()).sun == 0.0;
        let weather = hours
            .map(|t| Weather::new(1, t))
            .filter(dark)
            .min_by(|a, b| off(a).total_cmp(&off(b)))
            .expect("a year has hours");
        let mut site = Self {
            world,
            weather,
            heat: Heat::default(),
            here: Here::default(),
            corner,
            size,
            fires: Vec::new(),
            burns: 1.0,
            embers: None,
        };
        // What's around has to be simulated before it can be cooled.
        site.heat.with_heated(&mut site.world, |heat, world| {
            heat.blocks.cover(&mut heat.heated.blocks, world, &[], &built, &[], &[], &site.weather);
        });
        site.pass(1, 0.0);
        for p in built {
            site.chill(p, p);
        }
        site
    }

    /// Make a block as cold as it is outdoors in another place.
    fn chill(&mut self, p: IVec3, by: IVec3) {
        let outdoors = self.weather.outdoors(by.as_vec3());
        self.heat.with_heated(&mut self.world, |heat, _| heat.chill(p, outdoors));
    }

    /// Where someone's head would be.
    fn inside(&self) -> IVec3 {
        self.corner + IVec3::new(self.size.x / 2, 1.min(self.size.y - 1), self.size.z / 2)
    }

    fn pass(&mut self, seconds: u32, heat: f32) {
        let inside = Warm { pos: self.inside(), heat, flame: None, smoke: 0.0, in_burrow: false, waits: false, who: 0, stands: 0.0 };
        for _ in 0..seconds {
            let air = self.fires.first().map_or(0.0, |&fire| self.world.temperature(&self.weather, fire));
            let burns = FIRE_HEAT * self.burns;
            let embers = self.embers.map_or_else(|| settled(burns, air), |was| after(was, burns, air, 1.0));
            self.embers = Some(embers).filter(|_| !self.fires.is_empty());
            let heat = gives(embers, air);
            let fires = self.fires.iter().map(|&pos| {
                let flame = Some(Point::from(pos.as_vec3() + 0.5));
                Warm { pos, heat, flame, smoke: self.burns, in_burrow: false, waits: false, who: 0, stands: 0.0 }
            });
            let warm: Vec<_> = fires.chain([inside]).collect();
            let head = self.inside();
            self.heat.with_heated(&mut self.world, |heat, world| {
                heat.tick(world, &[head], std::iter::empty(), &warm, &self.weather, 1.0);
            });
            let feet = head.as_vec3() + glam::Vec3::new(0.5, -1.0, 0.5);
            self.heat.feel(&mut self.here, &self.world, feet.into(), head, &self.weather);
        }
    }

    fn room(&self) -> &Room {
        self.here.place.and_then(|i| self.world.rooms().get(i)).expect("it's a room")
    }

    fn temperature(&self) -> f32 {
        self.room().temperature
    }

    fn air(&self) -> usize {
        self.room().cells.len()
    }

    /// Fires in a row, with a hole for smoke above the first.
    fn light(&mut self, count: i32) {
        for y in self.size.y..FLAT {
            let p = self.corner + IVec3::Y * y;
            if self.world.at(p) != Some(Block::Air) {
                self.world.set(p, Block::Air);
            }
        }
        self.fires = (0..count).map(|i| self.corner + IVec3::X * i).collect();
        for &p in &self.fires {
            self.world.set(p, Block::LitCampfire);
        }
    }

    fn put_out(&mut self) {
        for p in std::mem::take(&mut self.fires) {
            self.world.set(p, Block::Campfire);
        }
    }

    /// How warm it is at each of `TIMES` from now, as cells of a table.
    fn over_time(&mut self) -> String {
        let mut row = String::new();
        let mut passed = 0;
        for time in TIMES {
            self.pass(time - passed, 0.0);
            passed = time;
            let _ = write!(row, " {}°C |", self.temperature().round() as i32);
        }
        row
    }
}

fn duration(seconds: f32) -> String {
    if seconds < 120.0 { format!("{seconds:.0} s") } else { format!("{} min", (seconds / 6.0).round() / 10.0) }
}

/// How long a block with air on all sides takes to get so far to its temperature, 0 to 1.
fn takes(block: Block, share: f32) -> f32 {
    let m = material(block).expect("it holds heat");
    -(1.0 - share).ln() * m.mass / (6.0 * passes(m.resistance(), AIR_RESISTANCE))
}

fn blocks(out: &mut String) {
    *out += "## Blocks in mid-air\n\n| Block | Halfway to the air's temperature | 95% of the way |\n|---|---|---|\n";
    for (name, block) in [
        ("Planks", PLANKS),
        ("Log", Block::SpruceLog),
        ("Stone", Block::Stone),
        ("Dirt", Block::Dirt),
        ("Clay", Block::Clay),
        ("Mud", Block::Mud),
        ("Thatch", Block::Thatch),
        ("Window", Block::Window),
    ] {
        *out += &format!("| {name} | {} | {} |\n", duration(takes(block, 0.5)), duration(takes(block, 0.95)));
    }
}

fn rooms(out: &mut String) {
    let times: String = TIMES.iter().map(|&t| format!(" {} |", duration(t as f32))).collect();
    for (name, size) in [("Small", IVec3::splat(4)), ("Big", IVec3::new(9, 4, 6))] {
        for (wall, layers) in [WALLS[0], WALLS[2]] {
            let (mut warming, mut cooling, mut air) = (String::new(), String::new(), 0);
            for fires in 1..=3 {
                let mut site = Site::new(size, layers, layers);
                site.light(fires);
                warming += &format!("| {fires} |{}\n", site.over_time());
                air = site.air();
                site.put_out();
                cooling += &format!("| {fires} |{}\n", site.over_time());
            }
            let head = format!("| Fires |{times}\n|---|{}\n", "---|".repeat(TIMES.len()));
            *out += &format!(
                "\n## {name} room, {air} blocks of air, walls of {wall}\n\nOn the ground, with a hole for smoke.\n"
            );
            *out += &format!("\nFrom cold:\n\n{head}{warming}\nThen, once the fires are out:\n\n{head}{cooling}");
        }
    }
}

fn walls(out: &mut String) {
    *out += "\n## Walls\n\nOf a closed room on the ground, 7 by 7 blocks inside and 4 high, kept warm for long. The floor and roof are 3 planks. ";
    *out += "Heat is per second and degree.\n\n";
    *out += "| Walls | Heat through a block of a wall without edges, calculated | Through one in the middle of a wall of the room | That the whole room loses | Once it's not kept warm, halfway to outdoors |\n|---|---|---|---|---|\n";
    for (name, layers) in WALLS {
        let mut site = Site::new(IVec3::new(7, 4, 7), layers, &[PLANKS; 3]);
        let mut heat = 0.0;
        for _ in 0..WARMED {
            let off = KEPT_AT - site.temperature();
            heat = f32::max(heat + off, 0.0);
            site.pass(1, (heat + 100.0 * off).max(0.0));
        }
        let outdoors = site.here.outdoors;
        let warm = site.temperature() - outdoors;
        let middle = site.corner + IVec3::new(-1, 3, 3);
        let m = material(layers[0]).expect("it holds heat");
        let surface = site.world.chunks.heated.blocks.at(middle).expect("it's simulated");
        let through = passes(m.resistance(), AIR_RESISTANCE) * (site.temperature() - surface) / warm;
        let mut halved = 0;
        while site.temperature() - outdoors > warm / 2.0 {
            site.pass(1, 0.0);
            halved += 1;
        }
        // Air keeps heat in at both faces of what's next to it.
        let keeps = |b: &Block| material(*b).map_or(2.0 * AIR_RESISTANCE, |m| 2.0 * m.resistance());
        let flat = 1.0 / (2.0 * AIR_RESISTANCE + layers.iter().map(keeps).sum::<f32>());
        *out += &format!("| {name} | {flat:.4} | {through:.4} | {:.1} | {} |\n", heat / warm, duration(halved as f32));
    }
}

/// Fires with walls close around them.
fn walled_in(out: &mut String) {
    let times: String = TIMES.iter().map(|&t| format!(" {} |", duration(t as f32))).collect();
    let head = format!("| Walls |{times}\n|---|{}\n", "---|".repeat(TIMES.len()));
    for (name, size) in [("1 block", IVec3::ONE), ("18 blocks", IVec3::new(3, 2, 3))] {
        for holes in [false, true] {
            let with = if holes { "a hole for smoke" } else { "no hole" };
            *out += &format!("\n## Walled-in fire, {name} of air, {with}\n\n{head}");
            for (wall, block) in [
                ("Clay", Block::Clay),
                ("Planks", PLANKS),
                ("Thatch", Block::Thatch),
                ("Mud", Block::Mud),
                ("Stone", Block::Stone),
            ] {
                let mut site = Site::new(size, &[block], &[block]);
                if holes {
                    site.light(1);
                } else {
                    site.fires = vec![site.corner];
                    site.world.set(site.corner, Block::LitCampfire);
                }
                *out += &format!("| {wall} |{}\n", site.over_time());
            }
        }
    }
}

/// Clay walls around a fire, with bellows in one, and a cast in another.
fn forges(out: &mut String) {
    const TIMES: [u32; 5] = [10, 30, 60, 120, 240];
    let times: String = TIMES.iter().map(|&t| format!(" {} |", duration(t as f32))).collect();
    let head = format!("| Air inside |{times}\n|---|{}\n", "---|".repeat(TIMES.len()));
    for (holes, pumped) in [(false, false), (false, true), (true, false), (true, true)] {
        let with = if holes { "a hole for smoke" } else { "no hole" };
        let how = if pumped { "pumped" } else { "not pumped" };
        *out += &format!(
            "\n## Clay forge, {with}, bellows {how}\n\nThe air, and a cast in the wall beside the fire.\n\n{head}"
        );
        for (x, y, z) in [(1, 1, 1), (2, 1, 1), (3, 1, 1), (2, 2, 1), (2, 2, 2), (3, 2, 3), (9, 4, 6)] {
            let mut site = Site::new(IVec3::new(x, y, z), &[Block::Clay], &[Block::Clay]);
            site.world.set(site.corner - IVec3::X, Block::Bellows);
            site.chill(site.corner - IVec3::X, site.corner);
            let cast = site.corner - IVec3::Z;
            site.world.set(cast, Block::Cast);
            site.burns = if pumped { BLOWN } else { 1.0 };
            if holes {
                site.light(1);
            } else {
                site.fires = vec![site.corner];
                site.world.set(site.corner, Block::LitCampfire);
            }
            let _ = write!(out, "| {} |", x * y * z);
            let mut passed = 0;
            for time in TIMES {
                site.pass(time - passed, 0.0);
                passed = time;
                let cast = site.world.temperature(&site.weather, cast);
                let _ = write!(out, " {}, {}°C |", site.temperature().round() as i32, cast.round() as i32);
            }
            *out += "\n";
        }
    }
}

/// The whole report, in Markdown.
pub fn report() -> String {
    let mut out = format!("# How heat behaves\n\nIt's {OUTDOORS}°C outdoors.\n\n");
    blocks(&mut out);
    rooms(&mut out);
    walls(&mut out);
    walled_in(&mut out);
    forges(&mut out);
    houses::report(&mut out);
    out
}
