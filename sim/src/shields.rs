//! Holding up a shield. It's up for as long as the button is held, but for while they hit something, and stops what comes
//! from where they look. That knocks it down for a while, unless it was raised just in time: then it throws back whoever struck.

use crate::damage::{Damage, Harm};
use crate::openings::shoved;
use crate::players::Someone;
use crate::sound::Material;
use crate::{Input, Inventory, Item, OFF_HAND, Sim, Sound, TICK, Turn};
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Seconds that it takes to raise or lower one. It stops nothing until it's all the way up.
const RAISING: f32 = 0.15;
/// How far from where they look a hit can come from to be stopped, as the cosine of that: a bit over 65 degrees.
const FRONT: f32 = 0.4;
/// For how many seconds after it's up it's just in time. And how long it has to have been down before that, or raising it again
/// and again would do.
const IN_TIME: f32 = 0.25;
const WAS_DOWN: f32 = 0.4;

/// How a hit on one sounds.
pub(crate) const BLOCKED: Sound = Sound::Dig(Material::Wood);

/// How a shield stopped a hit.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Blocked {
    /// It was raised just in time, and shoves whoever struck this fast.
    InTime(Vec3),
    Late,
}

/// The arm with the shield. As with the other one, a client knows its own player's best.
#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Guard {
    /// Whether the button was down.
    was_down: bool,
    /// Whether it was pressed to raise the shield, and is still held, also if the shield is gone by now.
    holds: bool,
    /// How far it's up, 0 to 1, at the last tick and at this one.
    up: [f32; 2],
    /// For how many seconds it has been all the way up, or down.
    up_for: f32,
    down_for: f32,
    /// Whether it had been down for long enough as the button was pressed.
    fresh: bool,
}

impl Guard {
    /// Whether the button does nothing else until it's let go of.
    pub fn holds(&self) -> bool {
        self.holds
    }

    /// Put it down at once, as while they can't hold one up. If the button is `down` by then, it takes another press.
    pub fn put_down(&mut self, down: bool) {
        *self = Self { was_down: down, ..Self::default() };
    }

    pub fn rest(&mut self) {
        self.put_down(self.was_down);
    }

    pub fn let_go(&mut self) {
        self.holds = false;
    }

    /// How far it's up, `t` (0 to 1) of the way from the last tick to this one.
    pub fn up(&self, t: f32) -> f32 {
        self.up[0] + (self.up[1] - self.up[0]) * t
    }

    fn is_up(&self) -> bool {
        self.up[1] >= 1.0
    }

    fn is_in_time(&self) -> bool {
        self.fresh && self.is_up() && self.up_for <= IN_TIME
    }

    /// Raise or lower it for a tick. `pressed` is whether the button only just went down.
    fn go_on(&mut self, rises: bool, pressed: bool) {
        if pressed {
            self.fresh = self.down_for >= WAS_DOWN;
        }
        let step = TICK / RAISING;
        let was = self.up[1];
        self.up = [was, (was + if rises { step } else { -step }).clamp(0.0, 1.0)];
        self.up_for = if self.is_up() { self.up_for + TICK } else { 0.0 };
        self.down_for = if self.up[1] <= 0.0 { self.down_for + TICK } else { 0.0 };
    }
}

/// Whether what comes from `from`, seen from someone, hits the shield of whoever looks this way. Both are any
/// length.
fn is_in_front(look: Vec3, from: Vec3) -> bool {
    look.normalize_or_zero().dot(from.normalize_or_zero()) >= FRONT
}

/// Whether they hold up a shield that stops a hit that comes from there, seen from them.
pub(crate) fn stops(who: &Someone, from: Vec3) -> bool {
    let is_ready = who.hands.arm.guard.is_up() && who.hands.shield_rests <= 0.0 && who.inventory.shield().is_some();
    is_ready && is_in_front(who.player.look_direction(), from)
}

