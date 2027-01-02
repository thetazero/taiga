//! What makes it felt that something hit, or that the player moved: the view is kicked, blades sweep, bits fly and marks show. It
//! only watches what happens, and changes nothing in the world. All of it is over in a moment.

use crate::hud::{Color, Painter};
use crate::light::Level;
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::{BONES, EMBERS, FUR, PALE_GLOW, SNOW};
use glam::{IVec3, Mat3, Mat4, Quat, Vec2, Vec3};
use std::collections::HashMap;
use std::f32::consts::{FRAC_1_SQRT_2, TAU};
use taiga_sim::animals::Kind;
use taiga_sim::noise::hash01;
use taiga_sim::{Animal, Item, Material, Point, Sim, Sound, Tool};

/// How stiff the springs are that hold the view in place, and how fast they come to rest.
const STIFF: f32 = 420.0;
const DAMPS: f32 = 24.0;
/// No step of theirs is longer, in seconds, or they'd fly apart on slow computers.
const STEP: f32 = 1.0 / 120.0;

/// How fast the view gets to how it is in a climb, and back, per second. Anything sudden there is jarring.
const CLIMB_EASES: f32 = 7.0;

/// Seconds that each way to strike is seen to take, and for how long the blade stops in whoever it hits.
const SLASHES: f32 = 0.38;
const CHOPS: f32 = 0.5;
const STABS: f32 = 0.28;
const STOPS: [f32; 3] = [0.07, 0.12, 0.05];
/// From and until when a blade sweeps, as parts of that, and from when it's taken back.
const SWEEPS: (f32, f32) = (0.08, 0.42);
const TAKEN_BACK: f32 = 0.6;
/// How long a blade is, next to the eye, in blocks, and from where on it leaves a trail.
const BLADE: f32 = 0.86;
const TRAILS_FROM: f32 = 0.4;
/// How much of a strike a trail goes back.
const TRAIL: f32 = 0.2;

/// Seconds for which the crosshair shows that it's a hit, or that it killed.
const MARKS: f32 = 0.22;
const MARKS_KILL: f32 = 0.5;
/// Seconds for which it's shown from where the player was hit, and for which all of the view is red.
const TELLS: f32 = 1.1;
const REDDENS: f32 = 0.22;
/// From how far off a hit can be the player's own, in blocks.
const OWN_REACH: f32 = 5.5;
/// The same animal isn't seen to be hit again sooner than that: a client hears twice of its player's own hits.
const AGAIN: f32 = 0.3;

const MOST_BITS: usize = 300;
const FALLS: f32 = 18.0;

/// How the view is moved: turned, in radians, sunk, in blocks, and how many degrees wider it is.
#[derive(Clone, Copy, Default, Debug)]
pub struct View {
    pitch: f32,
    yaw: f32,
    roll: f32,
    dip: f32,
    wider: f32,
}

impl View {
    /// From where things are as seen from the eye to where that shows them.
    pub fn turned(&self) -> Mat4 {
        Mat4::from_rotation_z(-self.roll) * Mat4::from_rotation_x(-self.pitch) * Mat4::from_rotation_y(-self.yaw)
    }

    pub fn sunk(&self) -> Mat4 {
        Mat4::from_translation(Vec3::Y * self.dip)
    }

    pub fn widened(&self, field_of_view: f32) -> f32 {
        field_of_view + self.wider
    }
}

/// Something that's pulled to where it belongs.
#[derive(Clone, Copy, Default)]
struct Spring {
    at: f32,
    speed: f32,
}

impl Spring {
    fn pass(&mut self, seconds: f32, to: f32) {
        let steps = (seconds / STEP).ceil().max(1.0);
        let step = seconds / steps;
        for _ in 0..steps as u32 {
            self.speed += ((to - self.at) * STIFF - self.speed * DAMPS) * step;
            self.at += self.speed * step;
        }
    }
}

/// How something in hand strikes.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    /// From side to side.
    Slash,
    /// From over the head.
    Chop,
    Stab,
}

impl Way {
    fn of(item: Option<Item>) -> Option<Self> {
        match item?.tool()? {
            Tool::Sword | Tool::Scythe => Some(Self::Slash),
            Tool::Axe | Tool::Pick => Some(Self::Chop),
            Tool::Knife => Some(Self::Stab),
            _ => None,
        }
    }

