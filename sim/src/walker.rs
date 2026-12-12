//! The frost walker: a tall figure of snow that comes with the worst cold. It freezes what's near it, and goes to whatever
//! is warm, until it's too warm for it there. It isn't an animal: it doesn't eat, and can't be hurt, only melted.
//!
//! It isn't saved, as it's soon back while it's that cold.

use crate::body::{Body, GAP};
use crate::chunk::SIZE;
use crate::hands::march;
use crate::heat::lets_air_by;
use crate::noise::hash01;
use crate::paths::{self, Route};
use crate::player::GRAVITY;
use crate::{Block, ChunkPos, Material, Sim, Sound, TICK, TICK_RATE, Weather, World};
use glam::{IVec3, Vec3, Vec3Swizzles};

/// It appears where it's colder than this outdoors, and melts where it's warmer than the second.
pub const APPEARS: f32 = -40.0;
pub const MELTS: f32 = -30.0;
/// It goes on to where it's this much colder than that, and turns back from where it's only that much.
const WARY: f32 = 3.0;
const UNEASY: f32 = 1.0;
/// About how many seconds it takes to appear, while it's cold enough, and how near and far from the player, in blocks.
const UNTIL: f32 = 20.0;
const AWAY: [f32; 2] = [25.0, 45.0];
/// How many places there it tries.
const TRIES: i32 = 8;
/// Farther from the player than this, it's gone.
const GONE: f32 = 90.0;
/// Seconds that it takes to rise out of the snow, and to melt.
const RISES: f32 = 4.0;
const MELTING: f32 = 6.0;

/// How tall it is, in blocks, and how far it stoops to get through somewhere.
pub const TALL: f32 = 3.0;
const STOOPS: f32 = 1.9;
const WIDTH: f32 = 0.7;
/// Blocks per second. The player walks at 4.5, but not in deep snow.
const SPEED: f32 = 3.5;
/// How fast it gets up what's in its way, and how high that can be, in blocks.
const CLIMB_SPEED: f32 = 3.5;
const CLIMBS: f32 = 1.05;
/// How far it gets with a step, in blocks, and every how many of those it creaks like ice.
const STRIDE: f32 = 1.4;
const CREAKS: u32 = 5;

/// How far off it freezes things, in blocks, and by how many degrees right next to it.
pub const REACH: f32 = 8.0;
const CHILL: f32 = 150.0;
/// How much health that takes from animals right next to it, per second.
const HURTS: f32 = 10.0;
/// How cold it is itself, and the heat that it takes out of a room it's in, per second and degree of difference.
const COLD: f32 = -150.0;
const TAKES: f32 = 20.0;

/// How much warmer something that gives off heat makes it for the walker, a block away, per heat. It's less with the square
/// of the distance, and none gets through walls or closed doors. So at -50 degrees, a fire in the open keeps it about 6
/// blocks away.
const WARMS: f32 = 1.0;
/// Closer than this, in blocks, nothing draws it more.
const DRAWN: f32 = 4.0;
/// Ticks between looking for a way there.
const PATH_TICKS: u32 = 40;

pub struct Walker {
    /// The middle of its bottom.
    pub pos: Vec3,
    /// Where it was a tick ago, for drawing in between.
    pub previous_pos: Vec3,
    /// Radians, like the player's.
    pub yaw: f32,
    /// How much of it there is, 0 to 1: it rises out of the snow, and sinks into it as it melts.
    pub formed: f32,
    /// How tall it stands, in blocks.
    pub height: f32,
    /// How far it has walked, for moving its legs.
    pub walked: f32,
    /// How fast it walks now, in blocks per second.
    pub pace: f32,
    falls: f32,
    /// The way it's on, if it isn't as close as it gets. It's an error if it's somewhere that no way starts from.
    route: Result<Option<Route>, ()>,
    until_path: u32,
}

impl Walker {
    /// One that has just appeared.
    pub fn at(pos: Vec3) -> Self {
        let pos = pos + Vec3::Y * GAP;
        Self {
            pos,
            previous_pos: pos,
            yaw: 0.0,
            formed: 0.0,
            height: TALL,
            walked: 0.0,
            pace: 0.0,
            falls: 0.0,
            route: Ok(None),
            until_path: 0,
        }
    }

