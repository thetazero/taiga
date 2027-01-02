//! What the game takes for a room, in thermal vision: lines along its edges, what's around it lighter, and a pane in every
//! hole that lets its warmth out.

use crate::far::Vertex;
use glam::{IVec3, Vec3};
use taiga_sim::heat::{Room, lets_air_by, room_around};
use taiga_sim::places::PlaceSet;
use taiga_sim::torus::near;
use taiga_sim::{Point, Sim};

const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
/// How far away the room is shown that someone looks into, in blocks.
const SHOWN: f32 = 32.0;
/// A hole in a wall is at most this wide one way, in blocks. Its pane is where the wall's inside is, to be seen from there.
const WIDE: i32 = 3;
/// How wide the lines are on each side of an edge, and how far all this is from the walls, in blocks.
const LINE: f32 = 0.035;
const OFF: f32 = 0.004;

// How things look: no temperature is like a hole. The last number is how much hides what's behind it.
const WALL: [u8; 4] = [255, 255, 255, 20];
const EDGE: [u8; 4] = [255, 255, 255, 235];
const HOLE: [u8; 4] = [255, 30, 230, 150];

/// The room that the player is in, or else the one that they look into.
pub fn paint(sim: &Sim) -> Vec<Vertex> {
    let looked_into = || {
        let (at, look) = (sim.looked_at(SHOWN)?, sim.entities.me.player.look_direction());
        // Whether anything warms it or not.
        let mut seen = SIDES.iter().filter(|side| side.as_vec3().dot(look) < 0.0);
        seen.find_map(|side| room_around(&sim.world, at + side))
    };
    let room = sim.room().cloned().or_else(looked_into);
    let is_open = |p| sim.world.at(p).is_none_or(lets_air_by);
    room.map_or(Vec::new(), |room| faces(&room, is_open, sim.entities.me.player.pos))
}

/// `is_open` is whether air gets through a block outside: there's a gap over or under a slab, but that's a wall otherwise.
fn faces(room: &Room, is_open: impl Fn(IVec3) -> bool, player: Point) -> Vec<Vertex> {
    let here = player.floor().as_ivec3();
    let is_deep = |&&(p, side): &&(IVec3, IVec3)| is_open(p + side) && is_in_wall(room, p, side);
    // Open doors to other rooms are holes too.
    let doors = room.doors.iter().map(|&(p, beyond)| (p, beyond - p));
    let openings: Vec<_> = room.holes.iter().copied().chain(doors).collect();
    let in_walls: Vec<_> = openings.iter().filter(is_deep).collect();
    let mut cells = room.cells.clone();
    in_walls.iter().for_each(|(p, _)| _ = cells.remove(p));
    let is_hole = |p, side| openings.contains(&(p, side)) || in_walls.contains(&&(p + side, side));
    let (mut walls, mut edges, mut holes) = (Vec::new(), Vec::new(), Vec::new());
    for &p in &cells {
        let at = near(p, here).as_vec3() + 0.5;
        for side in SIDES.into_iter().filter(|side| !cells.contains(&(p + side))) {
            let (out, [a, b]) = (side.as_vec3() * (0.5 - OFF), along(side));
            let middle = at + out;
            let (half_a, half_b) = (a.as_vec3() / 2.0, b.as_vec3() / 2.0);
            if is_hole(p, side) {
                holes.extend(face(middle, half_a, half_b, HOLE));
                continue;
            }
            walls.extend(face(middle, half_a, half_b, WALL));
            for (way, across) in [(a, half_b), (-a, half_b), (b, half_a), (-b, half_a)] {
                if is_edge(&cells, p, side, way) {
                    let line = way.as_vec3() * LINE / 2.0;
                    edges.extend(face(middle + way.as_vec3() / 2.0 - line, line, across, EDGE));
                }
            }
        }
    }
    // In the order in which they go on top of each other.
    walls.into_iter().chain(edges).chain(holes).collect()
}

/// The two ways that a side of a block goes.
fn along(side: IVec3) -> [IVec3; 2] {
    if side.x != 0 {
        [IVec3::Y, IVec3::Z]
    } else if side.y != 0 {
        [IVec3::X, IVec3::Z]
    } else {
        [IVec3::X, IVec3::Y]
    }
}

