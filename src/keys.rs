//! Which key of the game's a pressed one is: what the player's system has it as, as with Caps Lock as Escape.

use winit::keyboard::{Key, KeyCode, KeyLocation, NamedKey, PhysicalKey};

/// `key` is what the system says it is without shift and so on. None is for those that the game has no use for.
///
/// Characters other than A to Z and 0 to 9 go by where they are. Otherwise, there'd be no W on a Russian keyboard, or no digits on a
/// French one, which has them with shift.
pub fn meaning(key: &Key, location: KeyLocation, physical: PhysicalKey) -> Option<KeyCode> {
    let is_on_numpad = location == KeyLocation::Numpad;
    match key {
        Key::Named(NamedKey::Enter) if is_on_numpad => Some(KeyCode::NumpadEnter),
        // They aren't arrows or digits here, whatever Num Lock is.
        _ if is_on_numpad => None,
        Key::Named(named) => match named {
            NamedKey::Escape => Some(KeyCode::Escape),
            NamedKey::Enter => Some(KeyCode::Enter),
            NamedKey::Delete => Some(KeyCode::Delete),
            NamedKey::Backspace => Some(KeyCode::Backspace),
            NamedKey::Space => Some(KeyCode::Space),
            NamedKey::Tab => Some(KeyCode::Tab),
            NamedKey::F3 => Some(KeyCode::F3),
            NamedKey::F5 => Some(KeyCode::F5),
            NamedKey::F11 => Some(KeyCode::F11),
            NamedKey::ArrowUp => Some(KeyCode::ArrowUp),
            NamedKey::ArrowDown => Some(KeyCode::ArrowDown),
            NamedKey::ArrowLeft => Some(KeyCode::ArrowLeft),
            NamedKey::ArrowRight => Some(KeyCode::ArrowRight),
            NamedKey::Shift if location == KeyLocation::Right => Some(KeyCode::ShiftRight),
            NamedKey::Shift => Some(KeyCode::ShiftLeft),
            _ => None,
        },
        Key::Character(text) if text.len() == 1 && text.as_bytes()[0].is_ascii_alphanumeric() => {
            match text.as_bytes()[0].to_ascii_lowercase() {
                b'a' => Some(KeyCode::KeyA),
                b'b' => Some(KeyCode::KeyB),
                b'd' => Some(KeyCode::KeyD),
                b'e' => Some(KeyCode::KeyE),
                b'f' => Some(KeyCode::KeyF),
                b'g' => Some(KeyCode::KeyG),
                b'm' => Some(KeyCode::KeyM),
                b'q' => Some(KeyCode::KeyQ),
                b'r' => Some(KeyCode::KeyR),
                b's' => Some(KeyCode::KeyS),
                b't' => Some(KeyCode::KeyT),
                b'v' => Some(KeyCode::KeyV),
                b'w' => Some(KeyCode::KeyW),
                b'0' => Some(KeyCode::Digit0),
                b'1' => Some(KeyCode::Digit1),
                b'2' => Some(KeyCode::Digit2),
                b'3' => Some(KeyCode::Digit3),
                b'4' => Some(KeyCode::Digit4),
                b'5' => Some(KeyCode::Digit5),
                b'6' => Some(KeyCode::Digit6),
                b'7' => Some(KeyCode::Digit7),
                b'8' => Some(KeyCode::Digit8),
                b'9' => Some(KeyCode::Digit9),
                _ => None,
            }
        }
        _ => match physical {
            PhysicalKey::Code(code) => Some(code),
            PhysicalKey::Unidentified(_) => None,
        },
    }
}

/// What Ctrl does for who sits: a tap of it gets them out, but not if it was to throw a whole stack, or for something that's open
/// over the game.
#[derive(Default)]
pub struct Ctrl {
    was_held: bool,
    /// Whether it's only been held so far, since it was pressed.
    is_tap: bool,
    /// Whether they're to get out, until they have.
    gets_out: bool,
}

impl Ctrl {
    /// Whether they crouch in this frame. That gets them out if they sit.
    pub fn crouches(&mut self, is_held: bool, plays: bool, sits: bool) -> bool {
        let was_held = std::mem::replace(&mut self.was_held, is_held);
        if !sits || !plays {
            (self.is_tap, self.gets_out) = (false, false);
            return is_held && !sits;
        }
        if is_held {
            self.is_tap |= !was_held;
        } else {
            self.gets_out |= std::mem::take(&mut self.is_tap);
        }
        self.gets_out
    }

    /// They threw something, maybe before the frame that Ctrl is first seen in.
    pub fn throws(&mut self) {
        (self.was_held, self.is_tap) = (true, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(key: NamedKey, physical: KeyCode) -> Option<KeyCode> {
        meaning(&Key::Named(key), KeyLocation::Standard, PhysicalKey::Code(physical))
    }

    fn typed(text: &str, physical: KeyCode) -> Option<KeyCode> {
        meaning(&Key::Character(text.into()), KeyLocation::Standard, PhysicalKey::Code(physical))
    }

    #[test]
    fn caps_lock_and_escape_can_be_swapped() {
        assert_eq!(named(NamedKey::Escape, KeyCode::CapsLock), Some(KeyCode::Escape));
        assert_eq!(named(NamedKey::CapsLock, KeyCode::Escape), None);
    }

    #[test]
    fn letters_are_what_theyre_remapped_to() {
        assert_eq!(typed("w", KeyCode::KeyW), Some(KeyCode::KeyW));
        assert_eq!(typed("e", KeyCode::KeyD), Some(KeyCode::KeyE));
        // It isn't still Q as well, which throws.
        assert_eq!(typed("x", KeyCode::KeyQ), None);
    }

    #[test]
    fn other_characters_go_by_where_they_are() {
        assert_eq!(typed("ц", KeyCode::KeyW), Some(KeyCode::KeyW));
        assert_eq!(typed("&", KeyCode::Digit1), Some(KeyCode::Digit1));
        assert_eq!(
            meaning(&Key::Dead(None), KeyLocation::Standard, PhysicalKey::Code(KeyCode::KeyQ)),
            Some(KeyCode::KeyQ)
        );
    }

    #[test]
    fn only_enter_is_used_on_the_numpad() {
        let on_numpad = |key, physical| meaning(&Key::Named(key), KeyLocation::Numpad, PhysicalKey::Code(physical));
        assert_eq!(on_numpad(NamedKey::Enter, KeyCode::NumpadEnter), Some(KeyCode::NumpadEnter));
        assert_eq!(on_numpad(NamedKey::ArrowUp, KeyCode::Numpad8), None);
    }

    #[test]
    fn only_a_tap_of_ctrl_gets_who_sits_out() {
        let mut ctrl = Ctrl::default();
        assert!(ctrl.crouches(true, true, false), "on foot, it's to crouch");
        assert!(!ctrl.crouches(false, true, true));
        assert!(!ctrl.crouches(true, true, true));
        // Until they're out: not every frame has a step.
        assert!(ctrl.crouches(false, true, true) && ctrl.crouches(false, true, true));
        assert!(!ctrl.crouches(false, true, false));

        for sees_first in [false, true] {
            assert!(!sees_first || !ctrl.crouches(true, true, true));
            ctrl.throws();
            assert!(!ctrl.crouches(true, true, true) && !ctrl.crouches(false, true, true), "{sees_first}");
        }
        // Pressed in the inventory, then let go after it's closed.
        assert!(
            !ctrl.crouches(true, false, true) && !ctrl.crouches(true, true, true) && !ctrl.crouches(false, true, true)
        );
    }
}