    pub(crate) fn hold_still(&mut self) {
        self.previous_pos = self.pos;
    }

    /// It looks for one anew.
    pub(crate) fn forget_way(&mut self) {
        (self.route, self.until_path) = (Ok(None), 0);
    }

    fn body(&self) -> Body {
        Body { pos: self.pos, width: WIDTH, height: STOOPS, sinks: 0 }
    }

    fn middle(&self) -> Vec3 {
        self.pos + Vec3::Y * STOOPS / 2.0
    }

    /// What can be warmed: its middle, and its head as it stands now, which may be over a low wall or a bump.
    fn warmed(&self) -> [Vec3; 2] {
        [self.middle(), self.pos + Vec3::Y * (self.height - 0.3)]
    }

    fn cell(&self) -> IVec3 {
        self.middle().floor().as_ivec3()
    }

    /// How much colder it makes it somewhere, in degrees.
    fn chill(&self, p: Vec3) -> f32 {
        CHILL * self.formed * (1.0 - self.middle().distance(p) / REACH).max(0.0)
    }

    /// Which way to go to get to a point.
    fn way_to(&mut self, world: &World, to: Vec3) -> Vec3 {
        if self.until_path == 0 {
            self.until_path = PATH_TICKS;
            self.route = paths::to_warmth(world, (self.pos, WIDTH), (STOOPS, CLIMBS), to);
        }
        self.until_path -= 1;
        match &mut self.route {
            Ok(route) => route.as_mut().and_then(|r| r.go_on(self.pos)).map_or(Vec3::ZERO, |(_, way)| way),
            Err(()) => (to - self.pos).with_y(0.0).normalize_or_zero(),
        }
    }

    /// Move for a tick, with the horizontal velocity it wants.
    fn step(&mut self, world: &World, wanted: Vec3) {
        self.previous_pos = self.pos;
        if world.at(self.pos.floor().as_ivec3()).is_none() {
            return;
        }
        // Out of snow that fell on it.
        for _ in 0..24 {
            if self.body().touched(world).is_empty() {
                break;
            }
            self.pos.y += 0.125;
        }
        let mut climbs = false;
        for axis in [0, 2] {
            let move_by = wanted[axis] * TICK;
            let free = self.body().free_distance(world, axis, move_by);
            if free != move_by {
                // No higher than it has to, as there may be something right over it.
                climbs |= [CLIMBS / 4.0, CLIMBS / 2.0, CLIMBS].into_iter().any(|by| {
                    let mut above = self.body();
                    above.pos.y += above.free_distance(world, 1, by);
                    above.free_distance(world, axis, move_by).abs() > free.abs()
                });
            }
            self.pos[axis] += free;
        }
        self.falls = if climbs { -CLIMB_SPEED } else { (self.falls + GRAVITY * TICK).min(50.0) };
        let down = -self.falls * TICK;
        let free = self.body().free_distance(world, 1, down);
        self.pos.y += free;
        if free != down {
            self.falls = 0.0;
        }
        let room = STOOPS + Body { height: STOOPS, ..self.body() }.free_distance(world, 1, TALL - STOOPS);
        self.height += (room - self.height) * (1.0 - (-6.0 * TICK).exp());
        let moved = (self.pos - self.previous_pos).with_y(0.0).length();
        self.walked += moved;
        self.pace += (moved / TICK - self.pace) * (1.0 - (-6.0 * TICK).exp());
    }

    fn turn_to(&mut self, direction: Vec3) {
        let pi = std::f32::consts::PI;
        let turn = (direction.x.atan2(-direction.z) - self.yaw + pi).rem_euclid(2.0 * pi) - pi;
        self.yaw += turn * (1.0 - (-4.0 * TICK).exp());
    }
}

/// How cold the air outdoors is, with what walkers do to it.
pub(crate) struct Air<'a> {
    pub weather: &'a Weather,
    pub walkers: &'a [Walker],
}

