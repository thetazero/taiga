//! How plants grow: all of them by one rule, `Needs::speed`, and a table of what each needs. It goes by how warm the soil is,
//! how much daylight there is, and how well the ground suits them. What's scarcest holds them back.
//!
//! Nothing here knows the season, or whether someone planted it. What's wild grows by chance, see `wild`, and crops steadily.

use crate::chunk::{ChunkPos, HEIGHT, SIZE};
use crate::climate::warmth;
use crate::{Block, DAY, World};
use glam::IVec3;

/// How many degrees over where it stops growing a plant grows as fast as it can.
const WARM: f32 = 2.0;
/// How many degrees under that is a hard frost for it, and for how many seconds it has to last.
const FROST: f32 = 3.0;
/// How cold tilled soil is when it freezes, in °C: when it's a hard frost for crops. It only thaws once it's warmer than that,
/// or it would change back and forth.
const SOIL_FREEZES: f32 = BARLEY.stops - FROST;
const SOIL_THAWS: f32 = SOIL_FREEZES + 1.0;
pub const FREEZES: f32 = 2.0 / 24.0 * DAY as f32;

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
    /// How many days it takes to grow, if it has all it needs: on average, if that's by chance. For what comes up by itself,
    /// that's how long it takes in a spot where nothing else would.
    pub days: f32,
    /// How cold the soil is when it stops growing, in °C.
    pub stops: f32,
    pub light: Light,
}

const fn needs(days: f32, stops: f32, light: Light) -> Needs {
    Needs { days, stops, light }
}

/// Where what grows wild stops, where the player starts. In colder places, it's hardier: by this many degrees for each that
/// it's usually colder there. So there's a shorter summer there, but there is one, though the soil hardly thaws.
const HARDY: f32 = -5.0;
const HARDIER: f32 = 0.8;

/// What comes up by itself. It's warm enough for about 12 days a year where the player starts, and most of it is gone after
/// each winter.
pub(crate) const GRASS: Needs = needs(8.0 / 3.0, HARDY, Light::Sky(0.0, 0.5));
pub(crate) const MUSHROOMS: Needs = needs(6.0, HARDY, Light::Shade);
/// And shrubs and sedge. They stand for years.
pub(crate) const REEDS: Needs = needs(12.0, HARDY, Light::Sky(0.0, 0.25));
/// As fast as they grow back in caves far away.
pub(crate) const FUNGI: Needs = needs(crate::regions::GROWS_BACK_BELOW, HARDY, Light::Dark);
/// How long it takes to spread by a block. Far away, it counts as grass, so it has to be as quick as that.
pub(crate) const MOSS: Needs = needs(2.0, HARDY, Light::Shade);
/// What comes back on what stays.
pub(crate) const BERRIES: Needs = needs(3.0, HARDY, Light::Sky(0.0, 0.25));
/// Up to how much open sky around it a bush is in deep shade, where it dies: see `crops::next`.
const DEEP_SHADE: f32 = 0.2;
/// How bushes come up.
pub(crate) const BUSH: Needs = needs(12.0, HARDY, Light::Sky(0.6, 0.9));
/// How many warm days it takes a young bush until it can have berries: about a year where the player starts.
pub(crate) const BUSH_GROWS: f32 = 12.0;
/// The same for one in deep shade to look unhealthy, and then to die, for a dead one to be gone, and for an unhealthy one to
/// recover in the light.
pub(crate) const BUSH_SICKENS: f32 = 6.0;
pub(crate) const BUSH_DIES: f32 = 12.0;
pub(crate) const BUSH_ROTS: f32 = 6.0;
pub(crate) const BUSH_RECOVERS: f32 = 4.0;
pub(crate) const BARK: Needs = needs(4.0, HARDY, Light::Shade);
/// As fast as they grow back far away.
pub(crate) const CONES: Needs = needs(crate::regions::GROWS_BACK, HARDY, Light::Shade);
/// It takes two of those years.
pub(crate) const TREE: Needs = needs(24.0, HARDY, Light::Sky(0.45, 0.75));
pub(crate) const TURNIP: Needs = crop(1.5);
pub(crate) const BARLEY: Needs = crop(2.0);
pub(crate) const CABBAGE: Needs = crop(2.5);

const fn crop(days: f32) -> Needs {
    needs(days, 0.0, Light::Sky(0.0, 0.75))
}

