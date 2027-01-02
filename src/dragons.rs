//! What ice dragons look like, and the ice that they throw and the cold that they breathe. Unlike `animals`, they're made of
//! parts that bend: a neck, a tail and wings.

use crate::animals::redness;
use crate::light::{Level, Lights};
use crate::looks::Look;
use crate::mesh::{Lit, Vertex, add_box};
use crate::spiders;
use crate::textures::{self, DRAGON};
use glam::{Affine3A, EulerRot, Quat, Vec3};
use std::f32::consts::TAU;
use taiga_sim::animals::Kind;
use taiga_sim::dragons::{Strike, Thrown, beats, reach};
use taiga_sim::kills::Grip;
use taiga_sim::noise::hash01;
use taiga_sim::{Animal, Block, Sim, TICK};

const SCALES: u16 = DRAGON[0];
const BELLY: u16 = DRAGON[1];
const WING: u16 = DRAGON[2];
const HORN: u16 = DRAGON[3];
const EYE: u16 = DRAGON[4];

/// All of these are in sixteenths of a block, for one that has just hatched. How high its hips are, and how much lower it is
/// when it lies.
const HIPS: f32 = 9.0;
const LIES: f32 = 7.4;
/// Where its neck, its tail and its wings start.
const NECK: Vec3 = Vec3::new(0.0, 15.5, -9.0);
const TAIL: Vec3 = Vec3::new(0.0, 14.0, 9.0);
const SHOULDER: Vec3 = Vec3::new(4.6, 17.0, -5.0);
/// How long the parts of its neck and its tail are, and how thick the first and the last ones.
const NECK_PARTS: usize = 4;
const NECK_PART: f32 = 4.6;
const NECK_THICK: (f32, f32) = (6.6, 4.4);
const TAIL_PARTS: usize = 7;
const TAIL_PART: f32 = 5.2;
const TAIL_THICK: (f32, f32) = (7.0, 1.6);
/// How long the two parts of its wings are, and how wide, from front to back.
const ARM: f32 = 15.0;
const HAND: f32 = 19.0;
const WIDE: f32 = 15.0;

/// Puffs of steam at a time from one that melts, for how many seconds each is there, and how fast it rises, in blocks per
/// second.
const STEAMS: i32 = 26;
const STEAM_LASTS: f64 = 1.6;
const STEAM_RISES: f32 = 0.9;

/// Seconds that it takes to fold its wings, and that a dying one takes to sink down, and to shrink away in the end.
const FOLDS: f32 = 0.5;
const SINKS: f32 = 1.0;
const SHRINKS: f32 = 0.4;

/// Puffs of breath in each second, how fast they go, of how far they get in a second, and how wide the cone is, next to how
/// long.
const PUFFS: f32 = 70.0;
const BLOWS: f32 = 1.6;
const CONE: f32 = 0.24;

pub const LOOK: Look = Look { stretches: 8.0, ..Look::painted(paint_one) };

