//! The other players: what they look like, doing what they do. And the player, as they see themselves in bed, or from outside.

use crate::figure::{self, Limb, SKI};
use crate::hand;
use crate::held::{self, Held};
use crate::light::Lights;
use crate::mesh::{Lit, Vertex};
use crate::perspective::Viewpoint;
use crate::strikes::{Strike, Way};
use crate::{climbing, fishing, textures, thermal};
use glam::{IVec3, Mat3, Quat, Vec2, Vec3, Vec4};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
use taiga_sim::heading::{self, angle};
use taiga_sim::ladders::Hold;
use taiga_sim::torches::TorchKind;
use taiga_sim::{Block, Item, OFF_HAND, Point, Sim, Sled, Someone, TICK};

/// How far away they're drawn, in blocks.
const SEEN: f32 = 200.0;
/// The same of their names, and how far those are above the feet.
const NAMED: f32 = 48.0;
const NAME: f32 = 2.05;
/// Where the lamp of a miner's helmet is, on someone who stands at the middle.
const LAMP: Vec3 = Vec3::new(0.0, 1.77, 0.3);
/// How many lights that players carry shine at once.
pub const TORCHES: usize = 4;

/// What limbs turn around, above the feet, in blocks, and how far from the middle hands are.
const HIPS: f32 = 0.76;
const SHOULDERS: f32 = 1.27;
const NECK: f32 = 1.38;
const HANDS: (f32, f32) = (0.385, 0.75);
/// How far the middle of the head is above the feet.
const FACE: f32 = 1.55;
/// How much lower the hips of someone who crouches are, in blocks, how far back they are, and how far they lean forward, in
/// radians. Even a hat fits under what's 1.5 blocks up.
const SQUATS: f32 = 0.28;
const BACK: f32 = 0.16;
const LEANS: f32 = 0.6;
/// How far over the bottom of a bed the back of someone in it is.
const LIES: f32 = 0.5;

/// How fast legs go back and forth, in radians per second, how far, in radians, and how fast one walks to do that.
const STRIDES: f32 = 9.0;
const STRIDE: f32 = 0.7;
const WALKS: f32 = 4.0;
/// How much of that legs move on skis, which glide.
const GLIDES: f32 = 0.4;
/// From how fast on they only stand on them, and from how fast on their body goes the way that those do, in blocks per second.
const GLIDES_ON: f32 = 6.5;
const POINTS: f32 = 1.5;
/// How far skis are drawn in the snow at most where it's higher than the slope that they're on.
const IN_SNOW: f32 = 0.03;

/// How far arms are raised, in radians, to hold something, and to hold up a torch, to strike, to throw and to shoot.
const HOLDS: f32 = 0.6;
const HOLDS_UP: f32 = 1.25;
const STRIKES: f32 = 1.4;
/// From how far up and until how far down they chop, and how far to each side they slash, in radians.
const CHOPS: (f32, f32) = (2.4, 0.5);
const SLASHES: f32 = 1.1;
const THROWS: f32 = 2.6;
/// How far the arm is raised to hold up a shield, and how far to the middle.
const GUARDS: f32 = 1.3;
const GUARDS_INWARDS: f32 = 0.45;
/// How far arms are raised to hold the reins of what they ride, and legs forward and to the sides, around it.
const REINS: f32 = 0.75;
const RIDES: f32 = 0.35;
const ASTRIDE: f32 = 0.62;
const SHOOTS: f32 = 1.5;

/// How far from the wall the middle of someone on a ladder is, in blocks, how high over their feet hands and soles get,
/// which are on rungs then, how far in front of the middle soles are, and how far they look aside at most, in radians.
const CLIMBS_OUT: f32 = 0.52;
const HANDS_UP: f32 = 1.65;
const FEET_UP: f32 = 0.43;
const FEET_OUT: f32 = 0.22;
const GLANCES: f32 = 1.2;
/// How far arms are raised as far as it's about what's in their hands, which is upright then.
const GRIPS: f32 = 1.8;

