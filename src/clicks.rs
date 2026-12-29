//! What clicking and dragging in the inventory does, as in Minecraft.

use std::time::{Duration, Instant};
use taiga_sim::{Inventory, Move};

/// How soon after a click another makes it a double one.
const DOUBLE: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Left,
    Right,
}

#[derive(Default)]
pub struct Clicks {
    /// What's held down, and the slots it has been dragged over, if the cursor already held something.
    drag: Option<(Button, Vec<usize>)>,
    /// The slot that was last clicked, with the left button, and when.
    last: Option<(usize, Instant)>,
    /// Whether the button that's down was pressed for the second time.
    double: bool,
}

impl Clicks {
    /// Returns what that does right away.
    pub fn press(
        &mut self,
        inventory: &Inventory,
        button: Button,
        slot: Option<usize>,
        shift: bool,
        now: Instant,
    ) -> Option<Move> {
        // Pressing another button stops dragging.
        if self.drag.take().is_some() {
            return None;
        }
        let here = slot.filter(|_| button == Button::Left && !shift);
        self.double = self.last.is_some_and(|(i, at)| here == Some(i) && now - at < DOUBLE);
        // A third click isn't a double one again.
        self.last = here.filter(|_| !self.double).map(|i| (i, now));
        match slot {
            Some(slot) if shift => Some(Move::SendAcross(slot)),
            _ if inventory.on_cursor().is_some() => {
                self.drag = Some((button, Vec::new()));
                self.drag_to(inventory, slot);
                None
            }
            Some(slot) => Some(Move::Lift { slot, half: button == Button::Right }),
            None => None,
        }
    }

    pub fn drag_to(&mut self, inventory: &Inventory, slot: Option<usize>) {
        if let (Some((_, over)), Some(slot)) = (&mut self.drag, slot)
            && !over.contains(&slot)
            && inventory.can_spread(slot, over.len())
        {
            over.push(slot);
        }
    }

    /// Returns what that does.
    pub fn release(&mut self, button: Button, slot: Option<usize>) -> Option<Move> {
        let double = std::mem::take(&mut self.double) && button == Button::Left;
        let drag = self.drag.take_if(|d| d.0 == button).map(|d| d.1);
        let one = button == Button::Right;
        match drag {
            Some(slots) if slots.len() > 1 => Some(Move::Spread { slots, one }),
            _ if double => Some(Move::Gather),
            Some(over) => over.first().copied().or(slot).map(|slot| Move::PutDown { slot, one }),
            None => None,
        }
    }

    /// Whether letting go of this button now, with the cursor over no slot, would do nothing.
    pub fn is_idle(&self, button: Button) -> bool {
        self.drag.as_ref().is_some_and(|(b, over)| *b == button && over.is_empty())
    }

    /// What there would be if what's dragged were let go of now, if that's in several slots.
    pub fn preview(&self, inventory: &Inventory) -> Option<Inventory> {
        let (button, over) = self.drag.as_ref().filter(|d| d.1.len() > 1)?;
        let mut after = inventory.clone();
        after.spread(over, *button == Button::Right);
        Some(after)
    }
}

#[cfg(test)]
mod tests {
    use super::Button::{Left, Right};
    use super::*;
    use taiga_sim::Item::{self, Hatchet, Rock, Stick};

    struct Test {
        clicks: Clicks,
        inventory: Inventory,
        now: Instant,
    }

    impl Test {
        fn new(items: &[(Item, u32)]) -> Self {
            let mut inventory = Inventory::default();
            for &(item, count) in items {
                inventory.add(item, count);
            }
            Self { clicks: Clicks::default(), inventory, now: Instant::now() }
        }

        /// Press at the first slot, go over the others, and let go at the last. It's long after the last time.
        fn drag(&mut self, button: Button, over: &[usize]) {
            self.now += Duration::from_secs(1);
            self.drag_now(button, over);
        }

        fn drag_now(&mut self, button: Button, over: &[usize]) {
            self.press(button, over[0], false);
            for &slot in over {
                self.clicks.drag_to(&self.inventory, Some(slot));
            }
            self.release(button, *over.last().unwrap());
        }

        fn press(&mut self, button: Button, slot: usize, shift: bool) {
            let step = self.clicks.press(&self.inventory, button, Some(slot), shift, self.now);
            if let Some(step) = step {
                step.make(&mut self.inventory);
            }
        }

