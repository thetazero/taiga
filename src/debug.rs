//! What F3 shows: how fast it all goes, on which graphics card, where the player is, what can be hit, and where chunks end.

use crate::hud::{self, Color, LETTER, Painter, SHADE, Screen, WHITE};
use glam::{IVec3, Mat4, Vec3};
use std::f32::consts::FRAC_PI_2;
use std::time::Instant;
use taiga_sim::chunk::{HEIGHT, SIZE};
use taiga_sim::heading::angle;
use taiga_sim::hitboxes::Hitbox;
use taiga_sim::rate::Rate;
use taiga_sim::{ChunkPos, Sim};
use winit::keyboard::KeyCode;

/// How far away the block that's looked at can be.
const LOOKS: f32 = 20.0;
/// How many blocks there are between the lines around a chunk, and how far above and below the eye those go around it.
const APART: i32 = 2;
const AROUND: i32 = 32;
const BORDER: Color = [255, 220, 40, 255];
/// The corners of the chunks next to it.
const NEXT: Color = [235, 60, 50, 255];
/// What of animals bumps into blocks. What can be hit is white.
const BUMPS: Color = [70, 200, 255, 255];
/// How much nearer that's drawn, in blocks, so that it isn't hidden inside of them.
const NEARER: f32 = 2.0;

/// What of it is shown.
#[derive(Clone, Copy, Default)]
pub struct Debug {
    pub text: bool,
    pub hitboxes: bool,
    pub chunks: bool,
    /// Whether another key was pressed along with F3, so that letting go of it does nothing.
    is_combined: bool,
    pub frames: Frames,
    /// How many ticks a second the server says it runs.
    pub ticks: Option<u32>,
}

impl Debug {
    /// A key is pressed, maybe while F3 is down. Returns whether that's for this.
    pub fn press(&mut self, key: KeyCode, with_f3: bool) -> bool {
        match key {
            KeyCode::F3 => {
                self.is_combined = false;
                return true;
            }
            KeyCode::KeyB if with_f3 => self.hitboxes = !self.hitboxes,
            KeyCode::KeyG if with_f3 => self.chunks = !self.chunks,
            _ => return false,
        }
        self.is_combined = true;
        true
    }

    /// F3 is let go of.
    pub fn release(&mut self) {
        self.text ^= !self.is_combined;
    }
}

/// Counts them.
#[derive(Clone, Copy, Default)]
pub struct Frames {
    start: Option<Instant>,
    rate: Rate,
}

impl Frames {
    /// One is drawn now.
    pub fn count(&mut self, now: Instant) {
        self.rate.count(now - *self.start.get_or_insert(now));
    }
}

/// The boxes that F3 + B shows, where they are `t` (0 to 1) of the way from the last tick to this one. What can be hit goes on top.
pub fn boxes(sim: &Sim, t: f32) -> Vec<(Hitbox, Color)> {
    let bodies = sim.animal_bodies(t).into_iter().map(|b| (b, BUMPS));
    bodies.chain(sim.hitboxes(t).into_iter().map(|b| (b, WHITE))).collect()
}

/// `view_proj` is for the world's own coordinates around the player, seen `from` where the picture is taken, which may be away from
/// their eyes.
pub fn paint(
    debug: Debug,
    card: &str,
    sim: &Sim,
    screen: &Screen,
    size: (u32, u32),
    view_proj: &Mat4,
    from: Vec3,
    hitboxes: &[(Hitbox, Color)],
) -> Vec<hud::Vertex> {
    let mut ui = Painter::new(size);
    if !screen.is_in_world() {
        return ui.out;
    }
    let eye = sim.entities.me.player.eye(1.0);
    if debug.chunks {
        for (ends, color) in borders(eye.raw()) {
            hud::edge(&mut ui, ends[0], ends[1], color, view_proj);
        }
    }
    if debug.hitboxes {
        for (hitbox, color) in hitboxes {
            let at = hitbox.at.near(eye);
            for ends in hitbox.edges() {
                let ends = ends.map(|end| at + end);
                let [a, b] = if *color == BUMPS { ends.map(|end| nearer(end, from)) } else { ends };
                hud::edge(&mut ui, a, b, *color, view_proj);
            }
        }
    }
    // The map would hide it.
    if debug.text && !matches!(screen, Screen::Map(_)) {
        for (i, line) in lines(sim, debug, card).iter().enumerate() {
            let y = 11.0 + i as f32 * 13.0;
            ui.rect(6.0, y - 3.0, line.chars().count() as f32 * LETTER + 10.0, 13.0, SHADE);
            ui.text(11.0, y, line, WHITE);
        }
    }
    ui.out
}

/// A place that's seen right in front of this one, but never right at the eye.
fn nearer(place: Vec3, eye: Vec3) -> Vec3 {
    place.lerp(eye, (NEARER / place.distance(eye)).min(0.5))
}

fn lines(sim: &Sim, debug: Debug, card: &str) -> [String; 6] {
    let player = &sim.entities.me.player;
    let at = player.pos.raw();
    let looked_at = sim.looked_at(LOOKS).and_then(|p| Some((p, sim.world.at(p)?)));
    [
        rate("FPS", debug.frames.rate.per_second()),
        rate("Server TPS", debug.ticks),
        format!("Graphics card: {card}"),
        format!("XYZ: {:.2} / {:.2} / {:.2}", at.x, at.y, at.z),
        facing(player.yaw, player.pitch),
        looked_at.map_or("Block: none".into(), |(p, block)| {
            format!("Block: {} at {} / {} / {}", block.name(), p.x, p.y, p.z)
        }),
    ]
}