/// Where what's eaten is, above the feet and in front of the middle, in blocks: right at the mouth. It turns with the head.
const EATEN: Vec3 = Vec3::new(0.0, 1.43, 0.33);
/// How far the hand is under that.
const UNDER: f32 = 0.18;
/// How much further up a bite goes, in radians.
const BITES: f32 = 0.1;
/// How far up or down someone who eats looks at most, in radians. Arms wouldn't reach further.
const EATS_LOOKING: f32 = 0.4;

/// Where someone's limbs are.
struct Pose {
    /// Where the feet would be if they stood up straight, and how they're turned. They face z before that.
    pos: Vec3,
    turn: Mat3,
    /// How far up the head is turned, in radians, and how far to the right of the body.
    looks: f32,
    glances: f32,
    /// How far forward limbs are raised, right and left.
    arms: [f32; 2],
    /// How far arms that are raised are turned towards the middle, in radians.
    inwards: [f32; 2],
    legs: [f32; 2],
    /// How far legs are out to the side, in radians, as around what they ride.
    astride: f32,
    /// How long those are. They have no elbows or knees, so they get shorter instead.
    arms_long: [f32; 2],
    legs_long: [f32; 2],
    /// How far hands hold on to a ladder, 0 to 1.
    grips: [f32; 2],
    /// How far down they are in a crouch, 0 to 1.
    crouched: f32,
    /// Whether they stand on the skis that they wear. They aren't seen otherwise, as in bed, in a boat or on a ladder.
    on_skis: bool,
    /// How far what they ski on goes up in a block along x and z.
    slope: Vec2,
}

