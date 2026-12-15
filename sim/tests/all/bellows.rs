use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::bellows::BLOWN;
use taiga_sim::charcoal::POT_HOLDS;
use taiga_sim::food::CAST_HOLDS;
use taiga_sim::{Block, DAY, Input, Item, Metal, Point, RECIPES, Sim, Tool};

const COPPER_MELTS: f32 = 1085.0;
const FUEL: f32 = 900.0;

/// A player on flat, open ground, who looks at bellows that are next to a fire. Returns where that is.
fn by_bellows() -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
        for y in -4..12 {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
        }
    }
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    let bellows = feet + IVec3::X * 2;
    sim.world.set(bellows, Block::Bellows);
    let fire = bellows + IVec3::X;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, FUEL);
    let to = bellows.as_vec3() + 0.5 - sim.player.eye(1.0);
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.normalize().y.asin());
    (sim, fire)
}

/// Clay around the fire and this many blocks past it, but for the bellows.
fn wall_in(sim: &mut Sim, fire: IVec3, size: IVec3) {
    for p in
        (-1..=size.x).flat_map(|x| (-1..=size.y).flat_map(move |y| (-1..=size.z).map(move |z| IVec3::new(x, y, z))))
    {
        let inside = p.cmpge(IVec3::ZERO).all() && p.cmplt(size).all();
        if !inside && p != IVec3::NEG_X {
            sim.world.set(fire + p, Block::Clay);
        }
    }
}

fn pass(sim: &mut Sim, seconds: f32, pump: bool) {
    for _ in 0..(seconds * 60.0) as u32 {
        (sim.vitals.warmth, sim.vitals.food) = (100.0, 100.0);
        sim.tick(&Input { use_held: pump, ..Default::default() });
    }
}

#[test]
fn a_fire_burns_faster_while_they_are_pumped() {
    let (mut sim, fire) = by_bellows();
    let burned = |sim: &mut Sim, seconds: f32, pump: bool| {
        let before = sim.fires[&fire];
        pass(sim, seconds, pump);
        (before - sim.fires[&fire]) / seconds
    };
    assert!((burned(&mut sim, 5.0, false) - 1.0).abs() < 0.01);
    // Whatever is in hand.
    sim.inventory.add(Item::Block(Block::Planks), 5);
    assert!((burned(&mut sim, 10.0, true) - BLOWN).abs() < 0.1);
    assert_eq!((sim.blown(fire), sim.inventory.count(Item::Block(Block::Planks))), (1.0, 5));
    pass(&mut sim, 2.0, false);
    assert!((0.1..0.9).contains(&sim.blown(fire)));
    pass(&mut sim, 3.0, false);
    assert_eq!(sim.blown(fire), 0.0);
    assert!((burned(&mut sim, 5.0, false) - 1.0).abs() < 0.01);
}

#[test]
fn only_a_fire_next_to_them_does() {
    let (mut sim, fire) = by_bellows();
    let far = fire + IVec3::X;
    sim.world.set(far, Block::LitCampfire);
    sim.fires.insert(far, FUEL);
    pass(&mut sim, 5.0, true);
    assert_eq!((sim.blown(fire), sim.blown(far)), (1.0, 0.0));
}

#[test]
fn an_open_fire_is_felt_more_but_melts_nothing() {
    let (mut sim, fire) = by_bellows();
    // At night, as the sun is felt too.
    sim.time = DAY;
    pass(&mut sim, 1.0, false);
    assert_eq!(sim.heat.here.radiation, 0.0, "the bellows are in between");
    // Next to them, looking at their side.
    let beside = fire + IVec3::new(0, 0, 2);
    sim.player.pos = Point::from(beside.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    let to = (fire - IVec3::X).as_vec3() + 0.5 - sim.player.eye(1.0);
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.normalize().y.asin());
    pass(&mut sim, 1.0, false);
    let before = sim.heat.here.radiation;
    pass(&mut sim, 5.0, true);
    let pumped = sim.heat.here.radiation;
    assert!((pumped / before - BLOWN).abs() < 0.1, "{before} {pumped}");
    assert_eq!(sim.heat.air(), sim.heat.here.outdoors);
}

