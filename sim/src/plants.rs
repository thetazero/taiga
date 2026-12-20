//! How plants grow: all of them by one rule, `Needs::speed`, and a table of what each needs. It goes by how warm the soil is,
//! how much daylight there is, and how well the ground suits them. What's scarcest holds them back.
//!
//! Nothing here knows the season, or whether someone planted it.

use crate::chunk::{ChunkPos, HEIGHT};
use crate::{Block, DAY, World};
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

pub(crate) const GRASS: Needs = needs(1.5, HARDY, Light::Sky(0.0, 0.5), Frost::DiesBack);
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

impl World {
    /// How much of the sky around a plant isn't behind leaves, 0 to 1. `None` if it's under a roof. Only what's right over it
    /// is one: a house beside it doesn't matter, so that crops grow in a small greenhouse too.
    pub(crate) fn open_sky(&self, p: IVec3) -> Option<f32> {
        let over = |x: i32, z: i32, is: fn(Block) -> bool| {
            let column = self.chunk(ChunkPos::of_block(x, z)).map(|chunk| chunk.under_sky(x, z));
            let from = (p.y + 1).clamp(0, HEIGHT) as usize;
            column.is_some_and(|column| column.iter().skip(from).any(|b| is(*b)))
        };
        if over(p.x, p.z, |b| !b.lets_plants_grow_under()) {
            return None;
        }
        let reach = -SHADED_FROM..=SHADED_FROM;
        let around = reach.clone().flat_map(|x| reach.clone().map(move |z| (x, z)));
        let around = around.filter(|(x, z)| x * x + z * z <= SHADED_FROM * SHADED_FROM);
        let (mut open, mut all) = (0, 0);
        for (x, z) in around {
            all += 1;
            open += i32::from(!over(p.x + x, p.z + z, Block::is_leaves));
        }
        Some(open as f32 / all as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
