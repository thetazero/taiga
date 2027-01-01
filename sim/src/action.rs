//! What the player does. A client sends it to the server, which does it in the same order.
//!
//! Some of it, the client does to what it knows too, so that it shows at once: see `foresee`.

use crate::hands::Did;
use crate::places::same;
use crate::players::{Later, Motion, Step};
use crate::{CHEST_FROM, CHEST_SLOTS, Character, Input, Inventory, Item, RECIPES, Sign, Sim, Stat, Waypoint};
use glam::{IVec2, IVec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Action {
    /// Move, and use the hands, for a tick.
    Step {
        input: Input,
        /// Where that took the player, as their client has it, and the `Sim::moves` that it knew of.
        went: Motion,
        moves: u64,
        /// What they did with their hands then, as far as that's for their client to say.
        did: Did,
    },
    /// Turn the head, in radians.
    Look {
        right: f32,
        up: f32,
    },
    Move(Move),
    /// Throw what's in hand: one, or all of it.
    Throw {
        all: bool,
    },
    ThrowFrom {
        slot: usize,
        all: bool,
    },
    /// Get out of a boat, a cart or a chair, or off an animal.
    GetOut,
    /// Take in hand what's looked at.
    PickBlock,
    /// Don't throw or shoot after all.
    LowerHands,
    /// Close the inventory, and the chest if one is open.
    CloseInventory,
    Respawn,
    /// Leave the body behind to look around the world, or go back to it.
    Spectate,
    CarryOn,
    /// Change the weather around, to one of `Forced::NAMES`. That's a cheat.
    Conjure(String),
    /// Look like this from now on, and be called that.
    Become(Character),
    /// Call the tame animal with this `id` that, or nothing if it's empty.
    NameAnimal(u32, String),
    /// Have a sign say that, or nothing if it's empty.
    Write(IVec3, String),
    AddWaypoint(Waypoint),
    /// Which one, and what's on it now.
    SetSign(usize, Sign),
    /// Whether everyone sees it.
    SetPublic(usize, bool),
    Rename(usize, String),
    RemoveWaypoint(usize),
    /// Where the player died.
    RemoveDeath(IVec2),
}

/// Something done to the inventory, and the open chest.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Move {
    Select(usize),
    Scroll(i32),
    SwapHands,
    Swap(usize, usize),
    Lift {
        slot: usize,
        half: bool,
    },
    PutDown {
        slot: usize,
        one: bool,
    },
    Spread {
        slots: Vec<usize>,
        one: bool,
    },
    Gather,
    SendAcross(usize),
    /// Which of `RECIPES`, and whether as many as can be.
    Craft {
        recipe: usize,
        all: bool,
    },
}

impl Move {
    /// Returns what it crafted, if that's what it was for, and how many.
    pub fn make(&self, inventory: &mut Inventory) -> Option<(Item, u32)> {
        match *self {
            Move::Select(i) => inventory.select(i),
            Move::Scroll(by) => inventory.scroll(by),
            Move::SwapHands => inventory.swap_hands(),
            Move::Swap(a, b) => inventory.swap(a, b),
            Move::Lift { slot, half } => inventory.lift(slot, half),
            Move::PutDown { slot, one } => inventory.put_down(slot, one),
            Move::Spread { ref slots, one } => inventory.spread(slots, one),
            Move::Gather => inventory.gather(),
            Move::SendAcross(slot) => inventory.send_across(slot),
            Move::Craft { recipe, all } => {
                let recipe = RECIPES.get(recipe)?;
                let times = if all { inventory.craft_all(recipe) } else { inventory.craft(recipe).into() };
                return Some((recipe.makes.0, recipe.makes.1 * times));
            }
        }
        None
    }

    /// Whether the slots are there. The chest may have been closed since the player did it.
    fn is_possible(&self, chest: bool) -> bool {
        let slots = if chest { CHEST_FROM + CHEST_SLOTS } else { CHEST_FROM };
        match self {
            Move::Swap(a, b) => *a.max(b) < slots,
            Move::Lift { slot, .. } | Move::PutDown { slot, .. } | Move::SendAcross(slot) => *slot < slots,
            Move::Spread { slots: over, .. } => over.iter().all(|&slot| slot < slots),
            _ => true,
        }
    }
}

impl Sim {
    /// Do what a client asks for.
    pub fn act(&mut self, action: &Action) {
        self.act_seeing(action, 0);
    }

