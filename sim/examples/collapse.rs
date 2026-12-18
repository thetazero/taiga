//! How long things that people build take to come down, at the speed that the game runs at. Prints a table:
//! `collapse [PART OF A NAME]`, or `collapse --save WORLD.taiga X,Y,Z` for a world as it is, with someone there.

use glam::{IVec3, Vec3};
use std::ops::RangeInclusive;
use std::time::{Duration, Instant};
use taiga_sim::Block::{self, *};
use taiga_sim::block::EngineSize;
use taiga_sim::food::{Batch, CRATE_HOLDS, Stored};
use taiga_sim::places::PlaceSet;
use taiga_sim::sleds::{Loaded, SledKind};
use taiga_sim::trains::{Link, Motor};
use taiga_sim::{Input, Item, Point, Sim, Sled, made, worlds};

const LOG: Item = Item::Block(SpruceLog);
/// It's over once nothing creaks or falls for this many seconds.
const QUIET: f32 = 6.0;
/// It's stopped after this many.
const MOST: f32 = 120.0;
/// What should become of it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Then {
    /// Nothing falls.
    Holds,
    /// Something comes off, and it all ends within so many seconds.
    Falls(f32),
}

struct Scene {
    name: &'static str,
    build: fn(&mut Site),
    /// What someone does to it once it stands, if anything.
    change: Option<fn(&mut Site)>,
    then: Then,
}

/// A clearing, and its middle at the height that one stands at.
struct Site {
    sim: Sim,
    middle: IVec3,
}