    fn takes(self) -> f32 {
        [SLASHES, CHOPS, STABS][self as usize]
    }
}

struct Strike {
    way: Way,
    /// What with.
    item: Option<Item>,
    /// From which side it comes: 1 is from the right, and -1 from the left.
    side: f32,
    time: f32,
    /// How long it's yet to stop in whoever it hit.
    stops: f32,
}

/// Where a hand is as it strikes, as seen from the eye, how what it holds is turned, and how far that's so rather than as at rest.
#[derive(Clone, Copy)]
pub struct Blow {
    pub hand: Vec3,
    /// Which way the blade points, and its flat side.
    along: Vec3,
    flat: Vec3,
    pub much: f32,
}

impl Blow {
    /// Turns what's held by its end, as its picture has it: pointing to the top right.
    pub fn turn(&self) -> Mat3 {
        let picture = |along: Vec3, flat: Vec3| Mat3::from_cols(along, flat.cross(along), flat);
        picture(self.along, self.flat) * picture(Vec3::new(FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0.0), Vec3::Z).transpose()
    }

    /// Between how it's held at rest and that.
    pub fn from_rest(&self, rest: Mat3) -> Mat3 {
        Mat3::from_quat(Quat::from_mat3(&rest).slerp(Quat::from_mat3(&self.turn()), self.much))
    }

    fn tip(&self, far: f32) -> Vec3 {
        self.hand + self.along * BLADE * far
    }
}

fn smooth(part: f32) -> f32 {
    let part = part.clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

fn mix(a: f32, b: f32, part: f32) -> f32 {
    a + (b - a) * part
}

/// Where it is this far through a strike, 0 to 1.
fn blow(way: Way, side: f32, time: f32) -> Blow {
    let swept = ((time - SWEEPS.0) / (SWEEPS.1 - SWEEPS.0)).clamp(0.0, 1.0);
    // Fastest at first.
    let swept = 1.0 - (1.0 - swept).powi(2);
    let much = smooth(time / SWEEPS.0) * (1.0 - smooth((time - TAKEN_BACK) / (1.0 - TAKEN_BACK)));
    let (hand, along, flat) = match way {
        Way::Slash => {
            // Down a bit, to the other side.
            let plane = Mat3::from_rotation_z(0.4 * side) * Mat3::from_rotation_x(0.12);
            let angle = side * mix(1.5, -1.45, swept);
            let out = plane * Vec3::new(angle.sin(), 0.0, -angle.cos());
            (Vec3::new(0.18, -0.34, -0.52) + out * Vec3::new(0.42, 0.42, 0.34), out, plane * Vec3::Y)
        }
        Way::Chop => {
            let angle = mix(2.1, -0.75, swept);
            let out = Vec3::new(-0.12, angle.sin(), -angle.cos()).normalize();
            let hand = Vec3::new(mix(0.36, 0.2, swept), -0.24, -0.62) + Vec3::new(0.0, angle.sin(), -angle.cos()) * 0.3;
            (hand, out, Vec3::X.reject_from(out).normalize())
        }
        Way::Stab => {
            let out = Vec3::new(-0.16, 0.14, -1.0).normalize();
            let hand = Vec3::new(0.5, -0.42, -0.6).lerp(Vec3::new(0.12, -0.27, -1.2), swept);
            (hand, out, Vec3::Y.reject_from(out).normalize())
        }
    };
    Blow { hand, along, flat, much }
}

/// A small piece of what was hit, or of the ground.
struct Bit {
    at: Point,
    velocity: Vec3,
    size: f32,
    layer: u16,
    red: bool,
    glows: bool,
    age: f32,
    lasts: f32,
}

/// What flies off.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    Blood,
    Bone,
    Snow,
    Sparks,
}

impl Of {
    fn kind(kind: Kind) -> Self {
        match kind {
            Kind::Skeleton => Self::Bone,
            Kind::FrostWalker | Kind::IceDragon => Self::Snow,
            _ => Self::Blood,
        }
    }
}