impl Pose {
    /// `t` (0 to 1) of the way from the last tick to this one.
    fn of(sim: &Sim, who: &Someone, t: f32) -> Self {
        if let Some(sleep) = who.sleep {
            return Self::in_bed(sleep.head, sleep.way);
        }
        let (player, hands) = (who.player, who.hands);
        let speed = player.moved().with_y(0.0).length() / TICK;
        let stride = ((sim.time + f64::from(t * TICK)) % 1000.0) as f32 * STRIDES;
        let on_skis = who.inventory.wears(Item::Skis) && !player.seated && player.hold.is_none();
        // Nobody pushes off once they're fast.
        let glides = on_skis && speed > GLIDES_ON;
        let goes = if player.seated || glides { 0.0 } else { (speed / WALKS).min(1.3) };
        let swings = stride.sin() * STRIDE * goes * if on_skis { GLIDES } else { 1.0 };
        let holds = |item: Option<Item>| match item {
            Some(item) if item.torch().is_some() => HOLDS_UP,
            Some(_) => HOLDS,
            None => 0.0,
        };
        let strike = Strike::of(hands.stroke(t));
        let strikes = match strike {
            Some(strike) => {
                let raised =
                    strike.much * if strike.way == Way::Chop { mix(CHOPS.0, CHOPS.1, strike.swept) } else { STRIKES };
                [raised, if hands.both_strike() { raised } else { 0.0 }]
            }
            None => [hands.swing(t), hands.off_hand_swing(t)].map(|swing| hand::struck(swing) * STRIKES),
        };
        let (aim, draw) = match who.inventory.held() {
            Some(Item::Bow) => (0.0, (hands.draw(t) * 4.0).min(1.0)),
            _ => (hands.aim(t), 0.0),
        };
        let rest = |side: f32, item| swings * side * if item == None { 0.7 } else { 0.3 } + holds(item);
        let mut arms = [
            mix(mix(rest(-1.0, who.inventory.held()), THROWS, aim), SHOOTS, draw) + strikes[0],
            mix(rest(1.0, who.inventory.off_hand()), SHOOTS, draw * 0.9) + strikes[1],
        ];
        // Slowly at first and at last.
        let at_mouth = hands.at_mouth(t);
        let at_mouth = climbing::smooth(at_mouth);
        let looks = mix(player.pitch, player.pitch.clamp(-EATS_LOOKING, EATS_LOOKING), at_mouth);
        let (up, inward) = to_mouth(looks);
        let (eats, mut inwards) = (usize::from(hands.eats_from_off_hand), [0.0; 2]);
        arms[eats] = mix(arms[eats], up + BITES * hands.chew(t), at_mouth);
        inwards[eats] = inward * at_mouth;
        let mut guards = [0.0; 2];
        if let Some((slot, _)) = who.inventory.shield() {
            let (i, up) = (usize::from(slot == OFF_HAND), climbing::smooth(hands.guard(t)));
            guards[i] = up;
            arms[i] = mix(arms[i], GUARDS, up);
            inwards[i] = mix(inwards[i], GUARDS_INWARDS, up);
        }
        if let Some(strike) = strike.filter(|strike| strike.way == Way::Slash) {
            // Across.
            inwards[0] += mix(-SLASHES, SLASHES, strike.swept) * strike.side * strike.much;
        }
        let mut pos = player.drawn_at(t).raw();
        let (mut legs, mut tilt) = ([swings, -swings], Mat3::IDENTITY);
        if on_skis {
            // On the slope, and not from step to step, but hardly in the snow of a step.
            pos.y += SKI + (-player.risen(t)).max(-IN_SNOW);
        }
        if player.seated {
            // On the seat, with the legs along the bottom.
            legs = [1.45; 2];
            // Carts tilt.
            if let Some(cart) = sim.entities.sleds.iter().find(|sled| sled.rider == Some(who.id)) {
                tilt = Mat3::from_quat(cart.turned(t) * Sled::turn(cart.drawn(t).1).inverse());
            }
            pos -= tilt * Vec3::Y * (HIPS - 0.42);
        }
        let mount = player.rides.and_then(|id| sim.entities.animals.iter().find(|a| a.life.id == id && !a.is_dead()));
        let astride = if mount.is_some() { ASTRIDE } else { 0.0 };
        if mount.is_some() {
            legs = [RIDES; 2];
            // One hand is on the reins, or both.
            let free = [who.inventory.held(), who.inventory.off_hand()].map(|item| item.is_none());
            (0..2).filter(|&i| free[i]).for_each(|i| arms[i] = arms[i].max(REINS));
        }
        // It's the way that legs go, even when looking straight up. Those in a chair, on an animal or on a sled only turn their head.
        let chair = player.chair.and_then(|p| sim.world.at(p)?.chair());
        let went = player.moved().with_y(0.0);
        let driven = sim.entities.sleds.iter().find(|sled| sled.rider == Some(who.id) && !sled.kind.has_wheels());
        let body = match (chair, mount) {
            (Some(back), _) => heading::yaw(-back.as_vec3()),
            (_, Some(animal)) => animal.yaw,
            _ if let Some(sled) = driven => sled.drawn(t).1,
            _ if on_skis && speed > POINTS => heading::yaw(went),
            _ => player.facing(t),
        };
        let slope = if on_skis { sim.world.slope(player.pos).up } else { Vec2::ZERO };
        let glances = glance(body, player.facing(t)) * (1.0 - at_mouth);
        let turn = tilt * Mat3::from_rotation_y(PI - body);
        let mut pose = Self {
            pos,
            turn,
            looks,
            glances,
            arms,
            inwards,
            legs,
            astride,
            crouched: player.crouched,
            on_skis,
            slope,
            ..Self::STANDS
        };
        if let Some(hold) = &player.hold {
            let mut busy = [aim.max(draw).max(strikes[0] / STRIKES), draw.max(strikes[1] / STRIKES)];
            busy[eats] = busy[eats].max(at_mouth);
            (0..2).for_each(|i| busy[i] = busy[i].max(guards[i]));
            let yet = player.moved() * (1.0 - t);
            pose.climb(hold, player.facing(t), yet, busy);
        }
        pose
    }

