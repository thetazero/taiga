//! Squirrels: they live on the ground and in trees. From whoever they notice, they run to the nearest tree and up the far
//! side of its trunk, stay on that side as someone walks around it, and scold them from there until they're gone. They do the
//! same with wolves, bears and birds of prey, so one that's heard tells of those too.
//!
//! They live on the cones that hang on trees: see `cones`. A hungry one climbs a tree that has some, and eats one up there. In
//! autumn they also bring cones down to hoards on the ground, and in winter they eat from those. Players and bears take cones
//! from both, which the squirrels then lack.

use crate::animals::{Animal, Doing, GoesOn, Kind};
use crate::body::cells_between;
use crate::climate::Season;
use crate::ecology::PECKISH;
use crate::generate::Tree;
use crate::heading;
use crate::noise::Random;
use crate::paths::{self, Aim, Through, beside};
use crate::places::{PlaceSet, same};
use crate::senses::Creature;
use crate::{Block, FLAT_SIDES, Point, Setting, Sound, TICK, Turn, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// Blocks per second, up a trunk and around it: about as fast as someone who runs gets around it.
const CLIMBS: f32 = 4.5;
/// And when nothing scares it.
const CLIMBS_CALMLY: f32 = 2.0;
/// How far up it goes, in blocks over the lowest log, and how long a trunk has to be for that.
const UP: (f32, f32) = (3.5, 6.5);
const LEAST_TRUNK: usize = 4;
/// How far off it looks for trees and hoards, in blocks.
const FINDS: i32 = 10;
/// How far from its mother a young one goes on to food that it set off to, in blocks.
const STRAYS: f32 = 15.0;
/// How near to the middle of a trunk it gets hold of it, in blocks.
const GRABS: f32 = 1.3;
/// How long it stays afraid after it noticed someone, in seconds, and between its scolding.
const AFRAID: f32 = 6.0;
const SCOLDS: (f32, f32) = (2.5, 6.0);
/// From its tree, it sees whoever is this near, in blocks, also if they're quiet, until it's used to them, in seconds.
const SEES: f32 = 9.0;
const USED_TO: f32 = 40.0;
/// How far around the trunk it peeks at whom it scolds, in radians from the far side.
const PEEKS: f32 = 1.3;
/// How many seconds it stays up when nothing scares it, and is on the ground before it goes up again.
const STAYS: (f32, f32) = (4.0, 12.0);
const STROLLS: (f32, f32) = (20.0, 70.0);
/// How fat it has to be to hoard, rather than eat what it finds.
const HOARDS_AT: f32 = 0.6;
/// How near it has to be to put down a cone or eat one, in blocks, and how far out on the branches it gets one from its trunk.
const REACH: f32 = 1.0;
const BRANCH: f32 = 4.5;
/// Blocks per second, on the ground.
const WALKS: f32 = 2.2;

/// The trunk that a squirrel is on, and where it goes on it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Climb {
    /// Its lowest log.
    foot: IVec3,
    /// How many logs there are.
    logs: i32,
    /// On which side it is, as a yaw from the middle.
    side: f32,
    /// How high over the lowest log it wants to get.
    up: f32,
    /// How many seconds it stays there.
    stays: f32,
    /// How many seconds it goes on peeking.
    peeks: f32,
    /// For how many more seconds it minds whoever it sees from there.
    minds: f32,
}

/// The point on the bark of a trunk that's this way from its middle, from there. `half` is half as wide as the trunk.
pub(crate) fn on_bark(way: Vec3, half: f32) -> Vec3 {
    way / way.x.abs().max(way.z.abs()) * half
}

/// Where its middle is on a trunk, from the middle of that, and which way is away from it there. `half` is half as wide as
/// the trunk, and `off` is how far off its bark it is. It goes around the corners in a curve.
fn around_trunk(side: f32, half: f32, off: f32) -> (Vec3, Vec3) {
    let way = heading::ahead(side);
    let bark = on_bark(way, half);
    let away = Vec3::new(way.x.powi(5), 0.0, way.z.powi(5)).normalize();
    (bark + away * off, away)
}

/// How it turns from one side to another in a tick, the short way around, by at most so much.
fn turn(from: f32, to: f32, most: f32) -> f32 {
    from + heading::angle(to - from).clamp(-most, most)
}

/// Which side of a trunk is the far one from someone, as a yaw. None if they're right over or under it.
fn far_side(trunk: Point, from: Point) -> Option<f32> {
    let way = (trunk - from).with_y(0.0);
    (way.length() > 0.1).then(|| heading::yaw(way))
}

/// How much worse a tree is to run to that's this far, if who it runs from is that far from it: it doesn't run past them.
fn dread(far: f32, theirs: f32) -> f32 {
    far + (far - theirs).max(0.0) * 4.0
}

/// How many cones are in a hoard once it brought another. None if there's no room for it.
fn with_another(block: Block) -> Option<Block> {
    match block {
        Block::Air => Some(Block::of_cones(1)),
        _ => block.cones().filter(|n| usize::from(*n) < Block::CONES.len()).map(|n| Block::of_cones(n + 1)),
    }
}

/// Whether one brings cones now, or eats what it hoarded.
fn hoards(season: Season, food: f32) -> bool {
    season == Season::Autumn && food >= HOARDS_AT
}

fn eats_hoard(season: Season, food: f32) -> bool {
    season == Season::Winter && food < PECKISH
}

/// Whether it wants a cone off a tree to eat.
fn is_hungry(food: f32) -> bool {
    food < PECKISH
}

impl Climb {
    fn on(world: &World, tree: &Tree, from: Point, random: &mut Random) -> Self {
        let foot = tree.foot();
        let logs = tree.trunk().take_while(|p| world.at(*p).is_some_and(Block::is_log)).count() as i32;
        let side = far_side(from, paths::center(foot)).unwrap_or(0.0);
        let up = random.between(UP.0, UP.1).min(logs as f32 - 1.0);
        Self { foot, logs, side, up, stays: random.between(STAYS.0, STAYS.1), peeks: 0.0, minds: USED_TO }
    }

