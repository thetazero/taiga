//! Heat that passes sideways between columns of ground and water beside each other. What's at the same height touches, be
//! it ground or water, and heat passes by how much of it does, and by what both keep in.

use super::ground::{Column, Ground, LAYERS, THICK, between};
use super::water::{DEEPEST, Water, mass_below};
use crate::World;
use crate::chunk::{ChunkPos, SIZE, nth_column};
use glam::IVec3;
use std::ops::Range;
use taiga_matter::passing::{EARTH, EARTH_MASS, TOUCHING, WATER_MASS, passes};

/// How far around a chunk matters to how warm its ground is at first, in blocks.
const MARGIN: i32 = 5;
/// How many times that's gone over at most, and how little has to change to be done sooner, in degrees.
const TIMES: usize = 12;
const SETTLED: f32 = 0.01;

/// A layer of ground or of water in a column.
#[derive(Clone, Copy)]
struct Part {
    /// The heights it's between, in blocks.
    low: i32,
    high: i32,
    /// What's between its middle and its side keeps in this much, for each block of height.
    resistance: f32,
    /// Heat it takes to warm it by a degree. There's no end of that where it stays as warm as it is.
    mass: f32,
    temperature: f32,
}

/// Two parts that touch, and the heat that passes between them per degree of difference.
#[derive(Clone, Copy)]
struct Link {
    parts: [usize; 2],
    passes: f32,
}

/// Which ground each part of some ground touches, and the heat that passes between them per degree of difference: what of all
/// links `Columns::settle` goes over again and again.
struct Beside {
    links: Vec<(u32, f32)>,
    /// Where in there those of each part end.
    ends: Vec<usize>,
}

impl Beside {
    /// `ground` is which of the `count` parts are ground, from the first on.
    fn new(links: &[Link], ground: &[usize], count: usize) -> Self {
        let mut nth = vec![None; count];
        ground.iter().enumerate().for_each(|(i, &part)| nth[part] = Some(i));
        // Both ways, but only between ground.
        let both = || {
            let between = links.iter().filter(|link| link.parts.iter().all(|&part| nth[part].is_some()));
            between.flat_map(|&Link { parts: [a, b], passes }| [(a, b, passes), (b, a, passes)])
        };
        let mut ends = vec![0; ground.len()];
        both().for_each(|(part, ..)| ends[nth[part].unwrap_or(0)] += 1);
        let mut all = 0;
        for end in &mut ends {
            // Where they begin, until they're all there.
            all += std::mem::replace(end, all);
        }
        let mut found = vec![(0, 0.0); all];
        for (part, other, passes) in both() {
            let at = &mut ends[nth[part].unwrap_or(0)];
            found[*at] = (other as u32, passes);
            *at += 1;
        }
        Self { links: found, ends }
    }

    /// Those of each part.
    fn each(&self) -> impl DoubleEndedIterator<Item = &[(u32, f32)]> + ExactSizeIterator {
        let begin = |i: usize| if i == 0 { 0 } else { self.ends[i - 1] };
        (0..self.ends.len()).map(move |i| &self.links[begin(i)..self.ends[i]])
    }
}

/// The water in a column.
struct Wet {
    /// The y of its topmost block.
    y: i32,
    /// How warm that is, and what's below.
    top: f32,
    bottom: f32,
    iced: bool,
}

/// Columns in a square, some of which may not be known.
#[derive(Default)]
struct Columns {
    parts: Vec<Part>,
    /// Which of those are each column's: its layers of ground, then the top of its water, and what's below that.
    columns: Vec<Range<usize>>,
}

impl Columns {
    fn add(&mut self, column: Option<(&Column, Option<Wet>)>) {
        let first = self.parts.len();
        if let Some((ground, wet)) = column {
            let mut high = ground.top + 1;
            for (thick, temperature) in THICK.into_iter().zip(ground.layers) {
                let low = high - thick as i32;
                self.parts.push(Part { low, high, resistance: EARTH, mass: EARTH_MASS * thick, temperature });
                high = low;
            }
            if let Some(Wet { y, top, bottom, iced }) = wet {
                let depth = (y - ground.top).clamp(1, DEEPEST);
                // Ice stays at 0 degrees until it has melted.
                let mass = if iced { f32::INFINITY } else { WATER_MASS };
                let part = Part { low: y, high: y + 1, resistance: TOUCHING, mass, temperature: top };
                let below = Part { low: y + 1 - depth, high: y, mass: mass_below(depth), temperature: bottom, ..part };
                self.parts.extend([part, below]);
            }
        }
        self.columns.push(first..self.parts.len());
    }

