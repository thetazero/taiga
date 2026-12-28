//! What players do with their hands other than hitting: dig, use what they look at or hold, eat, and pull out a fishing line.
//! A player's own computer finds out when each of that is done, and shows it at once. It tells the server, which does the
//! same if that can be, and tells everyone.

use crate::hands::Target;
use crate::players::Motion;
use crate::{ChunkPos, Input, Sim, TICK};
use glam::IVec3;
use serde::{Deserialize, Serialize};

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
    /// Have something else in hand than the rod, which takes in the line.
    PutLineAway,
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
    /// Whether they pressed the one that uses things again later in that tick.
    pub presses_again: bool,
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
            Deed::Swallow { .. } | Deed::PullLine | Deed::PutLineAway => None,
        };
        let corners = [(-2, -2), (-2, 2), (2, -2), (2, 2)];
        at.into_iter().flat_map(move |p| corners.map(|(x, z)| ChunkPos::of_block(p.x + x, p.z + z)))
    }

    /// What they have to look at for that.
    fn target(&self) -> Option<Target> {
        match self.deed {
            Deed::Click { target, .. } => target,
            Deed::Dig(pos) | Deed::PickUp(pos) => Some(Target { pos, front: pos }),
            Deed::Swallow { .. } | Deed::PullLine | Deed::PutLineAway => None,
        }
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

    /// What the player's client says that they did, as far as that can be. Returns whether they pressed the button for something
    /// that isn't for the client to say, so that it's yet to be done.
    pub(crate) fn do_told_uses(&mut self) -> bool {
        let mut is_left = false;
        // They may have come far in a tick that took many steps, as down a shaft that they dug.
        let mut last = self.player.previous_pos;
        for told in std::mem::take(&mut self.uses) {
            let ToldUse { mut used, from, ago, lets_go, .. } = told;
            // On a fast cart, their client can have them far behind.
            let is_near = from.is_near(last) || from.is_near(self.player.pos);
            let from = if is_near { from } else { Motion::of(&self.player) };
            last = from.pos;
            let way = (used.yaw, used.pitch);
            if !(used.yaw + used.pitch).is_finite() {
                continue;
            }
            if used.target().is_some_and(|target| !self.standing(from, way, |sim| sim.can_look_at(target))) {
                // They may still eat or cast.
                let Deed::Click { target, .. } = &mut used.deed else { continue };
                *target = None;
            }
            if !self.had_time_for(&told) {
                continue;
            }
            let heard = self.noises.len();
            let foreseen = self.do_use(&used, from, ago);
            if foreseen {
                self.are_foretold(heard);
            }
            if lets_go {
                self.hands.let_go();
            }
            if let Deed::Click { pressed, .. } = used.deed {
                // Whoever presses it again and again doesn't have to wait, but has to let go of it in between.
                self.hands.owes.clicked(if pressed { 2.0 * TICK } else { self.hands.until_next_use });
                is_left = told.presses_again || (pressed && !foreseen);
            }
        }
        is_left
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
            Deed::PickUp(_) | Deed::Swallow { .. } | Deed::PullLine | Deed::PutLineAway => true,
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
        sim.player.pitch = -1.5;
        let mut there = sim.player.clone();
        there.pos += Vec3::X * behind;
        let (from, at) = (Motion::of(&there), there.pos.floor().as_ivec3() - IVec3::Y);
        sim.world.set(at, Block::Dirt);
        let used = Use { slot, ..sim.as_use(deed(at)) };
        sim.uses = vec![ToldUse { used, from, ago: 0, dug: 10.0, since: 10.0, lets_go: false, presses_again: false }];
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
        sim.uses = vec![ToldUse { used, from, ago: 0, dug: 0.0, since: 10.0, lets_go: false, presses_again: false }];
        sim.use_hands(&Input { use_held: true, ..Input::default() });
        assert!(far(&sim) < 0.1, "it's the new line");
    }

    #[test]
    fn a_line_that_was_put_away_stays_so_when_the_rod_is_back_in_hand() {
        let [mut client, mut server] = [Finds::ForServer, Finds::Client].map(|finds| {
            let mut sim = made::sim(1, 1);
            sim.inventory = Inventory::default();
            sim.inventory.add(Item::FishingRod, 1);
            sim.cast(0);
            sim.finds = finds;
            sim
        });
        client.inventory.select(1);
        let did = client.use_hands(&Input::default());
        assert!(client.line.is_none());
        assert_eq!(did.uses.iter().map(|used| used.deed).collect::<Vec<_>>(), [Deed::PutLineAway]);
        assert!(client.use_hands(&Input::default()).uses.is_empty(), "it's only told once");
        // By now, the server has them hold the rod again.
        let went = Some((Motion::of(&server.player), server.moves));
        server.hear_deeds(&[Step { input: Input::default(), went, used: did.uses, blow: None, ago: 0 }]);
        server.use_hands(&Input::default());
        assert!(server.line.is_none());
    }

    #[test]
    fn what_came_in_the_way_is_for_the_server_to_say() {
        for (finds, rides) in [(Finds::ForServer, false), (Finds::Client, true)] {
            let mut sim = made::sim(1, 1);
            sim.finds = finds;
            sim.inventory = Inventory::default();
            sim.inventory.add(Item::Block(Block::Crate), 1);
            sim.sleds.push(crate::Sled::at(sim.player.pos + Vec3::NEG_Z * 1.5, 0.0));
            sim.player.look_at(sim.sleds[0].pos + Vec3::Y * 0.3);
            assert!(sim.sled_in_reach().is_some());
            let used = sim.as_use(Deed::Click { target: sim.target(), pressed: true });
            let from = Motion::of(&sim.player);
            sim.uses =
                vec![ToldUse { used, from, ago: 0, dug: 0.0, since: 10.0, lets_go: false, presses_again: false }];
            if finds == Finds::Client {
                sim.use_hands(&Input { use_held: true, ..Input::default() });
            } else {
                sim.do_told_uses();
            }
            assert_eq!(sim.sleds[0].crates[0].is_some(), rides, "{finds:?}");
            assert_eq!(sim.inventory.count(Item::Block(Block::Crate)), u32::from(!rides), "{finds:?}");
        }
    }

    /// Someone who stands before a door, with a chest behind them, and the cells of both.
    fn between_a_door_and_a_chest() -> (Sim, IVec3, IVec3) {
        let mut sim = made::sim(1, 1);
        sim.finds = Finds::Client;
        sim.inventory = Inventory::default();
        let feet = sim.player.pos.floor().as_ivec3();
        let (door, chest) = (feet - IVec3::Z * 2, feet + IVec3::Z * 2);
        sim.world.set(door, Block::Door);
        sim.world.set(door + IVec3::Y, Block::DoorTop);
        sim.world.set(chest, Block::Chest);
        (sim, door, chest)
    }

    #[test]
    fn a_chest_opens_that_is_clicked_in_the_same_tick_as_a_door() {
        for (presses, opens) in [(vec![false], false), (vec![true, true], false), (vec![false, true], true)] {
            let (mut sim, door, chest) = between_a_door_and_a_chest();
            sim.player.look_at(door.as_vec3() + 0.5);
            let used = sim.as_use(Deed::Click { target: sim.target(), pressed: true });
            let went = Some((Motion::of(&sim.player), sim.moves));
            let step = |use_held: bool, used: Vec<Use>| Step {
                input: Input { use_held, ..Input::default() },
                went,
                used,
                blow: None,
                ago: 0,
            };
            let steps: Vec<_> =
                [step(true, vec![used])].into_iter().chain(presses.iter().map(|&p| step(p, Vec::new()))).collect();
            sim.player.look_at(chest.as_vec3() + 0.5);
            sim.hear_deeds(&steps);
            sim.use_hands(&Input { use_held: true, ..Input::default() });
            assert_ne!(sim.world.at(door), Some(Block::Door), "{presses:?}: it's opened");
            assert_eq!(sim.open_chest.is_some(), opens, "{presses:?}");
        }
    }

    #[test]
    fn nothing_is_used_or_dug_that_is_out_of_reach_or_behind_a_wall() {
        for (far, wall, may) in [(2, false, true), (2, true, false), (8, false, false)] {
            let mut sim = made::sim(1, 1);
            sim.finds = Finds::Client;
            sim.inventory = Inventory::default();
            let feet = sim.player.pos.floor().as_ivec3();
            let at = feet + IVec3::Y - IVec3::Z * far;
            (1..=far).for_each(|z| sim.world.set(feet + IVec3::Y - IVec3::Z * z, Block::Air));
            sim.world.set(at, Block::Trapdoor);
            sim.player.look_at(at.as_vec3() + Vec3::new(0.5, 0.05, 0.5));
            if wall {
                sim.world.set(at + IVec3::Z, Block::Planks);
            }
            let before = sim.world.at(at);
            let from = Motion::of(&sim.player);
            let click = Deed::Click { target: Some(Target { pos: at, front: at + IVec3::Z }), pressed: true };
            for deed in [click, Deed::Dig(at)] {
                let used = sim.as_use(deed);
                sim.uses =
                    vec![ToldUse { used, from, ago: 0, dug: 10.0, since: 10.0, lets_go: false, presses_again: false }];
                sim.do_told_uses();
                assert_eq!(sim.world.at(at) != before, may, "{deed:?}, {far} away, wall: {wall}");
            }
        }
    }

    #[test]
    fn what_is_under_or_over_a_cell_is_only_looked_at_if_it_shows_there() {
        let thing = |block| (IVec3::NEG_Y, block);
        for (looked_at, (by, block), may) in [
            // Under a floor.
            (Block::Planks, thing(Block::Crate), false),
            (Block::Planks, thing(Block::Table), false),
            (Block::Snow1, thing(Block::Crate), false),
            // What's on a table is in the cell over it.
            (Block::Snow1, thing(Block::Table), true),
            // Litter lies on thin snow, but is a cell higher.
            (Block::Snow1, (IVec3::Y, Block::LoneRock), true),
            (Block::Snow1, (IVec3::Y, Block::Crate), false),
            (Block::Planks, (IVec3::Y, Block::LoneRock), false),
        ] {
            let mut sim = made::sim(1, 1);
            let feet = sim.player.pos.floor().as_ivec3();
            let at = feet - IVec3::Z * 2;
            sim.world.set(at, looked_at);
            sim.world.set(at + by, block);
            // Into its side and out on the other, so that the look doesn't pass what's over or under it.
            sim.player.look_at(at.as_vec3() + Vec3::new(0.5, 0.9, 0.95));
            let target = Target { pos: at + by, front: at + by };
            assert_eq!(sim.can_look_at(target), may, "{block:?} by {by} of {looked_at:?}");
        }
    }

    #[test]
    fn a_client_leaves_tilling_to_the_server_as_the_ground_may_be_frozen() {
        for (finds, tills) in [(Finds::ForServer, false), (Finds::Client, true)] {
            let mut sim = made::sim(1, 1);
            sim.finds = finds;
            sim.inventory = Inventory::default();
            sim.inventory.add(Item::Hoe, 1);
            sim.world.grounds.clear();
            let at = sim.player.pos.floor().as_ivec3() - IVec3::Y;
            sim.world.set(at, Block::Dirt);
            sim.player.pitch = -1.5;
            let did = sim.use_hands(&Input { use_held: true, ..Input::default() });
            assert!(did.uses.is_empty(), "{finds:?}");
            assert_eq!(sim.world.at(at) != Some(Block::Dirt), tills, "{finds:?}");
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
            sim.player.pitch = -1.5;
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