    /// The middle of the trunk, at some height over its lowest log.
    fn middle(&self, up: f32) -> Point {
        Point::from(self.foot.as_vec3() + Vec3::new(0.5, up, 0.5))
    }
}

impl World {
    /// Half as wide as the trunk is in a cell, if there's one.
    fn trunk_half(&self, p: IVec3) -> Option<f32> {
        self.at(p).filter(|b| b.is_log()).map(|b| 0.5 - b.inset().x)
    }

    /// The trees near a place that a squirrel climbs. It can't get around the trunks of giants.
    fn climbable(&self, at: Point, reach: i32) -> Vec<Tree> {
        let p = at.floor().as_ivec3();
        let mut all = self.trees_around(p.x, p.z, reach);
        all.retain(|t| !t.species.is_giant() && t.trunk().count() >= LEAST_TRUNK && (t.foot().y - p.y).abs() <= 6);
        all
    }

    /// Whether something stops one on a trunk from being at a place. A thin trunk doesn't, whose cell it's in itself.
    fn is_in_its_way(&self, climb: &Climb, at: Point) -> bool {
        let p = at.floor().as_ivec3();
        let is_its_trunk = same((p.x, p.z), (climb.foot.x, climb.foot.z)) && self.trunk_half(p).is_some();
        self.stops_birds(p) && !is_its_trunk
    }

    /// The nearest side of a trunk where there's ground at its foot, and no drop, water or leaves: it only climbs through those.
    fn way_down(&self, climb: &Climb) -> Option<f32> {
        let is_free = |p: IVec3| !self.stops_birds(p) && self.at(p).is_some_and(|b| !b.is_leaves());
        let stands = |p: IVec3| is_free(p) && self.stops_birds(p - IVec3::Y);
        let has_ground = |side: &IVec3| (-1..=1).any(|y| stands(climb.foot + *side + IVec3::Y * y));
        let sides = FLAT_SIDES.into_iter().filter(has_ground).map(|side| heading::yaw(side.as_vec3()));
        let far = |side: &f32| heading::angle(side - climb.side).abs();
        sides.min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// On which side of a trunk, and how high, a squirrel gets at the cones of a tree, if it can: the lowest place, with
    /// nothing in the way below.
    fn way_to_cones(&self, tree: &Tree) -> Option<(f32, f32)> {
        let (foot, logs) = (tree.foot(), tree.trunk().count() as i32);
        let cones = self.cones_on(tree);
        let gets_at = |p: IVec3| cones.iter().any(|c| (paths::center(*c) - paths::center(p)).length() < BRANCH - 0.5);
        let lowest = |side: IVec3| {
            let up = |y: &i32| foot + side + IVec3::Y * *y;
            let is_free = |y: &i32| !self.stops_birds(up(y));
            // The ground may be higher on that side.
            let open = (0..logs).skip_while(|y| *y < 2 && !is_free(y)).take_while(is_free);
            open.map(|y| (y, up(&y))).find(|(_, p)| gets_at(*p)).map(|(y, _)| (y, heading::yaw(side.as_vec3())))
        };
        let (y, side) = FLAT_SIDES.into_iter().filter_map(lowest).min_by_key(|(y, _)| *y)?;
        Some((side, (y as f32 + 0.5).min(logs as f32 - 1.0)))
    }

    /// The hoards near a place that are like this.
    fn hoards_near(&self, at: Point, is: impl Fn(Block) -> bool) -> PlaceSet<IVec3> {
        let p = at.floor().as_ivec3();
        let cells = cells_between(p - IVec3::new(FINDS, 4, FINDS), p + IVec3::new(FINDS, 4, FINDS));
        cells.filter(|&p| self.at(p).is_some_and(|b| b.cones().is_some() && is(b))).collect()
    }

    /// Where a squirrel would start a hoard at the foot of a tree, if it can: on solid ground, where nothing is, not even snow.
    fn new_hoard(&self, tree: &Tree) -> Option<IVec3> {
        let is_free = |p: &IVec3| {
            self.at(*p) == Some(Block::Air)
                && self.snow_at(*p).is_none()
                && self.at(*p - IVec3::Y).is_some_and(|b| b.earth().is_some())
        };
        FLAT_SIDES.into_iter().flat_map(|side| [0, -1, 1].map(|y| tree.foot() + side + IVec3::Y * y)).find(is_free)
    }
}

impl Animal {
    /// Whether it's on a trunk, as others see it.
    pub fn is_on_trunk(&self) -> bool {
        self.kind == Kind::Squirrel && self.crawl.up.y < 0.9
    }

    fn jump_off(&mut self) {
        self.climb = None;
        self.crawl.up = Vec3::Y;
        // So it's known to fall on purpose, see `tick_squirrel`.
        self.velocity = Vec3::NEG_Y;
    }

    /// Get on along the trunk for a tick, to a side and a height. Returns whether it's there. It lets go if the trunk is gone.
    fn climb_to(&mut self, world: &World, climb: &mut Climb, side: f32, up: f32, speed: f32) -> bool {
        self.hold_still();
        self.since_hit += TICK;
        (self.airborne, self.on_ground, self.route) = (0.0, false, None);
        let now = self.middle();
        let height = now.y - climb.foot.y as f32;
        let log = climb.foot.with_y(now.y.floor() as i32);
        let step = speed * TICK;
        // It gets hold a bit below the lowest log too, where the ground is lower.
        let Some(half) = world.trunk_half(log.with_y(log.y.max(climb.foot.y))) else {
            self.jump_off();
            return true;
        };
        let off = self.size().1 / 2.0;
        let turned = turn(climb.side, side, step / (half + off));
        let next_up = height + (up - height).clamp(-step, step);
        let trunk = climb.middle(0.0);
        let place = |side: f32, up: f32| {
            let (at, away) = around_trunk(side, half, off);
            (trunk + Vec3::Y * up + at, away)
        };
        // Around a branch or a wall it doesn't get.
        let is_free = |side: f32, up: f32| !world.is_in_its_way(climb, place(side, up).0);
        let side_now = if is_free(turned, height) { turned } else { climb.side };
        let up_now = if is_free(side_now, next_up) { next_up } else { height };
        let there = (turned - side).sin().abs() < 0.05 && (up_now - up).abs() < 0.05;
        let is_stuck = up_now == height && side_now == climb.side;
        climb.side = side_now;
        let (to, away) = place(side_now, up_now);
        let by = (to - now).clamp_length_max(2.0 * step);
        self.pos += by;
        self.walked += by.length();
        self.velocity = by / TICK;
        self.crawl.up = self.crawl.up.lerp(away, (15.0 * TICK).min(1.0)).normalize_or(away);
        if by.length() > 0.2 * step {
            self.face(by);
        }
        there || is_stuck
    }