    /// The same, for whoever saw the world as it was so many ticks ago.
    pub(crate) fn act_seeing(&mut self, action: &Action, ago: u32) {
        let way = (self.entities.me.player.yaw, self.entities.me.player.pitch);
        // Those steps are yet to be taken, and this comes after them.
        if !matches!(action, Action::Step { .. } | Action::Look { .. })
            && let Some(step) = self.entities.me.steps.last_mut()
        {
            return step.then.push(Later { action: action.clone(), way, ago });
        }
        // Someone else may have just broken it.
        self.tick_chest();
        match *action {
            Action::Throw { all } => self.throw(all),
            Action::ThrowFrom { slot, all } => {
                if slot < CHEST_FROM {
                    self.throw_from(slot, all);
                } else if slot < CHEST_FROM + CHEST_SLOTS && self.entities.me.open_chest.is_some() {
                    self.with_chest(|sim| sim.throw_from(slot, all));
                }
            }
            Action::NameAnimal(id, ref name) => self.name_animal(id, name),
            Action::GetOut if self.is_up() && self.entities.me.player.seated => self.leave_seat(),
            Action::PickBlock => self.pick_block(),
            Action::CloseInventory => {
                self.clear_cursor();
                self.entities.me.open_chest = None;
            }
            Action::Respawn => {
                self.count_down();
                // They may have asked twice.
                if self.entities.me.death.is_some() && self.entities.me.out_for == 0 {
                    self.respawn();
                }
            }
            Action::CarryOn => self.carry_on(),
            Action::Conjure(ref name) if self.has_cheats() => self.conjure(name),
            Action::Spectate => {
                let body = self.entities.me.player.body;
                self.foresee(action);
                if let Some(body) = body {
                    // It's likely far from what's loaded.
                    self.world.prepare(body.x.floor() as i32, body.z.floor() as i32);
                } else if self.entities.me.player.is_spectating() {
                    self.turn().let_go();
                    self.turn().take_in_line();
                    self.entities.me.hands.lower();
                }
            }
            // For the next tick.
            Action::Step { input, went, moves, did } if input.walk.is_finite() => {
                self.entities.me.steps.push(Step { input, went: Some((went, moves)), way, did, ago, then: Vec::new() });
            }
            Action::Step { .. } => {}
            _ => self.foresee(action),
        }
    }

    /// Whether only the player's own steps move them. A boat or a cart also does.
    pub(crate) fn walks(&self) -> bool {
        let is_moved = self.entities.me.player.seated || self.entities.me.player.aboard;
        !is_moved && self.entities.me.sleep.is_none() && self.entities.me.death.is_none() && !self.entities.me.won
    }

    /// Do as much of it as only changes what's the player's own, and is the same wherever it's done. The rest waits for
    /// the server.
    pub(crate) fn foresee(&mut self, action: &Action) {
        match *action {
            Action::Step { ref input, .. } if self.walks() => self.walk(input),
            Action::Look { right, up } => self.entities.me.player.look(right, up),
            Action::LowerHands => self.entities.me.hands.lower(),
            Action::Spectate if self.has_cheats() && self.walks() => self.entities.me.player.spectate(),
            Action::Move(ref step) if step.is_possible(self.entities.me.open_chest.is_some()) => {
                self.with_chest(|sim| {
                    if let Some((item, count)) = step.make(&mut sim.entities.me.inventory) {
                        sim.entities.me.stats.add_of(Stat::Crafted, item.name(), count.into());
                    }
                });
            }
            Action::CloseInventory => {
                self.entities.me.inventory.clear_cursor();
                self.entities.me.open_chest = None;
            }
            Action::Write(p, ref text) => self.write_sign(p, text),
            Action::Become(ref character) => self.entities.me.character = character.checked(),
            Action::AddWaypoint(ref waypoint) => self.add_waypoint(waypoint),
            Action::SetPublic(i, public) => self.set_public(i, public),
            Action::SetSign(i, sign) => self.entities.me.waypoints.get_mut(i).into_iter().for_each(|w| w.sign = sign),
            Action::Rename(i, ref name) => {
                self.entities.me.waypoints.get_mut(i).into_iter().for_each(|w| w.rename(name))
            }
            Action::RemoveWaypoint(i) if i < self.entities.me.waypoints.len() => {
                self.entities.me.waypoints.remove(i);
            }
            Action::RemoveDeath(at) => {
                if let Some(i) = self.entities.me.deaths.iter().rposition(|d| same(*d, at)) {
                    self.entities.me.deaths.remove(i);
                }
            }
            _ => {}
        }
    }
}
