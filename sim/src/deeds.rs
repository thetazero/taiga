//! What players do with their hands other than hitting: dig, use what they look at or hold, eat, and pull out a fishing line.
//! A player's own computer finds out when each of that is done, and shows it at once. It tells the server, which does the
//! same if that can be, and tells everyone.

use crate::hands::Target;
use crate::players::Motion;
use crate::{ChunkPos, Input, Sim, TICK};
use glam::IVec3;
use serde::{Deserialize, Serialize};

/// How far from where the server has them a client can say that its player uses something, in blocks: some more than they
/// reach, as it's a bit ahead.
const TOLD_REACH: f32 = 12.0;

/// Something that a player did with their hands in a step, with what they held and which way they looked.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Use {
    pub(crate) deed: Deed,
    /// The slot in hand: they may have changed it since.
    slot: usize,
    yaw: f32,
    pitch: f32,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) enum Deed {
    /// Use what's looked at, or in hand. `pressed` is whether the button was only just pressed, rather than held.
    Click {
        target: Option<Target>,
        pressed: bool,
    },
    /// Be through with digging what's in a cell, or a layer of the snow there.
    Dig(IVec3),
    /// Take rocks or sticks off the ground with the button that digs.
    PickUp(IVec3),
    /// Be through with a mouthful.
    Swallow {
        off_hand: bool,
    },
    PullLine,
}

/// The same, as a client told of it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct ToldUse {
    pub used: Use,
    pub from: Motion,
    /// How many ticks ago what they saw was.
    pub ago: u32,
    /// For how many seconds they can have dug until then, and how many passed since they last clicked.
    pub dug: f32,
    pub since: f32,
    /// Whether they let go of the button that digs later in the same tick.
    pub lets_go: bool,
}

/// Who finds out what a player's hands do.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) enum Finds {
    /// It's all done right here.
    #[default]
    Here,
    /// Their client does, and says so.
    Client,
    /// This is the client.
    ForServer,
}

impl Use {
    /// The chunks that it may change something in: beds and engines are two blocks long.
    pub(crate) fn chunks(&self) -> impl Iterator<Item = ChunkPos> + use<> {
        let at = match self.deed {
            Deed::Click { target, .. } => target.map(|t| t.pos),
            Deed::Dig(pos) | Deed::PickUp(pos) => Some(pos),
            Deed::Swallow { .. } | Deed::PullLine => None,
        };
        let corners = [(-2, -2), (-2, 2), (2, -2), (2, 2)];
        at.into_iter().flat_map(move |p| corners.map(|(x, z)| ChunkPos::of_block(p.x + x, p.z + z)))
    }

    fn cells(&self) -> impl Iterator<Item = IVec3> + use<> {
        let cells = match self.deed {
            Deed::Click { target, .. } => [target.map(|t| t.pos), target.map(|t| t.front)],
            Deed::Dig(pos) | Deed::PickUp(pos) => [Some(pos), None],
            Deed::Swallow { .. } | Deed::PullLine => [None; 2],
        };
        cells.into_iter().flatten()
    }
}

impl Sim {
    /// The player does this now, as they stand and look.
    pub(crate) fn as_use(&self, deed: Deed) -> Use {
        Use { deed, slot: self.inventory.selected(), yaw: self.player.yaw, pitch: self.player.pitch }
    }

    /// Do that from there, as someone who saw the world as it was so many ticks `ago`. Returns whether a client does all of
    /// it ahead of the server.
    pub(crate) fn do_use(&mut self, used: &Use, from: Motion, ago: u32) -> bool {
        let now = self.inventory.selected();
        self.inventory.select(used.slot);
        let foreseen = self.standing(from, (used.yaw, used.pitch), |sim| sim.do_deed(used.deed, ago));
        self.inventory.select(now);
        foreseen
    }

    /// For a client: where this puts up a sign, if it does.
    pub(crate) fn sign_put_up(&mut self, used: &Use, from: Motion) -> Option<IVec3> {
        let Deed::Click { target, pressed } = used.deed else { return None };
        self.standing(from, (used.yaw, used.pitch), |sim| sim.sign_to_place(target, pressed))
    }