    /// Where those beside each other touch.
    fn links(&self) -> Vec<Link> {
        let width = self.columns.len().isqrt();
        let mut links = Vec::new();
        for (i, here) in self.columns.iter().enumerate() {
            let along_x = (i + width < self.columns.len()).then_some(i + width);
            let along_z = ((i + 1) % width != 0).then_some(i + 1);
            for there in along_x.into_iter().chain(along_z) {
                for (a, b) in here.clone().flat_map(|a| self.columns[there].clone().map(move |b| (a, b))) {
                    let passes = touching(&self.parts[a], &self.parts[b]);
                    if passes > 0.0 {
                        links.push(Link { parts: [a, b], passes });
                    }
                }
            }
        }
        links
    }

    /// Let heat through for a while, and add what each part gets to `got`. With more than a few minutes at a time, it'd
    /// swing back and forth.
    fn pass(&mut self, links: &[Link], seconds: f32, got: &mut [f32]) {
        let mut heat = vec![0.0; self.parts.len()];
        for &Link { parts: [a, b], passes } in links {
            let passed = passes * (self.parts[b].temperature - self.parts[a].temperature) * seconds;
            heat[a] += passed;
            heat[b] -= passed;
        }
        for (i, part) in self.parts.iter_mut().enumerate() {
            part.temperature += heat[i] / part.mass;
            got[i] += heat[i];
        }
    }

    /// Ground that's as warm as it'd be with nothing beside it gets as warm as it is in the end with what there is.
    /// `over` is the heat that passes between each column and what's over it, per degree of difference.
    fn settle(&mut self, over: &[f32]) {
        let mut links = self.links();
        let count = self.parts.len();
        // What comes in from the sides, which is more than what it'd be as warm with, and what lets that out again.
        let (mut comes, mut passes) = (vec![0.0; count], vec![0.0; count]);
        for &Link { parts: [a, b], passes } in &links {
            let heat = passes * (self.parts[b].temperature - self.parts[a].temperature);
            comes[a] += heat;
            comes[b] -= heat;
        }
        for (column, over) in self.columns.iter().zip(over).filter(|(c, _)| !c.is_empty()) {
            passes[column.start] += over;
            links.extend(
                (1..LAYERS).map(|i| Link { parts: [column.start + i - 1, column.start + i], passes: between(i) }),
            );
        }
        for link in &links {
            link.parts.iter().for_each(|&i| passes[i] += link.passes);
        }
        let ground: Vec<_> = self.columns.iter().flat_map(|c| c.clone().take(LAYERS)).collect();
        let beside = Beside::new(&links, &ground, count);
        // How much warmer each is because of that. Water stays as warm as it is.
        let mut warmer = vec![0.0_f32; count];
        for time in 0..TIMES {
            let mut changed = 0.0_f32;
            let mut warm = |(&i, beside): (&usize, &[(u32, f32)])| {
                let heat = beside.iter().fold(comes[i], |heat, &(j, passes)| heat + passes * warmer[j as usize]);
                let now = heat / passes[i];
                changed = changed.max((now - warmer[i]).abs());
                warmer[i] = now;
            };
            // What's gone over later goes by how warm the others are already, so it takes turns which end that is.
            let all = ground.iter().zip(beside.each());
            if time % 2 == 0 {
                all.for_each(&mut warm)
            } else {
                all.rev().for_each(&mut warm)
            }
            if changed < SETTLED {
                break;
            }
        }
        for (part, warmer) in self.parts.iter_mut().zip(warmer) {
            part.temperature += warmer;
        }
    }

    /// How warm the layers of ground in a column are.
    fn layers(&self, column: usize) -> [f32; LAYERS] {
        let first = self.columns[column].start;
        std::array::from_fn(|i| self.parts[first + i].temperature)
    }

    fn set_layers(&mut self, column: usize, layers: [f32; LAYERS]) {
        let first = self.columns[column].start;
        for (part, layer) in self.parts[first..].iter_mut().zip(layers) {
            part.temperature = layer;
        }
    }
}

/// The heat that passes between two parts of columns beside each other, per degree of difference.
fn touching(a: &Part, b: &Part) -> f32 {
    let height = a.high.min(b.high) - a.low.max(b.low);
    height.max(0) as f32 * passes(a.resistance, b.resistance)
}

/// The columns of a chunk and so many around it, along z, then x.
fn around(pos: ChunkPos, margin: i32) -> impl Iterator<Item = (i32, i32)> {
    let across = move || -margin..SIZE + margin;
    across().flat_map(move |x| across().map(move |z| (pos.x * SIZE + x, pos.z * SIZE + z)))
}

