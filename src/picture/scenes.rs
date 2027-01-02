//! What pictures are taken of: each scene is a function that builds it, in a world of its own. It decides all that's
//! there, like the hour, the weather, who's around and which screen is open. `picture` only decides how it's looked at.
//!
//! To add one, write a function, and put it in `ALL`.

use crate::hud::Screen;
use crate::screenshot::{know_weather, pass};
use crate::staging::full_crate;
use glam::{Vec2, Vec3};
use std::time::Duration;
use taiga_sim::animals::Kind;
use taiga_sim::kills::{Grip, Kill};
use taiga_sim::sleds::{Puller, SledKind};
use taiga_sim::young::Life;
use taiga_sim::{
    Animal, Block, DAY, Input, Item, LOAD_RADIUS, Origin, Player, PlayerId, Sim, Sled, TICK, player::EYE_HEIGHT,
};

pub struct Scene {
    pub name: &'static str,
    /// What there's to see.
    pub about: &'static str,
    /// Given how many chunks far the land has to be there.
    pub build: fn(i32) -> Set,
}

pub const ALL: [Scene; 4] = [
    Scene {
        name: "sled-team",
        about: "two moose pull a big sled with crates, and someone drives it",
        build: sled_team,
    },
    Scene { name: "dragon-kill", about: "an ice dragon flies home with a deer in its claws", build: dragon_kill },
    Scene { name: "angry-bees", about: "a bees' nest that was just robbed", build: angry_bees },
    Scene { name: "shield-rests", about: "the hotbar, with a shield that just took a hit", build: shield_rests },
];

pub fn named(name: &str) -> Option<&'static Scene> {
    ALL.iter().find(|scene| scene.name == name)
}

/// A scene that's built. The player is who looks at it: they aren't in the picture, unless it's taken from behind them.
pub struct Set {
    pub sim: Sim,
    pub screen: Option<Screen>,
    /// Where they look from, if it isn't where they stand.
    pub eye: Option<Vec3>,
    /// What goes on in a clip: who does what.
    pub acts: (PlayerId, Input),
}

impl Set {
    /// A world that's there already.
    pub fn of(mut sim: Sim, far: i32) -> Self {
        know_weather(&mut sim);
        sim.world.see_far(far);
        let acts = (sim.entities.me.id, Input::default());
        let mut set = Self { sim, screen: None, eye: None, acts };
        set.load();
        set
    }

    /// New land, so many hours after the world began, with the snow there is by then, and no animals.
    fn new(seed: u32, hour: f64, (x, z): (i32, i32), far: i32) -> Self {
        let mut sim = Sim::new(Origin::from(seed), LOAD_RADIUS);
        sim.time = hour / 24.0 * DAY;
        let mut sim = Sim::load(&sim.save(), LOAD_RADIUS).expect("what was just saved can be loaded");
        sim.entities.me.player = Player::at(sim.world.prepare(x, z));
        sim.animals.spawning = false;
        sim.entities.animals.clear();
        let mut set = Self::of(sim, far);
        set.sim.time = hour / 24.0 * DAY;
        know_weather(&mut set.sim);
        set
    }

