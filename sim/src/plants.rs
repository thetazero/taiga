//! How plants grow: all of them by one rule, `Needs::speed`, and a table of what each needs. It goes by how warm the soil is,
//! how much daylight there is, and how well the ground suits them. What's scarcest holds them back.
//!
//! Nothing here knows the season, or whether someone planted it.

use crate::chunk::{ChunkPos, HEIGHT, SIZE};
use crate::{DAY, World};
use glam::IVec3;

/// How many degrees over where it stops growing a plant grows as fast as it can.
const WARM: f32 = 2.0;
/// How many degrees under that is a hard frost for it, and for how many seconds it has to last.
const FROST: f32 = 3.0;
pub const FREEZES: f32 = 2.0 / 24.0 * DAY as f32;

/// What a hard frost does to a plant.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Frost {
    Rests,
    /// It starts over.
    DiesBack,
    Dies,
}

/// The daylight that a plant needs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Light {
    /// None, even under a roof.
    Dark,
    /// Any that isn't under a roof.
    Shade,
    /// It doesn't grow with this much open sky around it, and grows as fast as it can with that much, 0 to 1.
    Sky(f32, f32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Needs {
    /// How many days it takes to grow, if it has all it needs.
    pub days: f32,
    /// How cold the soil is when it stops growing, in °C.
    pub stops: f32,
    pub light: Light,
    pub frost: Frost,
}

const fn needs(days: f32, stops: f32, light: Light, frost: Frost) -> Needs {
    Needs { days, stops, light, frost }
}

/// Where what grows wild stops: the soil in the north hardly thaws.
const HARDY: f32 = -5.0;

pub(crate) const GRASS: Needs = needs(1.25, HARDY, Light::Sky(0.0, 0.5), Frost::DiesBack);
pub(crate) const BERRIES: Needs = needs(3.0, HARDY, Light::Sky(0.0, 0.25), Frost::DiesBack);
pub(crate) const MUSHROOMS: Needs = needs(3.0, HARDY, Light::Shade, Frost::DiesBack);
pub(crate) const REEDS: Needs = needs(4.0, HARDY, Light::Sky(0.0, 0.25), Frost::Rests);
pub(crate) const MOSS: Needs = needs(3.0, HARDY, Light::Shade, Frost::Rests);
pub(crate) const TURNIP: Needs = crop(1.5);
pub(crate) const BARLEY: Needs = crop(2.0);
pub(crate) const CABBAGE: Needs = crop(2.5);
pub(crate) const TREE: Needs = needs(20.0, HARDY, Light::Sky(0.45, 0.75), Frost::Rests);
pub(crate) const BARK: Needs = needs(4.0, HARDY, Light::Shade, Frost::Rests);
pub(crate) const FUNGI: Needs = needs(3.0, HARDY, Light::Dark, Frost::Rests);

const fn crop(days: f32) -> Needs {
    needs(days, 0.0, Light::Sky(0.0, 0.75), Frost::Dies)
}

impl Light {
    /// How much of what it needs it gets, 0 to 1. `sky` is how much around it is open, or `None` under a roof.
    fn of(self, sky: Option<f32>) -> f32 {
        match (self, sky) {
            (Light::Dark, _) | (Light::Shade, Some(_)) => 1.0,
            (Light::Sky(none, full), Some(sky)) => ((sky - none) / (full - none)).clamp(0.0, 1.0),
            (_, None) => 0.0,
        }
    }
}

impl Needs {
    /// How fast it grows, of how fast it can, 0 to 1. `fit` is how well the ground suits it.
    pub fn speed(&self, soil: f32, sky: Option<f32>, fit: f32) -> f32 {
        let warmth = ((soil - self.stops) / WARM).clamp(0.0, 1.0);
        warmth.min(self.light.of(sky)).min(fit)
    }

    pub fn is_frost(&self, soil: f32) -> bool {
        soil < self.stops - FROST
    }
}

/// How far along a plant is.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Growth {
    /// 0 to 1.
    pub grown: f32,
    /// For how long there has been a hard frost, in seconds.
    pub chill: f32,
}

impl Growth {
    pub(crate) fn is_dead(&self, needs: &Needs) -> bool {
        needs.frost == Frost::Dies && self.chill >= FREEZES
    }

    /// Let some seconds pass, in which the soil was this warm.
    pub(crate) fn pass(&mut self, needs: &Needs, soil: f32, sky: Option<f32>, fit: f32, seconds: f32) {
        if self.is_dead(needs) {
            return;
        }
        if needs.is_frost(soil) {
            self.chill = (self.chill + seconds).min(FREEZES);
            if self.chill >= FREEZES && needs.frost == Frost::DiesBack {
                self.grown = 0.0;
            }
            return;
        }
        self.chill = (self.chill - seconds).max(0.0);
        let more = needs.speed(soil, sky, fit) * seconds / (needs.days * DAY as f32);
        self.grown = (self.grown + more).min(1.0);
    }
}

/// How far around a plant trees shade it, in blocks.
const SHADED_FROM: i32 = 3;

/// The highest leaves in each column of some land, to look up how much light many plants get.
pub(crate) struct Canopy {
    corner: (i32, i32),
    width: i32,
    /// Along x, then z. `i32::MIN` if there are none.
    tops: Vec<i32>,
}

impl Canopy {
    /// Over all plants in a square with this corner, this wide.
    fn over(world: &World, corner: (i32, i32), width: i32) -> Self {
        let corner = (corner.0 - SHADED_FROM, corner.1 - SHADED_FROM);
        let width = width + 2 * SHADED_FROM;
        let columns = (0..width).flat_map(|x| (0..width).map(move |z| (corner.0 + x, corner.1 + z)));
        let top = |(x, z): (i32, i32)| {
            let column = world.chunk(ChunkPos::of_block(x, z))?.under_sky(x, z);
            column.iter().rposition(|b| b.is_leaves()).map(|y| y as i32)
        };
        Self { corner, width, tops: columns.map(|c| top(c).unwrap_or(i32::MIN)).collect() }
    }