fn mix(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn turned(x: f32, y: f32, z: f32) -> Affine3A {
    Affine3A::from_quat(Quat::from_euler(EulerRot::YXZ, y, x, z))
}

fn moved(by: Vec3) -> Affine3A {
    Affine3A::from_translation(by)
}

/// How it holds itself. Angles are in radians.
struct Pose {
    /// How far its neck bends up, where it starts and at each of the rest, and how far to the side.
    neck: (f32, f32),
    neck_aside: f32,
    /// How far its head bends down, and its mouth opens.
    nods: f32,
    gapes: f32,
    /// How far its tail bends up at each part, and to the side.
    tail: (f32, f32),
    /// How far its wings are spread, 0 to 1, and how far up they are.
    spread: f32,
    beat: f32,
    /// How far all of it leans up.
    leans: f32,
    /// How much lower it is, 0 to 1.
    down: f32,
    /// How far its right front leg reaches out, 0 to 1, and whether its legs hang behind it.
    claws: f32,
    flies: f32,
    /// Whether its front legs hold something under it.
    grips: bool,
    closed_eyes: bool,
}

impl Pose {
    fn of(dragon: &Animal, t: f32, time: f32) -> Self {
        let size = dragon.life.size(dragon.kind);
        let in_air = dragon.airborne + TICK * t;
        let flies = if dragon.airborne > 0.0 { smooth(0.1, FOLDS, in_air) } else { 0.0 };
        let beat = (in_air * beats(size) * TAU).cos();
        let breathes = (time * 1.3).sin();
        let mut pose = Self {
            neck: (mix(0.75, 0.3, flies), mix(0.1, 0.0, flies)),
            neck_aside: 0.12 * (time * 0.37).sin() * (1.0 - flies),
            nods: mix(0.95, 0.25, flies),
            gapes: 0.0,
            tail: (mix(-0.09, -0.02, flies) + 0.01 * breathes, 0.1 * (time * 0.8 + dragon.walked * 1.2).sin()),
            spread: flies,
            beat: flies * (0.65 * beat + 0.1),
            leans: flies * (dragon.velocity.y * 0.04).clamp(-0.3, 0.35),
            down: 0.0,
            claws: 0.0,
            flies,
            grips: dragon.has_in_grip(Grip::Held),
            closed_eyes: false,
        };
        if dragon.has_in_grip(Grip::Eaten) {
            // Down to what lies in front of it, and up a bit as it tears at that.
            let tears = (time * 5.0).sin().max(0.0);
            pose.neck = (-0.5 + 0.22 * tears, -0.05);
            (pose.neck_aside, pose.nods) = (0.05 * (time * 1.7).sin(), -0.3 + 0.15 * tears);
            pose.gapes = 0.35 * (1.0 - tears);
        }
        if dragon.asleep {
            pose.neck = (-0.2, -0.05);
            (pose.neck_aside, pose.nods, pose.tail) = (0.42, -0.2, (-0.025, -0.36));
            (pose.down, pose.closed_eyes) = (1.0, true);
        }
        if let Some(attack) = dragon.attack.filter(|_| !dragon.asleep) {
            pose.strike(attack.strike, attack.time + TICK * t, attack.way.y);
        }
        if dragon.is_dead() {
            let sunk = smooth(0.0, SINKS, dragon.dead_for);
            pose.neck = (mix(0.75, -0.2, sunk), mix(0.1, -0.05, sunk));
            (pose.neck_aside, pose.nods, pose.tail) =
                (0.2 * sunk, mix(0.95, -0.1, sunk), (mix(-0.09, -0.025, sunk), 0.1));
            (pose.spread, pose.beat, pose.flies) = (0.8 * sunk, -0.35 * sunk, 0.0);
            (pose.down, pose.closed_eyes, pose.leans) = (sunk, sunk > 0.5, 0.0);
            pose.grips = false;
        }
        pose
    }

    fn strike(&mut self, strike: Strike, time: f32, up: f32) {
        let (lasts, starts, _) = strike.times();
        let (winds_up, after) = (smooth(0.0, starts, time), smooth(starts, lasts, time));
        let hits = smooth(starts * 0.8, starts * 1.15, time);
        let (back, over) = (winds_up * (1.0 - hits), hits * (1.0 - smooth(0.7, 1.0, after)));
        let spread = 0.45 * winds_up * (1.0 - after);
        self.spread = self.spread.max(spread);
        self.beat += spread * (1.0 - self.flies);
        match strike {
            Strike::Claws => {
                self.claws = over.max(0.5 * back);
                self.leans += 0.3 * back + 0.12 * over;
                self.gapes = 0.5 * winds_up * (1.0 - after);
            }
            // Only moose and skeletons have these.
            Strike::Kick | Strike::Pick => {}
            Strike::Tail => self.tail = (0.02, 0.28 * back - 0.42 * over),
            Strike::Ice | Strike::Cold => {
                // Back, and then straight at them.
                let aims = up.asin();
                self.neck.0 = mix(self.neck.0, 1.1, back);
                self.neck = (mix(self.neck.0, 0.3 + 0.4 * aims, over), mix(self.neck.1, 0.0, over));
                self.nods = mix(self.nods, 0.3 - 0.6 * aims, over);
                self.gapes = (0.15 * back + 0.75 * over).min(0.75);
            }
        }
    }
}

/// Boxes that are put together into one.
struct Parts<'a> {
    out: &'a mut Vec<Vertex>,
    lit: Lit,
}