impl Site {
    fn new() -> Self {
        let mut sim = made::sim(1, 6);
        (sim.animals.spawning, sim.collapses) = (false, false);
        sim.forced_weather = taiga_sim::Forced::named("clear");
        while !sim.world.is_settled() {
            sim.tick(&Input::default());
        }
        let middle = sim.player.pos.floor().as_ivec3();
        let mut site = Self { sim, middle };
        for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x * 12, z * 12))) {
            site.sim.clear_trees(middle.x + x, middle.z + z, 12);
        }
        site.fill(-24..=24, 0..=12, -24..=24, Air);
        site.fill(-24..=24, -1..=-1, -24..=24, LushGrass);
        site.stand([0, 0, 22]);
        // What's left of the trees comes down first.
        site.sim.collapses = true;
        play(&mut site.sim);
        site
    }

    fn put(&mut self, at: [i32; 3], block: Block) {
        self.sim.world.set(self.middle + IVec3::from(at), block);
    }

    fn fill(&mut self, xs: RangeInclusive<i32>, ys: RangeInclusive<i32>, zs: RangeInclusive<i32>, block: Block) {
        for x in xs {
            for y in ys.clone() {
                zs.clone().for_each(|z| self.put([x, y, z], block));
            }
        }
    }

    /// Only the four sides.
    fn walls(&mut self, half: [i32; 2], ys: RangeInclusive<i32>, block: Block) {
        let [x, z] = half;
        for side in [-1, 1] {
            self.fill(side * x..=side * x, ys.clone(), -z..=z, block);
            self.fill(-x..=x, ys.clone(), side * z..=side * z, block);
        }
    }

    fn stand(&mut self, at: [i32; 3]) {
        let at = self.middle + IVec3::from(at);
        self.sim.player.pos = Point::from(at.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
    }

    /// 10 deep, 19 wide along x, and with stone on both sides.
    fn ravine(&mut self) {
        self.ravine_of(9);
    }

    /// This wide to both sides of its middle.
    fn ravine_of(&mut self, half: i32) {
        self.fill(-12..=12, -11..=-1, -8..=8, StoneBricks);
        self.fill(-half..=half, -10..=-1, -8..=8, Air);
        self.stand([0, 0, 22]);
    }

    /// Logs from the bottom of the ravine, under a bridge that's 3 wide.
    fn trestles(&mut self, xs: &[i32]) {
        xs.iter().for_each(|&x| self.fill(x..=x, -10..=-2, -1..=1, SpruceLog));
    }

    /// Rails along x over it all, and an engine with cars of so many full crates of logs in the middle.
    fn train(&mut self, y: i32, cars: usize, crates: usize) {
        self.fill(-20..=20, y..=y, 0..=0, SteelRailsX);
        for i in 0..=cars {
            let x = 4.0 * i as f32 - 2.0 * cars as f32;
            let at = self.middle.as_vec3() + Vec3::new(0.5 + x, y as f32 + 0.1, 0.5);
            let mut car = Sled::at(at, -std::f32::consts::FRAC_PI_2);
            (car.kind, car.links) = (SledKind::TrainCar, [Link::Coupled; 2]);
            if i == 0 {
                (car.kind, car.links[0]) = (SledKind::EngineCar, Link::Open);
                car.motor = Some(Motor::new(EngineSize::Medium.holds()));
            } else {
                for place in &mut car.crates[..crates] {
                    let mut stored = Stored::new(LOG);
                    stored.pile.add(Batch { rot: 0.0, count: (CRATE_HOLDS / LOG.weight()) as u32 });
                    *place = Some(Loaded { stored: Some(stored), chest: None, ..Default::default() });
                }
            }
            if i == cars {
                car.links[1] = Link::Open;
            }
            self.sim.sleds.push(car);
        }
    }

    /// 9 by 9, with a floor every 5.
    fn tower(&mut self, high: i32, wall: Block, floor: Block) {
        self.fill(-4..=4, -1..=-1, -4..=4, StoneBricks);
        for y in (4..high).step_by(5) {
            self.fill(-3..=3, y..=y, -3..=3, floor);
        }
        self.walls([4, 4], 0..=high - 1, wall);
        for y in (2..high).step_by(5) {
            [[0, y, 4], [0, y, -4], [4, y, 0], [-4, y, 0]].into_iter().for_each(|at| self.put(at, Glass));
        }
    }

    /// 25 by 17 in stone, with a wooden roof on pillars.
    fn hall(&mut self) {
        self.fill(-12..=12, -1..=-1, -8..=8, StoneBricks);
        self.walls([12, 8], 0..=6, StoneBricks);
        for x in [-8, -4, 0, 4, 8] {
            for side in [-8, 8] {
                self.fill(x..=x, 2..=4, side..=side, Glass);
            }
        }
        self.fill(-12..=12, 7..=7, -8..=8, Planks);
        self.pillars(SpruceLog);
        self.fill(-1..=1, 0..=2, 8..=8, Air);
    }

    fn pillars(&mut self, block: Block) {
        for x in [-6, 0, 6] {
            [-3, 3].into_iter().for_each(|z| self.fill(x..=x, 0..=6, z..=z, block));
        }
    }

    fn cabin(&mut self) {
        self.fill(-5..=5, -1..=-1, -4..=4, StoneBricks);
        self.walls([5, 4], 0..=3, SpruceLog);
        for i in 0..=4 {
            [i - 4, 4 - i].into_iter().for_each(|z| self.fill(-5..=5, 4 + i..=4 + i, z..=z, Planks));
            [-5, 5].into_iter().for_each(|x| self.fill(x..=x, 4..=4 + i, i - 4..=4 - i, Planks));
        }
        self.fill(0..=0, 0..=1, 4..=4, Air);
        [[-3, 1, 4], [3, 1, 4], [-5, 1, 0], [5, 1, 0]].into_iter().for_each(|at| self.put(at, Glass));
    }

    /// A room in stone, with so much of it above that, and earth on top.
    fn room(&mut self, half: i32, high: i32, over: i32) {
        let floor = -over - high;
        self.fill(-half - 4..=half + 4, floor - 2..=-3, -half - 4..=half + 4, Stone);
        self.fill(-half - 4..=half + 4, -2..=-2, -half - 4..=half + 4, Dirt);
        self.fill(-half..=half, floor..=-over - 1, -half..=half, Air);
    }
}

