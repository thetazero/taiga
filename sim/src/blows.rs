//! How players hit, throw and shoot. A player's own computer moves their arm and says what they do with it, or it would all
//! come late, and miss. The server does the same as soon as it hears of it, to what they saw then: see `hindsight`.

use crate::damage::Victim;
use crate::deeds::{Deed, ToldUse};
use crate::hands::{EAT_TIME, HIT_INTERVAL};
use crate::item::Item;
use crate::players::{Motion, Step};
use crate::{Input, Sim, TICK, hindsight};
use serde::{Deserialize, Serialize};

/// Seconds that the button is held to throw a spear or shoot rather than stab or hit, and after which the arm is raised.
const AIM: f32 = 0.3;
const RAISE: f32 = 0.1;
/// Seconds until a bow is drawn all the way.
const DRAW: f32 = 1.0;
/// Seconds that a swing of the arm takes: one to each sound of digging.
pub(crate) const SWING: f32 = crate::hands::DIG_SOUND;
/// How many seconds too early a client can say that its player hits, throws or shoots again, as what it says comes unevenly.
pub(crate) const EARLY: f32 = 0.35;
/// How many things a player does with their hands in a step at most: swallow, put a line away, dig and place.
const MOST_USES: usize = 4;
/// How many seconds without steps count for those that come later, as after a stall: as long as a client goes on without news.
const SAVES: f32 = crate::client::MAX_AHEAD_FAR as f32 * TICK;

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
    /// Whether the other arm swings along, to hit with a knife in each hand.
    both_swing: bool,
    /// How many seconds later than everything else it's to be drawn, as steps don't come at the same time as the news.
    #[serde(skip)]
    pub later: f32,
}

impl Arm {
    /// How long something took until it's drawn, `t` (0 to 1) of the way from the last tick to this one.
    pub fn drawn(&self, time: f32, t: f32) -> f32 {
        time - TICK * (1.0 - t) + self.later
    }

    pub fn swing(&self, t: f32) -> Option<f32> {
        self.swing.map(|time| (self.drawn(time, t) / SWING).clamp(0.0, 1.0))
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
        self.swing = None;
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
    /// The slot in hand: they may have changed it since.
    slot: usize,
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

/// A blow that a client told of.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Told {
    pub blow: Blow,
    pub from: Motion,
    /// How many ticks ago what they saw was.
    pub ago: u32,
}

/// What became of the arm in a tick.
pub(crate) struct Moved {
    /// Whether something is held that's thrown or shot with, so that nothing is dug with it.
    pub aims: bool,
    /// Whether to dig, or hit.
    pub digs: bool,
    /// Who's in reach of that.
    pub victim: Option<Victim>,
    pub blow: Option<Blow>,
}

/// How long it takes to hit, throw and shoot, so that a client can't say that its player does so more often than they can. That
/// goes by their steps, as a tick can take many at once, or none. But those take no longer than what passed here.
#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Owes {
    /// Seconds until they can hit again, and until they can have aimed again.
    hit: f32,
    aim: f32,
    /// The same until they can have eaten another mouthful.
    eat: f32,
    /// Seconds that they've dug since they were last through with something, and how much too early they were with that.
    dug: f32,
    early: f32,
    /// Seconds since they last clicked, and until they could again then.
    since: f32,
    click: f32,
    /// Seconds that passed here, and that steps didn't take yet.
    passed: f32,
}

impl Owes {
    /// So many seconds passed here.
    pub fn wait(&mut self, seconds: f32) {
        self.passed = (self.passed + seconds).min(SAVES);
    }

    /// They took a step, in which they may have dug.
    fn pay(&mut self, digs: bool) {
        // Also if nothing is owed, or that time could be saved up without a stall.
        let time = self.passed.min(TICK);
        self.passed -= time;
        self.since += time;
        [&mut self.hit, &mut self.aim, &mut self.eat].into_iter().for_each(|left| *left = (*left - time).max(0.0));
        if digs {
            self.dug += time;
        } else {
            self.early = (self.early - time).max(0.0);
            self.dug = 0.0;
        }
    }

    /// Whether they can be through with what takes this long, if they dug for so many seconds. If so, they are.
    pub fn dig(&mut self, takes: f32, dug: f32) -> bool {
        let early = (self.early + takes - dug).max(0.0);
        let may = early <= EARLY;
        if may {
            self.early = early;
        }
        may
    }