/// How the player was in the last frame.
#[derive(Clone, Copy, Default)]
struct Before {
    swings: Option<f32>,
    since_hurt: f32,
    health: f32,
    falls: f32,
    stood: bool,
    hopped: bool,
    pulled_up: bool,
    slid: bool,
}

#[derive(Default)]
pub struct Feel {
    pitch: Spring,
    yaw: Spring,
    roll: Spring,
    dip: Spring,
    wider: Spring,
    /// How much the view is that of someone who climbs over a ledge, 0 to 1.
    climbs: f32,
    strike: Option<Strike>,
    /// Whether the last slash came from the right, so that the next one comes from the left.
    from_right: bool,
    /// Seconds since a hit of the player's was felt. One swing can hit several, but is only felt once.
    since_landed: f32,
    /// Whether time stands still.
    pub paused: bool,
    /// Seconds until a mark at the crosshair is gone, and whether that's for a kill.
    marks: f32,
    kills: bool,
    /// Which way those are who hit the player, and seconds until that's no longer shown.
    from: Option<(Vec3, f32)>,
    reddens: f32,
    bits: Vec<Bit>,
    /// Of each animal around, for how long it hadn't been hit, whether it's dead, and how long ago a hit was seen here.
    animals: HashMap<u32, (f32, bool, f32)>,
    before: Option<Before>,
    /// Until the next bits, and the next sound, while they slide.
    until_spray: f32,
    until_scrape: f32,
    /// How many random numbers there were.
    count: i32,
    /// What's to be heard, how loud next to how loud it usually is, and how high.
    pub sounds: Vec<(Sound, f32, f32)>,
}

impl Feel {
    fn random(&mut self) -> f32 {
        self.count = self.count.wrapping_add(1);
        hash01(0xFEE1, self.count, 0)
    }

    fn sound(&mut self, sound: Sound, loud: f32, pitch: f32) {
        let pitch = pitch * mix(0.94, 1.06, self.random());
        self.sounds.push((sound, loud, pitch));
    }

    /// Something bursts there, and flies mostly this way.
    fn burst(&mut self, of: Of, count: u32, at: Point, way: Vec3, wide: f32) {
        for i in 0..count {
            let [a, b, c, d] = std::array::from_fn(|_| self.random());
            let around = Vec3::new((a * TAU).cos(), b * 1.4, (a * TAU).sin()) * wide * (0.3 + 0.7 * c);
            let (layer, size, lasts) = match of {
                Of::Blood => (FUR[1], 0.045, 0.7),
                Of::Bone if i % 3 == 0 => (PALE_GLOW, 0.035, 0.45),
                Of::Bone => (BONES, 0.045, 0.9),
                Of::Snow => (SNOW, 0.045, 0.6),
                Of::Sparks => (EMBERS, 0.013, 0.4),
            };
            let glows = layer == PALE_GLOW || layer == EMBERS;
            self.bits.push(Bit {
                at: at + around * 0.04,
                velocity: way * (0.4 + 0.8 * d) + around,
                size: size * (0.6 + 0.8 * c),
                layer,
                red: of == Of::Blood,
                glows,
                age: 0.0,
                lasts: lasts * (0.6 + 0.6 * b),
            });
        }
        let over = self.bits.len().saturating_sub(MOST_BITS);
        self.bits.drain(..over);
    }

    /// Snow is thrown up there, if there's any.
    fn snow(&mut self, sim: &Sim, count: u32, at: Point, way: Vec3, wide: f32) {
        let here = at.floor().as_ivec3();
        if [here, here - IVec3::Y]
            .into_iter()
            .any(|p| sim.world.at(p).is_some_and(|block| block.lying_snow().is_some()))
        {
            self.burst(Of::Snow, count, at, way, wide);
        }
    }

