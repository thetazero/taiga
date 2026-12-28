//! Flowers: some of the grass in clearings blooms, from spring until autumn. They come up like grass does, see `wild`.
//! So do wild turnips, cabbage and flax, in patches here and there, which stand until winter.

use crate::climate::{Season, season, withers};
pub use taiga_matter::flowers::*;
pub(crate) use taiga_worldgen::flowers::*;

/// Whether flowers bloom at a time and a z.
pub(crate) fn bloom(time: f64, z: f32) -> bool {
    !withers(z) || matches!(season(time), Season::Spring | Season::LateSummer)
}
