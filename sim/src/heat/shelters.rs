//! What players would build, and whether it's a room: shelters that should be, and other things that shouldn't.
//!
//! They were built in a world without looking at how rooms are found, for #1646, so don't change one to make its test pass. Each is
//! a script in `shelters/`, and next to it, the schematic that `shelters/build.sh` made with it: what's built, and the land
//! around it.

use super::{Room, lets_air_by, room_around};
use crate::save::Schematic;
use crate::{Block, Sim, World, made};
use glam::IVec3;

/// Where one would be in it, from the lowest corner of the schematic, or on the snow that fell in there.
const INSIDE: IVec3 = IVec3::new(16, 8, 16);
/// High up, where nothing else is around.
const CORNER: IVec3 = IVec3::new(0, 200, 0);

fn paste(schematic: &[u8]) -> Sim {
    let mut sim = made::sim(1, 1);
    let schematic = Schematic::from_bytes(schematic).expect("it can be read");
    let gone = sim.paste(&schematic, CORNER, 0, &[]).expect("it fits");
    assert!(gone.is_empty(), "these blocks are no longer in the game: {gone:?}");
    sim
}

fn room(world: &World) -> Option<Room> {
    let inside = (0..2).map(|y| CORNER + INSIDE + IVec3::Y * y);
    inside.filter(|&p| world.at(p).is_some_and(lets_air_by)).find_map(|p| room_around(world, p))
}

fn is_room(schematic: &[u8]) -> bool {
    let mut world = paste(schematic).around.world;
    let Some(found) = room(&world) else { return false };
    for &p in &found.cells {
        let same = room_around(&world, p).is_some_and(|other| other.cells == found.cells);
        assert!(same, "it's another room from {p}");
    }
    // It stays one with a shell around it, with a doorway in that, and a hole in its roof.
    let first = found.cells.iter().copied().reduce(IVec3::min).expect("it has cells") - 5;
    let last = found.cells.iter().copied().reduce(IVec3::max).expect("it has cells") + 5;
    let doorway = [IVec3::new(first.x, first.y + 5, first.z + 5), IVec3::new(first.x + 5, last.y, first.z + 5)];
    let mut built = paste(schematic).around.world;
    for (x, y) in (first.x..=last.x).flat_map(|x| (first.y..=last.y).map(move |y| (x, y))) {
        for p in (first.z..=last.z).map(|z| IVec3::new(x, y, z)) {
            let is_shell = p.cmpeq(first).any() || p.cmpeq(last).any();
            if is_shell && built.at(p).is_some_and(lets_air_by) && !doorway.contains(&p) {
                built.set(p, Block::Planks);
            }
        }
    }
    assert!(room(&built).is_some(), "it's no room with a shell around it");
    // And with its holes plugged, one after another.
    for (p, side) in found.holes {
        world.set(p + side, Block::Planks);
        assert!(room(&world).is_some(), "it's no room with {p} plugged");
    }
    true
}

/// Those that the game gets wrong are ignored, as known failures. Once one is fixed, take that away.
macro_rules! shelters {
    ($($(#[$known:meta])* $test:ident = $file:literal, $is_room:literal;)*) => {
        $(
            #[test]
            $(#[$known])*
            fn $test() {
                assert_eq!(is_room(include_bytes!(concat!("shelters/", $file, ".schematic"))), $is_room);
            }
        )*
    };
}

shelters! {
    // Shelters.
    dugout = "dugout", true;
    log_cabin = "log-cabin", true;
    snow_hut = "snow-hut", true;
    pit_house = "pit-house", true;
    thatched_a_frame = "thatched-a-frame", true;
    reed_hut = "reed-hut", true;
    #[ignore = "known failure: it's closed, but 552 blocks big, and a room is at most 512"]
    walled_off_cave = "walled-off-cave", true;
    boulder_lean_to = "boulder-lean-to", true;
    bough_shelter = "bough-shelter", true;
    bog_house_door_open = "bog-house-door-open", true;
    driftwood_hut_without_corners = "driftwood-hut-without-corners", true;
    ice_house = "ice-house", true;
    summit_bivouac = "summit-bivouac", true;
    treehouse = "treehouse", true;
    hole_for_one_night = "hole-for-one-night", true;
    // Not rooms.
    lean_to = "lean-to", false;
    roof_on_posts = "roof-on-posts", false;
    palisade = "palisade", false;
    covered_pen = "covered-pen", false;
    ledge_under_a_cliff = "ledge-under-a-cliff", false;
    covered_bridge = "covered-bridge", false;
    open_pit = "open-pit", false;
    ruin = "ruin", false;
    colonnade = "colonnade", false;
    three_sided_stall = "three-sided-stall", false;
}