/// Which of those each of the chunk's own is, in the order they're kept in.
fn own(margin: i32) -> impl Iterator<Item = usize> {
    let width = SIZE + 2 * margin;
    (0..SIZE * SIZE).map(move |i| ((i / SIZE + margin) * width + i % SIZE + margin) as usize)
}

impl World {
    /// The water over the ground in a column, if there is any. Where it isn't known, it's as warm as `usual`.
    fn wet_in(&self, x: i32, z: i32, ground: i32, usual: Water) -> Option<Wet> {
        let pos = ChunkPos::of_block(x, z);
        self.chunks.get(&pos)?;
        let p = self.surface_in(x, z);
        let y = p.y;
        if y <= ground || !self.is_wet_at(p) {
            return None;
        }
        let Water { top, bottom, ice, .. } = match self.waters.get(&pos).is_some_and(|w| !w.is_empty()) {
            true => self.water_in(p),
            false => usual,
        };
        let warm = self.warm_at(p);
        Some(Wet { y, top: top + warm, bottom: bottom + warm, iced: ice > 0.0 })
    }

    /// Ground in a chunk that was found from the weather alone gets as warm as what's around it makes it. `find` finds
    /// that in a column, by the y of its top, and the heat that passes between it and what's over it.
    pub(super) fn settle_ground(
        &self,
        pos: ChunkPos,
        usual: Water,
        find: impl Fn(IVec3) -> (Column, f32),
    ) -> Vec<Column> {
        let mut columns = Columns::default();
        let mut over = Vec::new();
        let mut tops = Vec::new();
        for (x, z) in around(pos, MARGIN) {
            let found = self.ground(x, z).map(|top| find(IVec3::new(x, top, z)));
            let column = found.as_ref().map(|(column, _)| (column, self.wet_in(x, z, column.top, usual)));
            columns.add(column);
            over.push(found.map_or(0.0, |f| f.1));
            tops.push(found.map_or(0, |f| f.0.top));
        }
        columns.settle(&over);
        own(MARGIN).map(|i| Column { top: tops[i], layers: columns.layers(i) }).collect()
    }