/// Whether what's on this side of a cell of a room doesn't go on straight that way.
fn is_edge(cells: &PlaceSet<IVec3>, p: IVec3, side: IVec3, way: IVec3) -> bool {
    !cells.contains(&(p + way)) || cells.contains(&(p + way + side))
}

/// Whether a cell that's open on a side is in a wall: it's narrow, and there's a wider place behind it.
fn is_in_wall(room: &Room, p: IVec3, side: IVec3) -> bool {
    let reaches = |p: IVec3, way: IVec3| (1..=WIDE).take_while(|&i| room.cells.contains(&(p + way * i))).count() as i32;
    let width = |p: IVec3, way: IVec3| reaches(p, way) + 1 + reaches(p, -way);
    let is_narrow = |way| width(p, way) <= WIDE.min(width(p - side, way) - 1);
    room.cells.contains(&(p - side)) && along(side).into_iter().any(is_narrow)
}

fn face(middle: Vec3, a: Vec3, b: Vec3, color: [u8; 4]) -> [Vertex; 4] {
    [-a - b, a - b, a + b, b - a].map(|corner| Vertex { pos: (middle + corner).to_array(), color })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many faces there are of each: walls, edges and holes.
    fn count(cells: &[IVec3], holes: &[(IVec3, IVec3)]) -> [usize; 3] {
        count_with(cells, holes, true)
    }

    /// `is_open` is whether they're open, rather than a slab.
    fn count_with(cells: &[IVec3], holes: &[(IVec3, IVec3)], is_open: bool) -> [usize; 3] {
        let mut room = Room::default();
        (room.cells, room.holes) = (cells.iter().copied().collect(), holes.to_vec());
        let faces = faces(&room, |_| is_open, Vec3::ZERO.into());
        [WALL, EDGE, HOLE].map(|color| faces.iter().filter(|v| v.color == color).count() / 4)
    }

    #[test]
    fn a_room_has_lines_only_along_its_edges() {
        assert_eq!(count(&[IVec3::ZERO], &[]), [6, 24, 0], "a cube has 12, each seen on two walls");
        // Its long walls go on straight.
        assert_eq!(count(&[IVec3::ZERO, IVec3::X], &[]), [10, 32, 0]);
    }

    #[test]
    fn a_hole_has_a_pane_instead_of_a_wall() {
        assert_eq!(count(&[IVec3::ZERO], &[(IVec3::ZERO, IVec3::Y)]), [5, 20, 1]);
    }

    #[test]
    fn an_open_door_to_another_room_has_a_pane_too() {
        let mut room = Room::default();
        room.cells.insert(IVec3::ZERO);
        let panes = |room: &Room| {
            let faces = faces(room, |_| true, Vec3::ZERO.into());
            faces.iter().filter(|v| v.color == HOLE).count() / 4
        };
        assert_eq!(panes(&room), 0);
        room.doors.push((IVec3::ZERO, IVec3::X));
        assert_eq!(panes(&room), 1);
    }

    #[test]
    fn the_pane_of_a_hole_in_the_roof_is_level_with_the_ceiling() {
        let room: Vec<_> = (0..25).map(|i| IVec3::new(i / 5, 0, i % 5)).collect();
        let hole = IVec3::new(2, 1, 2);
        let with_hole: Vec<_> = room.iter().copied().chain([hole]).collect();
        let [walls, edges, holes] = count(&room, &[]);
        assert_eq!((count(&with_hole, &[(hole, IVec3::Y)]), holes), ([walls - 1, edges, 1], 0));
    }

    #[test]
    fn the_pane_by_a_slab_is_at_the_wall_under_a_sloped_roof_too() {
        let all = (0..75).map(|i| IVec3::new(i / 15, i % 3, i / 3 % 5));
        // It's lower along the wall.
        let room: Vec<_> = all.filter(|p| p.x < 4 || p.y < 2).collect();
        let [walls, edges, _] = count(&room, &[]);
        // It's at the floor, where the pane has no line.
        assert_eq!(count_with(&room, &[(IVec3::new(4, 0, 2), IVec3::X)], false), [walls - 1, edges - 1, 1]);
    }
}