    /// What the player's client says that they did, as far as that can be.
    pub(crate) fn do_told_uses(&mut self) {
        for told in std::mem::take(&mut self.uses) {
            let ToldUse { mut used, from, ago, lets_go, .. } = told;
            // On a fast cart, their client can have them far behind.
            let from = if from.is_near(self.player.pos) { from } else { Motion::of(&self.player) };
            let is_far = |p: IVec3| self.player.pos.distance(p.as_vec3()) > TOLD_REACH;
            if used.cells().any(is_far) {
                // They may still eat or cast.
                let Deed::Click { target, .. } = &mut used.deed else { continue };
                *target = None;
            }
            if !(used.yaw + used.pitch).is_finite() || !self.had_time_for(&told) {
                continue;
            }
            let heard = self.noises.len();
            if self.do_use(&used, from, ago) {
                self.are_foretold(heard);
            }
            if lets_go {
                self.hands.let_go();
            }
            if let Deed::Click { pressed, .. } = used.deed {
                // Whoever presses it again and again doesn't have to wait, but has to let go of it in between.
                self.hands.owes.clicked(if pressed { 2.0 * TICK } else { self.hands.until_next_use });
            }
        }
    }

    /// The player's client makes the noises since there were this many of them by itself.
    pub(crate) fn are_foretold(&mut self, since: usize) {
        self.noises[since..].iter_mut().for_each(|noise| noise.foretold = Some(self.id));
    }

    /// Whether they took as long as it takes. For mouthfuls, `hear_deeds` sees to that.
    fn had_time_for(&mut self, told: &ToldUse) -> bool {
        let ToldUse { used, dug, since, .. } = *told;
        match used.deed {
            Deed::Dig(pos) if self.is_only_dug_there(pos) => false,
            Deed::Dig(pos) => {
                let now = self.inventory.selected();
                self.inventory.select(used.slot);
                let time = self.time_to_dig(pos);
                self.inventory.select(now);
                time.is_some_and(|time| self.hands.owes.dig(time, dug))
            }
            Deed::Click { .. } => self.hands.owes.can_click(since),
            Deed::PickUp(_) | Deed::Swallow { .. } | Deed::PullLine => true,
        }
    }