impl Parts<'_> {
    fn add(&mut self, at: Affine3A, min: [f32; 3], max: [f32; 3], layer: u16) {
        add_box(self.out, Vec3::from(min) / 16.0, Vec3::from(max) / 16.0, layer, self.lit, |p| {
            at.transform_point3(p * 16.0)
        });
    }

    /// The same on both sides.
    fn add_both(&mut self, at: Affine3A, min: [f32; 3], max: [f32; 3], layer: u16) {
        self.add(at, min, max, layer);
        self.add(at, [-max[0], min[1], min[2]], [-min[0], max[1], max[2]], layer);
    }

    fn body(&mut self, at: Affine3A) {
        self.add(at, [-4.6, 8.6, -4.0], [4.6, 16.6, 6.0], SCALES);
        // The chest, with its shoulders, and the rump.
        self.add(at, [-5.4, 8.0, -10.0], [5.4, 18.0, -3.0], SCALES);
        self.add(at, [-4.2, 9.2, 5.0], [4.2, 16.0, 10.0], SCALES);
        self.add(at, [-3.8, 7.5, -10.4], [3.8, 13.0, -2.0], BELLY);
        self.add(at, [-3.4, 7.9, -2.5], [3.4, 9.5, 8.0], BELLY);
        for (i, z) in [-7.5, -3.5, 0.6, 4.6].into_iter().enumerate() {
            let (top, high) = ([17.5, 16.8, 16.0, 15.8][i], [4.0, 4.4, 3.8, 3.0][i]);
            self.add(at, [-0.5, top, z], [0.5, top + high, z + 2.2], HORN);
        }
    }

    fn neck(&mut self, body: Affine3A, pose: &Pose) {
        let mut at = body * moved(NECK);
        for i in 0..NECK_PARTS {
            let bends = if i == 0 { pose.neck.0 } else { pose.neck.1 };
            at *= turned(bends, pose.neck_aside, 0.0);
            let half = mix(NECK_THICK.0, NECK_THICK.1, i as f32 / (NECK_PARTS - 1) as f32) / 2.0;
            // Each reaches into the next, so that there are no gaps where it bends.
            let (from, to) = (-NECK_PART - half * 0.4, half * 0.6);
            self.add(at, [-half, -half, from], [half, half, to], SCALES);
            self.add(at, [-half * 0.7, -half - 0.35, from + 0.3], [half * 0.7, 0.0, to - 0.3], BELLY);
            self.add(at, [-0.4, half - 0.3, -3.4], [0.4, half + 2.2, -1.6], HORN);
            at *= moved(Vec3::NEG_Z * NECK_PART);
        }
        self.head(at * turned(-pose.nods, pose.neck_aside, 0.0), pose);
    }

    fn head(&mut self, at: Affine3A, pose: &Pose) {
        self.add(at, [-2.9, -1.6, -5.2], [2.9, 2.6, 1.4], SCALES);
        // Its snout, and its nostrils.
        self.add(at, [-2.0, -1.2, -11.0], [2.0, 1.2, -5.0], SCALES);
        self.add(at, [-1.5, 1.0, -10.7], [1.5, 1.8, -8.8], SCALES);
        self.add_both(at, [0.5, 1.2, -11.15], [1.2, 1.6, -10.2], HORN);
        // Brows over its eyes.
        self.add_both(at, [1.6, 2.2, -5.8], [3.2, 3.1, -1.8], HORN);
        if !pose.closed_eyes {
            self.add_both(at, [2.2, 1.0, -4.6], [3.05, 2.1, -3.0], EYE);
        }
        // Horns, back and up, and smaller ones below.
        let horn = at * moved(Vec3::new(0.0, 2.0, 0.6)) * turned(0.45, 0.0, 0.0);
        self.add_both(horn, [1.3, -0.5, 0.0], [2.6, 0.8, 5.0], HORN);
        self.add_both(horn, [1.55, -0.2, 4.6], [2.35, 0.6, 9.0], HORN);
        self.add_both(at, [2.6, -1.0, 0.5], [3.4, 0.0, 3.6], HORN);
        // Teeth.
        self.add_both(at, [1.3, -2.0, -10.6], [1.8, -1.0, -10.0], BELLY);
        self.add_both(at, [1.35, -1.8, -8.4], [1.85, -1.0, -7.8], BELLY);
        let jaw = at * moved(Vec3::new(0.0, -1.5, -2.0)) * turned(-pose.gapes, 0.0, 0.0);
        self.add(jaw, [-1.75, -1.1, -8.5], [1.75, 0.15, 0.5], BELLY);
        self.add_both(jaw, [0.9, 0.1, -8.2], [1.4, 0.9, -7.6], BELLY);
    }

    fn tail(&mut self, body: Affine3A, pose: &Pose) {
        let mut at = body * moved(TAIL);
        for i in 0..TAIL_PARTS {
            // It ends level with the ground.
            let up = if i > TAIL_PARTS / 2 && pose.flies == 0.0 { -pose.tail.0 * 1.2 } else { pose.tail.0 };
            let up = if i == 0 { up * 2.5 } else { up };
            at *= turned(-up, pose.tail.1, 0.0);
            let half = mix(TAIL_THICK.0, TAIL_THICK.1, i as f32 / (TAIL_PARTS - 1) as f32) / 2.0;
            let (from, to) = (-half * 0.5, TAIL_PART + half * 0.3);
            self.add(at, [-half, -half, from], [half, half, to], SCALES);
            self.add(at, [-half * 0.65, -half - 0.25, from + 0.3], [half * 0.65, 0.0, to - 0.3], BELLY);
            let high = mix(2.4, 1.0, i as f32 / TAIL_PARTS as f32);
            self.add(at, [-0.35, half - 0.3, 1.4], [0.35, half + high, 3.2], HORN);
            at *= moved(Vec3::Z * TAIL_PART);
        }
        // Blades at its tip.
        self.add(at, [-0.5, -0.5, -0.4], [0.5, 0.5, 5.4], HORN);
        self.add_both(at, [0.3, -0.3, 0.2], [2.9, 0.3, 2.6], HORN);
    }

    fn wing(&mut self, body: Affine3A, side: f32, pose: &Pose) {
        let spread = pose.spread;
        let at = body * moved(SHOULDER * Vec3::new(side, 1.0, 1.0));
        // Folded, they lie along its back.
        let (back, up) = (mix(1.25, 0.0, spread), mix(0.28, pose.beat, spread));
        let arm = at * turned(0.0, -side * back, 0.0) * turned(0.0, 0.0, side * up);
        // On its left, it's the same the other way around.
        let mut add = |at: Affine3A, (x, x2): (f32, f32), (y, y2): (f32, f32), (z, z2): (f32, f32), layer| {
            let (x, x2) = (x * side, x2 * side);
            self.add(at, [x.min(x2), y, z], [x.max(x2), y2, z2], layer);
        };
        let wide = mix(0.4, 1.0, spread) * WIDE;
        add(arm, (-0.6, ARM + 0.6), (-0.8, 0.8), (-1.0, 0.9), SCALES);
        add(arm, (0.4, ARM), (-0.2, 0.2), (0.5, wide), WING);
        for x in [5.0, 10.0] {
            add(arm, (x, x + 0.6), (-0.35, 0.35), (0.6, wide + 0.5), HORN);
        }
        // The tip lags behind the rest.
        let (back, up) = (mix(-2.7, -0.25, spread), spread * (0.45 * pose.beat - 0.12));
        let hand = arm * moved(Vec3::new(side * ARM, mix(0.75, 0.0, spread), 0.0));
        let hand = hand * turned(0.0, side * back, 0.0) * turned(0.0, 0.0, side * up);
        add(hand, (-0.3, HAND), (-0.6, 0.6), (-0.7, 0.6), SCALES);
        add(hand, (0.1, HAND * 0.5), (-0.15, 0.15), (0.4, wide * 0.95), WING);
        add(hand, (HAND * 0.5 - 0.2, HAND * 0.85), (-0.13, 0.13), (0.3, wide * 0.6), WING);
        add(hand, (HAND * 0.5, HAND * 0.5 + 0.6), (-0.3, 0.3), (0.5, wide * 0.97), HORN);
        add(hand, (-0.4, 0.5), (-0.5, 0.5), (-3.0, -0.5), HORN);
    }

    fn legs(&mut self, body: Affine3A, dragon: &Animal, pose: &Pose) {
        let pace = dragon.velocity.with_y(0.0).length();
        let swing = (pace * 0.12).min(0.5) * (1.0 - pose.flies);
        for (side, end) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0f32)] {
            let step = (dragon.walked * 2.4 / dragon.life.size(dragon.kind)).sin();
            let walks = step * swing * if side == end { 1.0 } else { -1.0 };
            let reaches = if side > 0.0 && end < 0.0 { pose.claws } else { 0.0 };
            let is_front = end < 0.0;
            // Back while it flies. When it lies, they're folded under it.
            let trails = if is_front && pose.grips { 0.25 } else { 1.1 };
            let hip = -1.25 * pose.down - trails * pose.flies + walks + 1.5 * reaches;
            let knee = 2.75 * pose.down + 0.3 * pose.flies - 0.5 * reaches;
            let thick = if is_front { 1.7 } else { 2.1 };
            let z = if is_front { -6.5 } else { 6.8 };
            let at = body * moved(Vec3::new(side * 5.0, HIPS + 1.5, z)) * turned(hip, 0.0, 0.0);
            self.add(at, [-thick, -6.2, -thick], [thick, 2.0, thick], SCALES);
            let shin = at * moved(Vec3::NEG_Y * 5.6) * turned(knee, 0.0, 0.0);
            let thin = thick * 0.72;
            self.add(shin, [-thin, -4.2, -thin], [thin, 0.4, thin], SCALES);
            // Its feet are flat on the ground.
            let level = -(hip + knee) * (1.0 - 0.8 * pose.flies) * (1.0 - reaches);
            let foot = shin * moved(Vec3::NEG_Y * 3.8) * turned(level, 0.0, 0.0);
            self.add(foot, [-thick * 0.9, -1.1, -2.9], [thick * 0.9, 0.2, thin + 0.1], SCALES);
            for x in [-1.1, 0.0, 1.1] {
                self.add(foot, [x - 0.35, -1.08, -4.5], [x + 0.35, -0.3, -2.6], HORN);
            }
        }
    }
}