fn bridge(s: &mut Site) {
    s.ravine();
    s.fill(-9..=9, -1..=-1, -1..=1, Planks);
}

/// As long as people make them without anything under it.
fn short_bridge(s: &mut Site) {
    s.ravine_of(6);
    s.fill(-6..=6, -1..=-1, -1..=1, Planks);
}

fn trestle_bridge(s: &mut Site) {
    bridge(s);
    s.trestles(&[-5, 0, 5]);
}

fn log_bridge(s: &mut Site) {
    s.ravine();
    s.fill(-9..=9, -1..=-1, -1..=1, SpruceLogX);
    s.trestles(&[-3, 3]);
}

fn arch(s: &mut Site) {
    s.ravine();
    for x in -9..=9i32 {
        s.fill(x..=x, -1 - x * x / 12..=-1, -2..=2, StoneBricks);
    }
}

fn rails_on_trestles(s: &mut Site) {
    trestle_bridge(s);
    s.fill(-20..=20, 0..=0, 0..=0, SteelRailsX);
}

fn stone_viaduct(s: &mut Site) {
    s.ravine();
    s.fill(-9..=9, -1..=-1, -1..=1, StoneBricks);
    for x in [-5, 0, 5] {
        s.fill(x..=x, -10..=-2, -1..=1, StoneBricks);
    }
}

fn mine(s: &mut Site) {
    s.room(8, 4, 8);
    for x in [-3, 3] {
        [-3, 3].into_iter().for_each(|z| s.fill(x..=x + 1, -12..=-9, z..=z + 1, Stone));
    }
}

fn open_roof(s: &mut Site) {
    s.fill(-6..=6, 5..=5, -6..=6, Planks);
    for (x, z) in [(-6, -6), (-6, 6), (6, -6), (6, 6), (0, 0)] {
        s.fill(x..=x, 0..=4, z..=z, SpruceLog);
    }
}

/// Much of the ground floor gone, as if someone had gone at it for a while.
fn wreck_hall(s: &mut Site) {
    s.pillars(Air);
    s.fill(-11..=11, 0..=2, 8..=8, Air);
    s.fill(-12..=-12, 0..=2, -7..=7, Air);
    s.fill(-11..=4, 0..=1, -8..=-8, Air);
}

/// With tools, armor and what was mined on the way: 37 in all.
fn heavy(s: &mut Site, at: [i32; 3]) {
    s.sim.inventory.add(Item::Block(StoneBricks), 11);
    s.stand(at);
}

