//! Finds surfaces of models that would flicker, because others are in the same place. Only for tests.

use crate::mesh::Vertex;
use glam::Vec3;

/// How far apart surfaces have to be, in blocks.
const GAP: f32 = 0.001;
/// How much of them may be in the same place, in square blocks.
const AREA: f32 = 1e-5;
/// How far apart to look at whether something hides them, at most. A gap narrower than this may be missed.
const APART: f32 = 0.02;

type Face = [Vec3; 4];

fn normal(face: &Face) -> Vec3 {
    (face[2] - face[0]).cross(face[3] - face[1]).normalize_or_zero()
}

/// The lowest and highest corner of what's around a face, with room for what's just close enough to it.
fn bounds(face: &Face) -> (Vec3, Vec3) {
    let (low, high) = face.iter().fold((face[0], face[0]), |(low, high), &p| (low.min(p), high.max(p)));
    (low - 2.0 * GAP, high + 2.0 * GAP)
}

fn touch(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> bool {
    a.0.cmple(b.1).all() && b.0.cmple(a.1).all()
}

/// A box: a corner, and its sides.
pub struct Solid(Vec3, [Vec3; 3]);

impl Solid {
    pub fn new(min: Vec3, max: Vec3) -> Self {
        let size = max - min;
        Self(min, [Vec3::X * size.x, Vec3::Y * size.y, Vec3::Z * size.z])
    }

    /// The one that begins with the first of these, as `add_box` makes them, and how many are its sides: all, or all but the one
    /// that's in snow.
    fn first_of(faces: &[Face]) -> Option<(Self, usize)> {
        [6, 5].into_iter().find_map(|sides| Some((Self::of(faces.get(..sides)?)?, sides)))
    }

    /// If that's what these are the sides of.
    fn of(faces: &[Face]) -> Option<Self> {
        let mut sides: Vec<Vec3> = Vec::new();
        for face in faces {
            for side in [face[1] - face[0], face[3] - face[0]] {
                let is_known = |s: &Vec3| s.distance(side).min(s.distance(-side)) < 2e-3;
                if !sides.iter().any(is_known) {
                    sides.push(side);
                }
            }
        }
        let [a, b, c] = sides[..] else { return None };
        if a.cross(b).dot(c).abs() < 1e-10 || [a.dot(b), b.dot(c), c.dot(a)].iter().any(|d| d.abs() > 4e-3) {
            return None;
        }
        // One of the sides may be missing.
        let mut corners: Vec<Vec3> = Vec::new();
        for &p in faces.iter().flatten() {
            if !corners.iter().any(|c| c.distance(p) < 1e-4) {
                corners.push(p);
            }
        }
        if corners.len() != 8 {
            return None;
        }
        let middle = corners.iter().sum::<Vec3>() / 8.0;
        let half = (a + b + c) / 2.0;
        // All of its corners are there.
        let radius = half.length();
        let fits = faces.iter().flatten().all(|p| (p.distance(middle) - radius).abs() < 2e-3);
        fits.then_some(Self(middle - half, [a, b, c]))
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        let far = self
            .1
            .iter()
            .fold((self.0, self.0), |(low, high), &side| (low + side.min(Vec3::ZERO), high + side.max(Vec3::ZERO)));
        (far.0 - GAP, far.1 + GAP)
    }

    fn contains(&self, p: Vec3) -> bool {
        self.1.iter().all(|side| {
            let along = (p - self.0).dot(*side) / side.length();
            (-1e-5..=side.length() + 1e-5).contains(&along)
        })
    }
}

/// The part of a polygon that's within a face on the same plane.
fn clip(mut polygon: Vec<Vec3>, by: &Face, normal: Vec3) -> Vec<Vec3> {
    for i in 0..4 {
        let inward = normal.cross(by[(i + 1) % 4] - by[i]).normalize_or_zero();
        let inside = |p: Vec3| (p - by[i]).dot(inward);
        let mut kept = Vec::new();
        for (j, &a) in polygon.iter().enumerate() {
            let b = polygon[(j + 1) % polygon.len()];
            let (from, to) = (inside(a), inside(b));
            if from >= 0.0 {
                kept.push(a);
            }
            if (from >= 0.0) != (to >= 0.0) {
                kept.push(a.lerp(b, from / (from - to)));
            }
        }
        polygon = kept;
    }
    polygon
}

/// Pairs of faces that flicker where they can be seen: a point where they do, which way they face, and their textures.
/// `solids` are what else hides them, besides the boxes among them.
pub fn find(vertices: &[Vertex], mut solids: Vec<Solid>) -> Vec<(Vec3, Vec3, [u16; 2])> {
    let faces: Vec<Face> = vertices.chunks_exact(4).map(|f| [0, 1, 2, 3].map(|i| f[i].pos.into())).collect();
    let normals: Vec<_> = faces.iter().map(normal).collect();
    let mut i = 0;
    while i < faces.len() {
        let solid = Solid::first_of(&faces[i..]);
        i += solid.as_ref().map_or(1, |(_, sides)| *sides);
        solids.extend(solid.map(|(solid, _)| solid));
    }
    let bounds: Vec<_> = faces.iter().map(bounds).collect();
    let mut by_x: Vec<_> = (0..faces.len()).collect();
    by_x.sort_by(|&i, &j| bounds[i].0.x.total_cmp(&bounds[j].0.x));
    let mut found = Vec::new();
    for (nth, &first) in by_x.iter().enumerate() {
        // Hardly any are close to each other, so this is much quicker than to compare all.
        let near = by_x[nth + 1..].iter().take_while(|&&j| bounds[j].0.x <= bounds[first].1.x);
        for &second in near.filter(|&&j| touch(bounds[first], bounds[j])) {
            let (i, j) = (first.min(second), first.max(second));
            let (a, b, n) = (&faces[i], &faces[j], normals[i]);
            // Backs aren't drawn.
            if n.dot(normals[j]) < 0.999 {
                continue;
            }
            if b.iter().all(|p| (*p - a[0]).dot(n) > GAP) || b.iter().all(|p| (*p - a[0]).dot(n) < -GAP) {
                continue;
            }
            let flat = b.map(|p| p - n * (p - a[0]).dot(n));
            let shared = clip(flat.to_vec(), a, n);
            // Those that only cross are close just along a line.
            let close = |p: Vec3| ((p - b[0]).dot(normals[j])).abs() < GAP;
            if shared.len() < 3 || !shared.iter().all(|&p| close(p)) {
                continue;
            }
            // Most only meet at an edge. A bit more than their area, as the points below stand for up to an eighth more.
            let triangle = |k: usize| (shared[k] - shared[0]).cross(shared[k + 1] - shared[0]).length() / 2.0;
            let across = shared.iter().map(|p| p.distance(shared[0])).fold(0.0, f32::max);
            // Far from the middle of the world, places are rounded, so those that meet overlap by about as much as that.
            if (1..shared.len() - 1).map(triangle).sum::<f32>() * 1.2 <= AREA.max(2.0 * GAP * across) {
                continue;
            }
            // Where any of it is seen.
            let hiding: Vec<_> = solids.iter().filter(|solid| touch(bounds[i], solid.bounds())).collect();
            let hides = |solid: &Solid, point: Vec3| solid.contains(point + n * GAP * 1.5);
            // What hides all corners hides all between them.
            if hiding.iter().any(|solid| shared.iter().all(|&p| hides(solid, p))) {
                continue;
            }
            let (mut area, mut seen) = (0.0, None);
            let steps = ((across / APART).ceil() as usize).max(8);
            for k in 1..shared.len() - 1 {
                let (p, q, r) = (shared[0], shared[k], shared[k + 1]);
                let each = triangle(k) / (steps * steps) as f32;
                for (s, t) in (0..steps).flat_map(|s| (0..steps - s).map(move |t| (s, t))) {
                    let at = |v: usize| (v as f32 + 0.33) / steps as f32;
                    let point = p + (q - p) * at(s) + (r - p) * at(t);
                    if !hiding.iter().any(|solid| hides(solid, point)) {
                        area += each * 2.0;
                        seen = Some(point);
                    }
                }
            }
            if let Some(point) = seen.filter(|_| area > AREA) {
                found.push((point, n, [vertices[i * 4].layer(), vertices[j * 4].layer()]));
            }
        }
    }
    found
}

/// Where whole boxes go into each other, rather than meet at their sides: the corners of what they share. Not for what's turned.
pub fn overlaps(vertices: &[Vertex]) -> Vec<(Vec3, Vec3)> {
    let faces: Vec<Face> = vertices.chunks_exact(4).map(|f| [0, 1, 2, 3].map(|i| f[i].pos.into())).collect();
    let (mut boxes, mut i) = (Vec::new(), 0);
    while i < faces.len() {
        let found = Solid::first_of(&faces[i..]);
        i += found.as_ref().map_or(1, |(_, sides)| *sides);
        boxes.extend(found.map(|(solid, _)| solid.bounds()).map(|(low, high)| (low + GAP, high - GAP)));
    }
    let pairs = boxes.iter().enumerate().flat_map(|(i, a)| boxes[i + 1..].iter().map(move |b| (a, b)));
    let shared = pairs.map(|(a, b)| (a.0.max(b.0), a.1.min(b.1)));
    shared.filter(|(low, high)| (*high - *low).min_element() > GAP).collect()
}

/// The same, for what's never seen from below.
pub fn find_from_above(vertices: &[Vertex]) -> Vec<(Vec3, Vec3, [u16; 2])> {
    find(vertices, vec![]).into_iter().filter(|found| found.1.y > -0.9).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::light::Level;
    use crate::mesh::{Lit, add_box};

    #[test]
    fn faces_in_the_same_place_are_found_unless_something_hides_them() {
        let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
        let two = |up: f32| {
            let mut out = Vec::new();
            for low in [Vec3::ZERO, Vec3::new(0.5, up, 0.5)] {
                add_box(&mut out, low, low + 1.0, 0, lit, |p| p);
            }
            out
        };
        // Their tops, as what's below is hidden from above.
        let on_top = |found: &[(Vec3, Vec3, [u16; 2])]| found.iter().filter(|f| f.1.y > 0.9).count();
        assert_eq!(on_top(&find(&two(0.0005), vec![])), 1);
        assert_eq!(find(&two(0.01), vec![]), []);
        let lid = Solid::new(Vec3::new(-1.0, 0.9, -1.0), Vec3::new(2.0, 1.1, 2.0));
        assert_eq!(on_top(&find(&two(0.0005), vec![lid])), 0);
    }

    #[test]
    fn a_narrow_strip_that_is_not_hidden_is_found() {
        let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
        let mut out = Vec::new();
        for (min, max) in [(Vec3::ZERO, Vec3::ONE), (Vec3::new(0.2, 0.5, -0.1), Vec3::new(0.3, 1.0, 1.1))] {
            add_box(&mut out, min, max, 0, lit, |p| p);
        }
        // All but a strip at either end, like under the lid of a chest.
        let lid = Solid::new(Vec3::new(0.0, 1.0, 0.03), Vec3::new(1.0, 1.1, 0.97));
        assert!(find(&out, vec![lid]).iter().any(|f| f.1.y > 0.9));
    }
}