/// One that stands still, from its feet up, for a picture.
pub fn standing() -> Vec<Vertex> {
    let mut dragon = Animal::default();
    dragon.kind = Kind::IceDragon;
    let pose = Pose::of(&dragon, 0.0, 0.0);
    let body = Affine3A::from_scale(Vec3::splat(1.0 / 16.0));
    let mut out = Vec::new();
    let mut parts = Parts { out: &mut out, lit: Lit { shade: 1.0, level: Level::OUTDOORS } };
    parts.body(body);
    parts.neck(body, &pose);
    parts.tail(body, &pose);
    [-1.0, 1.0].into_iter().for_each(|side| parts.wing(body, side, &pose));
    parts.legs(body, &dragon, &pose);
    out
}

pub fn paint_one(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, dragon: &Animal, t: f32) {
    let start = out.len();
    let mut pos = dragon.drawn_at(t).raw();
    let size = dragon.life.size(dragon.kind);
    let time = ((sim.time + f64::from(TICK * t)) % 10_000.0) as f32;
    let pose = Pose::of(dragon, t, time);
    if dragon.asleep || dragon.is_dead() {
        pos.y = sim.world.on_snow(pos.into());
    }
    let shade = if sim.world.sees_sky((pos + Vec3::Y * size).floor().as_ivec3()) { 1.0 } else { 0.72 };
    let lit = Lit { shade, level: lights.at(pos + Vec3::Y * 0.8 * size) };
    let middle = Vec3::Y * 13.0;
    let body = moved(Vec3::NEG_Y * LIES * pose.down) * moved(middle) * turned(pose.leans, 0.0, 0.0) * moved(-middle);
    let place = moved(pos) * turned(0.0, -dragon.yaw, 0.0) * Affine3A::from_scale(Vec3::splat(size / 16.0));
    let mut parts = Parts { out, lit };
    parts.body(place * body);
    parts.neck(place * body, &pose);
    parts.tail(place * body, &pose);
    [-1.0, 1.0].into_iter().for_each(|side| parts.wing(place * body, side, &pose));
    parts.legs(place * body, dragon, &pose);
    let red = (redness(dragon).clamp(0.0, 1.0) * 255.0) as u8;
    let left = if dragon.is_dead() { (dragon.gone_in() / SHRINKS).clamp(0.0, 1.0) } else { 1.0 };
    for vertex in &mut out[start..] {
        vertex.level[2] = red;
        if left < 1.0 {
            vertex.pos = pos.lerp(vertex.pos.into(), left).to_array();
        }
    }
}

