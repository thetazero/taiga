//! What each key and button does. Presses are kept with the screen that they began on, and the tables here say what one means there:
//! something for as long as it's held, something once, as it's pressed, or something once, as it's let go after a tap.

use crate::hud::Screen;
use crate::sight::Sight;
use std::collections::HashMap;
use taiga_sim::HOTBAR;
use winit::event::MouseButton;
use winit::keyboard::{KeyCode, PhysicalKey};

/// What's open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum On {
    Playing,
    Inventory,
    /// Of how something is made, over the inventory.
    Picture,
    Map,
    Feats,
    /// Whatever takes the letters.
    Typing,
    Menu,
}

impl On {
    pub fn of(screen: &Screen) -> Self {
        match screen {
            Screen::Playing => On::Playing,
            Screen::Inventory(open) if open.book.has_picture() => On::Picture,
            Screen::Inventory(_) => On::Inventory,
            Screen::Map(_) => On::Map,
            Screen::Feats(_) => On::Feats,
            Screen::Naming(_) | Screen::Writing(_) | Screen::Command(_) | Screen::Chat(_) => On::Typing,
            Screen::Menu(_) => On::Menu,
        }
    }

    /// Where a press begins. In the inventory and on the map, letters may be typed too.
    pub fn pressed(screen: &Screen) -> Self {
        match screen {
            Screen::Inventory(open) if open.book.is_typing() => On::Typing,
            Screen::Map(map) if map.is_editing() => On::Typing,
            _ => On::of(screen),
        }
    }
}

/// What's pressed: the keyboard's layout may change before it's let go.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Source {
    Key(PhysicalKey),
    Mouse(MouseButton),
}

/// What that is to the game: see `keys::meaning`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Key(KeyCode),
    Mouse(MouseButton),
}

const SHIFT: [KeyCode; 2] = [KeyCode::ShiftLeft, KeyCode::ShiftRight];
const CTRL: [KeyCode; 2] = [KeyCode::ControlLeft, KeyCode::ControlRight];

/// What goes on for as long as a button is held.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hold {
    Forward,
    Back,
    Left,
    Right,
    Jump,
    Run,
    Crouch,
    /// A quick step where they walk.
    Hop,
    Dig,
    Use,
    /// See who's there.
    List,
}

impl Hold {
    /// What a button that was pressed on some screen does while the player plays. Those from the inventory are for once it's
    /// closed.
    fn of(on: On, button: Button) -> Option<Self> {
        let key = match button {
            Button::Key(key) if CTRL.contains(&key) => return Some(Hold::Crouch),
            Button::Key(key) if matches!(on, On::Playing | On::Inventory) => key,
            Button::Mouse(MouseButton::Left) if on == On::Playing => return Some(Hold::Dig),
            Button::Mouse(MouseButton::Right) if on == On::Playing => return Some(Hold::Use),
            Button::Mouse(MouseButton::Back) if on == On::Playing => return Some(Hold::Hop),
            _ => return None,
        };
        Some(match key {
            KeyCode::KeyW => Hold::Forward,
            KeyCode::KeyS => Hold::Back,
            KeyCode::KeyA => Hold::Left,
            KeyCode::KeyD => Hold::Right,
            KeyCode::Space => Hold::Jump,
            KeyCode::ShiftLeft => Hold::Run,
            KeyCode::KeyC if on == On::Playing => Hold::Crouch,
            KeyCode::Tab => Hold::List,
            _ => return None,
        })
    }

    /// Whether it goes on after something was opened over the game. Or they could slip off an edge.
    fn goes_on(self) -> bool {
        self == Hold::Crouch
    }
}

/// What's done once.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Once {
    FullScreen,
    /// In a menu: go down so many, or slide what's selected.
    Step(i32),
    Slide(i32),
    Choose,
    Back,
    Forget,
    Close,
    Pause,
    OpenMap,
    OpenFeats,
    OpenInventory,
    /// How to get the item that's pointed at.
    ShowHow,
    /// Come back, carry on, or say something.
    GoOn,
    See(Sight),
    TurnView,
    Spectate,
    SwapHands,
    Throw,
    Digit(usize),
    GetOut,
}

