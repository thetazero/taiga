//! What heat would do if air were simulated too, block by block: it rises when it's warm, and goes in and out wherever there's
//! nothing in its way. This knows nothing of rooms and holes, which is what it's for: to find where those are far off. It's far
//! too slow for the game. Blocks, fires and how much heat air holds are the game's own, a block is a meter, and nothing here is
//! made to fit what the game does. There's no wind, sun or snow in it.

use super::flames::{RADIATED, goes_into_of};
use super::passing::{AIR_RESISTANCE, material, passes};
use super::rooms::AIR_MASS;
use super::{ABSOLUTE_ZERO, FIRE_HEAT};
use crate::{Weather, World};
use glam::{IVec3, Vec3};

const GRAVITY: f32 = 9.8;
/// The most time that goes by at once, in seconds, and how much of the air in a block may leave it in that.
const LONGEST_STEP: f32 = 0.1;
const LEAVES: f32 = 0.8;
/// How exactly air that comes into a block leaves it too, next to how much moves, and after how many tries it's good enough.
const EXACT: f32 = 1e-3;
const TRIES: usize = 200;
/// Among how many blocks, or fewer, what a fire radiates is split.
const RAYS: u32 = 4000;
const AXES: [IVec3; 3] = [IVec3::X, IVec3::Y, IVec3::Z];

pub(super) struct Truth {
    lowest: IVec3,
    size: IVec3,
    /// How far apart cells are along each of `AXES`.
    stride: [usize; 3],
    is_air: Vec<bool>,
    /// The outermost cells stay as they are. Air comes and goes there.
    is_edge: Vec<bool>,
    /// The heat it takes to warm it by a degree.
    mass: Vec<f32>,
    /// What each gets from fires, per second.
    gets: Vec<f32>,
    temperature: Vec<f32>,
    /// For each axis, what's between each cell and the one before it: how much heat passes, whether air can, and how fast it does.
    passes: [Vec<f32>; 3],
    is_open: [Vec<bool>; 3],
    speed: [Vec<f32>; 3],
    pressure: Vec<f32>,
    outdoors: f32,
}

impl Truth {
    /// All from `lowest` to `highest`. `warmth` is how warm things are at first.
    pub(super) fn new(
        world: &World,
        weather: &Weather,
        [lowest, highest]: [IVec3; 2],
        warmth: impl Fn(IVec3) -> f32,
        fires: &[IVec3],
    ) -> Self {
        let size = highest - lowest + 1;
        let stride = [1, size.x as usize, (size.x * size.y) as usize];
        let count = size.element_product() as usize;
        let mut truth = Self {
            lowest,
            size,
            stride,
            is_air: Vec::with_capacity(count),
            is_edge: Vec::with_capacity(count),
            mass: Vec::with_capacity(count),
            gets: vec![0.0; count],
            temperature: Vec::with_capacity(count),
            passes: [0, 1, 2].map(|_| vec![0.0; count]),
            is_open: [0, 1, 2].map(|_| vec![false; count]),
            speed: [0, 1, 2].map(|_| vec![0.0; count]),
            pressure: vec![0.0; count],
            outdoors: weather.outdoors(highest.as_vec3()),
        };
        let mut keeps = Vec::with_capacity(count);
        for i in 0..count {
            let c = truth.cell(i);
            let p = lowest + c;
            let material = world.at(p).and_then(material);
            truth.is_air.push(material.is_none());
            truth.is_edge.push(c.min_element() == 0 || (size - c).min_element() == 1);
            truth.mass.push(material.map_or(AIR_MASS, |m| m.mass));
            truth.temperature.push(if material.is_none() { world.unheated(weather, p) } else { warmth(p) });
            keeps.push(material.map(|m| m.resistance()));
        }
        for (axis, along) in AXES.into_iter().enumerate() {
            for i in 0..count {
                if (truth.cell(i) * along).max_element() == 0 {
                    continue;
                }
                let before = i - stride[axis];
                truth.passes[axis][i] = match (keeps[before], keeps[i]) {
                    (Some(a), Some(b)) => passes(a, b),
                    (Some(a), None) | (None, Some(a)) => passes(a, AIR_RESISTANCE),
                    (None, None) => 0.0,
                };
                let is_inside = !truth.is_edge[before] || !truth.is_edge[i];
                truth.is_open[axis][i] = truth.is_air[before] && truth.is_air[i] && is_inside;
            }
        }
        for &fire in fires {
            truth.light(world, fire);
        }
        truth
    }