impl Light {
    /// How much of what it needs it gets, 0 to 1. `sky` is how much around it is open, or `None` under a roof.
    pub fn of(self, sky: Option<f32>) -> f32 {
        match (self, sky) {
            (Light::Dark, _) | (Light::Shade, Some(_)) => 1.0,
            (Light::Sky(none, full), Some(sky)) => ((sky - none) / (full - none)).clamp(0.0, 1.0),
            (_, None) => 0.0,
        }
    }
}

impl Needs {
    /// What one that grows at some place needs.
    pub fn at(&self, p: IVec3) -> Needs {
        self.where_warmer(warmth(p.as_vec3().into()))
    }

    /// The same, by how much warmer it usually is there than where the player starts.
    fn where_warmer(&self, warmer: f32) -> Needs {
        let is_wild = self.stops == HARDY;
        Needs { stops: self.stops + if is_wild { HARDIER * warmer.min(0.0) } else { 0.0 }, ..*self }
    }

    /// How fast it grows, of how fast it can, 0 to 1. `fit` is how well the ground suits it.
    pub fn speed(&self, soil: f32, sky: Option<f32>, fit: f32) -> f32 {
        self.least(self.warmth(soil), sky, fit)
    }

    /// How warm it is, of as warm as it needs, 0 to 1.
    pub fn warmth(&self, soil: f32) -> f32 {
        ((soil - self.stops) / WARM).clamp(0.0, 1.0)
    }

    /// `speed`, by its `warmth`.
    pub fn least(&self, warmth: f32, sky: Option<f32>, fit: f32) -> f32 {
        warmth.min(self.light.of(sky)).min(fit)
    }

    pub fn is_frost(&self, soil: f32) -> bool {
        soil < self.stops - FROST
    }
}

/// How far along a crop is.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Growth {
    /// 0 to 1.
    pub grown: f32,
    /// For how long there has been a hard frost, in seconds.
    pub chill: f32,
}

impl Growth {
    pub(crate) fn is_dead(&self) -> bool {
        self.chill >= FREEZES
    }

    /// Let some seconds pass, in which the soil was this warm, and frozen or not.
    pub(crate) fn pass(&mut self, needs: &Needs, soil: (f32, bool), sky: Option<f32>, fit: f32, seconds: f32) {
        if self.is_dead() {
            return;
        }
        let (soil, is_frozen) = soil;
        if is_frozen {
            self.chill = (self.chill + seconds).min(FREEZES);
            return;
        }
        self.chill = (self.chill - seconds).max(0.0);
        let more = needs.speed(soil, sky, fit) * seconds / (needs.days * DAY as f32);
        self.grown = (self.grown + more).min(1.0);
    }
}

/// Whether tilled soil that's this warm is frozen, if it was or wasn't before.
pub(crate) fn is_soil_frozen(soil: f32, was: bool) -> bool {
    soil < if was { SOIL_THAWS } else { SOIL_FREEZES }
}

/// Whether it's too dark for bushes, given how much of the sky is open around a place, or `None` under a roof.
pub(crate) fn is_deep_shade(sky: Option<f32>) -> bool {
    sky.is_none_or(|open| open <= DEEP_SHADE)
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
        open_sky(p, &|x, z| self.tops[((x - self.corner.0) * self.width + z - self.corner.1) as usize])
    }
}

/// The same, given how high up the highest leaves in each column around it are.
pub(crate) fn open_sky(p: IVec3, leaves: &dyn Fn(i32, i32) -> i32) -> f32 {
    let reach = -SHADED_FROM..=SHADED_FROM;
    let around = reach.clone().flat_map(|x| reach.clone().map(move |z| (x, z)));
    let (mut open, mut all) = (0, 0);
    for (x, z) in around.filter(|(x, z)| x * x + z * z <= SHADED_FROM * SHADED_FROM) {
        all += 1;
        open += i32::from(leaves(p.x + x, p.z + z) <= p.y);
    }
    open as f32 / all as f32
}

impl World {
    /// Whether a roof keeps daylight from a plant, or the sun from the land. Only what's right over it is one: a house beside it
    /// doesn't matter, so that crops grow in a small greenhouse too. Loose snow isn't one: it's gone before things grow, though
    /// it may lie there when a chunk catches up on a summer.
    pub(crate) fn has_roof(&self, p: IVec3) -> bool {
        self.is_under(p, |b| !b.lets_daylight_by() && b != Block::Snow)
    }

    /// Whether it's dark in a place right now, by what's right over it. That may be loose snow, too.
    pub(crate) fn is_in_the_dark(&self, p: IVec3) -> bool {
        self.is_under(p, |b| !b.lets_daylight_by())
    }