    /// Climb on for a tick without deciding where to.
    pub(crate) fn climb_on(&mut self, world: &World, side: f32, up: f32, speed: f32) {
        let Some(mut climb) = self.climb.take() else { return };
        self.climb_to(world, &mut climb, side, up, speed);
        // Or it fell.
        self.climb = Some(climb).filter(|_| self.crawl.up != Vec3::Y);
    }
}

/// A hoard that a squirrel goes to.
enum Hoard {
    /// It's there.
    At(IVec3),
    /// How it moves.
    OnTheWay(Vec3),
}

impl Animal {
    /// Whether it can begin something for which it has to be on the ground, or was at it already. The young only do to eat,
    /// and go to their mother first. Once they're on their way, they don't turn back halfway.
    fn may_set_off(&self, doing: Doing) -> bool {
        let is_at_it = self.doing == Some(doing);
        let may_leave = self.is_near_mother() || is_at_it && self.is_within_of_mother(STRAYS);
        let eats = doing != Doing::BringsCone && is_hungry(self.food) && may_leave;
        (!self.is_young() || eats) && (self.on_ground || is_at_it)
    }
}

impl Setting {
    /// The best tree to climb from where it is: the nearest, but not past whom it runs from.
    fn tree_for(&self, squirrel: &Animal) -> Option<Tree> {
        let (at, from) = (squirrel.pos, squirrel.flees_from);
        let score = |t: &Tree| {
            let to = paths::center(t.foot());
            let far = to.distance(at);
            if squirrel.fear > 0.0 { dread(far, to.distance(from)) } else { far }
        };
        let trees = self.world.climbable(at, FINDS).into_iter();
        trees.min_by(|a, b| score(a).total_cmp(&score(b)))
    }

    /// The trees near a squirrel with cones that it gets at once it's on them. It may not get to the foot of each.
    fn trees_with_cones(&self, squirrel: &Animal) -> Vec<Tree> {
        let mut trees = self.world.climbable(squirrel.pos, FINDS);
        trees.retain(|t| self.world.way_to_cones(t).is_some());
        trees
    }
}

impl Turn<'_> {
    /// What a squirrel does in a tick.
    pub(crate) fn tick_squirrel(&mut self, squirrel: &mut Animal, threats: &[Creature]) {
        if let Some(threat) = squirrel.hears_any(threats) {
            squirrel.fear = squirrel.fear.max(AFRAID);
            squirrel.flees_from = threat.pos;
            squirrel.asleep = false;
        }
        if let Some(climb) = squirrel.climb.take() {
            return self.tick_on_trunk(squirrel, climb, threats);
        }
        // One that was born on a trunk has it from its mother.
        squirrel.crawl.up = Vec3::Y;
        squirrel.until_errand -= squirrel.since_it_decided();
        // It may have been loaded in a tree. But one that just let go is falling already.
        let holds_on = squirrel.fear > 0.0 || squirrel.velocity.y == 0.0;
        let below = (squirrel.pos + Vec3::NEG_Y).floor().as_ivec3();
        if !squirrel.on_ground
            && holds_on
            && !self.world.stops_birds(below)
            && let Some(tree) = self.world.climbable(squirrel.pos, 1).first()
            && self.grab(squirrel, tree)
        {
            return;
        }
        self.tick_prey(squirrel, threats);
    }

    /// Go to a tree, and onto its trunk, if it's afraid or tired, as it sleeps there too, and now and then without a reason:
    /// how it moves. If it's hungry and gets to no cones on trees, it eats what it hoarded, in any season.
    pub(crate) fn run_up_tree(&mut self, squirrel: &mut Animal) -> Option<Vec3> {
        let (tired, afraid) = (squirrel.is_tired(self.hour()), squirrel.fear > 0.0);
        if !squirrel.may_set_off(Doing::RunsUpTree) || !(afraid || tired || squirrel.until_errand <= 0.0) {
            return None;
        }
        // Those that hoard, or are hungry, look for a tree with cones.
        let wants_cones = !afraid && !tired && self.wants_cones(squirrel);
        // It holds on to whichever it passes.
        let beside_it = self.world.climbable(squirrel.pos, 1);
        if let Some(tree) = beside_it.iter().find(|t| !wants_cones || self.world.way_to_cones(t).is_some())
            && self.grab(squirrel, tree)
        {
            return Some(Vec3::ZERO);
        }
        let to = match squirrel.looks_again(Aim::Tree, self.ticks) {
            true if wants_cones => self.trees_with_cones(squirrel),
            true => self.tree_for(squirrel).into_iter().collect(),
            false => Vec::new(),
        };
        let goals = || to.iter().flat_map(|t| beside(t.foot())).collect();
        match self.finds_way(squirrel, Aim::Tree, (Through::Nothing, false), goals) {
            Some(true) => {}
            Some(false) if wants_cones && is_hungry(squirrel.food) => {
                return self.eat_cone_there(squirrel).or_else(|| self.hunts_in_vain(squirrel));
            }
            _ => return None,
        }
        Some(squirrel.walk(&self.world, if afraid { squirrel.speed() } else { WALKS }))
    }
}

impl Setting {
    /// Whether one that's calm and awake wants cones off a tree: to eat them, or to hoard them.
    fn wants_cones(&self, squirrel: &Animal) -> bool {
        is_hungry(squirrel.food) || hoards(self.season(), squirrel.food)
    }

