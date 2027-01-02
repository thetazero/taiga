//! The second world gen, to be worked on. So far, it does all as `v1` does.
//!
//! To change something, write a function here with the name of the one in `v1` that it's instead of: it goes before that one.
//! What it needs to be different further down is copied too, never changed in place, as `v1` uses it: a test there fails if
//! its land changes.
//!
//! These only know of each other what you tell them. If `generate` makes other land, then `ground`, `glimpse`, `guess_cave`
//! and the rest have to say so too, or animals far away and the globe in the menu go by land that isn't there.

pub use crate::v1::*;