    pub fn over_chunk(world: &World, pos: ChunkPos) -> Self {
        Self::over(world, (pos.x * SIZE, pos.z * SIZE), SIZE)
    }

    /// How much of the sky around a place isn't behind leaves, 0 to 1.
    pub fn open(&self, p: IVec3) -> f32 {
        let reach = -SHADED_FROM..=SHADED_FROM;
        let around = reach.clone().flat_map(|x| reach.clone().map(move |z| (x, z)));
        let (mut open, mut all) = (0, 0);
        for (x, z) in around.filter(|(x, z)| x * x + z * z <= SHADED_FROM * SHADED_FROM) {
            let (x, z) = (p.x + x - self.corner.0, p.z + z - self.corner.1);
            all += 1;
            open += i32::from(self.tops[(x * self.width + z) as usize] <= p.y);
        }
        open as f32 / all as f32
    }
}

impl World {
    /// Whether a roof keeps daylight from a plant. Only what's right over it is one: a house beside it doesn't matter, so that crops
    /// grow in a small greenhouse too.
    pub(crate) fn is_in_the_dark(&self, p: IVec3) -> bool {
        let column = self.chunk(ChunkPos::of_block(p.x, p.z)).map(|chunk| chunk.under_sky(p.x, p.z));
        let from = (p.y + 1).clamp(0, HEIGHT) as usize;
        column.is_some_and(|column| column.iter().skip(from).any(|b| !b.lets_plants_grow_under()))
    }

    /// How much of the sky around a plant isn't behind leaves, 0 to 1. `None` if it's under a roof.
    pub fn open_sky(&self, p: IVec3) -> Option<f32> {
        (!self.is_in_the_dark(p)).then(|| Canopy::over(self, (p.x, p.z), 1).open(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Block;

    const OPEN: Option<f32> = Some(1.0);

    fn after(needs: Needs, soil: f32, sky: Option<f32>, days: f32) -> Growth {
        let mut growth = Growth::default();
        (0..100).for_each(|_| growth.pass(&needs, soil, sky, 1.0, days * DAY as f32 / 100.0));
        growth
    }

    #[test]
    fn what_is_scarcest_holds_a_plant_back() {
        assert_eq!(BARLEY.speed(20.0, OPEN, 1.0), 1.0);
        assert_eq!(BARLEY.speed(1.0, Some(0.375), 1.0), 0.5, "not a quarter");
        assert_eq!(BARLEY.speed(1.0, OPEN, 0.2), 0.2);
        assert_eq!(BARLEY.speed(0.0, OPEN, 1.0), 0.0);
    }

    #[test]
    fn only_fungi_grow_under_a_roof_and_trees_not_in_a_thicket() {
        let grow = [GRASS, BERRIES, MUSHROOMS, REEDS, MOSS, BARLEY, TREE, FUNGI].map(|n| n.speed(9.0, None, 1.0));
        assert_eq!(grow, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!([0.4, 0.75].map(|sky| TREE.speed(9.0, Some(sky), 1.0)), [0.0, 1.0]);
    }

    #[test]
    fn crops_wait_in_cold_soil_and_die_in_a_hard_frost() {
        assert_eq!(after(BARLEY, -1.0, OPEN, 9.0), Growth::default());
        assert!(after(BARLEY, 5.0, OPEN, 2.01).grown >= 1.0);
        let mut frozen = after(BARLEY, -4.0, OPEN, 0.1);
        assert!(frozen.is_dead(&BARLEY));
        frozen.pass(&BARLEY, 9.0, OPEN, 1.0, DAY as f32);
        assert!(frozen.is_dead(&BARLEY) && frozen.grown == 0.0);
    }

    #[test]
    fn a_hard_frost_takes_berries_but_not_reeds() {
        for (needs, left) in [(BERRIES, 0.0), (REEDS, 1.0)] {
            let mut growth = Growth { grown: 1.0, chill: 0.0 };
            growth.pass(&needs, -9.0, OPEN, 1.0, FREEZES);
            assert_eq!(growth.grown, left);
            growth.pass(&needs, 5.0, OPEN, 1.0, needs.days * DAY as f32 + 1.0);
            assert_eq!(growth, Growth { grown: 1.0, chill: 0.0 });
        }
    }

    #[test]
    fn only_leaves_that_are_higher_and_near_shade_a_plant() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::new(8, 200, 8);
        let mut sky = |at: IVec3, block: Block| {
            let before = world.at(at).unwrap();
            world.put(at, block);
            let open = world.open_sky(p);
            assert_eq!(
                open,
                (!world.is_in_the_dark(p)).then(|| Canopy::over_chunk(&world, ChunkPos::new(0, 0)).open(p))
            );
            world.put(at, before);
            open
        };
        let some = 28.0 / 29.0;
        assert_eq!(sky(p + IVec3::new(2, 5, 0), Block::SpruceLeaves), Some(some));
        assert_eq!(sky(p + IVec3::Y * 5, Block::SpruceLeaves), Some(some));
        assert_eq!(sky(p + IVec3::new(4, 5, 0), Block::SpruceLeaves), Some(1.0));
        assert_eq!(sky(p + IVec3::new(2, 5, 0), Block::Planks), Some(1.0), "a house beside it");
        assert_eq!([Block::Glass, Block::Window, Block::Ice].map(|b| sky(p + IVec3::Y * 5, b)), [Some(1.0); 3]);
        assert_eq!(sky(p + IVec3::Y * 5, Block::Planks), None);
    }
}