    /// Be on a ladder instead, as far as they hold on to it. They look this way, are `yet` to get that far
    /// in the tick, and hands may be `busy`, 0 to 1.
    fn climb(&mut self, hold: &Hold, yaw: f32, yet: Vec3, busy: [f32; 2]) {
        let (firm, feet) = (climbing::smooth(hold.firm), self.pos.y);
        let at = self.pos;
        let middle = climbing::ahead(hold, at) - hold.on.as_vec3() * CLIMBS_OUT;
        self.pos = self.pos.lerp(middle.with_y(feet), firm);
        let turns = angle(climbing::yaw(hold) - yaw) * firm;
        self.turn = Mat3::from_rotation_y(PI - yaw - turns);
        // What's eaten is right in front.
        self.glances = (-turns).clamp(-GLANCES, GLANCES) * (1.0 - busy[0].max(busy[1]));
        self.crouched *= 1.0 - firm;
        for (i, side) in [(0, -1.0), (1, 1.0)] {
            let (up, off) = climbing::hand(hold, at, yet, HANDS_UP, i == 1);
            let hand = Vec3::new(side * climbing::HANDS_APART, up, CLIMBS_OUT - climbing::HAND_OUT - off);
            let way = hand - Vec3::new(side * HANDS.0, SHOULDERS, 0.0);
            let (raised, inward) = reaches(way * Vec3::new(side, 1.0, 1.0));
            let grips = firm * (1.0 - busy[i]);
            self.arms[i] = mix(self.arms[i], raised, grips);
            self.inwards[i] = mix(self.inwards[i], inward, grips);
            self.arms_long[i] = mix(1.0, way.length() / (SHOULDERS - HANDS.1), grips);
            self.grips[i] = grips;

            let (under, off) = climbing::goes(climbing::climbed(hold, at, yet), i == 1);
            let way = Vec3::new(0.0, FEET_UP - under - HIPS, FEET_OUT - off);
            self.legs[i] = mix(self.legs[i], reaches(way).0, firm);
            self.legs_long[i] = mix(1.0, way.length() / HIPS, firm);
        }
    }

    /// Standing still, with nothing in hand.
    const STANDS: Self = Self {
        pos: Vec3::ZERO,
        turn: Mat3::IDENTITY,
        looks: 0.0,
        glances: 0.0,
        arms: [0.0; 2],
        inwards: [0.0; 2],
        legs: [0.0; 2],
        astride: 0.0,
        arms_long: [1.0; 2],
        legs_long: [1.0; 2],
        grips: [0.0; 2],
        crouched: 0.0,
        on_skis: false,
        slope: Vec2::ZERO,
    };

    /// On their back in the bed with this head, which is that way from its foot, with their own on the pillow.
    fn in_bed(head: IVec3, way: IVec3) -> Self {
        let way = way.as_vec3();
        let head = head.as_vec3() + Vec3::new(0.5, LIES, 0.5);
        let turn = Mat3::from_cols(way.cross(Vec3::Y), way, Vec3::Y);
        Self { pos: head - way * FACE, turn, ..Self::STANDS }
    }

    /// Where a point of a limb is in the world.
    fn place(&self, limb: Limb, p: Vec3) -> Vec3 {
        // Feet that are back or forth are a bit higher, but skis stay on the snow.
        let on_ski = |leg| {
            let at = self.place(leg, Vec3::ZERO).with_y(self.pos.y) + self.turn * p;
            let off = at - self.pos;
            at + Vec3::Y * self.slope.dot(Vec2::new(off.x, off.z))
        };
        let (joint, turned) = match limb {
            Limb::Body => (Vec3::Y * HIPS, raised(-LEANS * self.crouched)),
            Limb::Head => (Vec3::Y * NECK, Mat3::from_rotation_y(-self.glances) * head_turned(self.looks)),
            Limb::RightArm => (Vec3::new(-HANDS.0, SHOULDERS, 0.0), self.arm(false)),
            Limb::LeftArm => (Vec3::new(HANDS.0, SHOULDERS, 0.0), self.arm(true)),
            Limb::RightLeg => (Vec3::Y * HIPS, self.leg(false)),
            Limb::LeftLeg => (Vec3::Y * HIPS, self.leg(true)),
            Limb::RightSki => return on_ski(Limb::RightLeg),
            Limb::LeftSki => return on_ski(Limb::LeftLeg),
        };
        let crouches = 1.0 - SQUATS / HIPS * self.crouched;
        let long = match limb {
            Limb::Body | Limb::Head | Limb::RightSki | Limb::LeftSki => 1.0,
            Limb::RightArm => self.arms_long[0],
            Limb::LeftArm => self.arms_long[1],
            Limb::RightLeg => self.legs_long[0] * crouches,
            Limb::LeftLeg => self.legs_long[1] * crouches,
        };
        let hips = Vec3::new(0.0, HIPS - SQUATS * self.crouched, -BACK * self.crouched);
        let at = hips + Mat3::from_rotation_x(LEANS * self.crouched) * (joint - Vec3::Y * HIPS);
        let from_joint = (p - joint) * Vec3::new(1.0, long, 1.0);
        self.pos + self.turn * (at + turned * from_joint)
    }

