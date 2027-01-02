//! How to get somewhere: given this `Ground` and what a body gets over, its `Gait`, the way there. All that walk, swim, fly or
//! dig find it the same way. They look for where they want to go from where they are, so they also find out if they can't get
//! there.
//!
//! Those that walk go by `footing`, which knows where one can stand: first from area to area, however far that is, and then
//! spot by spot through the first few of those areas. Loose snow makes no difference to their way: they float near its top,
//! and only go down in it where there's no room over it, or if that's where what they want is. Only those that can't walk
//! somewhere look at the blocks around them, for where to dig.
//!
//! Who goes there, why, and when they look again isn't known here: that's in `taiga-sim`.

mod flight;
mod footing;
mod gait;
mod ledges;
mod moves;
mod overland;
mod path;
mod reach;
mod running;
#[cfg(test)]
mod sky;

pub use flight::stops_flight;
pub use footing::Footing;
pub use gait::{Gait, clearing_time};
pub use overland::Pen;
pub use path::{ARRIVES, Path, along, less_deep, rise};
pub use reach::Reach;
pub use running::aside;

use glam::{IVec3, Vec3};
use taiga_chunks::chunk_manager::ChunkManager;
use taiga_matter::places::PlaceSet;
use taiga_matter::{FLAT_SIDES, Point};

/// The loaded chunks, and where one can stand in them.
#[derive(Clone, Copy)]
pub struct Ground<'a> {
    pub chunks: &'a ChunkManager,
    pub footing: &'a Footing,
}

/// Where one stands in the middle of a cell.
pub fn center(p: IVec3) -> Point {
    Point::from(p.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
}

/// Those cells, and some above and below.
pub fn columns(cells: impl IntoIterator<Item = IVec3>, down: i32, up: i32) -> PlaceSet<IVec3> {
    cells.into_iter().flat_map(|p| (-down..=up).map(move |y| p + IVec3::Y * y)).collect()
}

/// What's next to a cell, and a bit above and below.
pub fn beside(p: IVec3) -> PlaceSet<IVec3> {
    columns(FLAT_SIDES.map(|side| p + side), 1, 1)
}
