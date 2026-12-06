//! The arm swings while digging, with the tool that does it.

use taiga_sim::{Block, Input, Item, Sim};

#[test]
fn digging_swings_the_tool_for_it() {
    let mut sim = Sim::new(1, 4);
    sim.animals.spawning = false;
    let idle = Input::default();
    for _ in 0..60 {
        sim.tick(&idle);
    }
    let below = sim.player.pos.floor().as_ivec3() - glam::IVec3::Y;
    sim.world.set(below + glam::IVec3::Y, Block::Air);
    sim.world.set(below, Block::Stone);
    sim.player.look(0.0, -2.0);
    sim.inventory.add(Item::Stick, 1);
    sim.inventory.add(Item::Pick, 1);
    assert_eq!(sim.in_hand(), Some(Item::Stick));
    assert_eq!(sim.hands.swing(1.0), 0.0);

    let mut swings = Vec::new();
    for _ in 0..60 {
        sim.tick(&Input { dig: true, ..idle });
        assert_eq!(sim.in_hand(), Some(Item::Pick));
        swings.push(sim.hands.swing(1.0));
    }
    assert!(swings.iter().all(|s| (0.0..1.0).contains(s)));
    // Over and over.
    assert!(swings.windows(2).filter(|s| s[1] < s[0]).count() >= 3);

    // It finishes the swing, and then it's what's selected again.
    for _ in 0..20 {
        sim.tick(&idle);
    }
    assert_eq!(sim.hands.swing(1.0), 0.0);
    assert_eq!(sim.in_hand(), Some(Item::Stick));
}