    /// Get hold of a trunk, if it's near enough. Returns whether it did.
    fn grab(&mut self, squirrel: &mut Animal, tree: &Tree) -> bool {
        let climb = Climb::on(&self.world, tree, squirrel.pos, &mut self.animals.random);
        let height = squirrel.middle().y - climb.foot.y as f32;
        let far = (squirrel.pos - climb.middle(0.0)).with_y(0.0).length();
        let reaches = far < GRABS && (-1.0..climb.logs as f32).contains(&height);
        if reaches && climb.logs >= LEAST_TRUNK as i32 {
            squirrel.climb = Some(climb);
            // It scolds soon, however long others that just turned up are quiet.
            squirrel.until_voice = squirrel.until_voice.min(SCOLDS.0);
        }
        squirrel.climb.is_some()
    }

    /// It's on a trunk: it hides behind it, scolds, sleeps, or takes a cone, and gets down again.
    fn tick_on_trunk(&mut self, squirrel: &mut Animal, mut climb: Climb, threats: &[Creature]) {
        let tired = squirrel.is_tired(self.hour());
        let since = squirrel.since_it_decided();
        squirrel.fear -= since;
        if squirrel.fear > 0.0
            && climb.minds > 0.0
            && let Some(seen) = squirrel.nearest(threats, |c| c.pos.distance(squirrel.pos) < SEES)
        {
            climb.minds -= since;
            (squirrel.fear, squirrel.flees_from) = (squirrel.fear.max(1.0), seen.pos);
        }
        let afraid = squirrel.fear > 0.0;
        let (mut side, mut up, mut speed) = (climb.side, climb.up, CLIMBS_CALMLY);
        if afraid {
            speed = CLIMBS;
            squirrel.until_voice -= since;
            climb.peeks -= since;
            climb.stays = climb.stays.max(STAYS.0);
            side = far_side(climb.middle(0.0), squirrel.flees_from).unwrap_or(side);
            if climb.peeks > 0.0 {
                // Around whichever edge is nearer.
                side += PEEKS * heading::angle(climb.side - side).signum();
            }
        } else if climb.stays <= 0.0 && !tired {
            // Down to where it can stand.
            up = -1.0;
            side = self.world.way_down(&climb).unwrap_or(side);
        } else if !tired
            && self.wants_cones(squirrel)
            && let Some(way) = self.world.tree_at(climb.foot).and_then(|tree| self.world.way_to_cones(&tree))
        {
            (side, up) = way;
        }
        let gets_down = up < 0.0;
        let feet = squirrel.pos + Vec3::NEG_Y * 0.1;
        if gets_down && self.world.is_in_its_way(&climb, feet) {
            // It's down, and only turns to where it can walk away: there may be leaves all around a thin trunk.
            up = squirrel.middle().y - climb.foot.y as f32;
        }
        let is_there = squirrel.climb_to(&self.world, &mut climb, side, up, speed);
        if squirrel.crawl.up == Vec3::Y {
            // It fell.
            return;
        }
        if gets_down && is_there {
            squirrel.jump_off();
            squirrel.until_errand = self.animals.random.between(STROLLS.0, STROLLS.1);
            return;
        }
        if is_there && afraid && squirrel.until_voice <= 0.0 {
            squirrel.until_voice = self.animals.voices.between(SCOLDS.0, SCOLDS.1);
            climb.peeks = self.animals.random.between(1.0, 2.0);
            self.make_noise(Sound::Chatter, squirrel.middle());
            // Someone may stay below for days.
            if is_hungry(squirrel.food) {
                self.take_cone(squirrel, &climb);
            }
        }
        if !afraid {
            squirrel.asleep = is_there && tired;
            if is_there && climb.stays > 0.0 {
                climb.stays -= since;
                if climb.stays <= 0.0 && !tired {
                    self.take_cone(squirrel, &climb);
                }
            }
        }
        squirrel.climb = Some(climb);
        squirrel.goes_on = Some(GoesOn::Climbs(side, up, speed));
    }

    /// Before it gets down from a tree with cones, it eats one if it's hungry, or takes one along in autumn, if it has somewhere
    /// to put it.
    fn take_cone(&mut self, squirrel: &mut Animal, climb: &Climb) {
        let (eats, brings) = (is_hungry(squirrel.food), hoards(self.season(), squirrel.food));
        if eats && squirrel.carries.is_some() {
            return self.eat_carried_cone(squirrel);
        }
        if squirrel.carries.is_some() || !(eats || brings) {
            return;
        }
        let Some(tree) = self.world.tree_at(climb.foot) else { return };
        let far = |p: &IVec3| (paths::center(*p) - squirrel.pos).length();
        let cones = self.world.cones_on(&tree).into_iter().filter(|p| far(p) < BRANCH);
        let Some(p) = cones.min_by(|a, b| far(a).total_cmp(&far(b))) else { return };
        if eats {
            return self.eat_cone_at(squirrel, p);
        }
        // From up there it doesn't see those on the ground, so it goes by where it gets down.
        let below = climb.middle(0.0) + heading::ahead(climb.side);
        if self.hoard_for(below).is_some() {
            self.world.take_cones(p, 1);
            squirrel.carries = Some(Block::of_cones(1));
        }
    }

    /// Eat a cone out of what's here, which it leaves some of, like any small animal: see `Kind::uses_up`.
    fn eat_cone_at(&mut self, squirrel: &mut Animal, p: IVec3) {
        let used_up = self.animals.random.next() < squirrel.kind.uses_up();
        let eaten = self.world.eat_cone(p, used_up);
        self.make_noise(Sound::Eat, squirrel.middle());
        squirrel.eats(eaten);
    }

    /// The hoards near a place on the ground that a cone can go in, or else where one can be started.
    fn hoard_for(&self, at: Point) -> Option<PlaceSet<IVec3>> {
        let any = self.world.hoards_near(at, |_| true);
        if any.is_empty() {
            let trees = self.world.climbable(at, FINDS);
            let new: PlaceSet<_> = trees.iter().filter_map(|t| self.world.new_hoard(t)).collect();
            return (!new.is_empty()).then_some(new);
        }
        let with_room: PlaceSet<_> =
            any.into_iter().filter(|&p| self.world.at(p).and_then(with_another).is_some()).collect();
        (!with_room.is_empty()).then_some(with_room)
    }
}

