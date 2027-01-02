//! What pictures are taken of: each scene is a function that builds it. It decides all that's there, like the hour, the
//! weather, who's around and which screen is open. `picture` only decides how it's looked at.
//!
//! To picture something, write a function here, and put it in `ALL`. Only commit it if it's to be taken again.

use crate::hud::Screen;
use crate::sight::Sight;
use glam::{Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::food::{CRATE_HOLDS, Stored};
use taiga_sim::player::EYE_HEIGHT;
use taiga_sim::sleds::{Loaded, Puller, SledKind};
use taiga_sim::{Animal, Block, DAY, Forced, Input, Item, LOAD_RADIUS, Player, PlayerId, Sim, Sled, Stack};

pub struct Scene {
    pub name: &'static str,
    /// What there's to see.
    pub about: &'static str,
    /// Given how many chunks far the land has to be there.
    pub build: fn(i32) -> Result<Set, String>,
}

pub static ALL: [Scene; 1] =
    [Scene { name: "sled-team", about: "two moose pull a big sled that someone drives", build: sled_team }];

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

    fn animal(&mut self, kind: Kind, x: f32, z: f32, yaw: f32) {
        let mut animal = Animal::at(kind, self.ground(x, z));
        animal.yaw = yaw.to_radians();
        self.sim.entities.animals.push(animal);
    }

    /// Someone else, in these clothes.
    fn friend(&mut self, at: Vec3, wears: &[&str]) -> PlayerId {
        let id = PlayerId(self.sim.others().count() as u128 + 1);
        self.sim.join(id);
        self.sim.as_player(id, |sim| {
            sim.entities.me.player = Player::at(at);
            for name in wears {
                sim.entities.me.inventory.add(Item::named(name).expect("it's an item"), 1);
                sim.entities.me.inventory.send_across(0);
            }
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
        self.sim.entities.me.player.crouched = 0.0;
        self.sim.entities.me.player.pos = (eye - Vec3::Y * EYE_HEIGHT).into();
        self.sim.entities.me.player.velocity = Vec3::ZERO;
        self.sim.entities.me.player.hold_still();
    }

    /// Go on for a tick, as in a clip.
    pub fn go_on(&mut self) {
        let (who, input) = self.acts;
        // Whoever looks isn't to die of it, or time would stand still.
        self.sim.heal();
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
    let driver = set.friend(sled.pos.raw(), &["fur coat"]);
    (sled.kind, sled.seat, sled.rider) = (SledKind::BigSled, true, Some(driver));
    set.sim.entities.sleds.push(sled);
    set.sim.as_player(driver, |sim| sim.entities.me.player.seated = true);
    set.acts = (driver, Input { walk: Vec2::Y, ..Input::default() });
    (0..10).for_each(|_| set.go_on());
    Ok(set)
}