    /// The arm begins to strike.
    fn begin_strike(&mut self, sim: &Sim) {
        let digs = sim.victim_in_reach().is_none() && sim.target().is_some();
        let way = Way::of(sim.entities.me.inventory.held());
        // Only swords aren't dug with.
        let Some(way) = way.filter(|way| !digs || *way == Way::Slash) else {
            if !digs {
                self.sound(Sound::Swing, 0.5, 1.15);
            }
            self.strike = None;
            return;
        };
        self.from_right = !self.from_right && way == Way::Slash;
        let side = if self.from_right { 1.0 } else { -1.0 };
        self.strike = Some(Strike { way, item: sim.entities.me.inventory.held(), side, time: 0.0, stops: 0.0 });
        let (loud, pitch) = [(1.0, 1.0), (1.0, 0.7), (0.7, 1.4)][way as usize];
        self.sound(Sound::Swing, loud, pitch);
        // The body goes along.
        match way {
            Way::Slash => {
                self.roll.speed += 0.35 * side;
                self.yaw.speed += 0.25 * side;
            }
            Way::Chop => self.pitch.speed += 0.5,
            Way::Stab => {}
        }
    }

    /// The player hit that one. `is_felt` is whether that was felt already, so that it only shows.
    fn land(&mut self, sim: &Sim, victim: &Animal, kills: bool, is_felt: bool) {
        (self.marks, self.kills) = (if kills { MARKS_KILL } else { MARKS }, kills);
        let more = if kills { 1.6 } else { 1.0 };
        let way = self.strike.as_ref().map(|strike| (strike.way, strike.side));
        if !is_felt {
            self.since_landed = 0.0;
            if let Some(strike) = &mut self.strike {
                strike.stops = STOPS[strike.way as usize] * more;
            }
            match way {
                Some((Way::Slash, side)) => {
                    self.yaw.speed += 1.1 * side * more;
                    self.roll.speed += 1.0 * side * more;
                    self.pitch.speed -= 0.4 * more;
                }
                Some((Way::Chop, _)) => self.pitch.speed -= 2.4 * more,
                _ => self.pitch.speed += 0.9 * more,
            }
            self.wider.speed -= 60.0 * more;
            let heavy = way.is_some_and(|(way, _)| way == Way::Chop);
            self.sound(Sound::Hit, more.min(1.3), if kills || heavy { 0.75 } else { 1.0 });
        }
        // Where the blade met it, on this side of it.
        let eye = sim.entities.me.player.eye(1.0);
        let to = victim.middle() - eye;
        let at = eye + to * ((to.length() - 0.45) / to.length()).clamp(0.3, 1.0);
        let along = match way {
            Some((Way::Slash, side)) => to.cross(Vec3::Y).normalize_or_zero() * -2.5 * side,
            Some((Way::Chop, _)) => Vec3::NEG_Y,
            _ => Vec3::ZERO,
        };
        let back = -to.normalize_or_zero() * 1.2 + Vec3::Y * 1.5;
        self.burst(Of::kind(victim.kind), if kills { 50 } else { 26 }, at, along + back, 2.4);
    }

    /// The player is hurt.
    fn hurt(&mut self, sim: &Sim, lost: f32) {
        let me = &sim.entities.me.player;
        let eye = me.eye(1.0);
        // Whoever strikes, or else who's nearest.
        let near = sim.entities.animals.near(me.pos, 7.0).filter(|a| may_hurt(a, (a.pos - me.pos).length()));
        let far = |a: &Animal| (a.pos - me.pos).length() + if a.attack.is_some() { 0.0 } else { 5.0 };
        let from = near.min_by(|a, b| far(a).total_cmp(&far(b))).map(|a| (a.middle() - eye).normalize_or_zero());
        let much = (0.6 + lost / 25.0).clamp(0.6, 1.8);
        let (right, ahead) = axes(sim);
        let side = from.map_or(0.0, |from| from.dot(right));
        let front = from.map_or(1.0, |from| from.dot(ahead));
        // Away from it.
        self.roll.speed += 2.8 * much * if side.abs() > 0.25 { side.signum() } else { 0.5 };
        self.yaw.speed += 1.4 * much * side;
        self.pitch.speed += 2.6 * much * if front < -0.3 { -1.0 } else { 1.0 };
        self.dip.speed += 1.6 * much;
        self.reddens = REDDENS;
        self.from = from.map(|from| (from, TELLS));
        self.sound(Sound::Hurt, 0.7 + 0.3 * much, 1.0);
    }