    /// How an arm is turned.
    fn arm(&self, is_left: bool) -> Mat3 {
        let (i, side) = if is_left { (1, 1.0) } else { (0, -1.0) };
        Mat3::from_rotation_y(-side * self.inwards[i]) * raised(self.arms[i])
    }

    /// How a leg is.
    fn leg(&self, is_left: bool) -> Mat3 {
        let (i, side) = if is_left { (1, 1.0) } else { (0, -1.0) };
        Mat3::from_rotation_z(side * self.astride) * raised(self.legs[i])
    }

    /// Where a hand is, and how what's in it is turned: up is y, and forward is -z.
    fn hand(&self, is_left: bool) -> (Vec3, Mat3) {
        let (limb, side) = if is_left { (Limb::LeftArm, 1.0) } else { (Limb::RightArm, -1.0) };
        // Straight across the arm.
        let across = Mat3::from_cols(Vec3::NEG_X, Vec3::Z, Vec3::Y);
        let i = usize::from(is_left);
        let held = raised(mix(self.arms[i], GRIPS, self.grips[i]) - self.arms[i]);
        (self.place(limb, Vec3::new(side * HANDS.0, HANDS.1, 0.0)), self.turn * self.arm(is_left) * held * across)
    }

    /// Where the tip of a torch in a hand is.
    fn torch_tip(&self, kind: TorchKind, is_left: bool) -> Vec3 {
        let (hand, turn) = self.hand(is_left);
        hand + turn * Vec3::Y * held::torch_tip(kind)
    }
}

/// How far to the right of their body someone's head is turned who looks that way, in radians, as far as it goes.
fn glance(body: f32, looks: f32) -> f32 {
    angle(looks - body).clamp(-GLANCES, GLANCES)
}

/// How a limb is turned that's raised forward this far, in radians.
fn raised(up: f32) -> Mat3 {
    Mat3::from_rotation_x(-up)
}

/// How the head of someone is turned who looks up this far, in radians.
fn head_turned(looks: f32) -> Mat3 {
    raised(looks * 0.8)
}

/// How far an arm is raised and turned towards the middle, in radians, to hold food at the mouth of someone who looks up
/// this far.
fn to_mouth(looks: f32) -> (f32, f32) {
    let neck = Vec3::Y * NECK;
    let hand = neck + head_turned(looks) * (EATEN - neck) - Vec3::Y * UNDER;
    // As for the left arm. The right one is its mirror image.
    reaches(hand - Vec3::new(HANDS.0, SHOULDERS, 0.0))
}

/// How far a left limb is raised and turned towards the middle, in radians, to point that way.
fn reaches(way: Vec3) -> (f32, f32) {
    let way = way.normalize();
    ((-way.y).acos(), (-way.x).atan2(way.z))
}

fn mix(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

/// Those who are there to be seen, however far away.
pub fn seen(sim: &Sim) -> impl Iterator<Item = Someone<'_>> {
    sim.others().filter(|p| !p.is_dead && !p.player.is_spectating())
}