const SCENES: &[Scene] = &[
    Scene { name: "house: log cabin", build: Site::cabin, change: None, then: Then::Holds },
    Scene {
        name: "house: log cabin, its front wall taken out",
        build: Site::cabin,
        change: Some(|s| s.fill(-4..=4, 0..=3, 4..=4, Air)),
        then: Then::Holds,
    },
    Scene {
        name: "house: log cabin, all walls gone but one corner",
        build: Site::cabin,
        change: Some(|s| {
            s.fill(-5..=5, 0..=3, -3..=4, Air);
            s.fill(-3..=5, 0..=3, -4..=-4, Air);
        }),
        then: Then::Falls(20.0),
    },
    Scene {
        name: "house: great hall, its six pillars taken out",
        build: Site::hall,
        change: Some(|s| s.pillars(Air)),
        then: Then::Falls(30.0),
    },
    Scene { name: "house: great hall, wrecked", build: Site::hall, change: Some(wreck_hall), then: Then::Falls(30.0) },
    Scene {
        name: "house: open roof, 13 wide, its middle pillar taken out",
        build: open_roof,
        change: Some(|s| s.fill(0..=0, 0..=4, 0..=0, Air)),
        then: Then::Falls(20.0),
    },
    Scene {
        name: "skyscraper: stone, 45 high",
        build: |s| s.tower(45, StoneBricks, Planks),
        change: None,
        then: Then::Holds,
    },
    Scene {
        name: "skyscraper: stone, 45 high, a door knocked in each side",
        build: |s| s.tower(45, StoneBricks, Planks),
        change: Some(|s| {
            s.fill(-1..=1, 0..=2, -4..=4, Air);
            s.fill(-4..=4, 0..=2, -1..=1, Air);
        }),
        then: Then::Holds,
    },
    Scene {
        name: "skyscraper: stone, 45 high, one side of the ground floor gone",
        build: |s| s.tower(45, StoneBricks, Planks),
        change: Some(|s| s.fill(-4..=2, 0..=3, -4..=4, Air)),
        then: Then::Falls(15.0),
    },
    Scene {
        name: "skyscraper: stone, 45 high, on one corner",
        build: |s| s.tower(45, StoneBricks, Planks),
        change: Some(|s| {
            s.fill(-4..=3, 0..=3, -4..=4, Air);
            s.fill(4..=4, 0..=3, -4..=3, Air);
        }),
        then: Then::Falls(10.0),
    },
    Scene {
        name: "skyscraper: wood, 45 high",
        build: |s| s.tower(45, Planks, Planks),
        change: None,
        then: Then::Holds,
    },
    Scene {
        name: "skyscraper: dirt pillar, 1 wide and 30 high",
        build: |s| s.fill(0..=0, 0..=29, 0..=0, Dirt),
        change: None,
        then: Then::Falls(15.0),
    },
    Scene {
        name: "skyscraper: stone pillar, 1 wide and 30 high, its lowest block dug",
        build: |s| s.fill(0..=0, 0..=29, 0..=0, Stone),
        change: Some(|s| s.put([0, 0, 0], Air)),
        then: Then::Falls(5.0),
    },
    Scene { name: "bridge: planks, 13 long, nobody on it", build: short_bridge, change: None, then: Then::Holds },
    Scene {
        name: "bridge: planks, 13 long, someone without anything in the middle",
        build: short_bridge,
        change: Some(|s| s.stand([0, 0, 0])),
        then: Then::Holds,
    },
    Scene {
        name: "bridge: planks, 13 long, someone with a full pack in the middle",
        build: short_bridge,
        change: Some(|s| heavy(s, [0, 0, 0])),
        then: Then::Falls(15.0),
    },
    Scene { name: "bridge: planks, 19 long, nobody on it", build: bridge, change: None, then: Then::Falls(15.0) },
    Scene {
        name: "bridge: planks on trestles, someone with a full pack in the middle",
        build: trestle_bridge,
        change: Some(|s| heavy(s, [2, 0, 0])),
        then: Then::Holds,
    },
    Scene {
        name: "bridge: planks on trestles, all of them taken out",
        build: trestle_bridge,
        change: Some(|s| s.fill(-5..=5, -10..=-2, -1..=1, Air)),
        then: Then::Falls(15.0),
    },
    Scene {
        name: "bridge: logs on trestles, one of them taken out",
        build: log_bridge,
        change: Some(|s| s.fill(3..=3, -10..=-2, -1..=1, Air)),
        then: Then::Holds,
    },
    Scene {
        name: "bridge: stone arch, someone with a full pack on it",
        build: arch,
        change: Some(|s| heavy(s, [0, 0, 0])),
        then: Then::Holds,
    },
    Scene {
        name: "bridge: stone arch, cut through at one end",
        build: arch,
        change: Some(|s| s.fill(-9..=-8, -10..=-1, -2..=2, Air)),
        then: Then::Falls(20.0),
    },
    Scene {
        name: "rail: an engine alone on planks and trestles",
        build: rails_on_trestles,
        change: Some(|s| s.train(0, 0, 0)),
        then: Then::Holds,
    },
    Scene {
        name: "rail: an engine and 3 cars of logs on planks and trestles",
        build: rails_on_trestles,
        change: Some(|s| s.train(0, 3, 4)),
        then: Then::Falls(20.0),
    },
    Scene {
        name: "rail: an engine and 3 cars of logs on planks, no trestles",
        build: short_bridge,
        change: Some(|s| s.train(0, 3, 4)),
        then: Then::Falls(15.0),
    },
    Scene {
        name: "rail: an engine and 3 cars of logs on a stone viaduct",
        build: stone_viaduct,
        change: Some(|s| s.train(0, 3, 4)),
        then: Then::Holds,
    },
    Scene {
        name: "rail: the same, and the middle pier is taken out",
        build: |s| {
            stone_viaduct(s);
            s.train(0, 3, 4);
        },
        change: Some(|s| s.fill(0..=0, -10..=-2, -1..=1, Air)),
        then: Then::Falls(20.0),
    },
    Scene {
        name: "rail: an engine and 3 cars of logs over a tunnel, 3 wide and 2 under",
        build: |s| {
            s.fill(-20..=20, -12..=-3, -8..=8, Stone);
            s.fill(-1..=1, -5..=-3, -20..=20, Air);
        },
        change: Some(|s| s.train(0, 3, 4)),
        then: Then::Holds,
    },
    Scene {
        name: "underground: tunnel in stone, 3 wide",
        build: |s| s.fill(-16..=16, -16..=-3, -16..=16, Stone),
        change: Some(|s| s.fill(-14..=14, -12..=-10, -1..=1, Air)),
        then: Then::Holds,
    },
    Scene {
        name: "underground: tunnel in dirt, 3 wide",
        build: |s| s.fill(-16..=16, -16..=-2, -16..=16, Dirt),
        change: Some(|s| s.fill(-14..=14, -8..=-6, -1..=1, Air)),
        then: Then::Holds,
    },
    Scene {
        name: "underground: dirt cellar, 7 wide and 2 under",
        build: |s| s.fill(-16..=16, -16..=-2, -16..=16, Dirt),
        change: Some(|s| s.fill(-3..=3, -5..=-3, -3..=3, Air)),
        then: Then::Falls(20.0),
    },
    Scene {
        name: "underground: stone room, 9 wide and 8 under",
        build: |s| s.room(4, 4, 8),
        change: None,
        then: Then::Holds,
    },
    Scene { name: "underground: mine, 17 wide with 4 pillars", build: mine, change: None, then: Then::Holds },
    Scene {
        name: "underground: mine, 17 wide, its pillars taken out",
        build: mine,
        change: Some(|s| s.fill(-8..=8, -12..=-9, -8..=8, Air)),
        then: Then::Holds,
    },
    Scene {
        name: "underground: stone hall, 25 wide and 4 under",
        build: |s| s.fill(-16..=16, -14..=-3, -16..=16, Stone),
        change: Some(|s| s.fill(-12..=12, -9..=-5, -12..=12, Air)),
        then: Then::Falls(30.0),
    },
    Scene {
        name: "underground: stone, 45 high tower over a mine whose pillars are taken out",
        build: |s| {
            mine(s);
            s.tower(45, StoneBricks, Planks);
        },
        change: Some(|s| s.fill(-8..=8, -12..=-9, -8..=8, Air)),
        then: Then::Falls(20.0),
    },
];

