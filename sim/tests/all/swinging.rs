//! The arm swings while digging, with what's in hand.

use crate::common;
use taiga_sim::{Block, Input, Item};

#[test]
fn digging_swings_what_is_in_hand() {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    let idle = Input::default();
    for _ in 0..60 {
        sim.tick(&idle);
    }
    let below = sim.entities.me.player.pos.floor().as_ivec3() - glam::IVec3::Y;
    sim.world.set(below + glam::IVec3::Y, Block::Air);
    sim.world.set(below, Block::Stone);
    sim.entities.me.player.look(0.0, -2.0);
    sim.entities.me.inventory.add(Item::Stick, 1);
    sim.entities.me.inventory.add(Item::Pick, 1);
    assert_eq!(sim.entities.me.inventory.held(), Some(Item::Stick));
    assert_eq!(sim.entities.me.hands.swing(1.0), 0.0);

    let mut swings = Vec::new();
    for _ in 0..60 {
        sim.tick(&Input { dig: true, ..idle });
        assert_eq!(sim.entities.me.inventory.held(), Some(Item::Stick));
        swings.push(sim.entities.me.hands.swing(1.0));
    }
    assert!(swings.iter().all(|s| (0.0..1.0).contains(s)));
    // Over and over.
    assert!(swings.windows(2).filter(|s| s[1] < s[0]).count() >= 3);

    // It finishes the swing, and then stops.
    for _ in 0..20 {
        sim.tick(&idle);
    }
    assert_eq!(sim.entities.me.hands.swing(1.0), 0.0);
    assert_eq!(sim.entities.me.inventory.held(), Some(Item::Stick));
}