/// The same with the player, if they're seen from outside: `shows_player` is as of `Viewpoint`.
fn seen_with(sim: &Sim, shows_player: bool) -> impl Iterator<Item = Someone<'_>> {
    seen(sim).chain(shows_player.then(|| sim.me()))
}

/// All of them, and the player if they're in bed or seen from outside, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, view: &Viewpoint, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for who in seen_with(sim, view.shows_player).filter(|p| p.player.pos.distance(view.eye) < SEEN) {
        paint_one(&mut out, sim, lights, &who, false, t);
    }
    if let Some(me) = sim.someone(sim.entities.me.id).filter(|me| me.sleep.is_some() && !me.is_dead) {
        paint_one(&mut out, sim, lights, &me, true, t);
    }
    out
}

/// The names of those the eye can see, and where they go: over their heads, from the eye.
pub fn names(sim: &Sim, eye: Point, t: f32) -> Vec<(Vec3, String)> {
    let named = seen(sim).filter(|who| !who.character.name.is_empty() && who.player.pos.distance(eye) < NAMED);
    let placed = named.filter_map(|who| {
        let pose = Pose::of(sim, &who, t);
        let [face, over] = [FACE, NAME].map(|up| Point::from(pose.place(Limb::Head, Vec3::Y * up)));
        sim.is_clear(eye, face).then(|| (over - eye, who.character.name.clone()))
    });
    placed.collect()
}

/// `is_me` is whether it's the player, who's looking out of their own head.
fn paint_one(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, who: &Someone, is_me: bool, t: f32) {
    let pose = Pose::of(sim, who, t);
    let middle = pose.pos + pose.turn * Vec3::Y * HIPS;
    let lit = Lit::someone(sim, lights, middle);
    let start = out.len();
    if is_me {
        figure::paint_body(out, who.character, who.inventory, lit, |limb, p| pose.place(limb, p));
    } else {
        figure::paint(out, who.character, who.inventory, lit, |limb, p| pose.place(limb, p));
    }
    if pose.on_skis {
        figure::paint_skis(out, who.inventory, lit, |limb, p| pose.place(limb, p));
    }
    // They're closed in sleep.
    if who.sleep.is_none() {
        // Just in front of the face, or they'd flicker.
        figure::paint_eyes(out, lit, |p| pose.place(Limb::Head, p + Vec3::Z * 0.005));
    }
    let skin = textures::skin(who.character.skin);
    for vertex in &mut out[start..] {
        let is_bare = vertex.layer() == skin;
        vertex.set_heat(if is_bare { thermal::BODY } else { thermal::MITTEN });
    }
    if who.sleep.is_none() {
        paint_held(out, who, &pose, false, lit, t);
        paint_held(out, who, &pose, true, lit, t);
    }
}

/// What's in a hand.
fn paint_held(out: &mut Vec<Vertex>, who: &Someone, pose: &Pose, is_left: bool, lit: Lit, t: f32) {
    let held = if is_left { who.inventory.off_hand() } else { who.inventory.held() };
    let Some(item) = held else { return };
    let (hand, turn) = pose.hand(is_left);
    let held = Held::of(item);
    let drawn = if is_left { 0.0 } else { who.hands.draw(t) };
    let on_its_side = Mat3::from_rotation_y(FRAC_PI_2);
    let pose = match held {
        Held::Torch(..) | Held::Rod => held::Pose::turned(turn),
        Held::Spear(_) => {
            // It goes straight ahead as it's thrown, or stabs.
            let (aim, swing) = if is_left { (0.0, 0.0) } else { (who.hands.aim(t), who.hands.swing(t)) };
            let strike = Strike::of(who.hands.stroke(t)).filter(|_| !is_left);
            let ahead = aim.max(strike.map_or(hand::struck(swing), |strike| strike.much));
            let way = (turn * Vec3::Y).lerp(pose.turn * Vec3::Z, ahead);
            held::Pose::turned(Mat3::from_quat(Quat::from_rotation_arc(Vec3::Y, way.normalize_or(Vec3::Y))))
        }
        Held::Shield(_) => {
            // To the side at rest, and ahead as it's held up.
            let is_it = who.inventory.shield().is_some_and(|(slot, _)| (slot == OFF_HAND) == is_left);
            let up = if is_it { climbing::smooth(who.hands.guard(t)) } else { 0.0 };
            let side = if is_left { FRAC_PI_2 } else { -FRAC_PI_2 };
            held::Pose::turned(pose.turn * Mat3::from_rotation_y(PI + side * (1.0 - up)))
        }
        Held::Bow => held::Pose::turned(pose.turn * Mat3::from_rotation_y(PI)),
        Held::Thick(model) => {
            let scale = 0.3 / model.longest;
            let at = turn * Vec3::new(0.0, 0.07 + model.size.y * scale / 2.0, -0.05);
            held::Pose { turn, at, scale }
        }
        Held::Long(_) => {
            // With the blade to the front.
            let turned = turn * on_its_side.transpose() * Mat3::from_rotation_z(FRAC_PI_4);
            held::Pose { turn: turned, at: turn * Vec3::Y * 0.3, scale: 0.65 }
        }
        Held::Flat(_) => held::Pose { turn: turn * on_its_side, at: turn * Vec3::Y * 0.18, scale: 0.35 },
    };
    held.paint(out, lit, drawn, hand, &pose);
}