    /// After each tick, for what's only heard of: a shield that's held up was hit. If that was just in time, whoever hit it is
    /// struck at once.
    pub fn hear(&mut self, sim: &Sim) {
        let me = &sim.entities.me;
        if me.hands.guard(1.0) < 0.3 {
            return;
        }
        let by_me = |sound: Sound| {
            sim.noises.iter().any(|noise| noise.sound == sound && (noise.at - me.player.pos).length() < 1.8)
        };
        if !by_me(Sound::Dig(Material::Wood)) {
            return;
        }
        let in_time = by_me(Sound::Strike);
        let (_, ahead) = axes(sim);
        let at = me.player.eye(1.0) + ahead * 0.8 + Vec3::NEG_Y * 0.25;
        self.pitch.speed += if in_time { 1.2 } else { 2.0 };
        self.dip.speed += if in_time { 0.0 } else { 1.0 };
        self.wider.speed -= if in_time { 110.0 } else { 0.0 };
        self.burst(
            Of::Sparks,
            if in_time { 36 } else { 10 },
            at,
            ahead * 1.5 + Vec3::Y,
            if in_time { 4.0 } else { 2.0 },
        );
        if in_time {
            (self.marks, self.kills) = (MARKS, false);
            self.sound(Sound::Clash, 1.0, 1.0);
        }
    }

    /// Each frame, after so many seconds.
    pub fn pass(&mut self, sim: &Sim, seconds: f32) {
        if self.paused {
            return;
        }
        let me = &sim.entities.me;
        let player = &me.player;
        let now = Before {
            swings: me.hands.swings_for(),
            since_hurt: me.since_hurt,
            health: player.health,
            falls: -player.velocity.y,
            stood: player.on_ground,
            hopped: player.feet.is_hopping(),
            pulled_up: player.hold.as_ref().is_some_and(|hold| hold.ledge),
            slid: player.feet.is_sliding(),
        };
        let has_body = me.sleep.is_none() && me.death.is_none() && !player.is_spectating();
        // Nothing just happened in a world that they only came to.
        let before = self.before.replace(now).unwrap_or(now);
        let (right, ahead) = axes(sim);
        for left in [&mut self.marks, &mut self.reddens, &mut self.until_spray, &mut self.until_scrape] {
            *left = (*left - seconds).max(0.0);
        }
        self.since_landed += seconds;
        self.from = self.from.map(|(from, left)| (from, left - seconds)).filter(|(_, left)| *left > 0.0);
        // It isn't gone on with by what's taken in hand next.
        let held = me.inventory.held();
        self.strike = self.strike.take().filter(|strike| strike.item == held).and_then(|mut strike| {
            let middle = mix(SWEEPS.0, SWEEPS.1, 0.3) * strike.way.takes();
            if strike.stops > 0.0 && strike.time >= middle {
                strike.stops -= seconds;
            } else {
                strike.time += seconds;
            }
            (strike.time < strike.way.takes()).then_some(strike)
        });
        if has_body {
            let begins = now.swings.is_some_and(|now| before.swings.is_none_or(|before| now < before));
            // One that's seen to take longer than it does is finished first.
            let is_free = self.strike.as_ref().is_none_or(|strike| strike.time > 0.55 * strike.way.takes());
            if begins && is_free {
                self.begin_strike(sim);
            }
            if now.since_hurt < before.since_hurt && now.since_hurt < 0.2 {
                self.hurt(sim, before.health - now.health);
            }
            self.feet(sim, &before, &now);
        }
        self.watch(sim, seconds);

        let slides = has_body && player.feet.is_sliding();
        if slides && self.until_spray <= 0.0 {
            self.until_spray = 0.025;
            // Ahead of their feet, and out to both sides, or they'd never see it.
            for side in [-1.0, 1.0] {
                let at = player.pos + ahead * 1.3 + right * 0.35 * side + Vec3::Y * 0.1;
                self.snow(sim, 2, at, player.velocity + right * 1.6 * side + Vec3::Y * 2.2, 0.9);
            }
        }
        if slides && self.until_scrape <= 0.0 {
            self.until_scrape = 0.2;
            self.sound(Sound::Slide, 1.0, 1.0);
        }
        // They look down a little at the edge that they climb over, and slowly up again.
        let climbs = if now.pulled_up && has_body { 1.0 } else { 0.0 };
        self.climbs += (climbs - self.climbs) * (1.0 - (-CLIMB_EASES * seconds).exp());
        let sideways = if now.hopped { player.velocity.dot(right).clamp(-10.0, 10.0) / 10.0 } else { 0.0 };
        self.roll.pass(seconds, 0.03 * self.climbs - 0.09 * sideways + if slides { 0.07 } else { 0.0 });
        self.pitch.pass(seconds, -0.14 * self.climbs);
        self.yaw.pass(seconds, 0.0);
        self.dip.pass(seconds, 0.0);
        self.wider.pass(seconds, if slides || now.hopped { 9.0 } else { 0.0 });

        for bit in &mut self.bits {
            bit.age += seconds;
            bit.velocity.y -= FALLS * seconds;
            // Through thin snow and grass too.
            let next = bit.at + bit.velocity * seconds;
            if sim.world.at(next.floor().as_ivec3()).is_some_and(|block| !block.is_solid()) {
                bit.at = next;
            } else {
                bit.velocity = Vec3::ZERO;
            }
        }
        self.bits.retain(|bit| bit.age < bit.lasts);
    }