impl Sim {
    /// Move the arm with the shield for a tick, if they have one in hand. `told` is whether the button holds it up, if
    /// their client said so.
    pub(crate) fn move_shield(&mut self, input: &Input, told: Option<bool>) {
        self.entities.me.hands.shield_rests = (self.entities.me.hands.shield_rests - TICK).max(0.0);
        let pressed = input.use_held && !self.entities.me.hands.arm.guard.was_down;
        let has_one = self.entities.me.inventory.shield().is_some();
        let holds = input.use_held
            && match told {
                Some(told) => told,
                None if pressed => self.clicks_shield(),
                None => self.entities.me.hands.arm.guard.holds,
            };
        let rises = has_one
            && holds
            && !input.dig
            && !self.entities.me.hands.arm.hits()
            && self.entities.me.hands.shield_rests <= 0.0;
        let guard = &mut self.entities.me.hands.arm.guard;
        (guard.was_down, guard.holds) = (input.use_held, holds);
        guard.go_on(rises, pressed);
    }

    /// The slot of their shield and how much of its rest is left, 0 to 1, while a hit has knocked it down.
    pub fn shield_rests(&self) -> Option<(usize, f32)> {
        let (slot, shield) = self.entities.me.inventory.shield()?;
        let left = self.entities.me.hands.shield_rests / shield.shield_rests();
        (left > 0.0).then_some((slot, left.min(1.0)))
    }

    /// Whether they hold a shield up, which slows them down.
    pub(crate) fn is_guarding(&self) -> bool {
        self.entities.me.hands.arm.guard.is_up() && self.entities.me.inventory.shield().is_some()
    }
}

impl Turn<'_> {
    /// Stop a hit with a shield, if one is up and in its way.
    pub(crate) fn block(&mut self, damage: Damage, harm: &Harm) -> Option<Blocked> {
        let (slot, shield) = self.entities.me.inventory.shield()?;
        let from = harm.comes_from(self.entities.me.player.pos).filter(|_| damage == Damage::Physical);
        let is_stopped = |from| self.entities.me.someone(self.entities.me.id).is_some_and(|who| stops(&who, from));
        let from = from.filter(|from| is_stopped(*from))?;
        let middle = self.entities.me.player.pos + Vec3::Y;
        let in_time = self.entities.me.hands.arm.guard.is_in_time();
        self.make_noise(BLOCKED, middle);
        if in_time {
            self.make_noise(Sound::Strike, middle);
        } else {
            self.entities.me.hands.shield_rests = shield.shield_rests();
        }
        if self.entities.me.inventory.wear_in(slot, (harm.amount * 10.0).round() as u32) {
            self.make_noise(Sound::Snap, middle);
        }
        // Whoever threw something is out of its reach.
        let back = if harm.flew.is_none() { shoved(from) } else { Vec3::ZERO };
        Some(if in_time { Blocked::InTime(back) } else { Blocked::Late })
    }
}

