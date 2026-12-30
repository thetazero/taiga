//! The seasons, the sun and the weather, which is simulated as air on a coarse grid around the whole world. It never looks at
//! blocks or the ground: how high up and how far north a place is, is all it knows of it.
//!
//! The weather here is as if nothing ever changed it, or in whatever air is passed in. Keeping that of a world that's played in
//! is up to `skies.rs` in `taiga-sim`.

pub mod air;
pub mod seasons;
pub mod sun;
pub mod weather;
pub mod wind;

pub use seasons::*;
pub use weather::*;
