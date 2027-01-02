//! How players hit, throw and shoot. A player's own computer moves their arm and says what they do with it, or it would all
//! come late, and miss. The server does the same as soon as it hears of it, to what they saw then: see `hindsight`.

use crate::hands::HIT_INTERVAL;
use crate::item::Item;
use crate::limits::Doing;
use crate::players::Motion;
use crate::senses::Who;
use crate::shields::Guard;
use crate::{Input, Sim, TICK, Tool, hindsight};
use serde::{Deserialize, Serialize};

/// Seconds that the button is held to throw a spear or shoot rather than stab or hit, and after which the arm is raised.
const AIM: f32 = 0.3;
const RAISE: f32 = 0.1;
/// Seconds until a bow is drawn all the way.
const DRAW: f32 = 1.0;
/// Seconds that a swing of the arm takes: one to each sound of digging.
pub(crate) const SWING: f32 = crate::hands::DIG_SOUND;

/// A strike with what's in hand, at someone or at nobody, as it's seen. It begins as the button is pressed, and that's also when it
/// hits.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stroke {
    /// Seconds since it began.
    time: f32,
    pub with: Option<Item>,
    /// Whether it meets someone.
    pub hits: bool,
    /// Whether it's another one than the last, as those go from side to side.
    pub is_second: bool,
}

/// Seconds after which a stroke is over, however long it's seen to take: until they can hit again.
pub const STROKE: f32 = HIT_INTERVAL;

/// The arm that hits, throws and shoots. A client has its own player's right away, and only hears of those of others.
#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Arm {
    /// Whether the button was down.
    pub dig_held: bool,
    /// Seconds that a spear has been held ready to throw, or a bow has been drawn, if it is.
    aim: Option<f32>,
    /// Which of those it is.
    aims_with: Option<Item>,
    pub until_next_hit: f32,
    /// Seconds since it began to swing, if it's swinging.
    swing: Option<f32>,
    pub stroke: Option<Stroke>,
    /// Whether the next of those is the second of two.
    next_is_second: bool,
    /// Whether the other arm swings along, to hit with a knife in each hand.
    both_swing: bool,
    pub guard: Guard,
    /// How many seconds later than everything else it's to be drawn, as steps don't come at the same time as the news.
    #[serde(skip)]
    pub later: f32,
}

impl Arm {
    /// Whether it's hitting something, or only just did.
    pub fn hits(&self) -> bool {
        self.swing.is_some() || self.until_next_hit > 0.0
    }

    /// How long something took until it's drawn, `t` (0 to 1) of the way from the last tick to this one.
    fn drawn(&self, time: f32, t: f32) -> f32 {
        time - TICK * (1.0 - t) + self.later
    }

    pub fn swing(&self, t: f32) -> Option<f32> {
        self.swing.map(|time| (self.drawn(time, t) / SWING).clamp(0.0, 1.0))
    }

    /// The stroke that it's at, if it is, and how many seconds that has been.
    pub fn stroke(&self, t: f32) -> Option<(Stroke, f32)> {
        self.stroke.map(|stroke| (stroke, self.drawn(stroke.time, t).max(0.0)))
    }

    /// Go on with a stroke for a tick, unless something else is in hand by now, and begin one if it's `due`: whether that hits.
    /// `pressed` is whether the button just was.
    fn go_on_striking(&mut self, with: Option<Item>, due: Option<bool>, pressed: bool) {
        let goes_on = |stroke: Stroke| Stroke { time: stroke.time + TICK, ..stroke };
        self.stroke = self.stroke.map(goes_on).filter(|stroke| stroke.with == with && stroke.time < STROKE);
        // One that hits nobody doesn't keep the next from hitting, nor does it begin while another is still to be seen.
        let is_free = self.stroke.is_none_or(|stroke| pressed && stroke.time > SWING);
        if let Some(hits) = due.filter(|hits| *hits || is_free) {
            self.stroke = Some(Stroke { time: 0.0, with, hits, is_second: self.next_is_second });
            self.next_is_second = !self.next_is_second;
        }
    }

    pub fn both_swing(&self) -> bool {
        self.both_swing
    }

