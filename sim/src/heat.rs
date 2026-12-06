//! How warm it is. Outdoors, that follows the time of day. A closed room is a
//! single cell at one temperature: fires heat it, and every face of its walls
//! loses heat, depending on what it's made of.

use crate::generate::WATER_LEVEL;
use crate::{Block, World};
use glam::IVec3;
use std::collections::{HashMap, HashSet, VecDeque};

/// Any bigger, and it's not a room.
const MAX_ROOM: usize = 512;
/// A fire in a smaller room than this, in blocks of air, fills it with smoke.
pub const SMOKY_ROOM: usize = 12;
/// What a fire gives off. A wall face passes its `Wall::loss` per degree.
const FIRE_HEAT: f32 = 700.0;
/// However many fires, no room gets warmer.
const MAX_ROOM_TEMPERATURE: f32 = 24.0;
/// Heat it takes to warm a block of air by a degree. Decides how fast rooms warm up.
const HEAT_CAPACITY: f32 = 25.0;
/// How far an open fire can be felt, in blocks, and how much warmer it is right next to it.
const FIRE_REACH: f32 = 5.0;
const FIRE_WARMTH: f32 = 5.0;

/// How much each layer of snow against the outside of a wall keeps in.
const SNOW_INSULATION: f32 = 0.4;

/// The temperature outdoors: coldest at 3:00 and warmest at 15:00. Snow, falling (0 to 1) or lying (in
/// layers), keeps the days from getting warm.
pub fn outdoors(hour: f32, y: f32, snowfall: f32, snow_cover: f32) -> f32 {
    let altitude = (y - WATER_LEVEL as f32 - 20.0).max(0.0);
    let temperature = 3.0 + 15.0 * ((hour - 15.0) / 24.0 * std::f32::consts::TAU).cos();
    let most = (18.0 - 7.0 * snow_cover.min(2.0)).min(18.0 - 19.0 * snowfall);
    temperature.min(most) - 0.06 * altitude
}

/// What a face of a room is made of.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Wall {
    Logs,
    Planks,
    Clay,
    Mud,
    Snow,
    Leaves,
    /// Dirt, stone and water: cold and damp, so that a hole makes a poor home.
    Ground,
    OpenDoor,
}

impl Wall {
    fn of(block: Block) -> Option<Self> {
        Some(match block {
            Block::OpenDoor => Wall::OpenDoor,
            Block::Water => Wall::Ground,
            _ if !block.is_solid() => return None,
            Block::SpruceLog | Block::BirchLog => Wall::Logs,
            Block::Planks | Block::Door => Wall::Planks,
            Block::Clay => Wall::Clay,
            Block::Mud => Wall::Mud,
            Block::Snow | Block::PackedSnow => Wall::Snow,
            Block::SpruceLeaves | Block::BirchLeaves => Wall::Leaves,
            _ => Wall::Ground,
        })
    }

    /// Heat lost through a face per degree of difference.
    pub fn loss(self) -> f32 {
        match self {
            Wall::Logs => 0.2,
            Wall::Planks | Wall::Snow => 0.3,
            Wall::Clay => 0.4,
            Wall::Mud => 0.5,
            Wall::Leaves => 0.7,
            Wall::Ground => 4.0,
            Wall::OpenDoor => 25.0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Wall::Logs => "logs",
            Wall::Planks => "planks",
            Wall::Clay => "clay",
            Wall::Mud => "mud",
            Wall::Snow => "snow",
            Wall::Leaves => "leaves",
            Wall::Ground => "bare ground",
            Wall::OpenDoor => "an open door",
        }
    }
}

#[derive(Debug)]
pub struct Room {
    pub cells: HashSet<IVec3>,
    /// How many faces of each kind it has. Those with snow on the outside count for less.
    pub walls: HashMap<Wall, f32>,
    /// How much of the heat that would be lost is kept in by snow outside, 0 to 1.
    pub kept_by_snow: f32,
    /// How close the roof is to giving way under snow; it does at 1.
    pub roof_strain: f32,
    pub fires: usize,
    pub temperature: f32,
}

impl Room {
    pub fn is_smoky(&self) -> bool {
        self.fires > 0 && self.cells.len() < SMOKY_ROOM
    }

    /// The kind of wall that loses the most heat, and how much of the total that is, 0 to 1.
    pub fn worst_wall(&self) -> Option<(Wall, f32)> {
        let loss = |(wall, count): (&Wall, &f32)| wall.loss() * count;
        let total: f32 = self.walls.iter().map(loss).sum();
        let worst = self.walls.iter().max_by(|a, b| loss(*a).total_cmp(&loss(*b)))?;
        Some((*worst.0, loss(worst) / total))
    }

    fn tick(&mut self, outdoors: f32, dt: f32) {
        // The ground lags behind the air.
        let ground = outdoors.clamp(0.0, 8.0);
        let (mut heat, mut loss) = (self.fires as f32 * FIRE_HEAT, 0.0);
        for (wall, &count) in &self.walls {
            let passes = wall.loss() * count;
            heat += passes * if *wall == Wall::Ground { ground } else { outdoors };
            loss += passes;
        }
        let settles_at = (heat / loss).min(MAX_ROOM_TEMPERATURE.max(outdoors));
        let rate = loss / (HEAT_CAPACITY * self.cells.len() as f32);
        self.temperature += (settles_at - self.temperature) * (1.0 - (-rate * dt).exp());
    }
}