    fn cell(&self, i: usize) -> IVec3 {
        let i = i as i32;
        IVec3::new(i % self.size.x, i / self.size.x % self.size.y, i / (self.size.x * self.size.y))
    }

    fn index(&self, c: IVec3) -> usize {
        (c.x + self.size.x * (c.y + self.size.y * c.z)) as usize
    }

    /// The air there gets some of its heat, and the rest goes to what's in sight.
    fn light(&mut self, world: &World, fire: IVec3) {
        let at = self.index(fire - self.lowest);
        self.gets[at] += FIRE_HEAT * (1.0 - RADIATED);
        let from = (fire - self.lowest).as_vec3() + 0.5;
        for ray in 0..RAYS {
            // Evenly in all directions.
            let y = 1.0 - (2 * ray + 1) as f32 / RAYS as f32;
            let (sin, cos) = (ray as f32 * 2.399_963).sin_cos();
            let direction = Vec3::new(cos * (1.0 - y * y).sqrt(), y, sin * (1.0 - y * y).sqrt());
            let path = (0..).map(|i| (from + direction * i as f32 * 0.05).floor().as_ivec3());
            let mut before = at;
            let hit = path
                .take_while(|c| c.min_element() >= 0 && (self.size - *c).min_element() > 0)
                .map(|c| self.index(c))
                .find(|&i| {
                    let is_hit = !self.is_air[i];
                    if !is_hit {
                        before = i;
                    }
                    is_hit
                });
            if let Some(i) = hit {
                // It warms the face, so the air there gets some of it.
                let heat = FIRE_HEAT * RADIATED / RAYS as f32;
                let into = goes_into_of(world.at(self.lowest + self.cell(i)).and_then(material));
                self.gets[i] += heat * into;
                self.gets[before] += heat * (1.0 - into);
            }
        }
    }

    pub(super) fn pass(&mut self, seconds: f32) {
        let mut left = seconds;
        while left > 0.0 {
            let step = self.longest_step().min(left);
            self.blow(step);
            // It may be faster now.
            let step = self.longest_step().min(step);
            self.carry(step);
            self.warm(step);
            left -= step;
        }
    }

    /// How warm each of these spots is, on average, while so many seconds go by.
    pub(super) fn average(&mut self, seconds: u32, spots: &[Vec<IVec3>]) -> Vec<f32> {
        let mut sums = vec![0.0; spots.len()];
        for _ in 0..seconds {
            self.pass(1.0);
            for (sum, spot) in sums.iter_mut().zip(spots) {
                let warmth = |p: &IVec3| self.temperature[self.index(p - self.lowest)];
                *sum += spot.iter().map(warmth).sum::<f32>() / (spot.len() as u32 * seconds) as f32;
            }
        }
        sums
    }

    fn longest_step(&self) -> f32 {
        let mut most = 0.0_f32;
        for i in (0..self.is_air.len()).filter(|&i| self.is_air[i] && !self.is_edge[i]) {
            let out = |axis: usize| self.speed[axis][i + self.stride[axis]].max(0.0) + (-self.speed[axis][i]).max(0.0);
            most = most.max(out(0) + out(1) + out(2));
        }
        LONGEST_STEP.min(LEAVES / most.max(1e-6))
    }

