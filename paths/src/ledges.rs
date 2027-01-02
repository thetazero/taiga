//! Ledges that one can get down onto, but not walk away from.

use crate::footing::fits;
use crate::moves::Moves;
use crate::overland::ShutIn;
use crate::reach::MOST_AROUND;
use crate::{Gait, Ground, Path, Reach};
use glam::IVec3;
use taiga_matter::places::PlaceSet;
use taiga_matter::{FLAT_SIDES, Point};

impl Reach {
    /// All that one can walk to, if it can't walk away from there, and how much it looked at to tell. If that's a lot
    /// of land, or more than so many cells, it isn't stuck.
    pub fn ledge(ground: Ground, gait: &Gait, (pos, width): (Point, f32), most: usize) -> (Option<Self>, usize) {
        let moves = Moves::new(ground, gait);
        let Some(start) = moves.start(pos, width) else { return (None, 0) };
        let Some(area) = moves.treads.area(start) else { return (None, 0) };
        // By areas first: that's quick where the land goes on, as it mostly does.
        let ShutIn { shut, looked, .. } = ground.shut_in(gait, std::iter::once(area), (MOST_AROUND, MOST_AROUND));
        if !shut.contains(&area) {
            return (None, looked);
        }
        let none = PlaceSet::default();
        let steps = |from, go: &mut dyn FnMut(IVec3, u32)| moves.steps(from, &none, None, go);
        let reach = Self::spread(gait, (pos, start), (None, 0), |_| false, most, steps);
        let looked = looked + reach.looked;
        (Some(reach).filter(|r| r.knows), looked)
    }

    /// The lowest drop from here to where it can't walk, and the nearest of those: from which cell, and to which.
    fn lowest_drop(&self, ground: Ground, gait: &Gait) -> Option<(IVec3, IVec3)> {
        let moves = Moves::new(ground, gait);
        let mut lowest = None;
        for &from in &self.seen {
            let Some(here) = moves.treads.at(from) else { continue };
            for beside in FLAT_SIDES.map(|side| from + side) {
                for spot in moves.treads.column(beside.x, beside.z) {
                    let (to, falls) = (beside.with_y(spot.y()), -here.rise(*spot));
                    let is_off = falls > 0.0 && fits(here.clearance(*spot), gait.tall) && !self.nodes.contains_key(&to);
                    if is_off && moves.cost(to).is_some() && lowest.is_none_or(|(least, _)| falls < least) {
                        lowest = Some((falls, (from, to)));
                    }
                }
            }
        }
        lowest.map(|l| l.1)
    }
    /// The way off a ledge, by the lowest drop.
    pub fn path_off(&self, ground: Ground, gait: &Gait) -> Option<Path> {
        let (from, to) = self.lowest_drop(ground, gait)?;
        // The drop is what it's for, or one would count as there while it's still on the edge, over deep snow.
        Some(self.path(ground, gait, from).and_then(to))
    }
}