/// The ice that they throw: a few splinters, stuck together, which tumble. And the webs of spiders.
pub fn bolts(sim: &Sim, lights: &Lights, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    let layer = textures::layer(Block::IceBlock, 0);
    for bolt in &sim.entities.bolts {
        if bolt.what == Thrown::Web {
            spiders::paint_web(&mut out, sim, lights, bolt, t);
            continue;
        }
        let pos = bolt.drawn_at(t).raw();
        let lit = Lit { shade: 1.0, level: lights.at(pos) };
        let spins = ((sim.time + f64::from(TICK * t)) % 1000.0) as f32 * 9.0;
        let way = Quat::from_rotation_arc(Vec3::NEG_Z, bolt.velocity.normalize_or(Vec3::NEG_Z));
        for i in 0..5 {
            let angle = i as f32 * TAU / 5.0;
            let (long, thick) = ([1.0, 0.7, 0.85, 0.6, 0.75][i] * bolt.size * 0.6, bolt.size * 0.16);
            let tilt = if i == 0 { 0.0 } else { 0.35 };
            let turn = way * Quat::from_rotation_z(spins + angle) * Quat::from_rotation_x(tilt);
            let half = Vec3::new(thick, thick * 1.1, long) * (1.0 - 0.03 * i as f32);
            add_box(&mut out, -half, half, layer, lit, |p| pos + turn * p);
        }
    }
    out
}