    /// What's inside, without what's at the edge.
    fn faces(&self, axis: usize) -> impl Iterator<Item = usize> + use<'_> {
        self.is_open[axis].iter().enumerate().filter(|&(_, &is_open)| is_open).map(|(i, _)| i)
    }

    /// The speed of air along an axis somewhere, from what's nearest. It's 0 at walls, so those slow it down.
    fn speed_at(&self, axis: usize, at: Vec3) -> f32 {
        let at = (at - 0.5 + 0.5 * AXES[axis].as_vec3()).clamp(Vec3::ZERO, (self.size - 1).as_vec3() - 0.001);
        let c = at.floor();
        let (i, f) = (self.index(c.as_ivec3()), at - c);
        let speed = &self.speed[axis];
        let mix = |a: f32, b: f32, by: f32| a + (b - a) * by;
        let row = |i: usize| mix(speed[i], speed[i + 1], f.x);
        let sheet = |i: usize| mix(row(i), row(i + self.stride[1]), f.y);
        mix(sheet(i), sheet(i + self.stride[2]), f.z)
    }

    /// Air goes on as it did, and up where it's warm, and then pushes away what's in its way.
    fn blow(&mut self, step: f32) {
        let mut faster = self.speed.clone();
        for (axis, along) in AXES.into_iter().enumerate() {
            for i in self.faces(axis) {
                let face = self.cell(i).as_vec3() + 0.5 - 0.5 * along.as_vec3();
                let speed = Vec3::from_array([0, 1, 2].map(|a| self.speed_at(a, face)));
                faster[axis][i] = self.speed_at(axis, face - speed * step);
                if axis == 1 {
                    let warmth = 0.5 * (self.temperature[i] + self.temperature[i - self.stride[1]]);
                    let light = 1.0 - (self.outdoors - ABSOLUTE_ZERO) / (warmth - ABSOLUTE_ZERO).max(1.0);
                    faster[axis][i] += GRAVITY * light * step;
                }
            }
        }
        self.speed = faster;
        self.push();
    }

    /// The air beside some, and whether that's at the edge, where there's as much pressure as outdoors.
    fn beside(&self, i: usize) -> impl Iterator<Item = usize> + use<'_> {
        (0..3).flat_map(move |axis| {
            let (before, after) = (i.wrapping_sub(self.stride[axis]), i + self.stride[axis]);
            let before = self.is_open[axis][i].then_some(before);
            before.into_iter().chain(self.is_open[axis][after].then_some(after))
        })
    }

    /// Find the pressure at which as much air leaves each block as comes in: by conjugate gradients.
    fn push(&mut self) {
        let inside: Vec<_> = (0..self.is_air.len())
            .filter(|&i| self.is_air[i] && !self.is_edge[i] && self.beside(i).next().is_some())
            .collect();
        let ways: Vec<_> = inside.iter().map(|&i| self.beside(i).count() as f32).collect();
        let around: Vec<Vec<_>> = inside.iter().map(|&i| self.beside(i).collect()).collect();
        let count = self.is_air.len();
        let differs = |of: &[f32], n: usize| around[n].iter().map(|&j| of[inside[n]] - of[j]).sum::<f32>();
        let mut rest: Vec<f32> = (0..inside.len())
            .map(|n| {
                let i = inside[n];
                let leaves: f32 = (0..3).map(|a| self.speed[a][i + self.stride[a]] - self.speed[a][i]).sum();
                -leaves - differs(&self.pressure, n)
            })
            .collect();
        let moves = self.speed.iter().flatten().fold(0.0_f32, |most, s| most.max(s.abs()));
        let mut way = vec![0.0; count];
        let mut was = 0.0;
        for _ in 0..TRIES {
            if rest.iter().all(|r| r.abs() <= EXACT * moves) {
                break;
            }
            let now: f32 = rest.iter().zip(&ways).map(|(r, w)| r * r / w).sum();
            let keep = if was > 0.0 { now / was } else { 0.0 };
            for (n, &i) in inside.iter().enumerate() {
                way[i] = rest[n] / ways[n] + keep * way[i];
            }
            let to: Vec<_> = (0..inside.len()).map(|n| differs(&way, n)).collect();
            let along: f32 = inside.iter().zip(&to).map(|(&i, t)| way[i] * t).sum();
            if along <= 0.0 {
                break;
            }
            let far = now / along;
            for (n, &i) in inside.iter().enumerate() {
                self.pressure[i] += far * way[i];
                rest[n] -= far * to[n];
            }
            was = now;
        }
        for axis in 0..3 {
            for i in 0..count {
                if self.is_open[axis][i] {
                    self.speed[axis][i] -= self.pressure[i] - self.pressure[i - self.stride[axis]];
                }
            }
        }
    }

    /// Air takes its heat along.
    fn carry(&mut self, step: f32) {
        let old = self.temperature.clone();
        for axis in 0..3 {
            for i in 0..old.len() {
                if self.is_open[axis][i] {
                    let before = i - self.stride[axis];
                    let speed = self.speed[axis][i] * step;
                    let heat = speed * if speed > 0.0 { old[before] } else { old[i] };
                    // Next to what was there, so that air that doesn't quite add up doesn't make heat.
                    self.temperature[i] += heat - speed * old[i];
                    self.temperature[before] -= heat - speed * old[before];
                }
            }
        }
        self.keep_edge(&old);
    }

    /// Heat goes into and through blocks, and comes from fires.
    fn warm(&mut self, step: f32) {
        let old = self.temperature.clone();
        for axis in 0..3 {
            for i in 0..old.len() {
                let passes = self.passes[axis][i];
                if passes > 0.0 {
                    let before = i - self.stride[axis];
                    let heat = passes * step * (old[before] - old[i]);
                    self.temperature[i] += heat / self.mass[i];
                    self.temperature[before] -= heat / self.mass[before];
                }
            }
        }
        for (i, gets) in self.gets.iter().enumerate() {
            self.temperature[i] += gets * step / self.mass[i];
        }
        self.keep_edge(&old);
    }

    fn keep_edge(&mut self, old: &[f32]) {
        for (i, &is_edge) in self.is_edge.iter().enumerate() {
            if is_edge {
                self.temperature[i] = old[i];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, made};

    /// A box of planks with a fire in it, with these blocks out of its walls.
    fn heated(holes: &[IVec3]) -> (Truth, IVec3) {
        let mut world = made::world(1, 3);
        let fire = world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 20;
        let cells = |r: i32| super::super::blocks::cells(-r, r + 1);
        for c in cells(6) {
            let is_wall = c.abs().max_element() == 2 && !holes.contains(&c);
            world.set(fire + c, if is_wall { Block::Planks } else { Block::Air });
        }
        let weather = Weather::new(1, 0.0);
        let outdoors = weather.outdoors(fire.as_vec3());
        (Truth::new(&world, &weather, [fire - 6, fire + 6], |_| outdoors, &[fire]), fire)
    }

    fn heat(truth: &Truth) -> f32 {
        let is_inside = |i: &usize| !truth.is_edge[*i];
        (0..truth.mass.len()).filter(is_inside).map(|i| truth.mass[i] * (truth.temperature[i] - truth.outdoors)).sum()
    }

    #[test]
    fn no_heat_gets_lost_in_a_closed_box() {
        let (mut truth, _) = heated(&[]);
        let before = heat(&truth);
        truth.pass(5.0);
        let share = (heat(&truth) - before) / (5.0 * FIRE_HEAT);
        assert!((0.95..1.02).contains(&share), "{share}");
    }

    #[test]
    fn warm_air_goes_out_at_the_top_and_more_if_some_gets_in_below() {
        let warmth = |holes: &[IVec3]| {
            let (mut truth, fire) = heated(holes);
            truth.pass(30.0);
            truth.average(10, &[vec![fire + IVec3::X, fire - IVec3::X]])[0] - truth.outdoors
        };
        let (top, bottom) = (IVec3::Y * 2, IVec3::new(2, -1, 0));
        let [closed, one, both] = [&[][..], &[top], &[top, bottom]].map(warmth);
        // A hole at the top alone does little: nothing comes in for what would go out.
        assert!((closed - one).abs() < 3.0 && both < one - 5.0 && both > 0.0, "{closed} {one} {both}");
    }
}