    /// The button that uses things is down, or not. What goes on for as long as it's held is over if it isn't. Returns whether
    /// it was only just pressed.
    pub(crate) fn hold(&mut self, input: &Input) -> bool {
        let hands = &mut self.hands;
        let pressed = input.use_held && !hands.use_held;
        hands.use_held = input.use_held;
        let goes_on = input.use_held && !pressed;
        hands.let_go_unless(goes_on);
        hands.is_taken &= goes_on;
        pressed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::players::Step;
    use crate::{Block, Inventory, Item, made};
    use glam::Vec3;

    /// What becomes of someone with a rod and a turnip, whose client has them this far behind, and says that they did this.
    fn done(behind: f32, slot: usize, deed: impl Fn(IVec3) -> Deed) -> (Sim, IVec3) {
        let mut sim = made::sim(1, 1);
        sim.finds = Finds::Client;
        sim.inventory = Inventory::default();
        sim.inventory.add(Item::RoastTurnip, 5);
        sim.inventory.add(Item::FishingRod, 1);
        sim.vitals.food = 20.0;
        let mut there = sim.player.clone();
        there.pos += Vec3::X * behind;
        let (from, at) = (Motion::of(&there), there.pos.floor().as_ivec3() - IVec3::Y);
        sim.world.set(at, Block::Dirt);
        let used = Use { slot, ..sim.as_use(deed(at)) };
        sim.uses = vec![ToldUse { used, from, ago: 0, dug: 10.0, since: 10.0, lets_go: false }];
        sim.do_told_uses();
        (sim, at)
    }

    #[test]
    fn who_is_ahead_of_their_client_still_eats_and_casts_but_digs_nothing_far_away() {
        for (behind, digs) in [(1.0, true), (20.0, false)] {
            let (sim, _) = done(behind, 0, |_| Deed::Swallow { off_hand: false });
            assert!(sim.vitals.food > 20.0, "{behind} behind, they eat");
            let on = |pos| Deed::Click { target: Some(Target { pos, front: pos + IVec3::Y }), pressed: true };
            assert!(done(behind, 1, on).0.line.is_some(), "{behind} behind, they cast");
            let (sim, at) = done(behind, 1, Deed::Dig);
            assert_eq!(sim.world.at(at) == Some(Block::Air), digs, "{behind} behind");
        }
    }

    #[test]
    fn who_put_the_rod_away_in_between_casts_again() {
        let mut sim = made::sim(1, 1);
        sim.finds = Finds::Client;
        sim.inventory = Inventory::default();
        sim.inventory.add(Item::FishingRod, 1);
        sim.cast(0);
        (0..30).for_each(|_| sim.tick_fishing());
        let far = |sim: &Sim| sim.line.as_ref().unwrap().pos.distance(sim.player.eye(1.0));
        assert!(far(&sim) > 1.0);
        let used = sim.as_use(Deed::Click { target: None, pressed: true });
        let from = Motion::of(&sim.player);
        sim.uses = vec![ToldUse { used, from, ago: 0, dug: 0.0, since: 10.0, lets_go: false }];
        sim.use_hands(&Input { use_held: true, ..Input::default() });
        assert!(far(&sim) < 0.1, "it's the new line");
    }

    #[test]
    fn a_client_leaves_what_came_in_the_way_to_the_server() {
        for (finds, rides) in [(Finds::ForServer, false), (Finds::Client, true)] {
            let mut sim = made::sim(1, 1);
            sim.finds = finds;
            sim.inventory = Inventory::default();
            sim.inventory.add(Item::Block(Block::Crate), 1);
            sim.sleds.push(crate::Sled::at(sim.player.pos + Vec3::NEG_Z * 1.5, 0.0));
            sim.player.look_at(sim.sleds[0].pos + Vec3::Y * 0.3);
            assert!(sim.sled_in_reach().is_some());
            let target = sim.target();
            sim.do_deed(Deed::Click { target, pressed: true }, 0);
            assert_eq!(sim.sleds[0].crates[0].is_some(), rides, "{finds:?}");
            assert_eq!(sim.inventory.count(Item::Block(Block::Crate)), u32::from(!rides), "{finds:?}");
        }
    }

    #[test]
    fn who_let_go_after_loading_something_digs_on_however_the_steps_come() {
        for (then, lifted) in [(vec![true], true), (vec![false], false), (vec![false, true], false)] {
            let mut sim = made::sim(1, 1);
            sim.finds = Finds::Client;
            sim.inventory = Inventory::default();
            let at = sim.player.pos.floor().as_ivec3() - IVec3::Y;
            sim.world.set(at, Block::Crate);
            let mut stored = crate::food::Stored::new(Item::Rock);
            stored.pile.add(crate::food::Batch { rot: 0.0, count: 3 });
            sim.crates.insert(at, stored);
            sim.sleds.push(crate::Sled::at(at.as_vec3() + Vec3::new(2.0, 1.0, 0.5), 0.0));
            let went = Some((Motion::of(&sim.player), sim.moves));
            let used = vec![sim.as_use(Deed::Dig(at))];
            let step = |dig: bool, used: Vec<Use>| Step {
                input: Input { dig, ..Input::default() },
                went,
                used,
                blow: None,
                ago: 0,
            };
            // They've dug for long enough.
            let digs = (0..120).map(|_| step(true, Vec::new()));
            let steps: Vec<_> =
                digs.chain([step(true, used)]).chain(then.iter().map(|&dig| step(dig, Vec::new()))).collect();
            sim.hands.owes.wait(3.0);
            sim.hear_deeds(&steps);
            sim.do_told_uses();
            assert!(sim.sleds[0].crates[0].is_some(), "{then:?}: it's loaded");
            assert_eq!(sim.hands.lifted(), lifted, "{then:?}");
        }
    }
}
