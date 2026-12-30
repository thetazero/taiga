//! What players would build, and whether it's a room: shelters that should be, and other things that shouldn't.
//!
//! They were built in a world without looking at how rooms are found, for #1646, so don't change one to make its test pass. Each is
//! a script in `shelters/`, and next to it, the schematic that `taiga edit --seed 1 --script FILE` exports, run in that folder:
//! what's built, and the land around it.

use super::Room;
use crate::made;
use crate::save::Schematic;
use glam::IVec3;

/// Where one would be in it, from the lowest corner of the schematic.
const INSIDE: IVec3 = IVec3::new(16, 8, 16);
/// High up, where nothing else is around.
const CORNER: IVec3 = IVec3::new(0, 200, 0);

fn is_room(schematic: &[u8]) -> bool {
    let mut sim = made::sim(1, 1);
    let schematic = Schematic::from_bytes(schematic).expect("it can be read");
    let gone = sim.paste(&schematic, CORNER, 0, &[]).expect("it fits");
    assert!(gone.is_empty(), "these blocks are no longer in the game: {gone:?}");
    Room::around(&sim.world, CORNER + INSIDE).is_some()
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
    #[ignore = "known failure: air gets out under its walls, through the thin snow that they stand on"]
    snow_hut = "snow-hut", true;
    pit_house = "pit-house", true;
    thatched_a_frame = "thatched-a-frame", true;
    reed_hut = "reed-hut", true;
    #[ignore = "known failure: it's closed, but 552 blocks big, and a room is at most 512"]
    walled_off_cave = "walled-off-cave", true;
    boulder_lean_to = "boulder-lean-to", true;
    #[ignore = "known failure: it goes on through the way in, as it counts as indoors under the trees around it"]
    bough_shelter = "bough-shelter", true;
    bog_house_door_open = "bog-house-door-open", true;
    driftwood_hut_without_corners = "driftwood-hut-without-corners", true;
    ice_house = "ice-house", true;
    summit_bivouac = "summit-bivouac", true;
    #[ignore = "known failure: it goes on through the holes to look out of, as it counts as indoors between the trees"]
    treehouse = "treehouse", true;
    hole_for_one_night = "hole-for-one-night", true;
    // Not rooms.
    lean_to = "lean-to", false;
    roof_on_posts = "roof-on-posts", false;
    #[ignore = "known failure: it's a room without a roof"]
    palisade = "palisade", false;
    covered_pen = "covered-pen", false;
    ledge_under_a_cliff = "ledge-under-a-cliff", false;
    #[ignore = "known failure: it's a room, though both ends are wide open"]
    covered_bridge = "covered-bridge", false;
    #[ignore = "known failure: it's a room without a roof"]
    open_pit = "open-pit", false;
    ruin = "ruin", false;
    colonnade = "colonnade", false;
    #[ignore = "known failure: it's a room without one of its walls"]
    three_sided_stall = "three-sided-stall", false;
}