impl Turn<'_> {
    /// Bring the cone that it carries to a hoard, or eat it if it doesn't get to any: how it moves.
    pub(crate) fn bring_cone(&mut self, squirrel: &mut Animal) -> Option<Vec3> {
        if squirrel.carries.is_none() || squirrel.is_tired(self.hour()) || !squirrel.may_set_off(Doing::BringsCone) {
            return None;
        }
        let there = self.go_to_hoard(squirrel, |sim, squirrel| sim.hoard_for(squirrel.pos).unwrap_or_default());
        match there {
            Some(Hoard::At(p)) => {
                // Something else may be there by now.
                if let Some(more) = self.world.at(p).and_then(with_another) {
                    self.world.set(p, more);
                    self.world.note_cones(p, more);
                    self.block_noise(Sound::Place, more, p);
                    squirrel.carries = None;
                }
                squirrel.route = None;
                Some(Vec3::ZERO)
            }
            Some(Hoard::OnTheWay(wanted)) => Some(wanted),
            // It has it now.
            None => {
                self.eat_carried_cone(squirrel);
                None
            }
        }
    }
}

impl Setting {
    fn eat_carried_cone(&mut self, squirrel: &mut Animal) {
        self.make_noise(Sound::Eat, squirrel.middle());
        let eaten = squirrel.eat_carried();
        squirrel.eats(eaten);
    }
}