    fn raised(&self, t: f32, until: f32) -> f32 {
        self.aim.map_or(0.0, |time| ((self.drawn(time, t) - RAISE) / (until - RAISE)).clamp(0.0, 1.0))
    }

    /// How far it's raised to throw, 0 to 1.
    pub fn aim(&self, t: f32) -> f32 {
        self.raised(t, AIM)
    }

    /// How far the bow is drawn, 0 to 1.
    pub fn draw(&self, t: f32) -> f32 {
        self.raised(t, DRAW)
    }

    pub fn takes_aim(&self) -> bool {
        self.aim.is_some()
    }

    pub fn lower(&mut self) {
        self.aim = None;
    }

    pub fn hold_still(&mut self) {
        (self.swing, self.stroke) = (None, None);
        self.guard.rest();
        self.lower();
    }

    /// With a spear, or a bow and arrows. Returns whether to stab or hit, and whether to throw it or shoot.
    fn take_aim(&mut self, input: &Input, with: Item) -> (bool, bool) {
        if self.aims_with.replace(with) != Some(with) {
            self.lower();
        }
        if input.dig {
            self.aim = match self.aim {
                _ if !self.dig_held => Some(0.0),
                aim => aim.map(|time| time + TICK),
            };
            return (false, false);
        }
        // Float sums fall a little short.
        self.aim.take().map_or((false, false), |time| (time < AIM - TICK / 2.0, time >= AIM - TICK / 2.0))
    }

    /// `again` is whether to start over once it's done.
    pub fn keep_swinging(&mut self, again: bool) {
        self.swing = go_on(self.swing).or_else(|| {
            self.both_swing = false;
            again.then_some(0.0)
        });
    }
}

/// How far a swing is after another tick, unless it's done.
pub(crate) fn go_on(swing: Option<f32>) -> Option<f32> {
    swing.map(|time| time + TICK).filter(|time| *time < SWING)
}

/// Something that a player does with their arm in a step, and which way they looked.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Blow {
    pub(crate) what: What,
    yaw: f32,
    pitch: f32,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) enum What {
    /// Hit whoever is in reach.
    Strike,
    /// Throw this spear.
    Throw(Item),
    /// With the bow drawn this far, 0 to 1.
    Shoot(f32),
}

/// What became of the arm in a tick.
pub(crate) struct Moved {
    /// Whether something is held that's thrown or shot with, so that nothing is dug with it.
    pub aims: bool,
    /// Whether to dig, or hit.
    pub digs: bool,
    /// Who's in reach of that.
    pub victim: Option<Who>,
    pub blow: Option<Blow>,
}

impl Sim {
    /// Move the player's arm for a tick. `guards` is whether the button holds up a shield, if their client said so.
    pub(crate) fn move_arm(&mut self, input: &Input, guards: Option<bool>) -> Moved {
        self.entities.me.hands.arm.until_next_hit -= TICK;
        let pressed = input.dig && !self.entities.me.hands.arm.dig_held;
        let held_shield = self.entities.me.hands.arm.guard.holds();
        self.move_shield(input, guards);
        // Without arrows, a bow is like anything else.
        let has_arrows = self.entities.me.inventory.count(Item::Arrow) > 0;
        let aims_with =
            self.entities.me.inventory.held().filter(|&held| held.is_spear() || (held == Item::Bow && has_arrows));
        let drawn = self.entities.me.hands.arm.draw(1.0);
        let (stabs, throws) = aims_with.map_or((false, false), |with| self.entities.me.hands.arm.take_aim(input, with));
        // Pressing the other button does that, but not holding up a shield with it since before.
        let keeps_shield = held_shield && self.entities.me.hands.arm.guard.holds();
        if aims_with.is_none() || (input.use_held && !keeps_shield) {
            self.entities.me.hands.arm.lower();
        }
        self.entities.me.hands.arm.dig_held = input.dig;
        // They aren't dug with, as the button is held to throw or shoot.
        let digs = if aims_with.is_some() { stabs } else { input.dig };
        // Going over everyone takes long, so only if it matters.
        let victim = if digs { self.victim_in_reach() } else { None };
        let strikes = victim.is_some() && self.entities.me.hands.arm.until_next_hit <= 0.0;
        let what = match aims_with {
            Some(Item::Bow) if throws => Some(What::Shoot(drawn)),
            Some(spear) if throws => Some(What::Throw(spear)),
            _ => strikes.then_some(What::Strike),
        };
        let swings = if victim.is_some() { strikes } else { digs || matches!(what, Some(What::Throw(_))) };
        self.entities.me.hands.arm.keep_swinging(swings);
        if strikes {
            self.entities.me.hands.arm.until_next_hit = HIT_INTERVAL;
            self.entities.me.hands.arm.both_swing = self.entities.me.inventory.second_knife().is_some();
        }
        // At nobody, only with a tool, and where it has nothing to dig.
        let held = self.entities.me.inventory.held();
        let misses = || {
            let tool = if digs && victim.is_none() { held.and_then(Item::tool) } else { None };
            tool.is_some_and(|tool| matches!(tool, Tool::Sword | Tool::Spear) || self.target().is_none())
        };
        let due = if strikes { Some(true) } else { misses().then_some(false) };
        self.entities.me.hands.arm.go_on_striking(held, due, pressed || stabs);
        let blow =
            what.map(|what| Blow { what, yaw: self.entities.me.player.yaw, pitch: self.entities.me.player.pitch });
        Moved { aims: aims_with.is_some(), digs, victim, blow }
    }