impl Once {
    /// As a key is pressed.
    pub fn of(on: On, key: KeyCode) -> Option<Self> {
        use KeyCode::*;
        Some(match (on, key) {
            (_, F11) => Once::FullScreen,
            (On::Typing, _) => return None,
            (On::Menu, KeyW | ArrowUp) => Once::Step(-1),
            (On::Menu, KeyS | ArrowDown) => Once::Step(1),
            (On::Menu, KeyA | ArrowLeft) => Once::Slide(-1),
            (On::Menu, KeyD | ArrowRight) => Once::Slide(1),
            (On::Menu, Enter | NumpadEnter) => Once::Choose,
            (On::Menu, Escape) => Once::Back,
            (On::Menu, Delete | Backspace) => Once::Forget,
            (On::Map, Escape | KeyM) | (On::Feats, Escape | KeyP) | (On::Inventory | On::Picture, Escape | KeyE) => {
                Once::Close
            }
            (On::Inventory | On::Picture, KeyR) => Once::ShowHow,
            // The rest would be unseen.
            (On::Menu | On::Map | On::Feats | On::Picture, _) => return None,
            (On::Playing, Escape) => Once::Pause,
            (On::Playing, KeyM) => Once::OpenMap,
            (On::Playing, KeyP) => Once::OpenFeats,
            (On::Playing, KeyE) => Once::OpenInventory,
            (On::Playing, Enter | NumpadEnter) => Once::GoOn,
            (On::Playing, KeyV) => Once::Spectate,
            (_, KeyT) => Once::See(Sight::Thermal),
            (_, KeyG) => Once::See(Sight::Stress),
            (_, KeyB) => Once::See(Sight::Flow),
            (_, F5) => Once::TurnView,
            (_, KeyF) => Once::SwapHands,
            (_, KeyQ) => Once::Throw,
            _ => {
                let digits: [_; HOTBAR] =
                    [Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0];
                Once::Digit(digits.iter().position(|&digit| digit == key)?)
            }
        })
    }

    /// As one is let go after a tap.
    fn of_tap(on: On, key: KeyCode) -> Option<Self> {
        (on == On::Playing && (CTRL.contains(&key) || key == KeyCode::KeyC)).then_some(Once::GetOut)
    }

    /// Whether it's done again and again while the key is held.
    pub fn repeats(self) -> bool {
        matches!(self, Once::Throw | Once::Step(_) | Once::Slide(_))
    }
}

/// Something that's held down.
#[derive(Clone, Copy)]
struct Press {
    button: Button,
    /// Where it began.
    on: On,
    /// Whether something was opened over the game since.
    is_over: bool,
    /// Whether it changed what something else does, so that it isn't a tap.
    is_combined: bool,
    /// Whether it's Shift, pressed by someone who walked aside or back: that's a sidestep, as only who goes forward means to run.
    is_aside: bool,
    /// Whether it's F3, and wasn't typed.
    is_for_debug: bool,
}

/// All that's held down.
#[derive(Default)]
pub struct Presses(HashMap<Source, Press>);

impl Presses {
    pub fn press(&mut self, source: Source, button: Button, on: On) {
        let goes_aside = [Hold::Left, Hold::Right, Hold::Back].into_iter().any(|way| self.holds(way));
        // A key that's held may be pressed again and again.
        let is_new = !self.0.contains_key(&source);
        let is_aside = is_new && Hold::of(on, button) == Some(Hold::Run) && goes_aside && !self.holds(Hold::Forward);
        self.0.insert(source, Press { button, on, is_over: false, is_combined: false, is_aside, is_for_debug: false });
    }

