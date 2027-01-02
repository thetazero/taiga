//! All that burns: campfires, steam engines, locomotives, torches and candles. Whatever fires do to something goes by this: their
//! heat, the smoke in rooms and past racks, what animals fear, what calms bees, and how they're drawn.

use crate::engines::Engine;
use crate::heat::{FIRE_HEAT, TORCH_HEAT, Warm, lets_air_by};
use crate::paths::center;
use crate::shape::torch_foot;
use crate::torches::TorchKind;
use crate::torus::off;
use crate::trains::ENGINE;
use crate::{Block, FADES, Item, Players, Point, Setting, Sim, Sled, Turn, World};
use glam::{IVec3, Vec3};
use taiga_matter::embers;

/// How much heat an ember lantern gives off, per second, for as long as it's there: a lot less than a campfire, but it needs no
/// wood.
const EMBER_HEAT: f32 = 3.0 * TORCH_HEAT;
/// How high over their feet someone holds a torch or a lantern: up next to the head.
const HELD: f32 = 1.5;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Burns {
    Campfire,
    Engine,
    Locomotive,
    /// On the ground, on a wall or on a table.
    Torch(TorchKind),
    /// In someone's hand.
    Held(TorchKind),
    /// An ember lantern, placed or in someone's hand. It's as strong as ever.
    Lantern,
}

/// Something that burns, or a campfire that's down to coals.
#[derive(Clone, Copy, Debug)]
pub struct Fire {
    pub what: Burns,
    /// The cell that it's in.
    pub pos: IVec3,
    /// Where its heat radiates from, which for torches is their tip.
    pub at: Point,
    /// The middle of the bottom of what burns, or of who holds it.
    pub(crate) bottom: Point,
    /// The cell that its smoke comes out into: its own, or the one with the chimney.
    pub smokes: IVec3,
    /// How high its flames are, 0 to 1. Coals have none.
    pub flames: f32,
    /// Whether its block is loaded, and burns. Torches also go on burning where it isn't, but aren't drawn there.
    pub is_there: bool,
    /// How much heat it gives off, per second.
    pub(crate) heat: f32,
    /// How much smoke it makes, next to a campfire.
    pub smoke: f32,
}

impl Fire {
    /// Whether it's more than a torch, a candle or a lantern.
    pub(crate) fn is_big(&self) -> bool {
        !matches!(self.what, Burns::Torch(_) | Burns::Held(_) | Burns::Lantern)
    }

    /// Whether wolves and bears stay away from it. The flame of a candle is too small, and coals have none.
    pub(crate) fn scares(&self) -> bool {
        self.flames > 0.0
            && match self.what {
                Burns::Torch(kind) | Burns::Held(kind) => kind == TorchKind::Torch,
                _ => true,
            }
    }

    /// How far its smoke has risen when it gets as high as a place, if it's big enough for that to matter outdoors, and how
    /// far to the side of that the place is. What's beside where it comes out gets none, as it rises past that.
    pub(crate) fn smoke_to(&self, p: IVec3) -> Option<(i32, i32)> {
        let up = off(p, self.smokes);
        let aside = up.x.abs().max(up.z.abs());
        let gets_there = up.y > 0 || up == IVec3::ZERO;
        (self.is_big() && self.smoke > 0.0 && gets_there).then_some((up.y, aside))
    }

    /// Whether its smoke rises to a place no higher than this over it, with nothing in the way.
    pub(crate) fn smokes_past(&self, world: &World, p: IVec3, high: i32) -> bool {
        let free = |y| world.at(p - IVec3::Y * y).is_some_and(lets_air_by);
        self.smoke_to(p).is_some_and(|(up, aside)| aside == 0 && up <= high && (1..up).all(free))
    }
}

/// What becomes of a campfire's heat.
#[derive(Clone, Copy)]
pub(crate) struct Ember {
    /// How hot the fire is itself, in degrees.
    temperature: f32,
    /// The heat that it gives off, per second.
    gives: f32,
}

impl From<Fire> for Warm {
    fn from(fire: Fire) -> Self {
        Self { pos: fire.pos, heat: fire.heat, flame: Some(fire.at), smoke: fire.smoke, in_burrow: false, waits: false }
    }
}

