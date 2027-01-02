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

    /// The smelter of an old mine, walled off from the rest of it, with the player in its middle. Returns where the fires are.
    fn smelter() -> (Sim, [IVec3; 2]) {
        let mines = crate::mines::near(1, -1600, -7200, 800);
        let mine = mines.first().expect("there's one");
        let floor = mine.find(|b| b == Block::Cast)[0].y;
        let from = mine.chimney.with_y(floor);
        // Its smoke only gathers once all the land that's looked at around it is there.
        let mut sim = made::sim(1, 3);
        sim.animals.spawning = false;
        sim.collapses = false;
        let at = sim.entities.me.player.pos.floor().as_ivec3();
        // Its walls are over the doorways, too.
        let is_wall = |p: &IVec3| mine.find(|b| b.is_bricks()).contains(p);
        let to_wall = |way: IVec3| (4..10).find(|&k| is_wall(&(from + way * k + IVec3::Y * 3))).expect("a wall");
        let half = IVec3::new(to_wall(IVec3::X), 0, to_wall(IVec3::Z));
        let off = |p: IVec3| (p - from).abs();
        let is_in = |p: IVec3| off(p).x <= half.x && off(p).z <= half.z && p.y >= floor - 1;
        for (p, block) in mine.blocks().filter(|(p, _)| is_in(*p)) {
            let is_at_wall = off(p).x == half.x || off(p).z == half.z;
            let is_way = is_at_wall && p.y >= floor && !block.is_solid();
            let is_miner = block.is_bone_heap();
            let block = if is_way {
                Block::StoneBricks
            } else if is_miner {
                Block::Air
            } else {
                block
            };
            sim.world.set(at + p - from, block);
        }
        let fires = [Block::Cast, Block::Retort].map(|b| at + mine.find(|c| c == b)[0] - from - IVec3::X);
        (sim, fires)
    }

    #[test]
    fn copper_melts_in_the_forge_of_an_old_mine() {
        let (mut sim, [fire, _]) = smelter();
        sim.world.set(fire, Block::LitCampfire);
        sim.fires.insert(fire, 900.0);
        let cast = fire + IVec3::X;
        assert_eq!(sim.world.at(cast), Some(Block::Cast));
        let melts = (0..(150.0 / TICK) as u32).any(|_| {
            sim.pump(fire + IVec3::NEG_X);
            sim.tick(&Input::default());
            sim.temperature(cast) > Metal::Copper.melts_at().unwrap()
        });
        assert!(melts, "{}", sim.temperature(cast));
    }

    #[test]
    fn the_chimney_of_an_old_mine_lets_the_smoke_of_open_forges_out() {
        let chokes = |blocked: bool| {
            let (mut sim, fires) = smelter();
            for fire in fires {
                sim.world.set(fire, Block::LitCampfire);
                sim.fires.insert(fire, 900.0);
                let door = [IVec3::Z, IVec3::NEG_Z].map(|to| fire + to).into_iter();
                let door = door.filter_map(|p| Some((p, sim.world.at(p)?.toggled()?))).next().unwrap();
                sim.world.set(door.0, door.1);
            }
            let head = sim.entities.me.player.eye(1.0).floor().as_ivec3();
            if blocked {
                let up = IVec3::new(head.x, fires[0].y, head.z);
                let shaft = (3..9).map(|y| up + IVec3::Y * y).find(|&p| {
                    let around = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
                    around.iter().all(|&way| sim.world.at(p + way).is_some_and(|b| b.is_bricks()))
                });
                sim.world.set(shaft.expect("a chimney"), Block::StoneBricks);
            }
            (0..(250.0 / TICK) as u32).any(|_| {
                sim.tick(&Input::default());
                sim.world.chokes(head)
            })
        };
        assert_eq!([true, false].map(chokes), [true, false], "blocked, and as they built it");
    }
}