    /// Whether they can click again, so many seconds after the last time.
    pub fn can_click(&mut self, since: f32) -> bool {
        self.click = (self.click - since).max(0.0);
        self.click <= EARLY
    }

    /// They clicked, and can again after this long.
    pub fn clicked(&mut self, takes: f32) {
        self.click += takes;
    }

    /// Whether they can swallow something now that takes this long. If so, they have.
    pub fn eat(&mut self, takes: f32) -> bool {
        let may = self.eat <= EARLY;
        if may {
            self.eat += takes;
        }
        may
    }

    /// Whether they can do this now. If so, they have.
    fn allow(&mut self, what: What) -> bool {
        let (left, takes) = match what {
            What::Strike => (&mut self.hit, HIT_INTERVAL),
            What::Throw(_) => (&mut self.aim, AIM),
            What::Shoot(drawn) => (&mut self.aim, (RAISE + drawn * (DRAW - RAISE)).max(AIM)),
        };
        let may = *left <= EARLY;
        if may {
            *left += takes;
        }
        may
    }
}

impl Sim {
    /// Move the player's arm for a tick.
    pub(crate) fn move_arm(&mut self, input: &Input) -> Moved {
        self.hands.arm.until_next_hit -= TICK;
        // Without arrows, a bow is like anything else.
        let has_arrows = self.inventory.count(Item::Arrow) > 0;
        let aims_with = self.inventory.held().filter(|&held| held.is_spear() || (held == Item::Bow && has_arrows));
        let drawn = self.hands.arm.draw(1.0);
        let (stabs, throws) = aims_with.map_or((false, false), |with| self.hands.arm.take_aim(input, with));
        if aims_with.is_none() || input.use_held {
            self.hands.arm.lower();
        }
        self.hands.arm.dig_held = input.dig;
        // They aren't dug with, as the button is held to throw or shoot.
        let digs = if aims_with.is_some() { stabs } else { input.dig };
        // Going over everyone takes long, so only if it matters.
        let victim = if digs { self.victim_in_reach() } else { None };
        let strikes = victim.is_some() && self.hands.arm.until_next_hit <= 0.0;
        let what = match aims_with {
            Some(Item::Bow) if throws => Some(What::Shoot(drawn)),
            Some(spear) if throws => Some(What::Throw(spear)),
            _ => strikes.then_some(What::Strike),
        };
        let swings = if victim.is_some() { strikes } else { digs || matches!(what, Some(What::Throw(_))) };
        self.hands.arm.keep_swinging(swings);
        if strikes {
            self.hands.arm.until_next_hit = HIT_INTERVAL;
            self.hands.arm.both_swing = self.inventory.second_knife().is_some();
        }
        let blow = what.map(|what| Blow {
            what,
            slot: self.inventory.selected(),
            yaw: self.player.yaw,
            pitch: self.player.pitch,
        });
        Moved { aims: aims_with.is_some(), digs, victim, blow }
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

    /// What the player's client says that they did in these steps, which are all for this tick. Blows that come too often are
    /// left out.
    pub(crate) fn hear_deeds(&mut self, steps: &[Step]) {
        (self.blows, self.uses) = Default::default();
        let last_up = steps.iter().rposition(|step| !step.input.dig);
        let last_press = steps.array_windows().rposition(|[a, b]| b.input.use_held && !a.input.use_held);
        if last_up.is_some() {
            self.hands.let_go();
        }
        let owes = &mut self.hands.owes;
        owes.wait(TICK);
        for (i, Step { input, went, used, blow, ago }) in steps.iter().enumerate() {
            owes.pay(input.dig);
            self.blows.extend(blow.filter(|told| owes.allow(told.blow.what)));
            let Some((from, _)) = *went else { continue };
            for &used in used.iter().take(MOST_USES) {
                let (mut dug, mut since) = (0.0, 0.0);
                match used.deed {
                    Deed::Dig(_) => dug = std::mem::take(&mut owes.dug),
                    Deed::Click { .. } => since = std::mem::take(&mut owes.since),
                    Deed::Swallow { .. } if !owes.eat(EAT_TIME) => continue,
                    _ => {}
                }
                // It's by the step before the press.
                let presses_again = last_press.is_some_and(|before| before >= i);
                let lets_go = last_up > Some(i);
                self.uses.push(ToldUse { used, from, ago: *ago, dug, since, lets_go, presses_again });
            }
        }
    }

    /// The same as `deal` for what the player's client said.
    pub(crate) fn deal_told(&mut self) {
        for Told { blow, from, ago } in std::mem::take(&mut self.blows) {
            let is_right = match blow.what {
                What::Strike => true,
                What::Throw(item) => item.is_spear(),
                What::Shoot(drawn) => (0.0..=1.0).contains(&drawn) && self.inventory.count(Item::Bow) > 0,
            };
            if !is_right || !(blow.yaw + blow.pitch).is_finite() {
                continue;
            }
            let from = if from.is_near(self.player.pos) { from } else { Motion::of(&self.player) };
            let now = self.inventory.selected();
            self.inventory.select(blow.slot);
            self.standing(from, (blow.yaw, blow.pitch), |sim| sim.deal(&blow, ago));
            self.inventory.select(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::deeds::Finds;
    use crate::{Animal, made};

    /// How many of those a server believes, if a client does this every so many steps for 10 seconds, and sends `at_once` steps
    /// for each tick, in which `passes` ticks passed.
    fn believed(what: What, every: usize, at_once: usize, passes: usize) -> usize {
        let blow = Blow { what, slot: 0, yaw: 0.0, pitch: 0.0 };
        let told = Told { blow, from: Motion::of(&crate::Player::at(glam::Vec3::ZERO)), ago: 0 };
        let step = |i: usize| Step {
            input: Input::default(),
            went: None,
            used: Vec::new(),
            ago: 0,
            blow: i.is_multiple_of(every).then_some(told),
        };
        let steps: Vec<_> = (0..600).map(step).collect();
        let mut sim = made::sim(1, 1);
        let mut count = |steps: &[Step]| {
            sim.hands.owes.wait((passes - 1) as f32 * TICK);
            sim.hear_deeds(steps);
            sim.blows.len()
        };
        steps.chunks(at_once).map(&mut count).sum()
    }

    const SPEAR: What = What::Throw(Item::Spear);

    #[test]
    fn blows_count_however_many_steps_a_tick_takes() {
        for at_once in [1, 2, 60, 120] {
            let all = [(What::Strike, 30), (SPEAR, 20), (What::Shoot(1.0), 61)];
            let counts = all.map(|(what, every)| believed(what, every, at_once, at_once));
            assert_eq!(counts, [20, 30, 10], "{at_once} steps in a tick");
        }
    }

    #[test]
    fn blows_do_not_come_more_often_than_they_can() {
        // In 10 seconds, with one in each step.
        let counts = [What::Strike, SPEAR, What::Shoot(1.0)].map(|what| believed(what, 1, 1, 1));
        assert!(counts[0] <= 21 && counts[1] <= 35 && counts[2] <= 11, "{counts:?}");
        // With 30 steps in each of 20 ticks, which are a third of a second.
        let counts = [What::Strike, SPEAR, What::Shoot(1.0)].map(|what| believed(what, 30, 30, 1));
        assert!(counts.iter().all(|count| *count <= 3), "{counts:?}");
    }

    #[test]
    fn only_time_without_steps_is_saved_up() {
        let hits = |walks: bool| {
            let mut sim = made::sim(1, 1);
            let blow = Blow { what: What::Strike, slot: 0, yaw: 0.0, pitch: 0.0 };
            let told = Told { blow, from: Motion::of(&sim.player), ago: 0 };
            let step = |blow| Step { input: Input::default(), went: None, used: Vec::new(), ago: 0, blow };
            let walk = if walks { vec![step(None)] } else { Vec::new() };
            (0..300).for_each(|_| sim.hear_deeds(&walk));
            sim.hear_deeds(&vec![step(Some(told)); 300]);
            sim.blows.len()
        };
        assert_eq!(hits(true), 1);
        assert!((10..=12).contains(&hits(false)), "after a stall, all that they did counts");
    }

    #[test]
    fn digging_takes_as_long_as_it_takes_however_the_steps_come() {
        // How many layers of snow someone digs in 10 seconds, who says that they're through every so many steps.
        let dug = |every: usize, at_once: usize, takes: f32| {
            let mut owes = Owes::default();
            let mut count = 0;
            for i in 1..=600 {
                if i % at_once == 0 {
                    owes.wait(at_once as f32 * TICK);
                    for step in i + 1 - at_once..=i {
                        owes.pay(true);
                        let took = std::mem::take(&mut owes.dug);
                        if !step.is_multiple_of(every) {
                            owes.dug = took;
                        } else if owes.dig(takes, took) {
                            count += 1;
                        }
                    }
                }
            }
            count
        };
        for at_once in [1, 2, 60] {
            assert_eq!([dug(30, at_once, 0.5), dug(300, at_once, 5.0), dug(5, at_once, 0.08)], [20, 2, 120]);
        }
        // Nobody can be through any faster, but for a little at first.
        assert!(dug(1, 1, 0.5) <= 1 && dug(1, 1, 0.08) <= 10 && dug(100, 1, 5.0) == 0);
    }

    #[test]
    fn clicks_and_mouthfuls_come_no_more_often_than_they_can() {
        // How many of them count in 10 seconds, with one in every so many steps, and so many steps in each tick.
        let counts = |deed: Deed, every: usize, at_once: usize| {
            let mut sim = made::sim(1, 1);
            sim.inventory = crate::Inventory::default();
            sim.inventory.add(Item::Salt, 1);
            let (used, went) = (sim.as_use(deed), Some((Motion::of(&sim.player), 0)));
            let input = Input { use_held: true, ..Input::default() };
            let step = |i: usize| {
                let used = if i % every == every - 1 { vec![used] } else { Vec::new() };
                Step { input, went, used, blow: None, ago: 0 }
            };
            let steps: Vec<_> = (0..600).map(step).collect();
            let mut count = 0;
            for steps in steps.chunks(at_once) {
                sim.hands.owes.wait((at_once - 1) as f32 * TICK);
                sim.hear_deeds(steps);
                if matches!(deed, Deed::Swallow { .. }) {
                    count += sim.uses.len();
                    continue;
                }
                for told in std::mem::take(&mut sim.uses) {
                    if sim.hands.owes.can_click(told.since) {
                        sim.hands.owes.clicked(0.25);
                        count += 1;
                    }
                }
            }
            count
        };
        let (click, eats) = (Deed::Click { target: None, pressed: false }, Deed::Swallow { off_hand: false });
        for at_once in [1, 2, 60, 120] {
            assert_eq!([counts(click, 15, at_once), counts(eats, 60, at_once)], [40, 10], "{at_once} at once");
        }
        assert!(counts(click, 1, 1) <= 42 && counts(eats, 1, 1) <= 11);
    }

    #[test]
    fn a_spear_is_raised_while_the_line_is_yet_to_be_taken_in() {
        let raises = |slot: usize| {
            let mut sim = made::sim(1, 1);
            sim.inventory = crate::Inventory::default();
            sim.inventory.add(Item::FishingRod, 1);
            sim.inventory.add(Item::Spear, 1);
            sim.cast(0);
            sim.inventory.select(slot);
            sim.finds = Finds::ForServer;
            sim.use_hands(&Input { dig: true, ..Input::default() });
            sim.hands.takes_aim()
        };
        assert_eq!([0, 1].map(raises), [false, true]);
    }

    #[test]
    fn a_throw_right_after_fishing_counts() {
        let mut sim = made::sim(1, 1);
        sim.inventory = crate::Inventory::default();
        sim.inventory.add(Item::FishingRod, 1);
        sim.inventory.add(Item::Spear, 1);
        sim.cast(0);
        assert!(sim.line.is_some());
        sim.inventory.select(1);
        let blow = Blow { what: SPEAR, slot: 1, yaw: 0.0, pitch: 0.0 };
        sim.finds = Finds::Client;
        sim.blows = vec![Told { blow, from: Motion::of(&sim.player), ago: 0 }];
        sim.use_hands(&Input::default());
        assert!(sim.line.is_none() && sim.drops.iter().any(|drop| drop.flying));
    }

    #[test]
    fn a_hit_is_with_what_was_in_hand_then() {
        let hurts = |slot: usize| {
            let mut sim = made::sim(1, 1);
            sim.inventory = crate::Inventory::default();
            sim.inventory.add(Item::Spear, 1);
            let mut deer = Animal::at(Kind::Deer, sim.player.pos + glam::Vec3::X * 2.0);
            deer.tag = 7;
            sim.player.look_at(deer.middle());
            sim.animals.all = vec![deer];
            let (yaw, pitch) = (sim.player.yaw, sim.player.pitch);
            let blow = Blow { what: What::Strike, slot, yaw, pitch };
            sim.blows = vec![Told { blow, from: Motion::of(&sim.player), ago: 0 }];
            sim.inventory.select(1);
            sim.deal_told();
            assert_eq!(sim.inventory.selected(), 1);
            Kind::Deer.health() - sim.animals.all[0].health
        };
        assert!(hurts(0) > hurts(1) && hurts(1) > 0.0);
    }
}