/// The steam off those that are too warm, as where, how big and how thick.
pub fn melting(sim: &Sim, t: f32, time: f64) -> Vec<(Vec3, f32, f32)> {
    let melt = sim.entities.animals.iter().filter(|a| a.too_warm && !a.is_dead());
    let puffs = melt.flat_map(|dragon| {
        let size = dragon.life.size(dragon.kind);
        let middle = dragon.pos.raw() - dragon.velocity * TICK * (1.0 - t);
        let ahead = Vec3::new(dragon.yaw.sin(), 0.0, -dragon.yaw.cos());
        let aside = Vec3::new(-ahead.z, 0.0, ahead.x);
        (0..STEAMS).map(move |i| {
            // Not all at once, and each time somewhere else.
            let age = time / STEAM_LASTS + f64::from(i) / f64::from(STEAMS);
            let random = |n: u32| hash01(n, i, age.floor().rem_euclid(1e6) as i32);
            let age = age.fract() as f32;
            let on_it =
                ahead * (random(0) - 0.5) * 2.4 + aside * (random(1) - 0.5) * 0.8 + Vec3::Y * (0.6 + 0.5 * random(2));
            let pos = middle + on_it * size + Vec3::Y * age * STEAM_LASTS as f32 * STEAM_RISES;
            (pos, (0.15 + 0.35 * age) * size.sqrt(), 0.55 * (age * 6.0).min(1.0) * (1.0 - age))
        })
    });
    puffs.collect()
}

