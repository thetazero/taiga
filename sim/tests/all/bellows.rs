use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::bellows::BLOWN;
use taiga_sim::engines::Engine;
use taiga_sim::food::CAST_HOLDS;
use taiga_sim::{Block, Input, Item, Metal, Point, RECIPES, Sim, Tool};

const FUEL: f32 = 900.0;

/// A player on flat, open ground, who looks at bellows that are next to a fire. Returns where that is.
fn by_bellows() -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    common::level(&mut sim, feet, 9, -4..12, Block::Dirt);
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    let bellows = feet + IVec3::X * 2;
    sim.world.set(bellows, Block::Bellows);
    let fire = bellows + IVec3::X;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, FUEL);
    sim.entities.me.player.look_at(bellows.as_vec3() + 0.5);
    (sim, fire)
}

/// Clay around an empty room of this size with the fire in its corner, but for where the bellows are.
fn wall_in(sim: &mut Sim, fire: IVec3, size: IVec3) {
    for p in
        (-1..=size.x).flat_map(|x| (-1..=size.y).flat_map(move |y| (-1..=size.z).map(move |z| IVec3::new(x, y, z))))
    {
        let inside = p.cmpge(IVec3::ZERO).all() && p.cmplt(size).all();
        if p != IVec3::ZERO && p != IVec3::NEG_X {
            sim.world.set(fire + p, if inside { Block::Air } else { Block::Clay });
        }
    }
}

fn pass(sim: &mut Sim, seconds: f32, pump: bool) {
    for _ in 0..(seconds * 60.0) as u32 {
        (sim.entities.me.vitals.warmth, sim.entities.me.vitals.food) = (100.0, 100.0);
        sim.tick(&Input { use_held: pump, ..Default::default() });
    }
}

const NUGGET: Item = Item::Nugget(Metal::Copper);
const INGOT: Item = Item::Ingot(Metal::Copper);

/// A forge whose only air is the fire's, with a cast in its wall, and the player at the bellows.
fn at_forge() -> (Sim, IVec3) {
    let (mut sim, fire) = by_bellows();
    wall_in(&mut sim, fire, IVec3::ONE);
    let cast = fire + IVec3::Z;
    sim.world.set(cast, Block::Cast);
    (sim, cast)
}

/// Press the button at a cell, from a few blocks in front of it, and then go back to pump.
fn use_at(sim: &mut Sim, at: IVec3) {
    let before = (sim.entities.me.player.pos, sim.entities.me.player.yaw, sim.entities.me.player.pitch);
    sim.entities.me.player.pos = Point::from(at.as_vec3() + Vec3::new(0.5, 0.0, 3.6));
    sim.entities.me.player.look_at(at.as_vec3() + Vec3::new(0.5, 0.3, 0.5));
    sim.tick(&Input::default());
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
    (sim.entities.me.player.pos, sim.entities.me.player.yaw, sim.entities.me.player.pitch) = before;
}