/// Why somewhere isn't a room.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Open {
    /// Right under the sky.
    Sky,
    /// Under cover, but air gets to the sky, first here.
    Leak(IVec3),
    /// Under cover, but it goes on and on.
    TooBig,
}

const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y, IVec3::NEG_Y];

/// The room around a block of air, if it's closed. Its temperature isn't known yet.
fn survey(world: &World, start: IVec3) -> Result<Room, Open> {
    let mut room = Room {
        cells: HashSet::from([start]),
        walls: HashMap::new(),
        kept_by_snow: 0.0,
        roof_strain: 0.0,
        fires: 0,
        temperature: 0.0,
    };
    let (mut bare, mut lost) = (0.0, 0.0);
    let mut queue = VecDeque::from([start]);
    while let Some(p) = queue.pop_front() {
        if world.sees_sky(p) {
            return Err(if p == start { Open::Sky } else { Open::Leak(p) });
        }
        room.fires += usize::from(world.at(p) == Some(Block::LitCampfire));
        for side in SIDES {
            let next = p + side;
            let Some(block) = world.at(next) else { return Err(Open::TooBig) };
            if let Some(wall) = Wall::of(block) {
                let outside = world.at(next + side).and_then(Block::snow);
                let layers = match wall {
                    Wall::Ground | Wall::OpenDoor => 0.0,
                    _ => outside.map_or(0.0, |(layers, _)| f32::from(layers)),
                };
                let face = 1.0 / (1.0 + SNOW_INSULATION * layers);
                *room.walls.entry(wall).or_default() += face;
                bare += wall.loss();
                lost += wall.loss() * face;
                if side == IVec3::Y {
                    room.roof_strain = room.roof_strain.max(world.roof_strain(next));
                }
            } else if room.cells.insert(next) {
                if room.cells.len() > MAX_ROOM {
                    return Err(Open::TooBig);
                }
                queue.push_back(next);
            }
        }
    }
    room.kept_by_snow = 1.0 - lost / bare;
    Ok(room)
}

/// How warm it is where the player is, and why.
#[derive(Debug)]
pub struct Heat {
    /// Those with the player or a fire in them. The others are as cold as outdoors soon enough.
    rooms: Vec<Room>,
    /// The player's, in `rooms`, or why they're not in one.
    place: Result<usize, Open>,
    pub outdoors: f32,
    /// What an open fire nearby adds.
    pub fire_warmth: f32,
    pub in_water: bool,
    started: bool,
}

impl Default for Heat {
    fn default() -> Self {
        Self {
            rooms: Vec::new(),
            place: Err(Open::Sky),
            outdoors: 10.0,
            fire_warmth: 0.0,
            in_water: false,
            started: false,
        }
    }
}

impl Heat {
    pub fn room(&self) -> Result<&Room, Open> {
        self.place.map(|i| &self.rooms[i])
    }

    /// The temperature the player feels.
    pub fn felt(&self) -> f32 {
        let air = self.room().map_or(self.outdoors + self.fire_warmth, |room| room.temperature);
        if self.in_water { air.min(4.0) - 12.0 } else { air }
    }

    pub(crate) fn tick(
        &mut self,
        world: &World,
        head: IVec3,
        fires: impl Iterator<Item = IVec3> + Clone,
        // The hour, and how hard it's snowing.
        (hour, snowfall): (f32, f32),
        dt: f32,
    ) {
        self.outdoors = outdoors(hour, head.y as f32, snowfall, world.snow_cover);
        // In a game that was just loaded, rooms have long settled.
        let dt = if std::mem::replace(&mut self.started, true) { dt } else { 1e6 };
        let before = std::mem::take(&mut self.rooms);
        let find = |start: IVec3, rooms: &mut Vec<Room>| {
            if let Some(i) = rooms.iter().position(|r| r.cells.contains(&start)) {
                return Ok(i);
            }
            let mut room = survey(world, start)?;
            // The air that was already in a room keeps its temperature; the rest came from outside.
            let outdoors = outdoors(hour, start.y as f32, snowfall, world.snow_cover);
            let was = |p| before.iter().find(|r: &&Room| r.cells.contains(p)).map_or(outdoors, |r| r.temperature);
            room.temperature = room.cells.iter().map(was).sum::<f32>() / room.cells.len() as f32;
            room.tick(outdoors, dt);
            rooms.push(room);
            Ok(rooms.len() - 1)
        };
        let mut rooms = Vec::new();
        self.place = find(head, &mut rooms);
        for fire in fires.clone().filter(|&f| world.at(f).is_some()) {
            let _ = find(fire, &mut rooms);
        }
        self.rooms = rooms;
        // Only the nearest fire, or a ring of them would do instead of a house.
        let open = fires.filter(|f| !self.rooms.iter().any(|r| r.cells.contains(f)));
        let nearest = open.map(|f| f.as_vec3().distance(head.as_vec3() - glam::Vec3::Y)).fold(f32::MAX, f32::min);
        self.fire_warmth = FIRE_WARMTH * (1.0 - nearest / FIRE_REACH).max(0.0);
    }
}