/// Where the puffs of breath are: for each, its middle, its size and how thick it is.
pub fn breath(sim: &Sim, t: f32) -> Vec<(Vec3, f32, f32)> {
    let mut puffs = Vec::new();
    for dragon in sim.entities.animals.iter().filter(|a| !a.is_dead()) {
        let Some((from, way, far)) = dragon.breath(&sim.world) else { continue };
        let Some(attack) = dragon.attack else { continue };
        let size = dragon.life.size(dragon.kind);
        let (lasts, starts, _) = Strike::Cold.times();
        let blows = (attack.time + TICK * t - starts).max(0.0);
        let most = reach(Strike::Cold, size);
        let speed = BLOWS * most;
        let (right, up) = way.any_orthonormal_pair();
        let newest = (blows * PUFFS) as i32;
        for i in (0..=newest).rev() {
            let went = (blows - i as f32 / PUFFS) * speed;
            if went > far {
                break;
            }
            let random = |n: u32| hash01(n, i, dragon.life.age as i32);
            let (angle, off) = (random(0) * TAU, random(1).sqrt() * CONE * went);
            let pos = from.raw() + way * went + (right * angle.cos() + up * angle.sin()) * off;
            let along = went / most;
            let fades = (1.0 - along).sqrt() * smooth(lasts - starts, lasts - starts - 0.3, blows);
            puffs.push((pos, (0.1 + 0.16 * went).min(0.4 + 0.2 * size), 0.75 * fades));
        }
    }
    puffs
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::dragons::Attack;
    use taiga_sim::young::Life;

    /// The lowest and the highest corner of one, from where it stands.
    fn reaches(change: impl Fn(&mut Animal)) -> (Vec3, Vec3) {
        let sim = Sim::new(1, 1);
        let mut dragon = Animal::at(Kind::IceDragon, Vec3::Y * 100.0);
        dragon.life = Life::aged(0.0);
        change(&mut dragon);
        let mut out = Vec::new();
        paint_one(&mut out, &sim, &Lights::default(), &dragon, 1.0);
        let corners = out.iter().map(|v| Vec3::from(v.pos) - dragon.pos.raw());
        corners.fold((Vec3::MAX, Vec3::MIN), |(low, high), p| (low.min(p), high.max(p)))
    }

    #[test]
    fn it_stands_and_lies_on_the_ground() {
        let standing = reaches(|_| {});
        let lying = reaches(|d| d.asleep = true);
        for (low, high) in [standing, lying] {
            assert!((-0.15..0.12).contains(&low.y), "{low} to {high}");
        }
        assert!(lying.1.y < 0.75 * standing.1.y);
    }

    #[test]
    fn its_breath_comes_from_its_mouth() {
        let aims = |d: &mut Animal| {
            d.attack = Some(Attack { strike: Strike::Cold, time: 1.0, way: Vec3::NEG_Z });
        };
        let (low, _) = reaches(aims);
        let mut dragon = Animal::at(Kind::IceDragon, Vec3::ZERO);
        dragon.life = Life::aged(0.0);
        let mouth = dragon.mouth() - dragon.pos;
        assert!((mouth.z - low.z).abs() < 0.4, "{low}, {mouth}");
    }

    #[test]
    fn wings_spread_in_the_air() {
        let wide = |(low, high): (Vec3, Vec3)| high.x - low.x;
        assert!(wide(reaches(|d| d.airborne = 2.0)) > 2.0 * wide(reaches(|_| {})));
    }
}