impl Inventory {
    /// The shield that's held, and its slot: the one in the main hand, if there's one in each.
    pub fn shield(&self) -> Option<(usize, Item)> {
        let held = |i: usize| Some((i, self.slots()[i]?.0)).filter(|(_, item)| item.is_shield());
        held(self.selected()).or_else(|| held(OFF_HAND))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::Actor;
    use crate::death::Hazard;
    use crate::hands::HIT_INTERVAL;
    use crate::players::Motion;
    use crate::senses::Who;
    use crate::{Block, Metal, Point, made};

    const HOLDS: Input = Input { use_held: true, ..REST };
    const REST: Input = Input {
        walk: glam::Vec2::ZERO,
        jump: false,
        run: false,
        crouch: false,
        hop: false,
        dig: false,
        use_held: false,
        flies: 0.0,
    };

    /// Someone who looks along x at nothing, with these in their hands.
    fn holding(held: Option<Item>, off_hand: Option<Item>) -> Sim {
        let mut sim = made::sim(1, 1);
        sim.entities.me.inventory = Inventory::default();
        for (slot, item) in [(OFF_HAND, off_hand), (0, held)] {
            if let Some(item) = item {
                sim.entities.me.inventory.add(item, 1);
                sim.entities.me.inventory.swap(0, slot);
            }
        }
        sim.entities.me.player.look_along(Vec3::X);
        sim
    }

    fn hold(sim: &mut Sim, input: &Input, seconds: f32) {
        (0..(seconds / TICK).ceil() as u32).for_each(|_| sim.use_hands(input));
    }

    /// How much health a hit of 10 from there takes.
    fn hurts(sim: &mut Sim, from: Vec3) -> f32 {
        let was = sim.entities.me.player.health;
        let from = Some(sim.entities.me.player.pos + Vec3::Y + from);
        let me = Who::Player(sim.entities.me.id);
        sim.turn().hurt(Actor::Hazard(Hazard::FallingBlock), me, Harm::new(10.0, from));
        was - sim.entities.me.player.health
    }

    #[test]
    fn only_what_comes_from_the_front_is_stopped() {
        let ahead = [Vec3::X, Vec3::new(1.0, 0.0, 1.0), Vec3::new(1.0, -1.0, 0.0), Vec3::new(20.0, 3.0, -9.0)];
        assert!(ahead.into_iter().all(|from| is_in_front(Vec3::X, from)));
        let aside = [Vec3::NEG_X, Vec3::Z, Vec3::Y, Vec3::new(1.0, 0.0, 3.0), Vec3::ZERO];
        assert!(!aside.into_iter().any(|from| is_in_front(Vec3::X, from)));
        // What falls on them, if they look up.
        assert!(is_in_front(Vec3::Y, Vec3::Y));
    }

    #[test]
    fn a_shield_in_either_hand_stops_a_hit_and_is_down_for_a_while() {
        let sword = Some(Item::Tool(crate::Tool::Sword, Metal::Iron));
        for (held, off_hand) in [(Some(Item::Shield), None), (sword, Some(Item::Shield)), (None, Some(Item::Shield))] {
            let mut sim = holding(held, off_hand);
            assert_eq!(hurts(&mut sim, Vec3::X), 10.0, "it's not up yet");
            hold(&mut sim, &HOLDS, RAISING + TICK);
            assert_eq!([Vec3::X, Vec3::X].map(|from| hurts(&mut sim, from)), [0.0, 10.0], "{held:?} {off_hand:?}");
            hold(&mut sim, &HOLDS, 1.0);
            assert_eq!(hurts(&mut sim, Vec3::X), 10.0, "it's still down");
            hold(&mut sim, &HOLDS, Item::Shield.shield_rests() - 1.0 + RAISING + TICK);
            assert_eq!([Vec3::NEG_X, Vec3::X].map(|from| hurts(&mut sim, from)), [10.0, 0.0]);
            let (slot, _) = sim.entities.me.inventory.shield().unwrap();
            assert_eq!(sim.entities.me.inventory.uses_in(slot), 200);
        }
    }

    #[test]
    fn a_blow_from_right_ahead_is_stopped_also_by_who_looks_a_little_up() {
        for up in [-0.4_f32, 0.0, 0.45, 0.8] {
            let mut sim = holding(Some(Item::Shield), None);
            sim.entities.me.player.look_along(Vec3::new(up.cos(), up.sin(), 0.0));
            hold(&mut sim, &HOLDS, 1.0);
            // By the feet of whoever hits them.
            let blow = Harm::weapon(1.0, sim.entities.me.player.pos + Vec3::X, Vec3::NEG_X);
            assert!(sim.turn().block(Damage::Physical, &blow).is_some(), "{up}");
        }
    }

    #[test]
    fn one_raised_just_in_time_throws_back_who_struck_and_stays_up() {
        let meets = |down: f32, up: f32| {
            let mut sim = holding(Some(Item::Shield), None);
            hold(&mut sim, &REST, down);
            hold(&mut sim, &HOLDS, RAISING + up);
            let blow = Harm::weapon(1.0, sim.entities.me.player.pos + Vec3::X, Vec3::NEG_X);
            let met = sim.turn().block(Damage::Physical, &blow).unwrap();
            (met != Blocked::Late, sim.entities.me.hands.shield_rests <= 0.0)
        };
        assert_eq!(meets(1.0, 0.1), (true, true));
        assert_eq!(meets(1.0, 0.5), (false, false), "it was up long before");
        assert_eq!(meets(0.1, 0.1), (false, false), "raising it all the time is no use");
    }

    #[test]
    fn how_much_of_its_rest_is_left_goes_down_to_nothing() {
        let mut sim = holding(None, Some(Item::Shield));
        assert_eq!(sim.shield_rests(), None);
        sim.entities.me.hands.shield_rests = Item::Shield.shield_rests();
        assert_eq!(sim.shield_rests(), Some((OFF_HAND, 1.0)));
        hold(&mut sim, &Input::default(), Item::Shield.shield_rests() / 2.0);
        assert!(sim.shield_rests().is_some_and(|(_, left)| (left - 0.5).abs() < 0.02));
        hold(&mut sim, &Input::default(), Item::Shield.shield_rests() / 2.0 + TICK);
        assert_eq!(sim.shield_rests(), None);
    }

    #[test]
    fn the_server_goes_by_whether_a_client_raised_it() {
        for guards in [false, true] {
            let mut sim = holding(Some(Item::Shield), None);
            sim.entities.me.told_uses = true;
            let did = crate::hands::Did { guards, ..Default::default() };
            (0..30).for_each(|_| sim.use_hands_as(&HOLDS, &did, Motion::of(&sim.entities.me.player), 0));
            assert_eq!(sim.is_guarding(), guards);
        }
    }

    #[test]
    fn what_flies_is_stopped_by_the_way_it_comes_wherever_its_thrower_is() {
        let stops = |look: Vec3, way: Vec3, thrower: Vec3| {
            let mut sim = holding(Some(Item::Shield), None);
            sim.entities.me.player.look_along(look);
            hold(&mut sim, &HOLDS, 1.0);
            let blow = Harm::weapon(1.0, sim.entities.me.player.pos + thrower, way).flying(way);
            sim.turn().block(Damage::Physical, &blow).is_some()
        };
        // Their own arrow, as it comes down.
        assert!(stops(Vec3::new(0.1, 1.0, 0.0).normalize(), Vec3::NEG_Y, Vec3::ZERO));
        assert!(stops(Vec3::X, Vec3::NEG_X, Vec3::NEG_X * 5.0) && !stops(Vec3::X, Vec3::X, Vec3::X * 5.0));
    }

    #[test]
    fn it_can_be_raised_while_the_line_is_yet_to_be_taken_in() {
        let raises = |slot: usize| {
            let mut sim = holding(Some(Item::FishingRod), None);
            sim.entities.me.inventory.add(Item::Shield, 1);
            sim.cast();
            sim.entities.me.inventory.select(slot);
            // As a client does it.
            (0..30).for_each(|_| drop(sim.arm_now(&HOLDS)));
            assert!(sim.entities.me.line.is_some());
            sim.is_guarding()
        };
        assert_eq!([0, 1].map(raises), [false, true]);
    }

    #[test]
    fn it_does_not_help_against_what_is_not_a_hit() {
        let mut sim = holding(Some(Item::Shield), None);
        hold(&mut sim, &HOLDS, 1.0);
        let from: Option<Point> = Some(sim.entities.me.player.pos + Vec3::new(1.0, 1.0, 0.0));
        let harms = [(Damage::Pure, from), (Damage::Physical, None)];
        assert!(!harms.iter().any(|&(kind, from)| sim.turn().block(kind, &Harm::new(1.0, from)).is_some()));
    }

    #[test]
    fn hitting_or_letting_go_or_putting_it_away_lowers_it() {
        let mut sim = holding(None, Some(Item::Shield));
        for lowers in [Input { dig: true, ..HOLDS }, REST] {
            hold(&mut sim, &HOLDS, 1.0);
            assert!(sim.is_guarding());
            hold(&mut sim, &lowers, TICK);
            assert!(!sim.is_guarding(), "{lowers:?}");
        }
        hold(&mut sim, &HOLDS, 1.0);
        sim.entities.me.inventory.swap(OFF_HAND, 5);
        assert!(!sim.is_guarding());
    }

    #[test]
    fn it_stays_down_between_quick_hits() {
        let mut sim = holding(None, Some(Item::Shield));
        hold(&mut sim, &HOLDS, 1.0);
        let mut moose = crate::Animal::at(crate::animals::Kind::Moose, sim.entities.me.player.pos + Vec3::X * 2.0);
        moose.id = 7;
        sim.entities.me.player.look_at(moose.middle());
        sim.entities.animals = vec![moose].into();
        for _ in 0..3 {
            hold(&mut sim, &Input { dig: true, ..HOLDS }, 2.0 * TICK);
            assert!(sim.entities.me.hands.arm.hits());
            for _ in 0..(HIT_INTERVAL / TICK) as u32 {
                hold(&mut sim, &HOLDS, TICK);
                assert!(!sim.is_guarding());
            }
        }
        hold(&mut sim, &HOLDS, 1.0);
        assert!(sim.is_guarding());
    }

    #[test]
    fn a_spear_can_be_raised_and_thrown_while_the_button_for_the_shield_is_held() {
        let mut sim = holding(Some(Item::Spear), Some(Item::Shield));
        hold(&mut sim, &HOLDS, 1.0);
        hold(&mut sim, &Input { dig: true, ..HOLDS }, 0.5);
        assert!(sim.entities.me.hands.takes_aim() && !sim.is_guarding());
        hold(&mut sim, &HOLDS, TICK);
        assert!(sim.entities.me.inventory.count(Item::Spear) == 0 && sim.entities.drops.iter().any(|drop| drop.flying));
        // But pressing it keeps them from throwing.
        let mut sim = holding(Some(Item::Spear), Some(Item::Shield));
        hold(&mut sim, &Input { dig: true, ..REST }, 0.5);
        hold(&mut sim, &Input { dig: true, ..HOLDS }, TICK);
        assert!(!sim.entities.me.hands.takes_aim());
    }

    #[test]
    fn a_tame_animal_is_not_named_with_a_shield_in_hand() {
        let names = |shield: Option<Item>| {
            let mut sim = holding(None, shield);
            let mut wolf = crate::Animal::at(crate::animals::Kind::Wolf, sim.entities.me.player.pos + Vec3::X * 2.0);
            (wolf.id, wolf.life.tame) = (7, true);
            sim.entities.me.player.look_at(wolf.middle());
            sim.entities.animals = vec![wolf].into();
            sim.to_name().is_some()
        };
        assert_eq!([None, Some(Item::Shield)].map(names), [true, false]);
    }

    #[test]
    fn the_button_places_nothing_once_the_shield_is_gone() {
        let places = |raises: bool| {
            let mut sim = holding(None, None);
            for item in [Item::Block(Block::Planks), Item::Shield] {
                sim.entities.me.inventory.add(item, 1);
            }
            let floor = sim.entities.me.player.pos.floor().as_ivec3() + glam::IVec3::new(2, -1, 0);
            sim.world.set(floor, Block::Stone);
            sim.world.set(floor + glam::IVec3::Y, Block::Air);
            if raises {
                sim.entities.me.inventory.select(1);
                hold(&mut sim, &HOLDS, 0.5);
                assert!(sim.is_guarding());
            }
            sim.entities.me.inventory.select(0);
            sim.entities.me.player.look_at(floor.as_vec3() + Vec3::new(0.5, 1.0, 0.5));
            hold(&mut sim, &HOLDS, 0.5);
            sim.entities.me.inventory.count(Item::Block(Block::Planks)) == 0
        };
        assert_eq!([false, true].map(places), [true, false]);
    }

    #[test]
    fn a_click_that_does_something_else_does_not_raise_it() {
        let mut sim = holding(Some(Item::Block(Block::Planks)), Some(Item::Shield));
        let floor = sim.entities.me.player.pos.floor().as_ivec3() + glam::IVec3::new(2, -1, 0);
        sim.world.set(floor, Block::Stone);
        sim.entities.me.player.look_at(floor.as_vec3() + 0.5);
        sim.use_hands_as(&HOLDS, &Default::default(), Motion::of(&sim.entities.me.player), 0);
        assert!(!sim.entities.me.hands.arm.guard.holds());
    }

    #[test]
    fn one_that_is_up_is_slow_to_walk_with() {
        let walks = |use_held: bool| {
            let mut sim = holding(Some(Item::Shield), None);
            hold(&mut sim, &Input { use_held, ..REST }, 1.0);
            sim.notice_carried();
            sim.entities.me.player.walk_speed(&Input { run: true, use_held, ..REST })
        };
        assert!(walks(true) < 0.5 * walks(false));
    }

    #[test]
    fn a_worn_out_one_breaks() {
        let mut sim = holding(Some(Item::RimmedShield(Metal::Iron)), None);
        sim.entities.me.inventory.set_worn_in(0, u32::MAX);
        hold(&mut sim, &HOLDS, 1.0);
        assert_eq!(hurts(&mut sim, Vec3::X), 0.0);
        assert!(
            sim.entities.me.inventory.shield().is_none()
                && sim.entities.me.inventory.count(Item::Ingot(Metal::Iron)) == 1
        );
    }
}