fn rate(name: &str, per_second: Option<u32>) -> String {
    per_second.map_or_else(|| format!("{name}: ..."), |count| format!("{name}: {count}"))
}

/// Which way someone looks, and how far that's turned from north to the right, and up, in degrees.
fn facing(yaw: f32, pitch: f32) -> String {
    let ways = ["north (-z)", "east (+x)", "south (+z)", "west (-x)"];
    let way = ways[(angle(yaw) / FRAC_PI_2).round().rem_euclid(4.0) as usize % 4];
    // Whole numbers, so that it's never -0 or 360.
    let (yaw, pitch) = (yaw.to_degrees().round() as i32, pitch.to_degrees().round() as i32);
    format!("Facing: {way}, {}°, {pitch}° up", yaw.rem_euclid(360))
}

/// Lines around the chunk that a place is in, and at the corners of those next to it.
fn borders(eye: Vec3) -> Vec<([Vec3; 2], Color)> {
    let chunk = ChunkPos::containing(eye);
    let corner = IVec3::new(chunk.x, 0, chunk.z) * SIZE;
    let line = |a: IVec3, b: IVec3, color| ([corner + a, corner + b].map(|p| p.as_vec3()), color);
    let upright = |x: i32, z: i32, color| line(IVec3::new(x, 0, z), IVec3::new(x, HEIGHT, z), color);
    let mut lines = Vec::new();
    for (x, z) in (-1..=2).flat_map(|x| (-1..=2).map(move |z| (x, z))) {
        if !((0..=1).contains(&x) && (0..=1).contains(&z)) {
            lines.push(upright(x * SIZE, z * SIZE, NEXT));
        }
    }
    // Each side has the corner that it starts at.
    for along in (0..SIZE).step_by(APART as usize) {
        lines.extend(
            [(along, 0), (SIZE, along), (SIZE - along, SIZE), (0, SIZE - along)].map(|(x, z)| upright(x, z, BORDER)),
        );
    }
    let middle = eye.y as i32 / APART * APART;
    for y in (middle - AROUND..=middle + AROUND).step_by(APART as usize).filter(|y| (0..=HEIGHT).contains(y)) {
        let corners = [(0, 0), (SIZE, 0), (SIZE, SIZE), (0, SIZE)].map(|(x, z)| IVec3::new(x, y, z));
        lines.extend((0..4).map(|i| line(corners[i], corners[(i + 1) % 4], BORDER)));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Press F3 along with these, and let go of it. Returns whether the text, hitboxes and chunks are shown then.
    fn press_f3(debug: &mut Debug, with: &[KeyCode]) -> [bool; 3] {
        assert!(debug.press(KeyCode::F3, false));
        with.iter().for_each(|&key| assert!(debug.press(key, true)));
        debug.release();
        [debug.text, debug.hitboxes, debug.chunks]
    }

    #[test]
    fn each_is_turned_on_and_off_without_the_others() {
        let mut debug = Debug::default();
        assert_eq!(press_f3(&mut debug, &[KeyCode::KeyB]), [false, true, false]);
        assert_eq!(press_f3(&mut debug, &[]), [true, true, false]);
        assert_eq!(press_f3(&mut debug, &[KeyCode::KeyG, KeyCode::KeyB]), [true, false, true]);
        assert_eq!(press_f3(&mut debug, &[]), [false, false, true]);
        assert_eq!(press_f3(&mut debug, &[KeyCode::KeyG]), [false; 3]);
    }

    #[test]
    fn without_f3_the_other_keys_do_what_they_always_do() {
        let mut debug = Debug::default();
        assert!(!debug.press(KeyCode::KeyG, false) && !debug.press(KeyCode::KeyB, false));
        assert!(!debug.press(KeyCode::KeyW, true));
        assert!(!debug.hitboxes && !debug.chunks);
    }

    #[test]
    fn what_is_drawn_nearer_stays_in_the_same_direction() {
        let eye = Vec3::new(1.0, 60.0, 2.0);
        for (far, drawn) in [(10.0, 8.0), (3.0, 1.5), (0.5, 0.25)] {
            let way = Vec3::new(0.6, 0.0, -0.8);
            assert!(nearer(eye + way * far, eye).distance(eye + way * drawn) < 1e-4, "{far} away");
        }
    }

    #[test]
    fn a_rate_that_is_not_known_yet_is_not_made_up() {
        assert_eq!(rate("Server TPS", Some(60)), "Server TPS: 60");
        assert_eq!(rate("Server TPS", None), "Server TPS: ...");
    }

    #[test]
    fn it_tells_which_way_someone_looks() {
        assert_eq!(facing(0.0, 0.0), "Facing: north (-z), 0°, 0° up");
        assert_eq!(facing(FRAC_PI_2 * 1.2, -0.5), "Facing: east (+x), 108°, -29° up");
        assert_eq!(facing(FRAC_PI_2 * 2.0, 0.0), "Facing: south (+z), 180°, 0° up");
        assert_eq!(facing(FRAC_PI_2 * 3.0, 0.0), "Facing: west (-x), 270°, 0° up");
        assert_eq!(facing(FRAC_PI_2 * 3.999, 0.0), "Facing: north (-z), 0°, 0° up");
    }

    #[test]
    fn borders_are_those_of_the_chunk_that_the_eye_is_in() {
        let lines = borders(Vec3::new(-3.0, 70.0, 20.0));
        let around = |color| lines.iter().filter(move |l| l.1 == color).flat_map(|l| l.0);
        let (min, max) = around(BORDER).fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
        assert_eq!((min, max), (Vec3::new(-16.0, 0.0, 16.0), Vec3::new(0.0, HEIGHT as f32, 32.0)));
        assert_eq!(around(NEXT).count(), 2 * 12);
    }
}