impl Sim {
    /// All that burns, and coals.
    pub fn all_fires(&self) -> impl Iterator<Item = Fire> {
        self.fires_with(&self.entities.me, &self.entities.sleds)
    }
}

impl Turn<'_> {
    pub(crate) fn all_fires(&self) -> impl Iterator<Item = Fire> {
        self.fires_with(self.entities.me, self.entities.sleds)
    }
}

impl Setting {
    /// All that burns, also what these have.
    fn fires_with(&self, players: &Players, sleds: &[Sled]) -> impl Iterator<Item = Fire> {
        let campfires = self.fires.keys().map(|&p| self.campfire(p));
        let engines =
            self.engines.iter().filter(|(_, engine)| engine.burns()).map(|(&p, engine)| self.engine(p, engine));
        let torches = self.all_torches(players);
        campfires.chain(engines).chain(Self::locomotives(sleds)).chain(torches).chain(self.lanterns(players))
    }
}

impl Setting {
    /// One that smokes from its own cell, and has its flames in the middle of that.
    fn fire_in(what: Burns, pos: IVec3) -> Fire {
        let at = Point::from(pos.as_vec3() + 0.5);
        Fire { what, pos, at, bottom: center(pos), smokes: pos, flames: 1.0, is_there: true, heat: 0.0, smoke: 0.0 }
    }

    fn campfire(&self, p: IVec3) -> Fire {
        let (burns, flames) = (self.burns(p), self.flames(p));
        let block = self.world.at(p);
        let is_there = block.is_some_and(Block::has_flames);
        // Where it isn't loaded, it warms nothing. Once it's as hot as it gets, it gives off all it gets.
        let heat = self.burns_with(p).map_or(0.0, |burns| self.embers.get(&p).map_or(burns, |ember| ember.gives));
        let smoke = if flames > 0.0 { burns } else { 0.0 };
        Fire { flames, is_there, heat, smoke, ..Self::fire_in(Burns::Campfire, p) }
    }

    /// The heat that a campfire gets from what burns in it, per second.
    fn burns_with(&self, p: IVec3) -> Option<f32> {
        self.world.at(p).map(|block| FIRE_HEAT * self.burns(p) * block.fire()).filter(|&heat| heat > 0.0)
    }
}

impl Sim {
    /// How hot a campfire is itself, if there's one. One that was just lit or loaded is as hot as it gets.
    pub(crate) fn fire_temperature(&self, p: IVec3) -> Option<f32> {
        let burns = self.burns_with(p)?;
        Some(self.embers.get(&p).map_or_else(|| embers::settled(burns, self.temperature(p)), |ember| ember.temperature))
    }

    /// How hot the flame of a torch or a candle is that stands there, or on a table there: as that of a campfire is that burns
    /// as well. They're so small that they're always as hot as they get.
    pub(crate) fn flame_temperature(&self, p: IVec3) -> Option<f32> {
        let flame = self
            .all_torches(&self.entities.me)
            .filter(|f| f.pos == p && matches!(f.what, Burns::Torch(_)))
            .map(|f| f.flames);
        flame.reduce(f32::max).map(|flame| embers::settled(FIRE_HEAT * flame, self.temperature(p)))
    }

    /// Let campfires get hotter or colder.
    pub(crate) fn heat_fires(&mut self, dt: f32) {
        let after = |&p: &IVec3| {
            let air = self.temperature(p);
            let temperature = embers::after(self.fire_temperature(p)?, self.burns_with(p)?, air, dt);
            Some((p, Ember { temperature, gives: embers::gives(temperature, air) }))
        };
        self.embers = self.fires.keys().filter_map(after).collect();
    }
}

impl Setting {
    fn engine(&self, p: IVec3, engine: &Engine) -> Fire {
        let fire = Fire { flames: (engine.fuel / FADES).min(1.0), ..Self::fire_in(Burns::Engine, p) };
        // Where it isn't loaded, nobody knows how big it is.
        let Some(size) = self.world.at(p).and_then(Block::engine) else { return fire };
        let chimney = p + size.chimney(engine.way);
        let is_free = self.world.at(chimney).is_some_and(lets_air_by);
        Fire { smokes: if is_free { chimney } else { p }, heat: engine.heat(size), smoke: size.burns(), ..fire }
    }
}

