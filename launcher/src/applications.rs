//! Taiga among the applications of this computer, with its icon.
//!
//! What's started from there is a copy of the launcher, as the one that was downloaded may be deleted. The copy starts the
//! newest launcher like any other: see `start`.

use crate::store::Store;
use std::io;

#[cfg_attr(windows, path = "applications/windows.rs")]
#[cfg_attr(target_os = "macos", path = "applications/mac.rs")]
#[cfg_attr(not(any(windows, target_os = "macos")), path = "applications/linux.rs")]
mod system;

#[cfg(target_os = "linux")]
pub use system::NAME;
pub use system::is_there;

/// There once it has been added. From then on, only the button adds or removes it.
const ADDED: &str = "added-to-applications";

/// Add it, unless that has been done before, or whoever uses this computer has put it there.
pub fn add_first_time(store: &Store) -> Result<(), String> {
    if store.0.join(ADDED).exists() || system::is_there_by_hand(store) { Ok(()) } else { add(store) }
}

pub fn add(store: &Store) -> Result<(), String> {
    let added = system::add(store).and_then(|()| store.keep(ADDED, b""));
    added.map_err(|error: io::Error| format!("Couldn't add it to your applications: {error}"))
}

pub fn remove(store: &Store) -> Result<(), String> {
    system::remove(store).map_err(|error| format!("Couldn't remove it from your applications: {error}"))
}