    /// For a client, after each step: the same, as far as its player can.
    pub(crate) fn arm_now(&mut self, input: &Input) -> Option<Moved> {
        if !self.is_up() || self.entities.me.sleep.is_some() || self.entities.me.player.is_on_face() {
            self.entities.me.hands.arm = Arm { dig_held: input.dig, ..Arm::default() };
            self.entities.me.hands.arm.guard.put_down(input.use_held);
            return None;
        }
        // The server takes it in once the rod isn't in hand, but that's yet to be told.
        if self.is_fishing() {
            // That only pulls it out.
            self.entities.me.hands.arm.dig_held = input.dig;
            self.entities.me.hands.arm.keep_swinging(false);
            self.entities.me.hands.arm.guard.put_down(input.use_held);
            return None;
        }
        Some(self.move_arm(input, None))
    }

    /// Do what the player does, to what they saw so many ticks ago.
    pub(crate) fn deal(&mut self, blow: &Blow, ago: u32) {
        match blow.what {
            What::Strike => {
                if let Some(victim) = self.victim_seen(ago.min(hindsight::MOST)) {
                    self.strike(victim);
                }
            }
            What::Throw(item) => self.throw_spear(item, ago),
            What::Shoot(drawn) => self.shoot(drawn, ago),
        }
    }