    /// What their feet do: land, step aside, or hang while hands pull them up.
    fn feet(&mut self, sim: &Sim, before: &Before, now: &Before) {
        let player = &sim.entities.me.player;
        let feet = player.pos + Vec3::Y * 0.1;
        if now.stood && !before.stood && before.falls > 3.0 {
            self.dip.speed += (before.falls * 0.65).min(9.0);
            self.pitch.speed -= (before.falls * 0.06).min(1.2);
            self.snow(sim, (before.falls * 1.5) as u32, feet, Vec3::Y * 0.5, before.falls.min(12.0) * 0.25);
        }
        if now.hopped && !before.hopped {
            self.sound(Sound::Dodge, 1.0, 1.0);
            self.snow(sim, 14, feet, player.velocity * -0.25 + Vec3::Y, 2.0);
        }
        if now.slid && !before.slid {
            // Only for a moment, or they'd not hit what's at the crosshair.
            self.dip.speed += 5.0;
        }
        if now.pulled_up && !before.pulled_up {
            self.sound(Sound::Grab, 1.0, 1.0);
            if let Some(hold) = &player.hold {
                self.snow(sim, 12, hold.top + Vec3::Y * 0.05, hold.on.as_vec3() * -1.0, 1.2);
            }
        }
    }

    /// Whom of those around a hit has just met.
    fn watch(&mut self, sim: &Sim, seconds: f32) {
        let eye = sim.entities.me.player.eye(1.0);
        let looks = sim.entities.me.player.look_direction();
        let mut seen = HashMap::new();
        for animal in sim.entities.animals.near(eye, 24.0) {
            let old = self.animals.get(&animal.id).copied();
            let (since, was_dead, ago) = old.unwrap_or((animal.since_hit, animal.is_dead(), f32::MAX));
            let dies = animal.is_dead() && !was_dead;
            let is_hit = (animal.since_hit < since && animal.since_hit < 0.2 && ago > AGAIN) || dies;
            seen.insert(animal.id, (animal.since_hit, animal.is_dead(), if is_hit { 0.0 } else { ago + seconds }));
            if !is_hit {
                continue;
            }
            let to = animal.middle() - eye;
            if sim.entities.me.hands.hit_lately() && to.length() < OWN_REACH && to.normalize_or_zero().dot(looks) > 0.5
            {
                // A server tells later that it died of it.
                self.land(sim, animal, dies, self.since_landed < 0.1 || (dies && ago < 1.0));
            } else {
                self.burst(Of::kind(animal.kind), 14, animal.middle(), Vec3::Y * 1.5, 2.2);
            }
        }
        self.animals = seen;
    }

    pub fn view(&self) -> View {
        let [pitch, yaw, roll, dip, wider] =
            [self.pitch, self.yaw, self.roll, self.dip, self.wider].map(|spring| spring.at);
        // The ground is never that near.
        View { pitch, yaw, roll, dip: dip.clamp(-0.3, 0.6), wider }
    }

    /// How far hands are moved: they lag behind what moves the view.
    pub fn sways(&self) -> Vec3 {
        Vec3::new(-self.roll.at * 0.5 - self.yaw.at * 0.6, -self.dip.at * 0.5 - self.pitch.at * 0.5, 0.0)
    }

