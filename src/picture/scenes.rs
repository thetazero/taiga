//! What pictures are taken of: each scene is a function that builds it. It decides all that's there, like the hour, the
//! weather, who's around and which screen is open. `picture` only decides how it's looked at.
//!
//! To picture something, write a function here, and put it in `ALL`. Only commit it if it's to be taken again.

use crate::edit::{self, pass};
use crate::hud::Screen;
use crate::sight::Sight;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::boats::{Boat, Fitting, Hull, Section};
use taiga_sim::food::{CRATE_HOLDS, Stored};
use taiga_sim::player::EYE_HEIGHT;
use taiga_sim::sleds::{Loaded, Puller, SledKind};
use taiga_sim::{Animal, Block, DAY, Forced, Input, Item, LOAD_RADIUS, Player, PlayerId, Sim, Sled, Stack, TICK};

pub struct Scene {
    pub name: &'static str,
    /// What there's to see.
    pub about: &'static str,
    /// Given how many chunks far the land has to be there.
    pub build: fn(i32) -> Result<Set, String>,
}

/// Those of the house are the ones on the site: `site/pictures.sh` builds it and takes them.
pub static ALL: [Scene; 9] = [
    Scene { name: "sled-team", about: "two moose pull a big sled that someone drives", build: sled_team },
    Scene { name: "rain", about: "the house from the lake, with two people in a boat", build: rain },
    Scene { name: "greenhouse", about: "the house's greenhouse in a storm", build: greenhouse },
    Scene { name: "ice", about: "two people fish through the ice by the house", build: ice },
    Scene { name: "house", about: "the house in winter, with a deer", build: house_in_winter },
    Scene { name: "house-heat", about: "how warm that is", build: house_heat },
    Scene { name: "inside", about: "two people eat in the house in a storm", build: inside },
    Scene { name: "buried", about: "someone digs the house out of deep snow", build: buried },
    Scene { name: "lights", about: "wolves look at the house at night", build: lights },
];

/// Where `site/pictures.sh` builds the house.
const HOUSE: &str = "target/house.taiga";

pub fn named(name: &str) -> Option<&'static Scene> {
    ALL.iter().find(|scene| scene.name == name)
}

/// A scene that's built. The player is who looks at it: they aren't in the picture, unless it's taken from behind them.
pub struct Set {
    pub sim: Sim,
    pub screen: Option<Screen>,
    pub sight: Sight,
    /// Where they look from, if it isn't where they stand.
    pub eye: Option<Vec3>,
    /// What goes on in a clip: who does what.
    pub acts: (PlayerId, Input),
}

impl Set {
    pub fn of(mut sim: Sim, far: i32) -> Self {
        sim.world.see_far(far);
        let acts = (sim.entities.me.id, Input::default());
        let mut set = Self { sim, screen: None, sight: Sight::default(), eye: None, acts };
        set.load();
        set
    }