    fn is_under(&self, p: IVec3, is_it: impl Fn(Block) -> bool) -> bool {
        let column = self.chunk(ChunkPos::of_block(p.x, p.z)).map(|chunk| chunk.under_sky(p.x, p.z));
        let from = (p.y + 1).clamp(0, HEIGHT) as usize;
        column.is_some_and(|column| column.iter().skip(from).any(|&b| is_it(b)))
    }

    /// How much of the sky around a plant isn't behind leaves, 0 to 1. `None` if it's under a roof.
    pub fn open_sky(&self, p: IVec3) -> Option<f32> {
        // Only leaves that are higher count, and most of a column isn't.
        let from = (p.y + 1).clamp(0, HEIGHT) as usize;
        let has_leaves = |x: i32, z: i32| {
            let column = self.chunk(ChunkPos::of_block(x, z)).map(|chunk| chunk.under_sky(x, z));
            column.and_then(|column| column.get(from..)).is_some_and(|over| over.iter().any(|b| b.is_leaves()))
        };
        (!self.has_roof(p)).then(|| open_sky(p, &|x, z| if has_leaves(x, z) { i32::MAX } else { i32::MIN }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::YEAR;

    const OPEN: Option<f32> = Some(1.0);

    #[test]
    fn the_open_sky_over_a_place_is_the_same_as_over_a_chunk() {
        let mut world = crate::made::world(1, 2);
        let at = world.prepare(-40, 0).floor().as_ivec3();
        let pos = ChunkPos::of_block(at.x, at.z);
        let canopy = Canopy::over_chunk(&world, pos);
        let places = pos.columns().flat_map(|(x, z)| (-1..12).step_by(3).map(move |up| IVec3::new(x, at.y + up, z)));
        let open: Vec<_> = places.filter_map(|p| Some((world.open_sky(p)?, canopy.open(p)))).collect();
        assert!(open.iter().all(|(here, over)| here == over));
        assert!(open.iter().any(|o| o.0 < 0.8) && open.iter().any(|o| o.0 == 1.0), "some trees, and some room");
    }

    fn after(needs: Needs, soil: f32, sky: Option<f32>, days: f32) -> Growth {
        let mut growth = Growth::default();
        (0..100).for_each(|_| growth.pass(&needs, (soil, needs.is_frost(soil)), sky, 1.0, days * DAY as f32 / 100.0));
        growth
    }

    #[test]
    fn loose_snow_on_a_tree_is_no_roof_for_what_is_under_it_but_packed_snow_is() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::new(8, 200, 8);
        world.set(p + IVec3::Y * 3, Block::SpruceLeaves);
        let mut sky = |snow: Block| {
            world.set(p + IVec3::Y * 4, snow);
            (world.open_sky(p), world.is_in_the_dark(p))
        };
        let (light, _) = sky(Block::Air);
        assert!(light.is_some_and(|open| open > 0.9));
        assert_eq!((sky(Block::Snow), sky(Block::PackedSnow)), ((light, true), (None, true)));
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
        assert!(frozen.is_dead());
        frozen.pass(&BARLEY, (9.0, false), OPEN, 1.0, DAY as f32);
        assert!(frozen.is_dead() && frozen.grown == 0.0);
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

    #[test]
    fn wild_plants_have_a_summer_everywhere_and_the_colder_the_shorter() {
        let around = crate::torus::AROUND as f32;
        let days = |needs: &Needs, z: f32| {
            let p = glam::Vec3::new(0.0, 60.0, z * around);
            let soils = crate::snow::Past::new(1, 2.0 * YEAR).ground(p, false).soils(2.0 * YEAR);
            soils.warmth(YEAR, YEAR, &needs.at(p.as_ivec3())) * (YEAR / DAY) as f32
        };
        let wild = [-0.25, -0.12, 0.0, 0.05, 0.25].map(|z| days(&TREE, z));
        assert!(wild.is_sorted() && wild[0] > 1.0 && wild[4] > 23.0, "{wild:?}");
        assert!((10.0..14.0).contains(&wild[2]), "trees take about two years where the player starts: {wild:?}");
        // Barley ripens in summer there, but not in the north.
        let barley = [-0.12, 0.0].map(|z| days(&BARLEY, z));
        assert!(barley[0] == 0.0 && barley[1] > 2.0 * BARLEY.days, "{barley:?}");
    }
}