#[test]
fn copper_melts_in_a_cast_and_cools_into_ingots_for_tools() {
    for (item, count) in [(NUGGET, CAST_HOLDS + 2)] {
        let (mut sim, cast) = at_forge();
        // Logs don't go in there, nor are they put down in front of it.
        let log = Item::Block(Block::SpruceLog);
        sim.entities.me.inventory.add(log, 1);
        use_at(&mut sim, cast);
        assert_eq!((sim.crates.len(), sim.entities.me.inventory.count(log)), (0, 1));
        sim.entities.me.inventory.take(log, 1);
        let melts = count.min(CAST_HOLDS);
        sim.entities.me.inventory.add(item, count);
        use_at(&mut sim, cast);
        assert_eq!((sim.crates[&cast].item, sim.crates[&cast].pile.count()), (item, melts));
        assert_eq!(sim.entities.me.inventory.count(item), count - melts);
        sim.entities.me.inventory.take(item, count - melts);
        // Not without the bellows, which only blow on the fire next to them.
        let fires = [cast - IVec3::Z, cast + IVec3::new(-2, 0, 2)];
        sim.world.set(fires[1], Block::LitCampfire);
        sim.fires.insert(fires[1], FUEL);
        let burned = |sim: &mut Sim, seconds: f32, pump: bool| {
            let before = fires.map(|p| sim.fires[&p]);
            pass(sim, seconds, pump);
            [0, 1].map(|i| (before[i] - sim.fires[&fires[i]]) / seconds)
        };
        assert!(burned(&mut sim, 30.0, false).iter().all(|speed| (speed - 1.0).abs() < 0.01));
        assert_eq!(sim.crates[&cast].item, item);
        let [next, far] = burned(&mut sim, 110.0, true);
        assert!((next - BLOWN).abs() < 0.1 && (far - 1.0).abs() < 0.01, "{next} {far}");
        assert_eq!(fires.map(|p| sim.blown(p)), [1.0, 0.0]);
        assert_eq!(sim.crates[&cast].molten(), Some(Metal::Copper));
        // It's too hot to be taken out.
        use_at(&mut sim, cast);
        assert_eq!((sim.crates[&cast].pile.count(), sim.entities.me.inventory.count(INGOT)), (melts, 0));
        pass(&mut sim, 60.0, false);
        assert_eq!((sim.crates[&cast].molten(), sim.blown(fires[0])), (None, 0.0));
        use_at(&mut sim, cast);
        assert_eq!((sim.crates.len(), sim.entities.me.inventory.count(INGOT)), (0, melts));
        sim.entities.me.inventory.add(Item::Stick, 2);
        let pick = Item::Tool(Tool::Pick, Metal::Copper);
        let recipe = RECIPES.iter().find(|r| r.makes.0 == pick).expect("there's one");
        assert!(sim.entities.me.inventory.craft(recipe));
    }
}

#[test]
fn iron_ingots_make_steel_only_once_an_engine_drives_the_bellows() {
    let (iron, steel) = (Item::Ingot(Metal::Iron), Item::Ingot(Metal::Steel));
    let (mut sim, cast) = at_forge();
    let fire = cast - IVec3::Z;
    sim.entities.me.inventory.add(iron, 3);
    use_at(&mut sim, cast);
    pass(&mut sim, 145.0, true);
    let by_hand = &sim.crates[&cast];
    assert_eq!(
        (by_hand.item, by_hand.molten()),
        (iron, Some(Metal::Iron)),
        "it's hot enough for iron by hand, but not for steel"
    );
    // The fire is down to its last wood by now.
    sim.fires.insert(fire, FUEL);
    let axle = fire - IVec3::X * 2;
    sim.entities.me.player.pos = Point::from(axle.as_vec3() + Vec3::new(0.5, 0.0, 4.5));
    sim.world.set(axle, Block::AxleX);
    sim.world.set(axle - IVec3::X, Block::SmallEngine);
    sim.engines.insert(axle - IVec3::X, Engine::new(IVec3::X, FUEL));
    let seconds = (1..40).find(|_| {
        pass(&mut sim, 1.0, false);
        sim.crates[&cast].molten() == Some(Metal::Steel)
    });
    assert!(seconds.is_some() && sim.fires[&fire] > 0.0, "{seconds:?}");
    let loaded = common::load(&sim.save(), 2).expect("it loads");
    assert_eq!(loaded.crates[&cast], sim.crates[&cast], "it's still as hot");
    sim.world.set(axle, Block::Air);
    pass(&mut sim, 90.0, false);
    use_at(&mut sim, cast);
    assert_eq!(sim.entities.me.inventory.count(steel), 3);
    sim.entities.me.inventory.add(Item::Stick, 2);
    let pick = Item::Tool(Tool::Pick, Metal::Steel);
    assert!(sim.entities.me.inventory.craft(RECIPES.iter().find(|r| r.makes.0 == pick).expect("there's one")));

    // A bigger one doesn't even get half as hot as copper has to.
    wall_in(&mut sim, fire, IVec3::new(4, 3, 4));
    sim.fires.insert(fire, FUEL);
    pass(&mut sim, 60.0, true);
    let big = sim.world.room_temperature(fire).expect("it's a room");
    assert!(big < 1085.0 / 2.0, "{big}");
}