impl Setting {
    fn locomotives(sleds: &[Sled]) -> impl Iterator<Item = Fire> {
        let lit = sleds.iter().filter_map(|sled| Some((sled, sled.motor.filter(|motor| motor.burns())?)));
        lit.map(|(sled, motor)| Fire {
            smokes: sled.chimney(1.0).floor().as_ivec3(),
            flames: (motor.fuel / FADES).min(1.0),
            heat: motor.heat(),
            smoke: ENGINE.burns(),
            ..Self::fire_in(Burns::Locomotive, sled.cell())
        })
    }

    /// Torches and candles that are lit.
    fn all_torches(&self, players: &Players) -> impl Iterator<Item = Fire> {
        let of = |what, kind: TorchKind, pos, at, flames| {
            let (heat, smoke) = (kind.heat() * flames, kind.smoke() * flames);
            Fire { at, flames, heat, smoke, ..Self::fire_in(what, pos) }
        };
        let placed = self.torches.iter().filter(|(_, torch)| torch.lit).map(move |(&p, torch)| {
            let block = self.world.at(p).and_then(Block::torch);
            let tip = block.map(torch_foot).map_or(Vec3::splat(0.5), |foot| foot + Vec3::Y * torch.kind.tip());
            let fire = of(Burns::Torch(torch.kind), torch.kind, p, Point::from(p.as_vec3() + tip), torch.flame());
            Fire { is_there: block.is_some_and(|b| b.lit), ..fire }
        });
        let on_tables = self.candles_on_tables().filter(|(.., candle)| candle.lit).map(move |(p, foot, candle)| {
            let tip = Point::from(foot + candle.kind.aside() + Vec3::Y * candle.kind.tip());
            of(Burns::Torch(candle.kind), candle.kind, p, tip, candle.flame())
        });
        let held = players.those_up().flat_map(move |someone| {
            let feet = someone.player.pos;
            let lit = TorchKind::ALL.into_iter().map(move |kind| (kind, someone.inventory.flame(kind)));
            lit.filter(|(_, flames)| *flames > 0.0).map(move |(kind, flames)| {
                let at = feet + Vec3::Y * HELD;
                Fire { bottom: feet, ..of(Burns::Held(kind), kind, someone.player.head(), at, flames) }
            })
        });
        placed.chain(on_tables).chain(held)
    }