impl Air<'_> {
    pub fn outdoors(&self, p: Vec3) -> f32 {
        self.weather.outdoors(p) - self.chill(p)
    }

    /// How warm it is in a place that nothing heats. What isn't air only gets colder as heat goes from it into the air.
    pub fn unheated(&self, world: &World, p: IVec3) -> f32 {
        let is_air = world.at(p).is_none_or(lets_air_by);
        world.unheated(self.weather, p) - if is_air { self.chill(p.as_vec3()) } else { 0.0 }
    }

    /// How much colder walkers make it in the open there, in degrees. Several aren't worse than one.
    pub fn chill(&self, p: Vec3) -> f32 {
        self.walkers.iter().map(|w| w.chill(p)).fold(0.0, f32::max)
    }

    /// The same in a room, if they're in there too.
    pub fn chill_in(&self, is_in: impl Fn(IVec3) -> bool, p: Vec3) -> f32 {
        self.walkers.iter().filter(|w| is_in(w.cell())).map(|w| w.chill(p)).fold(0.0, f32::max)
    }

    /// What those in a room do to its air: the heat that they let through per degree, and how cold they are.
    pub fn freeze(&self, is_in: impl Fn(IVec3) -> bool) -> (f32, f32) {
        let takes = self.walkers.iter().filter(|w| is_in(w.cell())).map(|w| TAKES * w.formed).sum();
        (takes, COLD)
    }
}

/// Whether heat or cold gets straight from one point to another: nothing that keeps air in is between them.
fn gets_through(world: &World, from: Vec3, to: Vec3) -> bool {
    let (direction, distance) = ((to - from).normalize_or_zero(), from.distance(to));
    !march(from, direction, distance).any(|s| world.at(s.pos).is_some_and(|b| !lets_air_by(b)))
}

/// Something that gives off heat: where it is, and how much.
type Source = (Vec3, f32);

impl Sim {
    /// What draws walkers, also through walls.
    fn sources(&self) -> Vec<Source> {
        let middle = |p: IVec3| p.as_vec3() + 0.5;
        let fires = self.fires.keys().map(|&p| (middle(p), self.fire_heat(p)));
        // What's in a burrow is hidden from it.
        let others = self.warm().filter(|w| !w.in_burrow).map(|w| (middle(w.pos), w.heat));
        fires.chain(others).filter(|s| s.1 > 0.0).collect()
    }

    /// How warm it is for a walker with its middle and its head there.
    fn warmth_for(&self, weather: &Weather, sources: &[Source], [at, head]: [Vec3; 2]) -> f32 {
        let cell = at.floor().as_ivec3();
        let air = self.heat.room_temperature(cell).unwrap_or_else(|| self.world.unheated(weather, cell));
        let warms = |s: &Source| WARMS * s.1 / s.0.distance_squared(at).max(1.0);
        let reaches = |s: &&Source| [at, head].iter().any(|&p| gets_through(&self.world, s.0, p));
        // Those that hardly matter aren't worth looking for what's in between.
        let felt = sources.iter().filter(|s| warms(s) > 0.01).filter(reaches);
        air + felt.map(warms).sum::<f32>()
    }

    pub(crate) fn tick_walkers(&mut self) {
        let weather = self.weather();
        if self.walkers.is_empty() {
            // Only now and then, as it's nearly always too warm.
            if self.animals.spawning && self.ticks.is_multiple_of(TICK_RATE as u32) {
                self.raise_walker(&weather);
            }
            return;
        }
        let sources = self.sources();
        let mut walkers = std::mem::take(&mut self.walkers);
        for walker in &mut walkers {
            let warmth = self.warmth_for(&weather, &sources, walker.warmed());
            let change = if warmth > MELTS { -TICK / MELTING } else { TICK / RISES };
            walker.formed = (walker.formed + change).min(1.0);
            let draws = |s: &Source| s.1 / s.0.distance_squared(walker.middle()).max(DRAWN * DRAWN);
            let goal = sources.iter().max_by(|a, b| draws(a).total_cmp(&draws(b))).map(|s| s.0);
            let mut wanted = Vec3::ZERO;
            if let Some(goal) = goal.filter(|_| walker.formed >= 1.0 || warmth > MELTS) {
                let way = walker.way_to(&self.world, goal);
                let ahead = self.warmth_for(&weather, &sources, walker.warmed().map(|p| p + way));
                if warmth > MELTS - UNEASY {
                    wanted = (walker.pos - goal).with_y(0.0).normalize_or_zero() * SPEED;
                } else if ahead < MELTS - WARY {
                    wanted = way * SPEED;
                }
                // It faces what it's after, even as it backs off.
                let faces = if wanted == way * SPEED { way } else { (goal - walker.pos).with_y(0.0) };
                if faces.length() > 0.1 {
                    walker.turn_to(faces);
                }
            }
            let steps = (walker.walked / STRIDE) as u32;
            walker.step(&self.world, wanted);
            if (walker.walked / STRIDE) as u32 > steps {
                if let Some(material) = Material::underfoot(&self.world, walker.pos) {
                    self.make_noise(Sound::Paw(material), walker.pos);
                }
                if steps.is_multiple_of(CREAKS) {
                    self.make_noise(Sound::Creak(Material::Stone), walker.middle());
                }
            }
            for animal in self.animals.all.iter_mut().filter(|a| !a.is_dead() && a.is_exposed()) {
                let chill = walker.chill(animal.middle());
                if chill > 0.0 && gets_through(&self.world, walker.middle(), animal.middle()) {
                    animal.health -= HURTS * chill / CHILL * TICK;
                    animal.fear = animal.fear.max(3.0);
                    (animal.flees_from, animal.warned_of) = (walker.pos, None);
                }
            }
        }
        let player = self.player.pos.xz();
        walkers.retain(|w| w.formed > 0.0 && w.pos.xz().distance(player) < GONE);
        self.walkers = walkers;
    }