/// The tips of the burning torches and candles in their hands, and how high the flames are.
pub fn torch_tips(sim: &Sim, shows_player: bool, t: f32) -> impl Iterator<Item = (Point, TorchKind, f32)> {
    seen_with(sim, shows_player).filter(|p| p.sleep.is_none()).flat_map(move |who| {
        let pose = Pose::of(sim, &who, t);
        let hands = [(false, who.inventory.held()), (true, who.inventory.off_hand())];
        let burning = hands.into_iter().filter_map(|(is_left, item)| match item?.torch()? {
            (kind, true) => Some((pose.torch_tip(kind, is_left).into(), kind, who.inventory.flame(kind))),
            _ => None,
        });
        burning.collect::<Vec<_>>()
    })
}

/// Where the pale lanterns are that they hold, or have on their heads, and how bright.
fn lanterns(sim: &Sim, t: f32) -> impl Iterator<Item = (Point, f32)> {
    seen(sim).filter(|p| p.sleep.is_none()).filter_map(move |who| {
        let bright = who.inventory.pale_light();
        let is_lantern = |item: Option<Item>| item == Some(Item::Block(Block::PaleLantern));
        let hands = [who.inventory.held(), who.inventory.off_hand()].map(is_lantern);
        (bright > 0.0).then(|| {
            let pose = Pose::of(sim, &who, t);
            let at = match hands {
                [false, false] => pose.place(Limb::Head, LAMP),
                [is_right, _] => pose.hand(!is_right).0,
            };
            (at.into(), bright)
        })
    })
}

/// Where the nearest torches and pale lanterns in hands are, from the eye, and how bright, which is negative for pale light.
/// The player's own are first, if they're `playing`, and always at their own eyes, so that they light as much however they're
/// seen.
pub fn torches(sim: &Sim, eye: Point, playing: bool, t: f32) -> [Vec4; TORCHES] {
    let own =
        [sim.held_flame(), -sim.entities.me.inventory.pale_light()].map(|bright| (sim.eye(t) - eye).extend(bright));
    let flames = torch_tips(sim, false, t).map(|(tip, kind, high)| (tip - eye).extend(high * kind.brightness()));
    let mut others: Vec<_> = flames.chain(lanterns(sim, t).map(|(at, bright)| (at - eye).extend(-bright))).collect();
    others.sort_by(|a, b| a.truncate().length().total_cmp(&b.truncate().length()));
    let mut torches = [Vec4::ZERO; TORCHES];
    let own = own.into_iter().filter(|light| playing && light.w != 0.0);
    for (torch, light) in torches.iter_mut().zip(own.chain(others)) {
        *torch = light;
    }
    torches
}

