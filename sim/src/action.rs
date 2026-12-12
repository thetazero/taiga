//! What the player does. A client sends it to the server, which does it in the same order.
//!
//! Some of it, the client does to what it knows too, so that it shows at once: see `foresee`.

use crate::{CHEST_FROM, CHEST_SLOTS, Input, Inventory, RECIPES, Sign, Sim, Waypoint};
use glam::IVec2;
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Action {
    /// Move, and use the hands, for a tick. They're counted, as the server may have gone on without one that's late.
    Step {
        number: u64,
        input: Input,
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
    /// Take in hand what's looked at.
    PickBlock,
    /// Don't throw or shoot after all.
    LowerHands,
    /// Close the inventory, and the chest if one is open.
    CloseInventory,
    Respawn,
    CarryOn,
    AddWaypoint(Waypoint),
    /// Which one, and what's on it now.
    SetSign(usize, Sign),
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

/// Which steps are done with. When one is late, the server guesses it, and then it's spent: neither the server nor the
/// client takes it any more. Both go by this, so that they agree.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Taken {
    /// The last one's number.
    pub number: u64,
    /// What was pressed in those that were spent before they came. The next one does it.
    pub late: Input,
}

impl Taken {
    /// What to do in a step, unless it's spent.
    pub fn take(&mut self, number: u64, input: Input) -> Option<Input> {
        let Input { jump, dig, use_held, .. } = self.late;
        let input =
            Input { jump: input.jump || jump, dig: input.dig || dig, use_held: input.use_held || use_held, ..input };
        if number <= self.number {
            self.late = input;
            return None;
        }
        *self = Self { number, late: Input::default() };
        Some(input)
    }
}

impl Move {
    pub fn make(&self, inventory: &mut Inventory) {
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
                let Some(recipe) = RECIPES.get(recipe) else { return };
                if all {
                    inventory.craft_all(recipe);
                } else {
                    inventory.craft(recipe);
                }
            }
        }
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
        match *action {
            Action::Throw { all } => self.throw(all),
            Action::ThrowFrom { slot, all } => {
                if slot < CHEST_FROM {
                    self.throw_from(slot, all);
                } else if slot < CHEST_FROM + CHEST_SLOTS && self.open_chest.is_some() {
                    self.with_chest(|sim| sim.throw_from(slot, all));
                }
            }
            Action::PickBlock => self.pick_block(),
            Action::LowerHands => self.hands.lower(),
            Action::CloseInventory => {
                self.clear_cursor();
                self.open_chest = None;
            }
            // They may have asked twice.
            Action::Respawn if self.death.is_some() => self.respawn(),
            Action::Respawn => {}
            Action::CarryOn => self.carry_on(),
            // The rest of the world moves along with it: see `Server::tick`.
            Action::Step { .. } => {}
            _ => self.foresee(action),
        }
    }

    /// Whether only the player's own steps move them. A boat also does.
    pub(crate) fn walks(&self) -> bool {
        let is_in_boat = self.player.seated || self.player.aboard;
        !is_in_boat && self.sleep.is_none() && self.death.is_none() && !self.won
    }

    /// Do as much of it as only changes what's the player's own, and is the same wherever it's done. The rest waits for
    /// the server.
    pub(crate) fn foresee(&mut self, action: &Action) {
        match *action {
            Action::Step { ref input, .. } if self.walks() => self.walk(input),
            Action::Look { right, up } => self.player.look(right, up),
            Action::Move(ref step) if step.is_possible(self.open_chest.is_some()) => {
                self.with_chest(|sim| step.make(&mut sim.inventory));
            }
            Action::CloseInventory => {
                self.inventory.clear_cursor();
                self.open_chest = None;
            }
            Action::AddWaypoint(ref waypoint) => self.waypoints.push(waypoint.clone()),
            Action::SetSign(i, sign) => self.waypoints.get_mut(i).into_iter().for_each(|w| w.sign = sign),
            Action::Rename(i, ref name) => self.waypoints.get_mut(i).into_iter().for_each(|w| w.name.clone_from(name)),
            Action::RemoveWaypoint(i) if i < self.waypoints.len() => {
                self.waypoints.remove(i);
            }
            Action::RemoveDeath(at) => {
                if let Some(i) = self.deaths.iter().rposition(|d| *d == at) {
                    self.deaths.remove(i);
                }
            }
            _ => {}
        }
    }
}