/// What happened after a change, in seconds since then.
struct Seen {
    creaked: Option<f32>,
    fell: Option<f32>,
    /// When nothing moved anymore, unless it was stopped before that.
    over: Option<f32>,
    /// How many blocks came off. One that lands and falls again is more than one.
    lost: usize,
}

/// Let it go on at the speed of the game, until it's over.
fn play(sim: &mut Sim) -> Seen {
    let (start, mut ticks, mut last) = (Instant::now(), 0u32, 0.0);
    let mut seen = Seen { creaked: None, fell: None, over: None, lost: 0 };
    let mut log = sim.world.log().len();
    let is_solid = |sim: &Sim, p: IVec3| sim.world.at(p).is_some_and(|b| b.is_solid() && b != Snow);
    let here = sim.player.pos.floor().as_ivec3();
    let near = (-48..48).flat_map(|x| (-48..48).flat_map(move |z| (-30..70).map(move |y| IVec3::new(x, y, z))));
    let mut solid: PlaceSet<IVec3> = near.map(|p| here + p).filter(|&p| is_solid(sim, p)).collect();
    loop {
        (sim.vitals.warmth, sim.vitals.health, sim.vitals.food) = (100.0, 100.0, 100.0);
        sim.tick(&Input::default());
        ticks += 1;
        let now = ticks as f32 / 60.0;
        // What shatters doesn't fall. Nobody digs meanwhile, but some plants go away by themselves.
        let news: Vec<_> = sim.world.log()[log..].iter().map(|c| c.at).collect();
        let mut falls = !sim.falling_blocks.is_empty();
        for &at in &news {
            if is_solid(sim, at) {
                solid.insert(at);
            } else {
                let is_lost = solid.remove(&at);
                falls |= is_lost;
                seen.lost += usize::from(is_lost);
            }
        }
        log += news.len();
        if !sim.creaks.is_empty() {
            seen.creaked.get_or_insert(now);
            last = now;
        }
        if falls {
            seen.fell.get_or_insert(now);
            last = now;
        }
        if now - last > QUIET {
            seen.over = Some(last);
            return seen;
        }
        if now > MOST {
            return seen;
        }
        if let Some(early) = Duration::from_secs_f32(now).checked_sub(start.elapsed()) {
            std::thread::sleep(early);
        }
    }
}