    /// The same as `deal` for what the player's client said, if that can be.
    pub(crate) fn deal_told(&mut self, blow: &Blow, from: Motion, ago: u32) {
        let (is_right, (doing, takes)) = match blow.what {
            What::Strike => (true, (Doing::Hit, HIT_INTERVAL)),
            What::Throw(item) => (item.is_spear(), (Doing::Aim, AIM)),
            What::Shoot(drawn) => {
                let has_bow = self.entities.me.inventory.held() == Some(Item::Bow);
                let takes = (RAISE + drawn * (DRAW - RAISE)).max(AIM);
                (has_bow && (0.0..=1.0).contains(&drawn), (Doing::Aim, takes))
            }
        };
        let way = (blow.yaw, blow.pitch);
        if is_right && (way.0 + way.1).is_finite() && self.entities.me.hands.limits.allow(doing, takes) {
            self.standing(from, way, |sim| sim.deal(blow, ago));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::hands::Did;
    use crate::metal::Metal;
    use crate::{Action, Animal, made};

    #[test]
    fn a_spear_is_raised_while_the_line_is_yet_to_be_taken_in() {
        let raises = |slot: usize| {
            let mut sim = made::sim(1, 1);
            sim.entities.me.inventory = crate::Inventory::default();
            sim.entities.me.inventory.add(Item::FishingRod, 1);
            sim.entities.me.inventory.add(Item::Spear, 1);
            sim.cast();
            sim.entities.me.inventory.select(slot);
            sim.arm_now(&Input { dig: true, ..Input::default() });
            sim.entities.me.hands.takes_aim()
        };
        assert_eq!([0, 1].map(raises), [false, true]);
    }

    #[test]
    fn strokes_go_from_side_to_side_and_end_with_what_they_are_with() {
        let (sword, axe) = (Some(Item::Tool(Tool::Sword, Metal::Iron)), Some(Item::Tool(Tool::Axe, Metal::Iron)));
        let mut arm = Arm::default();
        let mut go_on = |with: Option<Item>, due: Option<bool>, pressed: bool| {
            arm.go_on_striking(with, due, pressed);
            arm.stroke
        };
        let first = go_on(sword, Some(true), true).unwrap();
        assert!(first.hits && first.time == 0.0 && !first.is_second, "the first is from where it's held");
        assert!(go_on(sword, Some(false), false).unwrap().hits, "the button is held, and it's yet to be seen");
        let second = go_on(sword, Some(true), false).unwrap();
        assert!(second.time == 0.0 && second.is_second != first.is_second);
        assert_eq!(go_on(axe, None, false), None, "it isn't gone on with by what's taken in hand next");

        let missed = |stroke: Option<Stroke>| stroke.filter(|stroke| !stroke.hits).map(|stroke| stroke.time);
        assert_eq!(missed(go_on(axe, Some(false), true)), Some(0.0));
        (0..(SWING / TICK) as u32 + 2).for_each(|_| _ = go_on(axe, None, false));
        assert!(missed(go_on(axe, Some(false), false)) > Some(SWING));
        assert_eq!(missed(go_on(axe, Some(false), true)), Some(0.0), "every click is seen");
    }

    #[test]
    fn a_throw_right_after_fishing_counts() {
        let mut sim = made::sim(1, 1);
        sim.entities.me.inventory = crate::Inventory::default();
        sim.entities.me.inventory.add(Item::FishingRod, 1);
        sim.entities.me.inventory.add(Item::Spear, 1);
        sim.cast();
        assert!(sim.entities.me.line.is_some());
        sim.entities.me.inventory.select(1);
        let blow = Blow { what: What::Throw(Item::Spear), yaw: 0.0, pitch: 0.0 };
        sim.entities.me.told_uses = true;
        let from = Motion::of(&sim.entities.me.player);
        sim.use_hands_as(&Input::default(), &Did { blow: Some(blow), ..Did::default() }, from, 0);
        assert!(sim.entities.me.line.is_none() && sim.entities.drops.iter().any(|drop| drop.flying));
    }

    #[test]
    fn a_hit_is_with_what_was_in_hand_then() {
        let hurts = |spear_first: bool| {
            let mut sim = made::sim(1, 1);
            sim.entities.me.inventory = crate::Inventory::default();
            sim.entities.me.inventory.add(Item::Spear, 1);
            let mut deer = Animal::at(Kind::Deer, sim.entities.me.player.pos + glam::Vec3::X * 2.0);
            deer.id = 7;
            sim.entities.me.player.look_at(deer.middle());
            sim.entities.animals = vec![deer].into();
            let blow =
                Blow { what: What::Strike, yaw: sim.entities.me.player.yaw, pitch: sim.entities.me.player.pitch };
            let (went, moves) = (Motion::of(&sim.entities.me.player), sim.entities.me.moves);
            let step =
                Action::Step { input: Input::default(), went, moves, did: Did { blow: Some(blow), ..Did::default() } };
            let change = Action::Move(crate::Move::Select(1));
            // Both come in the same tick.
            let both = if spear_first { [step, change] } else { [change, step] };
            both.iter().for_each(|action| sim.act(action));
            sim.entities.me.told_uses = true;
            sim.do_steps();
            assert_eq!(sim.entities.me.inventory.selected(), 1);
            Kind::Deer.health() - sim.entities.animals[0].health
        };
        assert!(hurts(true) > hurts(false) && hurts(false) > 0.0);
    }
}