    /// Let time pass until all land is there.
    fn load(&mut self) {
        loop {
            pass(&mut self.sim, TICK);
            if self.sim.world.is_settled() {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.sim.finish_far_view();
    }

    /// On top of what's there.
    fn ground(&mut self, at: Vec2) -> Vec3 {
        let y = self.sim.world.prepare(at.x.floor() as i32, at.y.floor() as i32).y;
        Vec3::new(at.x, y, at.y)
    }

    /// Look at something from somewhere.
    fn look(&mut self, from: Vec3, at: Vec3) {
        self.eye = Some(from);
        self.sim.entities.me.player.look_along((at - from).normalize());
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

fn sled_team(far: i32) -> Set {
    let middle = Vec2::new(264.5, 524.5);
    let mut set = Set::new(1, 12.0, (264, 524), far);
    set.sim.clear_trees(264, 524, 24);
    set.sim.world.add_snow(3.0);
    set.load();
    let driver = PlayerId(1);
    set.sim.join(driver);
    // They go to -z.
    let mut sled = Sled::at(set.ground(middle), 0.0);
    (sled.kind, sled.seat, sled.rider) = (SledKind::BigSled, true, Some(driver));
    // The seat takes the room of two.
    for place in sled.crates.iter_mut().skip(2).take(4) {
        *place = Some(full_crate(Item::Block(Block::SpruceLog)));
    }
    for (i, x) in [-1.2, 1.2].into_iter().enumerate() {
        let at = set.ground(middle + Vec2::new(x, -5.0));
        let mut moose = Animal::at(Kind::Moose, at);
        // Nobody else is called that.
        (moose.life.tame, moose.life.id) = (true, u32::MAX - i as u32);
        sled.ropes.push(Puller::Animal(moose.life.id));
        set.sim.entities.animals.push(moose);
    }
    let at = sled.pos;
    set.sim.entities.sleds.push(sled);
    set.sim.as_player(driver, |sim| {
        sim.entities.me.player = Player::at(at.raw());
        (sim.entities.me.player.seated, sim.entities.me.player.yaw) = (true, 0.0);
    });
    set.acts = (driver, Input { walk: Vec2::Y, ..Input::default() });
    (0..10).for_each(|_| set.go_on());
    let at = at.raw();
    set.look(at + Vec3::new(7.0, 3.5, -8.0), at + Vec3::new(0.0, 0.8, -2.5));
    set
}

fn dragon_kill(far: i32) -> Set {
    let mut set = Set::new(1, 12.0, (264, 524), far);
    let at = set.ground(Vec2::new(264.5, 524.5)) + Vec3::Y * 22.0;
    let mut dragon = Animal::at(Kind::IceDragon, at);
    dragon.life = Life::aged(100.0);
    dragon.health = dragon.life.health(Kind::IceDragon);
    dragon.airborne = 1.0;
    dragon.hold_still();
    let mut deer = Animal::at(Kind::Deer, at);
    (deer.health, deer.dead_for, deer.yaw) = (0.0, 10.0, 1.2);
    deer.pos = dragon.in_claws(&deer);
    deer.hold_still();
    dragon.kill = Some(Kill::seen(Grip::Held));
    set.sim.entities.animals.push(deer);
    set.sim.entities.animals.push(dragon);
    set.look(at + Vec3::new(13.0, -3.0, -13.0), at);
    set
}

fn angry_bees(far: i32) -> Set {
    let mut set = Set::new(1, 12.0, (264, 524), far);
    let sim = &mut set.sim;
    let player = sim.entities.me.player.pos;
    let world = &sim.around.world;
    let hives = sim.around.hives.iter_mut().filter(|h| !h.gone && world.at(h.place).is_some_and(Block::is_hive));
    let near = hives.min_by(|a, b| a.middle().distance(player).total_cmp(&b.middle().distance(player)));
    let hive = near.expect("there's a bees' nest");
    hive.angry = 20.0;
    let (middle, side) = (hive.middle().raw(), hive.side.as_vec3());
    let away = side.cross(Vec3::Y) * 0.5 - side;
    set.look(middle + away.normalize() * 4.0 - Vec3::Y * 1.2, middle);
    pass(&mut set.sim, 1.0);
    set
}

fn shield_rests(far: i32) -> Set {
    let mut set = Set::new(1, 12.0, (264, 524), far);
    let me = &mut set.sim.entities.me;
    me.inventory.add(Item::named("shield").expect("there are shields"), 1);
    me.inventory.swap_hands();
    me.inventory.add(Item::named("copper sword").expect("there are swords"), 1);
    me.hands.shield_rests = 2.0;
    set.screen = Some(Screen::Playing);
    set
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_have_names_of_their_own() {
        for scene in &ALL {
            assert!(std::ptr::eq(named(scene.name).unwrap(), scene), "two are called {}", scene.name);
        }
    }
}