/// Nothing is made to come out like this.
#[test]
fn only_a_small_forge_with_them_melts_copper() {
    let gets = |size: IVec3, pump: bool| {
        let (mut sim, fire) = by_bellows();
        wall_in(&mut sim, fire, size);
        pass(&mut sim, 60.0, pump);
        sim.heat.room_temperature(fire).expect("it's a room")
    };
    let (small, big) = (IVec3::new(2, 1, 1), IVec3::new(4, 3, 4));
    let all = [gets(small, true), gets(small, false), gets(big, true)];
    assert!(all[0] > COPPER_MELTS && all[1] < COPPER_MELTS && all[2] < COPPER_MELTS / 2.0, "{all:?}");
}

const NUGGET: Item = Item::Nugget(Metal::Copper);
const INGOT: Item = Item::Ingot(Metal::Copper);

/// A forge with a cast or a pot in it, open at the front of that, and the player there.
fn at_forge(with: Block) -> (Sim, IVec3, IVec3) {
    let (mut sim, fire) = by_bellows();
    wall_in(&mut sim, fire, IVec3::new(2, 1, 1));
    let (cast, front) = (fire + IVec3::X, fire + IVec3::new(1, 0, 1));
    sim.world.set(cast, with);
    sim.world.set(front, Block::Air);
    (sim, cast, front)
}

/// Press the button at a cell, from a few blocks in front of it, and then go back to pump.
fn use_at(sim: &mut Sim, at: IVec3) {
    let before = (sim.player.pos, sim.player.yaw, sim.player.pitch);
    sim.player.pos = Point::from(at.as_vec3() + Vec3::new(0.5, 0.0, 3.6));
    let to = at.as_vec3() + Vec3::new(0.5, 0.3, 0.5) - sim.player.eye(1.0);
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.normalize().y.asin());
    sim.tick(&Input::default());
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
    (sim.player.pos, sim.player.yaw, sim.player.pitch) = before;
}

#[test]
fn copper_melts_in_a_cast_and_cools_into_ingots_for_tools() {
    for (item, count) in [(NUGGET, CAST_HOLDS + 2), (Item::Block(Block::CopperOre), 3)] {
        let (mut sim, cast, front) = at_forge(Block::Cast);
        let melts = count.min(CAST_HOLDS);
        sim.inventory.add(item, count);
        use_at(&mut sim, cast);
        assert_eq!((sim.crates[&cast].item, sim.crates[&cast].pile.count()), (item, melts));
        assert_eq!(sim.inventory.count(item), count - melts);
        sim.inventory.take(item, count - melts);
        sim.world.set(front, Block::Clay);
        // Not without the bellows.
        pass(&mut sim, 60.0, false);
        assert_eq!(sim.crates[&cast].item, item);
        pass(&mut sim, 60.0, true);
        assert_eq!(sim.crates[&cast].molten(), Some(Metal::Copper));
        // It's too hot to be taken out.
        sim.world.set(front, Block::Air);
        use_at(&mut sim, cast);
        assert_eq!((sim.crates[&cast].pile.count(), sim.inventory.count(INGOT)), (melts, 0));
        pass(&mut sim, 30.0, false);
        assert_eq!(sim.crates[&cast].molten(), None);
        use_at(&mut sim, cast);
        assert_eq!((sim.crates.len(), sim.inventory.count(INGOT)), (0, melts));
        sim.inventory.add(Item::Stick, 2);
        let pick = Item::Tool(Tool::Pick, Metal::Copper);
        let recipe = RECIPES.iter().find(|r| r.makes.0 == pick).expect("there's one");
        assert!(sim.inventory.craft(recipe));
    }
}

#[test]
fn only_what_melts_goes_in_a_cast() {
    for item in [Item::Rock, INGOT, Item::Nugget(Metal::Titanium), Item::Block(Block::SpruceLog)] {
        let (mut sim, cast, _) = at_forge(Block::Cast);
        sim.inventory.add(item, 1);
        use_at(&mut sim, cast);
        assert_eq!((sim.crates.len(), sim.inventory.count(item)), (0, 1), "{item:?}");
    }
}