impl Turn<'_> {
    /// Go to a hoard and eat a cone out of it, if it's hungry, and gets to one: how it moves.
    pub(crate) fn eat_from_hoard(&mut self, squirrel: &mut Animal) -> Option<Vec3> {
        if !eats_hoard(self.season(), squirrel.food)
            || squirrel.is_tired(self.hour())
            || !squirrel.may_set_off(Doing::EatsFromHoard)
        {
            return None;
        }
        self.eat_cone_there(squirrel)
    }

    fn eat_cone_there(&mut self, squirrel: &mut Animal) -> Option<Vec3> {
        match self.go_to_hoard(squirrel, |sim, squirrel| sim.world.hoards_near(squirrel.pos, |_| true))? {
            Hoard::At(p) => {
                if self.world.at(p).and_then(Block::cones).is_some() {
                    self.eat_cone_at(squirrel, p);
                }
                squirrel.route = None;
                Some(Vec3::ZERO)
            }
            Hoard::OnTheWay(wanted) => Some(wanted),
        }
    }

    /// Go to the nearest of some hoards, if it can get to any.
    fn go_to_hoard(
        &mut self,
        squirrel: &mut Animal,
        hoards: impl FnOnce(&Self, &Animal) -> PlaceSet<IVec3>,
    ) -> Option<Hoard> {
        let known =
            if squirrel.looks_again(Aim::Store, self.ticks) { hoards(self, squirrel) } else { PlaceSet::default() };
        let is_near = |p: IVec3| (paths::center(p) - squirrel.pos).length() < REACH;
        let end = squirrel.route.as_ref().filter(|r| r.aim == Aim::Store).and_then(|r| r.goal());
        let there = end.into_iter().chain(known.iter().copied()).find(|p| is_near(*p));
        if let Some(p) = there {
            return Some(Hoard::At(p));
        }
        let wanted = match self.finds_way(squirrel, Aim::Store, (Through::Nothing, false), || known) {
            Some(true) => squirrel.walk(&self.world, WALKS),
            Some(false) => return None,
            // Others are looking for ways, so it can't tell yet.
            None => Vec3::ZERO,
        };
        Some(Hoard::OnTheWay(wanted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sim;
    use crate::climate::{YEAR, season};
    use crate::ranks::Sorts;
    use crate::{DAY, Input, made};

    #[test]
    fn it_stays_on_the_bark_all_around() {
        for i in 0..64 {
            let (at, away) = around_trunk(i as f32 * 0.1, 0.5, 0.25);
            let wide = at.x.abs().max(at.z.abs());
            assert!((0.67..=0.76).contains(&wide) && away.dot(at) > 0.0, "{at} {away}");
        }
        let (north, away) = around_trunk(0.0, 0.5, 0.25);
        assert!(north.distance(Vec3::NEG_Z * 0.75) < 1e-5 && away.distance(Vec3::NEG_Z) < 1e-5);
    }

    #[test]
    fn it_hides_behind_the_trunk() {
        let trunk = Point::from(Vec3::ZERO);
        let side = far_side(trunk, Vec3::X.into()).unwrap();
        assert!(heading::ahead(side).distance(Vec3::NEG_X) < 1e-5);
        assert!(far_side(trunk, (Vec3::Y * 9.0).into()).is_none());
        // The short way around.
        assert!((turn(3.0, -3.0, 0.1) - 3.1).abs() < 1e-5);
        assert_eq!(turn(1.0, 1.05, 0.1), 1.05);
    }

    #[test]
    fn it_does_not_run_past_whom_it_fears() {
        assert!(dread(6.0, 12.0) < dread(4.0, 1.0));
        assert!(dread(3.0, 9.0) < dread(6.0, 12.0));
    }

    #[test]
    fn hoards_grow_until_they_are_full() {
        let all: Vec<_> = std::iter::successors(Some(Block::Air), |b| with_another(*b)).skip(1).collect();
        assert_eq!(all, Block::CONES);
        assert_eq!(with_another(Block::Mushroom), None);
    }

    #[test]
    fn cones_are_brought_in_autumn_and_eaten_in_winter() {
        assert!(hoards(Season::Autumn, 0.9) && !hoards(Season::Autumn, 0.3) && !hoards(Season::Spring, 0.9));
        assert!(eats_hoard(Season::Winter, 0.3) && !eats_hoard(Season::Winter, 0.99));
        assert!(!eats_hoard(Season::Autumn, 0.3));
    }

    /// A squirrel by a tree with cones that it can start a hoard at, on loaded land, and where that would be.
    fn beside_a_tree() -> (Sim, Animal, Tree, IVec3) {
        let mut sim = made::sim(1, 3);
        sim.animals.spawning = false;
        made::settle(&mut sim);
        let trees = sim.world.climbable(sim.entities.me.player.pos, 40);
        let has_room = |t: &&Tree| t.species.bears_cones() && t.trunk().count() > 7 && sim.world.new_hoard(t).is_some();
        let has_room = |t: &&Tree| has_room(t) && sim.world.way_to_cones(t).is_some();
        let tree = *trees.iter().find(has_room).unwrap();
        let hoard = sim.world.new_hoard(&tree).unwrap();
        let mut squirrel = Animal::at(Kind::Squirrel, paths::center(hoard));
        squirrel.on_ground = true;
        (sim, squirrel, tree, hoard)
    }

    #[test]
    fn a_cone_gets_to_a_hoard_that_is_farther_than_one_look() {
        let (mut sim, mut squirrel, _, hoard) = beside_a_tree();
        // The farthest place that it gets to.
        let there = (2..=9).rev().flat_map(|x| [-x, x]).map(|x| hoard + IVec3::X * x).find(|p| {
            let is_free = |p: IVec3| sim.world.at(p) == Some(Block::Air) && sim.world.stops_birds(p - IVec3::Y);
            is_free(*p) && squirrel.could_reach(&sim.world, &PlaceSet::from_iter([*p]))
        });
        let there = there.unwrap();
        assert!((there.x - hoard.x).abs() >= 6, "{there} is near {hoard}");
        sim.world.set(there, Block::Cones1);
        squirrel.carries = Some(Block::Cones1);
        // It can't tell on a busy tick, and holds on to it.
        sim.animals.looks.set(usize::MAX);
        sim.turn().bring_cone(&mut squirrel);
        assert!(squirrel.carries.is_some());
        for _ in 0..(15.0 / TICK) as u32 {
            sim.animals.looks.set(0);
            sim.ticks += 1;
            if squirrel.carries.is_some() {
                squirrel.doing = Some(Doing::BringsCone);
                let wanted = sim.turn().bring_cone(&mut squirrel).unwrap_or_default();
                squirrel.step(&sim.world, wanted, squirrel.hops);
            }
        }
        assert_eq!(sim.world.at(there), Some(Block::Cones2), "it's at {}", squirrel.pos);
    }

    #[test]
    fn it_takes_no_cone_if_the_hoard_at_the_foot_of_its_tree_is_full() {
        let (mut sim, mut squirrel, tree, hoard) = beside_a_tree();
        sim.time =
            (0..(YEAR / DAY) as i32).map(|day| f64::from(day) * DAY).find(|t| season(*t) == Season::Autumn).unwrap();
        squirrel.food = 1.0;
        let mut climb = Climb::on(&sim.around.world, &tree, squirrel.pos, &mut sim.around.animals.random);
        let (side, up) = sim.world.way_to_cones(&tree).unwrap();
        (climb.side, squirrel.pos) = (side, climb.middle(up) + heading::ahead(side));
        sim.world.set(hoard, Block::Cones4);
        sim.take_cone(&mut squirrel, &climb);
        assert_eq!(squirrel.carries, None);
        sim.world.set(hoard, Block::Cones3);
        sim.take_cone(&mut squirrel, &climb);
        assert_eq!(squirrel.carries, Some(Block::Cones1));
    }

    #[test]
    fn it_takes_a_cone_for_a_hoard_at_its_own_tree_if_no_other_has_room() {
        let (mut sim, mut squirrel, tree, _) = beside_a_tree();
        sim.time =
            (0..(YEAR / DAY) as i32).map(|day| f64::from(day) * DAY).find(|t| season(*t) == Season::Autumn).unwrap();
        squirrel.food = 1.0;
        let mut climb = Climb::on(&sim.around.world, &tree, squirrel.pos, &mut sim.around.animals.random);
        for other in sim.world.climbable(tree.foot().as_vec3().into(), 2 * FINDS) {
            while let Some(p) = sim.world.new_hoard(&other).filter(|_| other.foot() != tree.foot()) {
                sim.world.set(p, Block::Stone);
            }
        }
        assert!(sim.world.new_hoard(&tree).is_some());
        let (side, up) = sim.world.way_to_cones(&tree).unwrap();
        (climb.side, squirrel.pos) = (side, climb.middle(up) + heading::ahead(side));
        let before = sim.world.cones_on(&tree).len();
        sim.take_cone(&mut squirrel, &climb);
        assert_eq!(squirrel.carries, Some(Block::Cones1));
        assert_eq!(sim.world.cones_on(&tree).len(), before - 1, "it's off the tree");
    }

    #[test]
    fn it_gets_up_a_thin_trunk_and_down_where_it_can_walk_away() {
        let (mut sim, _, tree, _) = beside_a_tree();
        let foot = tree.foot();
        for y in 0..6 {
            sim.world.set(foot + IVec3::Y * y, Block::ThinSpruceLog);
            FLAT_SIDES.into_iter().for_each(|side| sim.world.set(foot + side + IVec3::Y * y, Block::Air));
        }
        // Leaves are all around it at the bottom, but for one side.
        for side in FLAT_SIDES {
            sim.world.set(foot + side - IVec3::Y, Block::Dirt);
            let block = if side == IVec3::X { Block::Air } else { Block::SpruceLeaves };
            (0..3).for_each(|y| sim.world.set(foot + side + IVec3::Y * y, block));
        }
        let mut squirrel = Animal::at(Kind::Squirrel, paths::center(foot + IVec3::X));
        let mut climb = Climb::on(&sim.around.world, &tree, squirrel.pos, &mut sim.around.animals.random);
        (climb.side, climb.up, climb.stays) = (heading::yaw(Vec3::Z), 3.0, 1.0);
        (squirrel.food, squirrel.until_errand, squirrel.climb) = (1.0, 1e6, Some(climb));
        let mut highest = 0.0f32;
        for _ in 0..(20.0 / TICK) as u32 {
            if squirrel.climb.is_none() {
                break;
            }
            sim.turn().tick_squirrel(&mut squirrel, &[]);
            highest = highest.max(squirrel.pos.y - foot.y as f32);
        }
        let off = squirrel.pos - paths::center(foot);
        assert!(highest > 2.0 && squirrel.climb.is_none(), "{highest} {off}");
        assert!(off.x > 0.3 && off.z.abs() < 0.1, "it's down on the open side: {off}");
    }

    #[test]
    fn it_climbs_to_cones_where_nothing_is_in_the_way() {
        let (mut sim, _, tree, _) = beside_a_tree();
        let (side, up) = sim.world.way_to_cones(&tree).unwrap();
        let foot = tree.foot();
        let wall = |sim: &mut Sim, side: Vec3| {
            (0..=2).for_each(|y| sim.world.set(foot + side.round().as_ivec3() + IVec3::Y * y, Block::Stone));
        };
        wall(&mut sim, heading::ahead(side));
        let other = sim.world.way_to_cones(&tree);
        assert!(other.is_none_or(|(other, other_up)| other != side && other_up >= up), "{other:?}");
        FLAT_SIDES.into_iter().for_each(|side| wall(&mut sim, side.as_vec3()));
        assert_eq!(sim.world.way_to_cones(&tree), None);
    }

    #[test]
    fn a_hungry_one_climbs_a_tree_and_eats_its_cones() {
        let (mut sim, mut squirrel, tree, _) = beside_a_tree();
        // At noon in summer.
        sim.time = 2.5 * DAY;
        squirrel.food = 0.5;
        sim.entities.animals = vec![squirrel].into();
        let trunk = paths::center(tree.foot());
        let eats = (0..(60.0 / TICK) as u32).any(|_| {
            sim.entities.me.player.pos = trunk + Vec3::X * 40.0;
            sim.tick(&Input::default());
            sim.entities.animals[0].food > 0.5
        });
        assert!(eats && sim.entities.animals[0].is_on_trunk(), "at {}", sim.entities.animals[0].pos);
    }

    #[test]
    fn a_hungry_one_goes_to_another_tree_if_it_cannot_get_to_the_nearest() {
        let (mut sim, mut squirrel, ..) = beside_a_tree();
        // At noon in summer.
        sim.time = 2.5 * DAY;
        (squirrel.food, squirrel.until_errand) = (0.5, 0.0);
        // Next to none, so that it has to walk.
        let trees = sim.trees_with_cones(&squirrel);
        let is_open = |p: IVec3| sim.world.at(p) == Some(Block::Air) && sim.world.stops_birds(p - IVec3::Y);
        let from = squirrel.pos.floor().as_ivec3();
        let far = |p: IVec3, t: &Tree| (p - t.foot()).with_y(0).as_vec3().length();
        let starts = cells_between(from - IVec3::new(8, 2, 8), from + IVec3::new(8, 2, 8)).filter(|p| is_open(*p));
        let gets_to = |p: IVec3, t: &Tree| {
            Animal::at(Kind::Squirrel, paths::center(p)).could_reach(&sim.world, &beside(t.foot()))
        };
        let find = |p: IVec3| {
            let nearest = trees.iter().min_by(|a, b| far(p, a).total_cmp(&far(p, b)))?;
            let other = trees.iter().find(|t| far(nearest.foot(), t) > 3.0 && far(p, t) < 9.0 && gets_to(p, t))?;
            (far(p, nearest) > 3.0).then_some((p, *nearest, *other))
        };
        let (start, nearest, _) = starts.into_iter().find_map(find).unwrap();
        // Nothing can stand beside it, but the way up from there is as free as before.
        let mut cells: Vec<_> = beside(nearest.foot()).into_iter().collect();
        // From the bottom up, or it could stand on what was put there.
        cells.sort_by_rank(|p| p.y);
        for p in cells {
            if sim.world.at(p - IVec3::Y).is_some_and(Block::is_solid) && !sim.world.stops_birds(p) {
                sim.world.set(p, Block::Stone);
            }
        }
        squirrel.pos = paths::center(start);
        sim.animals.looks.set(0);
        assert!(!squirrel.could_reach(&sim.world, &beside(nearest.foot())));
        assert!(sim.world.way_to_cones(&nearest).is_some(), "it still seems worth going to");
        assert!(sim.turn().run_up_tree(&mut squirrel).is_some());
        let goal = squirrel.route.as_ref().and_then(|r| r.goal()).unwrap();
        assert!(!beside(nearest.foot()).contains(&goal), "{goal}");
    }

    #[test]
    fn a_hungry_young_one_looks_for_cones_only_near_its_mother() {
        let mut young = Animal::at(Kind::Squirrel, Point::default());
        (young.life.age, young.food, young.on_ground) = (0.0, 0.5, true);
        for (far, sets_off) in [(1.0, true), (12.0, false)] {
            young.mother_at = Some(young.pos + Vec3::X * far);
            assert_eq!(young.may_set_off(Doing::RunsUpTree), sets_off, "{far}");
        }
        assert!(!young.may_set_off(Doing::BringsCone));
        // It doesn't turn back on its way.
        young.doing = Some(Doing::RunsUpTree);
        for (far, goes_on) in [(12.0, true), (20.0, false)] {
            young.mother_at = Some(young.pos + Vec3::X * far);
            assert_eq!(young.may_set_off(Doing::RunsUpTree), goes_on, "{far}");
        }
        young.food = 1.0;
        young.mother_at = None;
        assert!(!young.may_set_off(Doing::RunsUpTree), "it isn't hungry");
    }

    #[test]
    fn a_hungry_one_eats_from_a_hoard_in_summer_if_no_tree_has_cones() {
        let (mut sim, mut squirrel, _, hoard) = beside_a_tree();
        // At noon in summer.
        sim.time = 2.5 * DAY;
        for tree in sim.world.climbable(squirrel.pos, 2 * FINDS) {
            sim.world.cones_on(&tree).into_iter().for_each(|p| sim.world.take_cones(p, 1));
        }
        // Right where it is.
        sim.world.set(hoard, Block::Cones4);
        (squirrel.food, squirrel.until_errand) = (0.5, 0.0);
        sim.animals.looks.set(0);
        assert_eq!(sim.turn().eat_from_hoard(&mut squirrel), None, "it only does so first in winter");
        assert!(sim.turn().run_up_tree(&mut squirrel).is_some());
        assert!(squirrel.food > 0.5 && squirrel.climb.is_none());
    }

    #[test]
    fn a_hungry_one_in_a_tree_eats_the_cone_that_it_carries() {
        let (mut sim, mut squirrel, tree, _) = beside_a_tree();
        let climb = Climb::on(&sim.around.world, &tree, squirrel.pos, &mut sim.around.animals.random);
        (squirrel.carries, squirrel.food) = (Some(Block::Cones1), 0.5);
        let before = sim.world.cones_on(&tree).len();
        sim.take_cone(&mut squirrel, &climb);
        assert!(squirrel.carries.is_none() && squirrel.food > 0.5 && sim.world.cones_on(&tree).len() == before);
    }

    #[test]
    fn one_that_gets_to_no_hoard_eats_its_cone() {
        let (mut sim, mut squirrel, _, here) = beside_a_tree();
        sim.world.set(here + IVec3::new(4, 0, 0), Block::Cones1);
        for p in cells_between(here - IVec3::ONE, here + IVec3::new(1, 2, 1)) {
            if (p.x, p.z) != (here.x, here.z) || p.y == here.y + 2 {
                sim.world.set(p, Block::Stone);
            }
        }
        (squirrel.carries, squirrel.food) = (Some(Block::Cones1), 0.6);
        let drops = sim.entities.drops.len();
        sim.animals.looks.set(0);
        sim.turn().bring_cone(&mut squirrel);
        assert!(squirrel.carries.is_none() && squirrel.food > 0.6 && sim.entities.drops.len() == drops);
    }

    #[test]
    fn it_gets_down_where_there_is_ground_and_lets_go_for_good() {
        let (mut sim, mut squirrel, tree, _) = beside_a_tree();
        let mut climb = Climb::on(&sim.around.world, &tree, squirrel.pos, &mut sim.around.animals.random);
        let foot = tree.foot();
        for side in FLAT_SIDES {
            (-6..=2).for_each(|y| sim.world.set(foot + side + IVec3::Y * y, Block::Air));
        }
        climb.side = heading::yaw(Vec3::X);
        assert_eq!(sim.world.way_down(&climb), None);
        sim.world.set(foot + IVec3::new(0, -1, 1), Block::Dirt);
        let down = sim.world.way_down(&climb).unwrap();
        assert!(heading::ahead(down).distance(Vec3::Z) < 1e-5);
        // Over the drop, it only falls if it let go.
        squirrel.pos = climb.middle(0.0) + Vec3::X * 0.75;
        squirrel.on_ground = false;
        let mut loaded = squirrel.clone();
        sim.turn().tick_squirrel(&mut loaded, &[]);
        assert!(loaded.climb.is_some());
        squirrel.jump_off();
        sim.turn().tick_squirrel(&mut squirrel, &[]);
        assert!(squirrel.climb.is_none());
    }

    #[test]
    fn a_hoard_that_is_eaten_leaves_the_snow_it_was_in() {
        let (mut sim, mut squirrel, _, hoard) = beside_a_tree();
        sim.world.set(hoard, Block::Cones2);
        sim.world.set_layers(hoard, 3);
        // It leaves some of each, so it takes a few times until one is gone.
        for left in [(Block::Cones1, 3), (Block::of_snow(3), 0)] {
            let before = sim.world.at(hoard);
            while sim.world.at(hoard) == before {
                assert!(sim.turn().eat_cone_there(&mut squirrel).is_some());
            }
            assert_eq!((sim.world.at(hoard), sim.world.buried(hoard)), (Some(left.0), left.1));
        }
    }

    #[test]
    fn one_born_on_a_trunk_stands_up_on_the_ground() {
        let (mut sim, mut young, ..) = beside_a_tree();
        young.crawl.up = Vec3::X;
        assert!(young.is_on_trunk());
        sim.turn().tick_squirrel(&mut young, &[]);
        assert!(!young.is_on_trunk());
    }

    #[test]
    fn one_hides_behind_a_trunk_and_hoards_cones_once_it_is_calm() {
        let (mut sim, mut squirrel, tree, _) = beside_a_tree();
        // At noon in autumn.
        let noon = |day: &i32| (f64::from(*day) + 0.5) * DAY;
        sim.time = (0..(YEAR / DAY) as i32).map(|day| noon(&day)).find(|t| season(*t) == Season::Autumn).unwrap();
        let trunk = paths::center(tree.foot());
        (squirrel.food, squirrel.until_errand, squirrel.until_voice) = (0.95, 1e6, 30.0);
        sim.entities.animals = vec![squirrel].into();
        // Someone walks up to it, first from one side and then from the other.
        let walks = Input { walk: glam::Vec2::Y, ..Input::default() };
        let mut scolded = false;
        for from in [Vec3::X, Vec3::NEG_X] {
            for _ in 0..(6.0 / TICK) as u32 {
                (sim.entities.me.player.pos, sim.entities.me.player.velocity) = (trunk + from * 4.0, Vec3::ZERO);
                sim.tick(&walks);
                scolded |= sim.audible().any(|n| n.sound == Sound::Chatter);
            }
            let squirrel = &sim.entities.animals[0];
            assert!(squirrel.is_on_trunk() && squirrel.pos.y > trunk.y + 2.0, "{}", squirrel.pos);
            let climb = squirrel.climb.as_ref().unwrap();
            assert!(heading::ahead(climb.side).dot(from) < 0.4, "it's on the other side: {}", climb.side);
        }
        assert!(scolded);
        // They leave, and it takes a cone down with it.
        let mut carried = false;
        let hoarded = (0..(60.0 / TICK) as u32).any(|_| {
            sim.entities.me.player.pos = trunk + Vec3::X * 40.0;
            sim.tick(&Input::default());
            carried |= sim.entities.animals[0].carries.is_some();
            !sim.world.hoards_near(trunk, |_| true).is_empty()
        });
        assert!(carried && hoarded, "carried: {carried}, at {}", sim.entities.animals[0].pos);
    }
}