    /// Ember lanterns. They don't smoke.
    fn lanterns(&self, players: &Players) -> impl Iterator<Item = Fire> {
        let one = |pos| Fire { heat: EMBER_HEAT, ..Self::fire_in(Burns::Lantern, pos) };
        let held = players.those_up().filter(|who| who.inventory.holds(Item::Block(Block::EmberLantern)));
        let held = held.map(move |who| {
            let feet = who.player.pos;
            Fire { bottom: feet, at: feet + Vec3::Y * HELD, ..one(who.player.head()) }
        });
        self.world.embers.iter().map(move |&p| one(p)).chain(held)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::bellows::{BLOWN, Blow, SETTLES};
    use crate::block::EngineSize;
    use crate::heat::PLAYER_HEAT;
    use crate::sleds::SledKind;
    use crate::torches::Placed;
    use crate::trains::Motor;
    use crate::{Animal, COALS, Sled, made};

    /// High up, where there's only air.
    const AT: IVec3 = IVec3::new(4, 300, 4);

    fn with_engine(size: EngineSize, fuel: f32) -> Sim {
        let mut sim = made::sim(1, 1);
        sim.put_engine(AT, size, Engine::new(IVec3::Z, fuel));
        sim
    }

    fn with_locomotive(fuel: f32) -> Sim {
        let mut sim = made::sim(1, 1);
        let mut car = Sled::at(AT.as_vec3() + 0.5, 0.0);
        (car.kind, car.motor) = (SledKind::EngineCar, Some(Motor::new(fuel)));
        sim.entities.sleds.push(car);
        sim
    }

    fn with_campfire(fuel: f32) -> Sim {
        let mut sim = made::sim(1, 1);
        sim.world.set(AT, Block::of_fire(fuel));
        sim.fires.insert(AT, fuel);
        sim
    }

    #[test]
    fn animals_bees_and_racks_agree_on_what_burns() {
        let engines = |fuel| EngineSize::ALL.map(|size| with_engine(size, fuel));
        let of = |fuel| engines(fuel).into_iter().chain([with_locomotive(fuel)]);
        let lit = of(100.0).chain([with_campfire(100.0)]).map(|sim| (sim, true));
        let out = of(0.0).chain([with_campfire(-COALS / 4.0)]).map(|sim| (sim, false));
        for (i, (mut sim, burns)) in lit.chain(out).enumerate() {
            let fires: Vec<_> = sim.all_fires().collect();
            let over = fires.first().map_or(AT, |fire| fire.smokes) + IVec3::Y * 2;
            assert_eq!(sim.burning().count(), usize::from(burns), "{i}");
            assert_eq!(sim.turn().is_smoked(over), burns, "{i}");
            assert_eq!(sim.world.smoke_passing(&fires, over) > 0.0, burns, "{i}");
        }
    }

    #[test]
    fn smoke_of_engines_comes_out_of_their_chimney() {
        for size in EngineSize::ALL {
            let mut sim = with_engine(size, 100.0);
            let gets_to = |sim: &Sim, p| sim.all_fires().next().unwrap().smokes_past(&sim.world, p, 4);
            let chimney = sim.all_fires().next().unwrap().smokes;
            assert!(sim.engine_at(chimney - IVec3::Y).is_some(), "{size:?}: it's right over the engine");
            assert_eq!(sim.world.at(chimney), Some(Block::Air), "{size:?}");
            assert!(gets_to(&sim, chimney) && gets_to(&sim, chimney + IVec3::Y * 4));
            assert!(!gets_to(&sim, chimney + IVec3::Y * 5) && !gets_to(&sim, chimney + IVec3::X));
            assert!(
                !sim.turn().is_smoked(chimney + IVec3::X) && sim.turn().is_smoked(chimney + IVec3::new(1, 1, 0)),
                "it rises past"
            );
            sim.world.set(chimney + IVec3::Y, Block::Planks);
            assert!(!gets_to(&sim, chimney + IVec3::Y * 2), "something's in the way");
        }
    }

    #[test]
    fn what_burns_is_only_there_with_its_block() {
        let is_there = |sim: &Sim| sim.all_fires().map(|fire| fire.is_there).collect::<Vec<_>>();
        let mut campfire = with_campfire(100.0);
        let mut torch = made::sim(1, 1);
        torch.world.set(AT, Block::LitTorch);
        torch.torches.insert(AT, Placed { kind: TorchKind::Torch, left: 100.0, lit: true });
        for sim in [&mut campfire, &mut torch] {
            assert_eq!(is_there(sim), [true]);
            sim.world.set(AT, Block::Air);
            assert_eq!(is_there(sim), [false]);
        }
        torch.torches.get_mut(&AT).unwrap().lit = false;
        assert_eq!(torch.all_fires().count(), 0);
    }

    #[test]
    fn an_ember_lantern_warms_and_scares_wherever_it_is_without_smoke() {
        let mut sim = made::sim(1, 1);
        assert_eq!(sim.all_fires().count(), 0);
        sim.entities.me.inventory.add(Item::Block(Block::EmberLantern), 1);
        let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::X * 2;
        sim.world.set(p, Block::EmberLantern);
        assert!(sim.all_fires().all(|f| f.scares() && !f.is_big() && f.smoke == 0.0 && f.heat > TORCH_HEAT));
        assert_eq!((sim.all_fires().count(), sim.all_fires().filter(|f| f.pos == p).count()), (2, 1));
        sim.world.set(p, Block::Air);
        assert_eq!(sim.all_fires().count(), 1);
    }

    #[test]
    fn torches_scare_and_only_tallow_smokes_but_not_enough_for_racks_and_bees() {
        for kind in TorchKind::ALL {
            let mut sim = made::sim(1, 1);
            sim.entities.me.inventory.add(kind.item(true), 1);
            let fire = sim.all_fires().next().expect("it's in hand");
            assert!(fire.what == Burns::Held(kind) && fire.heat > 0.0, "{kind:?}");
            assert_eq!((fire.scares(), fire.smoke > 0.0), (kind == TorchKind::Torch, kind == TorchKind::Tallow));
            assert_eq!(fire.smoke_to(fire.pos + IVec3::Y), None);
            sim.entities.me.inventory.douse_torches();
            assert_eq!(sim.all_fires().count(), 0);
            sim.entities.animals = [Kind::Deer, Kind::Perch].map(|kind| Animal::at(kind, AT.as_vec3())).into();
            let warm: Vec<_> = sim.warm().map(|warm| warm.heat).collect();
            assert_eq!(warm, [PLAYER_HEAT, Kind::Deer.heat()], "but no fish");
        }
    }

    #[test]
    fn fires_warm_more_than_torches_and_those_more_than_bodies() {
        let [hare, deer] = [Kind::Hare, Kind::Deer].map(Kind::heat);
        assert!([0.0, hare, PLAYER_HEAT, deer, 4.0 * deer, FIRE_HEAT].is_sorted_by(|a, b| a < b));
        assert!(TORCH_HEAT > PLAYER_HEAT && FIRE_HEAT > 3.0 * TORCH_HEAT);
    }

    #[test]
    fn bellows_make_a_campfire_that_much_hotter() {
        let mut sim = with_campfire(100.0);
        let heat = |sim: &Sim| sim.all_fires().next().unwrap().heat;
        sim.heat_fires(1.0);
        let (before, was) = (heat(&sim), sim.fire_temperature(AT).unwrap());
        assert!((before / FIRE_HEAT - 1.0).abs() < 0.01, "{before}");
        sim.blown.insert(AT, vec![Blow::new(AT - IVec3::X, 1.0, SETTLES)]);
        assert!((heat(&sim) / before - 1.0).abs() < 0.01, "it takes a while");
        sim.heat_fires(30.0);
        assert!((heat(&sim) / before / BLOWN - 1.0).abs() < 0.05, "{}", heat(&sim));
        assert!(sim.fire_temperature(AT).unwrap() > was + 400.0);
        sim.world.set(AT, Block::Campfire);
        assert_eq!(sim.fire_temperature(AT), None);
    }

    #[test]
    fn smoke_rises_past_racks_unless_something_is_in_the_way() {
        let mut sim = with_campfire(100.0);
        let fire = sim.all_fires().next().unwrap();
        let rack = AT + IVec3::Y * 2;
        for (between, gets_there) in [(Block::Air, true), (Block::Rack, true), (Block::Planks, false)] {
            sim.world.set(AT + IVec3::Y, between);
            assert_eq!(fire.smokes_past(&sim.world, rack, 3), gets_there, "{between:?}");
        }
        sim.world.set(AT + IVec3::Y, Block::Air);
        assert!(!fire.smokes_past(&sim.world, rack, 1) && !fire.smokes_past(&sim.world, rack + IVec3::X, 3));
    }

    #[test]
    fn smoke_goes_past_racks_on_its_way_to_a_gap_beside_the_fire() {
        let mut sim = with_campfire(100.0);
        // A roof two blocks over it.
        for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
            sim.world.set(AT + IVec3::new(x, 2, z), Block::Planks);
        }
        let gap = AT + IVec3::new(1, 2, 0);
        sim.world.set(gap, Block::Air);
        let fires: Vec<_> = sim.all_fires().collect();
        let passes = |sim: &Sim, p| sim.world.smoke_passing(&fires, p) > 0.0;
        let rack = gap - IVec3::Y;
        sim.world.set(rack, Block::Rack);
        assert!(passes(&sim, rack));
        assert!(!passes(&sim, rack + IVec3::X) && !passes(&sim, AT + IVec3::X), "it doesn't go there");
        sim.world.set(rack, Block::Planks);
        assert!(!passes(&sim, rack), "it can't get there");
    }
}