/// With the forge closed, pump for a minute, then open it and let it cool.
fn forge(sim: &mut Sim, front: IVec3) {
    sim.world.set(front, Block::Clay);
    pass(sim, 60.0, true);
    sim.world.set(front, Block::Air);
    pass(sim, 30.0, false);
}

#[test]
fn logs_make_charcoal_in_a_pot_and_that_makes_iron_of_ore() {
    let (logs, ore) = (Item::Block(Block::SpruceLog), Item::Block(Block::IronOre));
    let (mut sim, at, front) = at_forge(Block::Pot);
    sim.inventory.add(logs, POT_HOLDS + 1);
    use_at(&mut sim, at);
    assert_eq!(sim.inventory.count(logs), 1);
    sim.inventory.take(logs, 1);
    forge(&mut sim, front);
    use_at(&mut sim, at);
    let charcoal = sim.inventory.count(Item::Charcoal);
    assert!(charcoal >= CAST_HOLDS && sim.crates[&at].item == Item::Charcoal, "{charcoal}");

    let ingot = Item::Ingot(Metal::Iron);
    sim.crates.clear();
    sim.world.set(at, Block::Cast);
    // Not without charcoal.
    let left = sim.inventory.count(Item::Charcoal);
    sim.inventory.take(Item::Charcoal, left);
    sim.inventory.add(ore, 3);
    use_at(&mut sim, at);
    forge(&mut sim, front);
    assert_eq!((sim.crates[&at].item, sim.crates[&at].pile.count()), (ore, 3));
    sim.inventory.add(Item::Charcoal, left);
    use_at(&mut sim, at);
    assert_eq!((sim.crates[&at].charcoal, sim.inventory.count(Item::Charcoal)), (CAST_HOLDS, left - CAST_HOLDS));
    assert_eq!(common::load(&sim.save(), 2).expect("it loads").crates[&at].charcoal, CAST_HOLDS);
    sim.inventory.take(Item::Charcoal, left - CAST_HOLDS);
    forge(&mut sim, front);
    use_at(&mut sim, at);
    assert_eq!(sim.inventory.count(ingot), 3);
    // What wasn't needed is still there.
    assert_eq!((sim.crates[&at].item, sim.crates[&at].pile.count()), (Item::Charcoal, CAST_HOLDS - 3));
    sim.inventory.add(Item::Stick, 2);
    let pick = Item::Tool(Tool::Pick, Metal::Iron);
    assert!(sim.inventory.craft(RECIPES.iter().find(|r| r.makes.0 == pick).expect("there's one")));
}

#[test]
fn iron_ingots_make_steel_in_the_same_forge_after_minutes_of_pumping() {
    let (iron, steel) = (Item::Ingot(Metal::Iron), Item::Ingot(Metal::Steel));
    let (mut sim, cast, front) = at_forge(Block::Cast);
    sim.inventory.add(iron, 3);
    use_at(&mut sim, cast);
    forge(&mut sim, front);
    assert_eq!(sim.crates[&cast].item, iron, "that's enough for iron, but not for steel");
    sim.world.set(front, Block::Clay);
    let minutes = (1..=8).find(|_| {
        // It burns for longer than it's fed for here.
        sim.fires.values_mut().for_each(|left| *left = FUEL);
        pass(&mut sim, 60.0, true);
        sim.crates[&cast].molten() == Some(Metal::Steel)
    });
    assert!(minutes.is_some_and(|m| m > 1), "{minutes:?}");
    let loaded = common::load(&sim.save(), 2).expect("it loads");
    assert_eq!(loaded.crates[&cast], sim.crates[&cast], "it's still as hot");
    sim.world.set(front, Block::Air);
    pass(&mut sim, 30.0, false);
    use_at(&mut sim, cast);
    assert_eq!(sim.inventory.count(steel), 3);
    sim.inventory.add(Item::Stick, 2);
    let pick = Item::Tool(Tool::Pick, Metal::Steel);
    assert!(sim.inventory.craft(RECIPES.iter().find(|r| r.makes.0 == pick).expect("there's one")));
}