    pub fn blow(&self) -> Option<Blow> {
        self.strike.as_ref().map(|strike| blow(strike.way, strike.side, strike.time / strike.way.takes()))
    }

    /// The bits that fly around, each in the light that's there.
    pub fn bits(&self, light: impl Fn(Vec3) -> Level) -> Vec<Vertex> {
        let mut out = Vec::new();
        for bit in &self.bits {
            let at = bit.at.raw();
            let half = Vec3::splat(bit.size * (1.0 - (bit.age / bit.lasts).powi(3)));
            let level = if bit.glows { Level::PALE } else { light(at) };
            let from = out.len();
            add_box(&mut out, -half, half, bit.layer, Lit { shade: 1.0, level }, |p| at + p);
            if bit.red {
                out[from..].iter_mut().for_each(|vertex| vertex.level[2] = 255);
            }
        }
        out
    }

    /// What's on the screen of it. `tall` is how high up something can be seen next to hands, at most, for each block away.
    pub fn paint(&self, ui: &mut Painter, sim: &Sim, tall: f32, is_first: bool) {
        let middle = (ui.size / 2.0).floor();
        if let Some(strike) = self.strike.as_ref().filter(|strike| is_first && strike.way != Way::Stab) {
            let high = ui.size.y;
            let on_screen = |p: Vec3| {
                let ahead = (-p.z).max(0.15);
                middle + Vec2::new(p.x, -p.y) / ahead / tall * high / 2.0
            };
            let time = strike.time / strike.way.takes();
            // Only as far as it sweeps.
            let (to, from) = (time.min(SWEEPS.1), (time - TRAIL).max(SWEEPS.0));
            let fades = (1.0 - (time - SWEEPS.1) / TRAIL).clamp(0.0, 1.0);
            const PARTS: i32 = 14;
            for i in (0..PARTS).filter(|_| to > from) {
                let edges = [i, i + 1].map(|i| {
                    let at = blow(strike.way, strike.side, mix(from, to, i as f32 / PARTS as f32));
                    [at.tip(TRAILS_FROM), at.tip(1.0)].map(on_screen)
                });
                let bright = (i + 1) as f32 / PARTS as f32;
                let color = [235, 242, 250, (215.0 * bright * bright * fades) as u8];
                both_sides(ui, [edges[0][0], edges[1][0], edges[1][1], edges[0][1]], color);
            }
        }
        if self.reddens > 0.0 {
            ui.rect(0.0, 0.0, ui.size.x, ui.size.y, [170, 10, 5, (self.reddens / REDDENS * 95.0) as u8]);
        }
        if let Some((from, left)) = self.from {
            // Around the crosshair, on the side that it came from.
            let (right, ahead) = axes(sim);
            let angle = from.dot(right).atan2(from.dot(ahead));
            let at = |angle: f32, far: f32| middle + Vec2::new(angle.sin(), -angle.cos()) * far;
            let far = ui.size.y * 0.2;
            let alpha = ((left / TELLS).min(0.7) / 0.7 * 230.0) as u8;
            const PARTS: i32 = 8;
            for i in -PARTS..PARTS {
                let [a, b] = [i, i + 1].map(|i| i as f32 / PARTS as f32);
                // Thickest in the middle.
                let thick = |part: f32| ui.size.y * 0.035 * (1.0 - part * part);
                let [x, y] = [a, b].map(|part| (angle + part * 0.42, thick(part)));
                let corners = [at(x.0, far), at(y.0, far), at(y.0, far + y.1), at(x.0, far + x.1)];
                both_sides(ui, corners, [235, 40, 25, alpha]);
            }
        }
        if self.marks > 0.0 {
            let all = if self.kills { MARKS_KILL } else { MARKS };
            let left = self.marks / all;
            let color: Color = if self.kills { [255, 70, 50, 255] } else { [255, 255, 255, 255] };
            let [r, g, b, _] = color;
            let color = [r, g, b, (255.0 * left.sqrt()) as u8];
            // It snaps in from further out.
            let near = 5.0 + 7.0 * smooth((left - 0.6) / 0.4);
            let long = if self.kills { 11.0 } else { 7.0 };
            for (x, y) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                let (way, side) = (Vec2::new(x, y) * FRAC_1_SQRT_2, Vec2::new(-y, x) * FRAC_1_SQRT_2);
                let (from, to) = (middle + way * near, middle + way * (near + long));
                both_sides(ui, [from - side, to - side, to + side, from + side], color);
            }
        }
    }
}