    /// A world so many hours after it began, with the snow there is by then, and no wild animals.
    fn at_hour(mut sim: Sim, hour: f64, weather: &str, eye: Vec3, look: (f32, f32), far: i32) -> Result<Self, String> {
        sim.time = hour / 24.0 * DAY;
        let mut sim = Sim::load(&sim.save(), LOAD_RADIUS).map_err(|error| format!("{error:?}"))?;
        sim.animals.spawning = false;
        sim.entities.animals.clear();
        sim.forced_weather = Some(Forced::named(weather).ok_or("there's no such weather")?);
        sim.entities.me.player = Player::at(eye);
        (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (look.0.to_radians(), look.1.to_radians());
        let mut set = Self::of(sim, far);
        set.eye = Some(eye);
        set.place_eye();
        Ok(set)
    }

    /// Have all land and weather there, without time passing.
    pub fn load(&mut self) {
        self.sim.finish_far_view();
        self.sim.keep_weather();
        self.sim.finish_cover();
    }

    /// On top of what's there.
    fn ground(&mut self, x: f32, z: f32) -> Vec3 {
        self.sim.world.prepare(x.floor() as i32, z.floor() as i32).raw().with_x(x).with_z(z)
    }

    fn fill(&mut self, block: &str, from: [i32; 3], to: [i32; 3]) {
        let block = Block::named(block).unwrap_or_else(|| panic!("there's no block called {block}"));
        // From the top down, or what lies on others would drop.
        for y in (from[1]..=to[1]).rev() {
            for z in from[2]..=to[2] {
                (from[0]..=to[0]).for_each(|x| edit::put(&mut self.sim, IVec3::new(x, y, z), block));
            }
        }
    }

    fn animal(&mut self, kind: Kind, x: f32, z: f32, yaw: f32) {
        let mut animal = Animal::at(kind, self.ground(x, z));
        animal.yaw = yaw.to_radians();
        self.sim.entities.animals.push(animal);
    }

    /// Someone else, and what they wear and hold. They do that for a moment.
    fn friend(&mut self, at: Vec3, (yaw, pitch): (f32, f32), does: Input, has: &[&str]) -> PlayerId {
        let id = PlayerId(self.sim.others().count() as u128 + 1);
        self.sim.join(id);
        self.sim.as_player(id, |sim| {
            let me = &mut sim.entities.me;
            me.player = Player::at(at);
            me.player.look(yaw.to_radians(), pitch.to_radians());
            // So that they can eat.
            me.vitals.food = 50.0;
            for name in has {
                let item = Item::named(name).unwrap_or_else(|| panic!("there's no item called {name}"));
                let slot = me.inventory.slots().iter().position(Option::is_none).expect("there's room");
                me.inventory.add(item, 1);
                if taiga_sim::worn_in(item).is_some() {
                    me.inventory.send_across(slot);
                }
            }
            (0..4).for_each(|_| sim.tick(&does));
        });
        id
    }

    /// Put the player's eyes where the scene, or who takes the picture, wants them.
    pub fn place_eye(&mut self) {
        let Some(eye) = self.eye else { return };
        // From in there, all that's solid would be see-through, down to the sky under the world.
        let within = self.sim.world.at(eye.floor().as_ivec3()).filter(|b| b.is_opaque());
        let within = within.filter(|_| !self.sim.world.is_in_loose_snow(eye.into()));
        assert!(within.is_none(), "the eye at {eye} is inside a block: {within:?}");
        self.sim.entities.me.player.pos = (eye - Vec3::Y * EYE_HEIGHT).into();
        self.sim.entities.me.player.hold_still();
    }

    /// Go on for a tick, as in a clip.
    pub fn go_on(&mut self) {
        let (who, input) = self.acts;
        self.sim.as_player(who, |sim| sim.tick(&input));
        // They don't fall.
        self.place_eye();
    }
}

fn full_crate(item: Item) -> Loaded {
    let stored = Stored::of(Stack::new(item, (CRATE_HOLDS / item.weight()) as u32));
    Loaded { stored: Some(stored), chest: None, ..Default::default() }
}

fn sled_team(far: i32) -> Result<Set, String> {
    let mut set =
        Set::at_hour(Sim::new(1, LOAD_RADIUS), 12.0, "clear", Vec3::new(6.0, 66.0, -9.5), (-145.0, -22.0), far)?;
    set.sim.clear_trees(0, 0, 24);
    set.sim.world.add_snow(3.0);
    // They go to -z.
    let mut sled = Sled::at(set.ground(0.5, 0.5), 0.0);
    // The seat takes the room of two crates.
    sled.crates.iter_mut().skip(2).take(4).for_each(|place| *place = Some(full_crate(Item::Block(Block::SpruceLog))));
    for (x, id) in [(-1.0, u32::MAX), (2.0, u32::MAX - 1)] {
        set.animal(Kind::Moose, x, -4.5, 0.0);
        let moose = set.sim.entities.animals.last_mut().expect("it was just put there");
        (moose.life.tame, moose.life.id) = (true, id);
        sled.ropes.push(Puller::Animal(id));
    }
    let driver = set.friend(sled.pos.raw(), (0.0, 0.0), Input::default(), &["fur coat"]);
    (sled.kind, sled.seat, sled.rider) = (SledKind::BigSled, true, Some(driver));
    set.sim.entities.sleds.push(sled);
    set.sim.as_player(driver, |sim| sim.entities.me.player.seated = true);
    set.acts = (driver, Input { walk: Vec2::Y, ..Input::default() });
    (0..10).for_each(|_| set.go_on());
    Ok(set)
}

/// The house on the site at some hour.
fn house(hour: f64, weather: &str, eye: [f32; 3], look: (f32, f32), far: i32) -> Result<Set, String> {
    let sim = edit::open(HOUSE).map_err(|error| format!("{error}: site/pictures.sh builds the house"))?;
    Set::at_hour(sim, hour, weather, eye.into(), look, far)
}

/// Let things settle, and smoke rise.
fn settle(set: &mut Set) {
    let time = set.sim.time;
    pass(&mut set.sim, 60.0);
    set.sim.time = time;
    set.place_eye();
}

/// By winter, torches have burned down, and someone has shoveled the deck and the steps.
fn winter(set: &mut Set) {
    set.fill("air", [256, 55, 513], [258, 58, 530]);
    set.fill("air", [259, 55, 519], [259, 58, 521]);
    (0..6).for_each(|i| set.fill("air", [260 + i, 55 - i, 519], [260 + i, 57 - i, 521]));
    [512, 518, 522, 531].into_iter().for_each(|z| set.fill("lit torch", [259, 56, z], [259, 56, z]));
    for x in [265, 271, 277, 283] {
        [518, 522].into_iter().for_each(|z| set.fill("lit torch", [x, 51, z], [x, 51, z]));
    }
    for y in [57, 60] {
        set.fill("lit torch on a wall to the north", [254, y, 518], [254, y, 518]);
        set.fill("lit torch on a wall to the south", [254, y, 522], [254, y, 522]);
    }
}

fn rain(far: i32) -> Result<Set, String> {
    let mut set = house(12.5, "rain", [283.0, 52.5, 505.0], (-115.0, 7.0), far)?;
    settle(&mut set);
    let seat = Some(Fitting::Seat);
    let fish = Item::named("medium raw fish").ok_or("there's no such fish")?;
    let cargo = [Item::Block(Block::SpruceLog), fish].map(|item| Some(Fitting::Crate(full_crate(item))));
    let [logs, fish] = cargo;
    let mut boat = Boat::at(
        set.sim.world.place_to_float(Vec2::new(271.0, 513.0).into()).ok_or("there's no water")?,
        -70f32.to_radians(),
    );
    boat.sections = [vec![None], vec![seat.clone(), None], vec![logs, fish], vec![seat.clone(), seat]]
        .into_iter()
        .map(|blocks| {
            let mut section = Section { width: blocks.len(), hull: Some(Hull::Wood), ..Default::default() };
            section.room.iter_mut().zip(blocks).for_each(|(room, what)| *room = what);
            section
        })
        .collect();
    for (z, has, at) in [(510.0, &["fur coat"][..], (1, 0)), (512.0, &["fur hat", "leather coat"], (3, 1))] {
        let on = set.ground(270.0, z);
        boat.rowers.push((set.friend(on, (0.0, 0.0), Input::default(), has), at));
    }
    set.sim.entities.boats.push(boat);
    set.go_on();
    Ok(set)
}

fn greenhouse(far: i32) -> Result<Set, String> {
    let mut set = house(446.0, "storm", [248.0, 57.0, 512.6], (4.0, -10.0), far)?;
    winter(&mut set);
    settle(&mut set);
    let has = ["leather coat", "leather trousers", "turnip"];
    set.friend(Vec3::new(248.6, 55.0, 506.5), (180.0, -10.0), Input::default(), &has);
    Ok(set)
}

fn ice(far: i32) -> Result<Set, String> {
    let mut set = house(425.6, "snow", [281.5, 51.2, 505.5], (-119.0, 1.0), far)?;
    winter(&mut set);
    set.fill("thick ice", [266, 48, 503], [284, 48, 516]);
    set.fill("air", [266, 49, 503], [284, 52, 516]);
    settle(&mut set);
    // A hole in it, with little snow around.
    set.fill("air", [266, 49, 503], [284, 52, 516]);
    set.fill("2 snow layers", [266, 49, 503], [284, 49, 516]);
    set.fill("air", [272, 49, 507], [277, 49, 512]);
    set.fill("lit torch", [277, 49, 512], [277, 49, 512]);
    set.fill("water", [274, 48, 509], [275, 48, 510]);
    let furs = ["fur hat", "fur coat", "fur trousers", "fishing rod", "small raw meat"];
    let leather = ["leather coat", "leather trousers", "fishing rod", "small raw meat"];
    for (at, yaw, has) in [([273.0, 49.0, 509.8], 90.0, &furs[..]), ([275.0, 49.0, 511.9], 0.0, &leather)] {
        let who = set.friend(at.into(), (yaw, -40.0), Input::default(), has);
        set.sim.as_player(who, |sim| {
            sim.tick(&Input { use_held: true, ..Default::default() });
            (0..(2.0 / TICK) as u32).for_each(|_| sim.tick(&Input::default()));
        });
    }
    Ok(set)
}

fn house_in_winter(far: i32) -> Result<Set, String> {
    let mut set = house(424.0, "light snow", [274.0, 55.0, 507.0], (-121.0, 9.0), far)?;
    winter(&mut set);
    settle(&mut set);
    set.animal(Kind::Deer, 262.0, 505.0, 120.0);
    Ok(set)
}

fn house_heat(far: i32) -> Result<Set, String> {
    Ok(Set { sight: Sight::Thermal, ..house_in_winter(far)? })
}

fn inside(far: i32) -> Result<Set, String> {
    let mut set = house(452.0, "storm", [252.5, 57.0, 516.6], (-144.0, -12.0), far)?;
    winter(&mut set);
    settle(&mut set);
    let eats = Input { use_held: true, ..Input::default() };
    set.friend(Vec3::new(247.6, 55.0, 522.5), (-132.0, -37.0), eats, &["linen shirt", "leather trousers"]);
    let furs = ["fur hat", "fur coat", "fur trousers", "fur boots"];
    set.friend(Vec3::new(249.3, 55.0, 520.8), (145.0, -28.0), eats, &furs);
    Ok(set)
}

fn buried(far: i32) -> Result<Set, String> {
    let mut set = house(446.0, "clear", [274.0, 57.0, 507.0], (-118.0, 5.0), far)?;
    set.sim.world.add_snow(30.0);
    settle(&mut set);
    let digs = Input { dig: true, ..Input::default() };
    let at = set.ground(265.0, 513.0);
    set.friend(at, (-120.0, -20.0), digs, &["fur coat", "fur trousers", "fur boots", "fur hat", "stone shovel"]);
    Ok(set)
}

fn lights(far: i32) -> Result<Set, String> {
    let mut set = house(338.0, "clear", [284.0, 52.5, 562.0], (-42.0, 24.0), far)?;
    winter(&mut set);
    settle(&mut set);
    for (x, z, yaw) in [(280.0, 555.0, -40.0), (276.0, 556.0, -10.0), (281.5, 551.0, -70.0)] {
        set.animal(Kind::Wolf, x, z, yaw);
    }
    Ok(set)
}
