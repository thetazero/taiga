//! Doors of forges, through which one gets at the fire: see the test for how a forge with one is used.

pub use taiga_matter::forge_doors::*;

#[cfg(test)]
mod tests {
    use crate::made;
    use crate::{Block, Input, Item, Metal, Sim, TICK, TICK_RATE};
    use glam::{IVec3, Vec3};

    /// Look somewhere and click, with nine of this in hand, or nothing.
    fn click(sim: &mut Sim, at: Vec3, held: Option<Item>) {
        sim.entities.me.inventory = Default::default();
        held.into_iter().for_each(|item| _ = sim.entities.me.inventory.add(item, 9));
        // Until the last click is over.
        (0..TICK_RATE as u32 / 2).for_each(|_| sim.tick(&Input::default()));
        sim.entities.me.player.look_at(at);
        sim.tick(&Input { use_held: true, ..Input::default() });
    }

    #[test]
    fn a_forge_with_a_door_is_lit_and_shut_and_melts_copper() {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        let fire = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::NEG_Z * 2;
        for p in (0..27).map(|i| IVec3::new(i % 3, i / 3 % 3, i / 9) - 1) {
            sim.world.set(fire + p, Block::Clay);
        }
        let (door, cast, bellows) = (fire + IVec3::Z, fire + IVec3::X, fire + IVec3::NEG_X);
        let parts = [(fire, Block::Campfire), (door, Block::ForgeDoor), (cast, Block::Cast), (bellows, Block::Bellows)];
        parts.into_iter().for_each(|(p, block)| sim.world.set(p, block));
        // From closer up, the clay over the door is in the way.
        sim.entities.me.player.pos += Vec3::Z * 1.5;

        let middle = |p: IVec3| p.as_vec3() + 0.5;
        click(&mut sim, middle(door), None);
        assert_eq!(sim.world.at(door), Some(Block::OpenForgeDoor));
        (0..5).for_each(|_| click(&mut sim, middle(fire) - Vec3::Y * 0.3, Some(Item::Block(Block::SpruceLog))));
        assert_eq!(sim.world.at(fire), Some(Block::LitCampfire), "it's lit through the door");
        // By its frame.
        click(&mut sim, middle(door) + Vec3::new(0.0, 0.45, 0.5), None);
        assert_eq!(sim.world.at(door), Some(Block::ForgeDoor));

        let melts = (0..(120.0 / TICK) as u32).any(|_| {
            sim.pump(bellows);
            sim.tick(&Input::default());
            sim.temperature(cast) > Metal::Copper.melts_at().unwrap()
        });
        assert!(melts, "{}", sim.temperature(cast));
    }
}