    /// Maybe one appears, somewhere around the player.
    fn raise_walker(&mut self, weather: &Weather) {
        if weather.outdoors(self.player.pos) >= APPEARS {
            return;
        }
        let random = |i: i32| hash01(self.world.seed() ^ 0xF057, self.time as i32, i);
        if random(0) > 1.0 / UNTIL {
            return;
        }
        let sources = self.sources();
        let place = (0..TRIES).find_map(|i| {
            let way = glam::Vec2::from_angle(random(1 + 2 * i) * std::f32::consts::TAU);
            let at = self.player.pos.xz() + way * (AWAY[0] + (AWAY[1] - AWAY[0]) * random(2 + 2 * i));
            let place = self.open_snow(at.x.floor() as i32, at.y.floor() as i32)?;
            let cold = weather.outdoors(place) < APPEARS;
            (cold && self.warmth_for(weather, &sources, Walker::at(place).warmed()) < MELTS - WARY).then_some(place)
        });
        self.walkers.extend(place.map(Walker::at));
    }

    /// The top of the ground in a column, if it's loaded, with nothing but snow on it.
    fn open_snow(&self, x: i32, z: i32) -> Option<Vec3> {
        let chunk = self.world.chunk(ChunkPos::of_block(x, z))?;
        let top = IVec3::new(x, chunk.top(x.rem_euclid(SIZE), z.rem_euclid(SIZE)), z);
        let is_open = self.world.is_ground(top) || self.world.at(top).is_some_and(Block::is_snow);
        let snowy = self.world.snow_on(top) > 0 || self.world.at(top).is_some_and(Block::is_snow);
        (is_open && snowy).then(|| (top + IVec3::Y).as_vec3() + Vec3::new(0.5, 0.0, 0.5))
    }

    /// Water near walkers freezes: how cold the air over it is. In a room, only if they're in there too.
    pub(crate) fn air_near_walkers(&self) -> Vec<(IVec3, f32)> {
        let weather = self.weather();
        let air = Air { weather: &weather, walkers: &self.walkers };
        let reach = REACH as i32;
        let around = |w: &Walker| {
            let c = w.cell();
            let along = move || -reach..=reach;
            along().flat_map(move |x| along().flat_map(move |y| along().map(move |z| c + IVec3::new(x, y, z))))
        };
        let is_over = |p: &IVec3| {
            let is = |p: IVec3, what: fn(Block) -> bool| self.world.at(p).is_some_and(what);
            is(p - IVec3::Y, Block::is_wet) && !is(*p, Block::is_wet)
        };
        let cells = self.walkers.iter().flat_map(around).filter(is_over);
        let cold = |p: IVec3| {
            let at = p.as_vec3() + 0.5;
            let room = self.heat.room_at(p);
            room.map_or_else(
                || air.unheated(&self.world, p),
                |r| r.temperature - air.chill_in(|c| r.cells.contains(&c), at),
            )
        };
        cells.map(|p| (p, cold(p))).collect()
    }
}