fn seconds(at: Option<f32>) -> String {
    at.map_or("-".into(), |at| format!("{at:.1} s"))
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [flag, file, at] = &args[..]
        && flag == "--save"
    {
        let mut sim = worlds::read(std::path::Path::new(file), None, 6).expect("a world");
        let at: Vec<f32> = at.split(',').map(|v| v.parse().expect("a number")).collect();
        (sim.animals.spawning, sim.player.pos) = (false, Point::from(Vec3::new(at[0], at[1], at[2])));
        let seen = play(&mut sim);
        println!(
            "creaks {}, falls {}, over {}, {} came off",
            seconds(seen.creaked),
            seconds(seen.fell),
            seconds(seen.over),
            seen.lost
        );
        return;
    }
    let part = args.first().map_or("", |v| v);
    println!("| | Creaks | First block falls | Over | Blocks that came off | As it should be |");
    println!("|---|---|---|---|---|---|");
    let mut bad = 0;
    for scene in SCENES.iter().filter(|s| s.name.contains(part)) {
        let mut site = Site::new();
        (scene.build)(&mut site);
        let built = play(&mut site.sim);
        let early = built.lost;
        let seen = match scene.change {
            Some(change) => {
                change(&mut site);
                play(&mut site.sim)
            }
            None => built,
        };
        let mut wrong = Vec::new();
        // What's built as it can't stand may fall before anyone touches it.
        if early > 0 && scene.change.is_some() {
            wrong.push(format!("lost {early} before anything was done"));
        }
        match scene.then {
            Then::Holds if seen.fell.is_some() => wrong.push("should hold".into()),
            Then::Falls(_) if seen.fell.is_none() => wrong.push("should fall".into()),
            Then::Falls(most) if seen.over.is_none_or(|over| over > most) => wrong.push(format!("over {most:.0} s")),
            _ => {}
        }
        bad += usize::from(!wrong.is_empty());
        let over = if seen.fell.is_none() && seen.creaked.is_none() {
            "-".into()
        } else {
            seen.over.map_or(format!("not in {MOST:.0} s"), |s| format!("{s:.1} s"))
        };
        let as_it_should = if wrong.is_empty() { "yes".into() } else { format!("**no: {}**", wrong.join(", ")) };
        println!(
            "| {} | {} | {} | {over} | {} | {as_it_should} |",
            scene.name,
            seconds(seen.creaked),
            seconds(seen.fell),
            seen.lost
        );
    }
    println!("\n{bad} not as they should be");
}