/// Whether it may be who just hurt someone this far off: it strikes, or it's one that goes for people, and close.
fn may_hurt(animal: &Animal, far: f32) -> bool {
    let fights = matches!(
        animal.kind,
        Kind::Wolf | Kind::Bear | Kind::Moose | Kind::Skeleton | Kind::CaveSpider | Kind::FrostWalker | Kind::IceDragon
    );
    !animal.is_dead() && !animal.life.tame && (animal.attack.is_some() || (fights && far < 3.0))
}

/// A face on the screen, whichever way around its corners go.
fn both_sides(ui: &mut Painter, corners: [Vec2; 4], color: Color) {
    let [a, b, c, d] = corners;
    let around = (b - a).perp_dot(c - a) + (c - a).perp_dot(d - a);
    ui.quad(if around > 0.0 { [d, c, b, a] } else { corners }, None, color);
}

/// Which way right and ahead are for the player, level.
fn axes(sim: &Sim) -> (Vec3, Vec3) {
    let ahead = sim.entities.me.player.look_direction().with_y(0.0).normalize_or(Vec3::NEG_Z);
    (ahead.cross(Vec3::Y), ahead)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_kicked_comes_back() {
        for frames in [30, 60, 240] {
            let mut spring = Spring { at: 0.0, speed: 3.0 };
            let mut most: f32 = 0.0;
            for _ in 0..frames {
                spring.pass(1.0 / frames as f32, 0.0);
                most = most.max(spring.at);
            }
            assert!(spring.at.abs() < 0.001 && (0.04..0.2).contains(&most), "{frames}: {most}, {}", spring.at);
        }
    }

    #[test]
    fn a_sword_goes_from_one_side_to_the_other_and_back_to_rest() {
        let at = |side: f32, time: f32| blow(Way::Slash, side, time).tip(1.0).x;
        for side in [1.0, -1.0] {
            assert!(at(side, SWEEPS.0) * side > 0.5 && at(side, SWEEPS.1) * side < -0.3);
        }
        for way in [Way::Slash, Way::Chop, Way::Stab] {
            assert_eq!([0.0, 0.3, 1.0].map(|time| blow(way, 1.0, time).much), [0.0, 1.0, 0.0]);
            let turn = blow(way, 1.0, 0.3).turn();
            assert!((turn.determinant() - 1.0).abs() < 1e-3, "{way:?}");
        }
    }

    #[test]
    fn the_view_is_still_when_nothing_happens() {
        let sim = taiga_sim::made::sim(1, 1);
        let mut feel = Feel::default();
        (0..30).for_each(|_| feel.pass(&sim, 1.0 / 60.0));
        assert_eq!(feel.view().turned(), Mat4::IDENTITY);
        assert!(feel.sounds.is_empty() && feel.bits.is_empty() && feel.blow().is_none());
    }

    #[test]
    fn only_who_may_have_done_it_is_blamed() {
        let at = |kind| Animal::at(kind, Point::ZERO);
        assert!(may_hurt(&at(Kind::Wolf), 2.0) && !may_hurt(&at(Kind::Wolf), 6.0) && !may_hurt(&at(Kind::Hare), 1.0));
        let mut tame = at(Kind::Wolf);
        tame.life.tame = true;
        assert!(!may_hurt(&tame, 1.0));
    }

    #[test]
    fn being_hurt_kicks_the_view() {
        let mut sim = taiga_sim::made::sim(1, 1);
        let mut feel = Feel::default();
        feel.pass(&sim, 1.0 / 60.0);
        sim.entities.me.since_hurt = 0.0;
        sim.entities.me.player.health -= 20.0;
        (0..3).for_each(|_| feel.pass(&sim, 1.0 / 60.0));
        assert!(feel.view().pitch > 0.02 && feel.sounds.iter().filter(|s| s.0 == Sound::Hurt).count() == 1);
    }
}