/// Their fishing lines.
pub fn lines(sim: &Sim, lights: &Lights, shows_player: bool, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for who in seen_with(sim, shows_player) {
        if let Some(line) = who.line {
            let (hand, turn) = Pose::of(sim, &who, t).hand(false);
            out.extend(fishing::paint_line(sim, lights, line, hand + turn * Vec3::Y * fishing::TIP, t));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::light::Level;
    use taiga_sim::FLAT_SIDES;
    use taiga_sim::{CLOTHES, Character, FUR_CLOTHES, Inventory, Item, Metal, sleep_eye};

    #[test]
    fn a_head_turns_the_short_way_and_only_so_far() {
        assert!((glance(0.1, 2.0 * PI - 0.1) + 0.2).abs() < 1e-5);
        assert_eq!([glance(0.0, 3.0), glance(0.0, -3.0)], [GLANCES, -GLANCES]);
    }

    #[test]
    fn ones_own_body_in_bed_is_below_the_eye_and_toward_the_foot() {
        let head = IVec3::new(3, 70, -5);
        let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
        for way in FLAT_SIDES {
            for set in [None, Some(CLOTHES), Some(FUR_CLOTHES)] {
                let mut inventory = Inventory::default();
                for item in set.into_iter().flatten().chain([Item::Armor(Metal::Copper)]) {
                    inventory.add(item, 1);
                    inventory.send_across(0);
                }
                let (pose, mut out) = (Pose::in_bed(head, way), Vec::new());
                figure::paint_body(&mut out, &Character::default(), &inventory, lit, |limb, p| pose.place(limb, p));
                assert!(!out.is_empty());
                for vertex in out {
                    let from_eye = Vec3::from(vertex.pos) - sleep_eye(head);
                    assert!(from_eye.y < 0.0 && from_eye.dot(way.as_vec3()) < -0.1, "{way} {set:?}: {from_eye}");
                }
            }
        }
    }

    #[test]
    fn hands_and_feet_are_on_the_ladder() {
        for on in FLAT_SIDES {
            let wall = Vec3::new(3.5, 9.0, 7.5) + on.as_vec3() * 0.5;
            let hold = Hold { top: wall.into(), on, firm: 1.0, picks: false, climbed: 0.0 };
            for feet in (0..160).map(|i| 5.0 + i as f32 / 40.0) {
                let mut pose = Pose { pos: Vec3::new(3.3, feet, 7.6), ..Pose::STANDS };
                pose.climb(&hold, 2.0, Vec3::ZERO, [0.0; 2]);
                for is_left in [false, true] {
                    let from_wall = |p: Vec3| (wall - p).dot(on.as_vec3());
                    let hand = pose.hand(is_left).0;
                    assert!((0.05..0.3).contains(&from_wall(hand)) && hand.y < wall.y, "{hand} on {on}");
                    let (limb, side) = if is_left { (Limb::LeftLeg, 0.13) } else { (Limb::RightLeg, -0.13) };
                    let toes = from_wall(pose.place(limb, Vec3::new(side, 0.05, 0.2)));
                    assert!((0.0..0.35).contains(&toes), "{toes} on {on} at {feet}");
                }
            }
        }
    }

    #[test]
    fn food_is_at_the_mouth_of_someone_who_eats() {
        for looks in [-EATS_LOOKING, 0.0, EATS_LOOKING] {
            for (crouched, is_left) in [(0.0, false), (0.0, true), (1.0, false), (1.0, true)] {
                let (up, inward) = to_mouth(looks);
                let (arms, inwards) = ([up; 2], [inward; 2]);
                let (pos, turn) = (Vec3::new(3.0, 5.0, 7.0), Mat3::from_rotation_y(1.0));
                let pose = Pose { pos, turn, looks, arms, inwards, crouched, ..Pose::STANDS };
                let (hand, turn) = pose.hand(is_left);
                let food = hand + turn * Vec3::Y * UNDER;
                let off = food.distance(pose.place(Limb::Head, EATEN));
                assert!(off < 0.1, "{off} off, looking up {looks}, crouched {crouched}");
            }
        }
    }
}