    /// Returns what a tap of it does, if that's what it was, and whether it was F3, to be let go of.
    pub fn release(&mut self, source: Source) -> (Option<Once>, bool) {
        let Some(press) = self.0.remove(&source) else { return (None, false) };
        let Button::Key(key) = press.button else { return (None, false) };
        let is_tap = !press.is_over && !press.is_combined;
        (Once::of_tap(press.on, key).filter(|_| is_tap), press.is_for_debug && !press.is_over)
    }

    /// Something was opened over the game. What's held doesn't go on after it.
    pub fn end(&mut self) {
        self.0.values_mut().for_each(|press| press.is_over = true);
    }

    /// Their releases may go to another window.
    pub fn forget(&mut self) {
        self.0.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn holds(&self, what: Hold) -> bool {
        let mut held = self.0.values().filter(|p| !p.is_over || what.goes_on());
        held.any(|p| Hold::of(p.on, p.button) == Some(what) || (what == Hold::Hop && p.is_aside))
    }

    /// F3 was pressed for what it shows, or something along with it.
    pub fn debug(&mut self) {
        let f3 = self.0.values_mut().filter(|press| press.button == Button::Key(KeyCode::F3));
        f3.for_each(|press| press.is_for_debug = true);
    }

    pub fn with_f3(&self) -> bool {
        self.0.values().any(|press| press.is_for_debug && !press.is_over)
    }

    /// Whether what's done now is done with Shift, wherever that was pressed.
    pub fn with_shift(&mut self) -> bool {
        self.with(SHIFT)
    }

    /// The same for Ctrl.
    pub fn with_ctrl(&mut self) -> bool {
        self.with(CTRL)
    }

    fn with(&mut self, keys: [KeyCode; 2]) -> bool {
        let mut is_held = false;
        for press in self.0.values_mut().filter(|p| keys.map(Button::Key).contains(&p.button)) {
            (press.is_combined, is_held) = (true, true);
        }
        is_held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(key: KeyCode) -> Source {
        Source::Key(PhysicalKey::Code(key))
    }

    fn press(presses: &mut Presses, key: KeyCode, on: On) {
        presses.press(source(key), Button::Key(key), on);
    }

    const CTRL: KeyCode = KeyCode::ControlLeft;

    /// What letting go of Ctrl does, if it was pressed on some screen, and this happened meanwhile.
    fn lets_go(on: On, meanwhile: impl Fn(&mut Presses)) -> Option<Once> {
        let mut presses = Presses::default();
        press(&mut presses, CTRL, on);
        meanwhile(&mut presses);
        assert!(presses.holds(Hold::Crouch));
        let (tap, _) = presses.release(source(CTRL));
        assert!(!presses.holds(Hold::Crouch));
        tap
    }

    #[test]
    fn only_a_tap_of_ctrl_while_playing_gets_out() {
        assert_eq!(lets_go(On::Playing, |_| ()), Some(Once::GetOut));
        // Rowing goes on meanwhile.
        assert_eq!(lets_go(On::Playing, |all| press(all, KeyCode::KeyW, On::Playing)), Some(Once::GetOut));
        // A menu or the inventory was opened, and closed again.
        assert_eq!(lets_go(On::Playing, Presses::end), None);
        for on in [On::Inventory, On::Map, On::Typing, On::Menu] {
            assert_eq!(lets_go(on, |_| ()), None, "{on:?}");
        }
        // It was to throw all of something.
        assert_eq!(lets_go(On::Playing, |all| assert!(all.with_ctrl())), None);
    }

    #[test]
    fn c_does_what_ctrl_does() {
        for key in [CTRL, KeyCode::KeyC] {
            let mut presses = Presses::default();
            press(&mut presses, key, On::Playing);
            assert!(presses.holds(Hold::Crouch), "{key:?}");
            assert_eq!(presses.release(source(key)).0, Some(Once::GetOut), "{key:?}");
        }
    }

    #[test]
    fn shift_sidesteps_for_who_walks_aside_and_runs_for_who_goes_forward() {
        for (keys, hops) in [
            (vec![KeyCode::KeyA], true),
            (vec![KeyCode::KeyS, KeyCode::KeyD], true),
            (vec![KeyCode::KeyW], false),
            (vec![KeyCode::KeyW, KeyCode::KeyA], false),
            (vec![], false),
        ] {
            let mut presses = Presses::default();
            keys.iter().for_each(|&key| press(&mut presses, key, On::Playing));
            press(&mut presses, KeyCode::ShiftLeft, On::Playing);
            assert!(presses.holds(Hold::Run));
            assert_eq!(presses.holds(Hold::Hop), hops, "{keys:?}");
        }
    }

    #[test]
    fn who_runs_and_turns_aside_does_not_sidestep() {
        let mut presses = Presses::default();
        [KeyCode::KeyW, KeyCode::ShiftLeft, KeyCode::KeyA].map(|key| press(&mut presses, key, On::Playing));
        presses.release(source(KeyCode::KeyW));
        press(&mut presses, KeyCode::ShiftLeft, On::Playing);
        assert!(presses.holds(Hold::Run) && !presses.holds(Hold::Hop));
    }

    #[test]
    fn what_was_held_before_something_was_opened_does_not_go_on_but_for_crouching() {
        let mut presses = Presses::default();
        press(&mut presses, KeyCode::KeyW, On::Playing);
        press(&mut presses, CTRL, On::Playing);
        presses.press(Source::Mouse(MouseButton::Left), Button::Mouse(MouseButton::Left), On::Playing);
        assert!([Hold::Forward, Hold::Crouch, Hold::Dig].iter().all(|&hold| presses.holds(hold)));
        presses.end();
        assert_eq!([Hold::Forward, Hold::Crouch, Hold::Dig].map(|hold| presses.holds(hold)), [false, true, false]);
        presses.forget();
        assert!(!presses.holds(Hold::Crouch));
    }

    #[test]
    fn who_closes_the_inventory_can_walk_on_at_once_but_not_with_what_they_typed() {
        for (on, walks) in [(On::Inventory, true), (On::Typing, false), (On::Menu, false), (On::Map, false)] {
            let mut presses = Presses::default();
            press(&mut presses, KeyCode::KeyW, on);
            assert_eq!(presses.holds(Hold::Forward), walks, "{on:?}");
        }
    }

    #[test]
    fn f3_shows_something_unless_it_was_typed() {
        for is_typed in [false, true] {
            let mut presses = Presses::default();
            press(&mut presses, KeyCode::F3, On::Typing);
            if !is_typed {
                presses.debug();
            }
            assert_eq!(presses.with_f3(), !is_typed);
            assert_eq!(presses.release(source(KeyCode::F3)), (None, !is_typed));
        }
    }

    #[test]
    fn a_key_does_what_it_is_for_on_that_screen() {
        for (on, key, does) in [
            (On::Playing, KeyCode::KeyE, Some(Once::OpenInventory)),
            (On::Inventory, KeyCode::KeyE, Some(Once::Close)),
            (On::Picture, KeyCode::KeyE, Some(Once::Close)),
            (On::Picture, KeyCode::KeyQ, None),
            (On::Inventory, KeyCode::KeyR, Some(Once::ShowHow)),
            (On::Picture, KeyCode::KeyR, Some(Once::ShowHow)),
            (On::Typing, KeyCode::KeyR, None),
            (On::Playing, KeyCode::KeyR, None),
            (On::Map, KeyCode::KeyE, None),
            (On::Typing, KeyCode::KeyE, None),
            (On::Inventory, KeyCode::KeyM, None),
            (On::Playing, KeyCode::KeyP, Some(Once::OpenFeats)),
            (On::Feats, KeyCode::KeyP, Some(Once::Close)),
            (On::Feats, KeyCode::KeyE, None),
            (On::Playing, KeyCode::Digit0, Some(Once::Digit(9))),
            (On::Menu, KeyCode::KeyW, Some(Once::Step(-1))),
            (On::Playing, KeyCode::KeyW, None),
        ] {
            assert_eq!(Once::of(on, key), does, "{on:?}, {key:?}");
        }
    }
}