    /// In each of some steps, `down` passes heat up and down in the ground of a chunk, and then it passes sideways there,
    /// and between it and what's right beside it. That gets its part in its own turn.
    pub(super) fn pass_sideways(
        &mut self,
        pos: ChunkPos,
        ground: &mut Ground,
        steps: usize,
        seconds: f32,
        down: impl Fn(&mut Ground, usize),
    ) {
        let mut columns = Columns::default();
        for (x, z) in around(pos, 1) {
            let there = ChunkPos::of_block(x, z);
            let known = if there == pos { Some(&*ground) } else { self.grounds.get(&there) };
            let column = known.map(|g| &g.columns[nth_column(x, z)]);
            columns.add(column.map(|c| (c, self.wet_in(x, z, c.top, Water::default()))));
            if there != pos {
                // It stays as warm as it is.
                let last = columns.columns.last().cloned().unwrap_or_default();
                columns.parts[last].iter_mut().for_each(|p| p.mass = f32::INFINITY);
            }
        }
        let links = columns.links();
        let mut got = vec![0.0; columns.parts.len()];
        for step in 0..steps {
            down(ground, step);
            ground.columns.iter().zip(own(1)).for_each(|(column, i)| columns.set_layers(i, column.layers));
            columns.pass(&links, seconds, &mut got);
            ground.columns.iter_mut().zip(own(1)).for_each(|(column, i)| column.layers = columns.layers(i));
        }
        let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        let waters: Vec<_> = (0..SIZE * SIZE)
            .zip(own(1))
            .filter_map(|(at, i)| {
                let water = columns.columns[i].clone().nth(LAYERS)?;
                let p = corner + IVec3::new(at / SIZE, columns.parts[water].low, at % SIZE);
                // Roofed over, it stays as it is, as in `water.rs`.
                let depth = self.open_water(p)?;
                Some((p, got[water], got[water + 1] / mass_below(depth)))
            })
            .collect();
        for (p, top, below) in waters {
            let Some(water) = self.water_at(p) else { continue };
            let was = *water;
            water.soak(top);
            water.bottom += below;
            let ice = water.ice;
            if ice != was.ice {
                let ice = self.trade_ice(p, was, ice);
                self.water_at(p).expect("it was just there").ice = ice;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ground(top: i32, temperature: f32) -> Column {
        Column { top, layers: [temperature; LAYERS] }
    }

    fn water(y: i32, temperature: f32) -> Wet {
        Wet { y, top: temperature, bottom: temperature, iced: false }
    }

    /// Let heat through a minute at a time. Returns how much each part got.
    fn pass(columns: &mut Columns, minutes: u32) -> Vec<f32> {
        let (links, mut got) = (columns.links(), vec![0.0; columns.parts.len()]);
        (0..minutes).for_each(|_| columns.pass(&links, 60.0, &mut got));
        got
    }

    /// Rows of columns along z that are all the same, from what each of those is.
    fn rows(of: &[(Column, Option<f32>)]) -> Columns {
        let mut columns = Columns::default();
        for (column, wet) in of {
            (0..of.len()).for_each(|_| columns.add(Some((column, wet.map(|t| water(10, t))))));
        }
        columns
    }

    #[test]
    fn heat_passes_where_things_touch_and_none_is_lost() {
        // Water 2 deep, beside ground as high as it.
        let mut columns = rows(&[(ground(8, 30.0), Some(30.0)), (ground(10, 0.0), None)]);
        let heat = |c: &Columns| c.parts.iter().map(|p| p.mass * p.temperature).sum::<f32>();
        let before = heat(&columns);
        let got = pass(&mut columns, 10);
        assert!((heat(&columns) / before - 1.0).abs() < 1e-3);
        assert!(got.iter().sum::<f32>().abs() < before * 1e-3);
        let bank = columns.layers(2);
        assert!(bank.iter().all(|&t| t > 0.5 && t < 30.0), "{bank:?}");
        assert!(columns.parts[LAYERS].temperature < 30.0, "the water gets colder");
        // What's only higher up doesn't touch it.
        let apart = Part { low: 11, high: 12, ..columns.parts[LAYERS] };
        assert_eq!(touching(&apart, &columns.parts[LAYERS]), 0.0);
    }

    #[test]
    fn it_passes_alike_between_ground_and_between_water() {
        for wet in [None, Some((0.0, 20.0))] {
            let of = |t: f32| if t == 0.0 { wet.map(|w| w.0) } else { wet.map(|w| w.1) };
            let mut columns = rows(&[(ground(8, 0.0), of(0.0)), (ground(8, 20.0), of(20.0))]);
            pass(&mut columns, 1);
            let (cold, warm) = (columns.columns[0].clone(), columns.columns[2].clone());
            for (a, b) in cold.zip(warm) {
                let (a, b) = (columns.parts[a].temperature, columns.parts[b].temperature);
                assert!(a > 0.0 && a < b && (a + b - 20.0).abs() < 1e-3, "{a} {b}");
            }
        }
    }

    #[test]
    fn banks_settle_warmer_the_closer_they_are_to_warm_water_and_then_stay_so() {
        let mut of = vec![(ground(10, 0.0), None); 8];
        of[0] = (ground(9, 40.0), Some(40.0));
        let mut columns = rows(&of);
        let over = 0.2;
        columns.settle(&[over; 64]);
        let tops: Vec<_> = (0..8).map(|row| columns.layers(row * 8)[0]).collect();
        assert!(tops[1..].is_sorted_by(|a, b| a > b), "{tops:?}");
        assert!(tops[1] > 10.0 && tops[1] < 40.0 && tops[7] < 5.0, "{tops:?}");
        // What comes in from the sides, right by the water, is what goes out up and down.
        let mut later = rows(&of);
        later.parts.clone_from(&columns.parts);
        let first = later.columns[8].start;
        let got = pass(&mut later, 1)[first] / 60.0;
        let [top, below, ..] = columns.layers(8);
        let lost = top * over + (top - below) * between(1);
        assert!((got / lost - 1.0).abs() < 0.1, "{got} {lost}");
    }

    #[test]
    fn ground_settles_about_alike_on_either_side_of_warm_water() {
        let mut of = vec![(ground(10, 0.0), None); 9];
        of[4] = (ground(9, 40.0), Some(40.0));
        let mut columns = rows(&of);
        columns.settle(&[0.2; 81]);
        for away in 1..=4 {
            let [before, after] = [4 - away, 4 + away].map(|row| columns.layers(row * 9 + 4)[0]);
            assert!(before > 0.0 && (before - after).abs() < 0.25, "{away} away: {before} and {after}");
        }
    }

    #[test]
    fn ice_gets_heat_but_no_warmer() {
        let mut columns = Columns::default();
        columns.add(Some((&ground(8, 0.0), Some(Wet { iced: true, ..water(10, 0.0) }))));
        (0..3).for_each(|_| columns.add(Some((&ground(10, 20.0), None))));
        let got = pass(&mut columns, 1);
        assert!(got[LAYERS] > 0.0 && columns.parts[LAYERS].temperature == 0.0);
    }
}