        fn release(&mut self, button: Button, slot: usize) {
            let step = self.clicks.release(button, Some(slot));
            if let Some(step) = step {
                step.make(&mut self.inventory);
            }
        }

        fn counts(&self) -> [u32; 4] {
            [0, 1, 2, 3].map(|i| self.inventory.slots()[i].map_or(0, |s| s.1))
        }

        fn on_cursor(&self) -> u32 {
            self.inventory.on_cursor().map_or(0, |s| s.1)
        }
    }

    #[test]
    fn clicks_pick_up_and_put_down() {
        let mut t = Test::new(&[(Stick, 7), (Rock, 2)]);
        t.drag(Right, &[0]);
        assert_eq!((t.on_cursor(), t.counts()), (4, [3, 2, 0, 0]));
        t.drag(Right, &[2]);
        t.drag(Right, &[2]);
        assert_eq!((t.on_cursor(), t.counts()), (2, [3, 2, 2, 0]));
        t.drag(Left, &[1]);
        assert_eq!((t.inventory.on_cursor(), t.inventory.slots()[1]), (Some((Rock, 2)), Some((Stick, 2))));
        t.drag(Left, &[3]);
        assert_eq!((t.on_cursor(), t.counts()), (0, [3, 2, 2, 2]));
        t.drag(Left, &[0]);
        t.drag(Left, &[2]);
        assert_eq!((t.on_cursor(), t.counts()), (0, [0, 2, 5, 2]));
    }

    #[test]
    fn dragging_spreads() {
        let mut t = Test::new(&[(Stick, 11), (Rock, 1)]);
        t.drag(Left, &[0]);
        // Not onto something else.
        t.drag(Left, &[0, 1, 2, 3]);
        assert_eq!((t.on_cursor(), t.counts()), (2, [3, 1, 3, 3]));
        // Only as far as there's enough.
        t.drag(Right, &[0, 2, 3]);
        assert_eq!((t.on_cursor(), t.counts()), (0, [4, 1, 4, 3]));
    }

    #[test]
    fn a_drag_is_seen_and_can_be_stopped() {
        let mut t = Test::new(&[(Stick, 6)]);
        t.drag(Left, &[0]);
        t.now += Duration::from_secs(1);
        t.press(Left, 0, false);
        t.clicks.drag_to(&t.inventory, Some(1));
        let seen = t.clicks.preview(&t.inventory).unwrap();
        assert_eq!((seen.slots()[1], seen.on_cursor()), (Some((Stick, 3)), None));
        t.press(Right, 1, false);
        t.release(Right, 1);
        t.release(Left, 1);
        assert_eq!((t.on_cursor(), t.counts()), (6, [0; 4]));
    }

    #[test]
    fn a_double_click_gathers() {
        let mut t = Test::new(&[(Stick, 9), (Rock, 1)]);
        t.drag(Left, &[0]);
        t.drag(Left, &[0, 2, 3]);
        assert_eq!(t.counts(), [3, 1, 3, 3]);
        t.drag(Left, &[2]);
        t.drag_now(Left, &[2]);
        assert_eq!((t.on_cursor(), t.counts()), (9, [0, 1, 0, 0]));
        // A third click puts it down.
        t.drag_now(Left, &[2]);
        assert_eq!((t.on_cursor(), t.counts()), (0, [0, 1, 9, 0]));
    }

    #[test]
    fn tools_do_not_gather_or_spread() {
        let mut t = Test::new(&[(Hatchet, 2)]);
        t.drag(Left, &[0]);
        t.drag_now(Left, &[0]);
        assert_eq!((t.on_cursor(), t.counts()), (1, [0, 1, 0, 0]));
        t.drag(Left, &[2, 3]);
        assert_eq!((t.on_cursor(), t.counts()), (0, [0, 1, 1, 0]));
    }

    #[test]
    fn a_shift_click_sends_across() {
        let mut t = Test::new(&[(Stick, 6)]);
        t.press(Left, 0, true);
        t.release(Left, 0);
        assert_eq!((t.on_cursor(), t.inventory.slots()[taiga_sim::HOTBAR]), (0, Some((Stick, 6))));
    }
}
