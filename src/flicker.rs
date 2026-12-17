//! Finds surfaces of models that would flicker, because others are in the same place. Only for tests.

use crate::mesh::Vertex;
use glam::Vec3;

/// How far apart surfaces have to be, in blocks.
const GAP: f32 = 0.001;
/// How much of them may be in the same place, in square blocks.
const AREA: f32 = 1e-5;

type Face = [Vec3; 4];

fn normal(face: &Face) -> Vec3 {
    (face[2] - face[0]).cross(face[3] - face[1]).normalize_or_zero()
}

/// A box: a corner, and its sides.
pub struct Solid(Vec3, [Vec3; 3]);

impl Solid {
    pub fn new(min: Vec3, max: Vec3) -> Self {
        let size = max - min;
        Self(min, [Vec3::X * size.x, Vec3::Y * size.y, Vec3::Z * size.z])
    }

    /// If that's what these are the sides of, as `add_box` makes them.
    fn of(faces: &[Face]) -> Option<Self> {
        let mut sides: Vec<Vec3> = Vec::new();
        for face in faces {
            for side in [face[1] - face[0], face[3] - face[0]] {
                let is_known = |s: &Vec3| s.distance(side).min(s.distance(-side)) < 1e-4;
                if !sides.iter().any(is_known) {
                    sides.push(side);
                }
            }
        }
        let [a, b, c] = sides[..] else { return None };
        if a.cross(b).dot(c).abs() < 1e-10 || [a.dot(b), b.dot(c), c.dot(a)].iter().any(|d| d.abs() > 1e-4) {
            return None;
        }
        let middle = faces.iter().flatten().sum::<Vec3>() / (4 * faces.len()) as f32;
        let half = (a + b + c) / 2.0;
        // All of its corners are there.
        let radius = half.length();
        let fits = faces.iter().flatten().all(|p| (p.distance(middle) - radius).abs() < 1e-4);
        fits.then_some(Self(middle - half, [a, b, c]))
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
    while i + 6 <= faces.len() {
        let solid = Solid::of(&faces[i..i + 6]);
        i += if solid.is_some() { 6 } else { 1 };
        solids.extend(solid);
    }
    let mut found = Vec::new();
    for (i, a) in faces.iter().enumerate() {
        for (j, b) in faces.iter().enumerate().skip(i + 1) {
            let n = normals[i];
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
            // Where any of it is seen.
            const STEPS: usize = 8;
            let (mut area, mut seen) = (0.0, None);
            for k in 1..shared.len() - 1 {
                let (p, q, r) = (shared[0], shared[k], shared[k + 1]);
                let each = (q - p).cross(r - p).length() / 2.0 / (STEPS * STEPS) as f32;
                for (s, t) in (0..STEPS).flat_map(|s| (0..STEPS - s).map(move |t| (s, t))) {
                    let at = |v: usize| (v as f32 + 0.33) / STEPS as f32;
                    let point = p + (q - p) * at(s) + (r - p) * at(t);
                    if !solids.iter().any(|solid| solid.contains(point + n * GAP * 1.5)) {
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

/// The same, for what's never seen from below.
pub fn find_from_above(vertices: &[Vertex]) -> Vec<(Vec3, Vec3, [u16; 2])> {
    find(vertices, vec![]).into_iter().filter(|found| found.1.y > -0.9).collect()
}
