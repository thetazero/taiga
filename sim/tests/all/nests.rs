use crate::common::{self, load};
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::ecology::Ecology;
use taiga_sim::nests::{CLUTCH, Egg, FLEDGES, HATCHES, Nest};
use taiga_sim::species::Site;
use taiga_sim::young::Life;
use taiga_sim::{Animal, Block, Crowd, DAY, Flat, Input, Item, Point, Sim};

/// Noon, once the snow is gone.
const THAWED: f64 = 21.5 * DAY;
const MOTHER: Life = Life { age: 40.0, id: 900_000, mother: 0, tame: false, milk: 0.0 };

fn wait(sim: &mut Sim, seconds: u32) {
    for _ in 0..seconds * 60 {
        (sim.vitals.food, sim.vitals.warmth, sim.vitals.health) = (100.0, 100.0, 100.0);
        sim.tick(&Input::default());
    }
}

fn nest(kind: Kind, pos: impl Into<Flat>, eggs: usize) -> Nest {
    let mut nest = Nest::new(kind, MOTHER.id, pos.into());
    nest.eggs = vec![Egg::default(); eggs];
    nest
}

/// A world whose only nest has its place near the player.
fn at_nest(kind: Kind, eggs: usize) -> (Sim, IVec3) {
    let mut sim = common::new(5);
    sim.animals.spawning = false;
    sim.time = THAWED;
    let mut sim = load(&sim.save(), 5).unwrap();
    sim.animals.spawning = false;
    sim.animals.all.clear();
    common::settle(&mut sim);
    let near = sim.player.pos.xz() + Vec2::new(30.0, 0.0);
    sim.animals.ecology.nests = vec![nest(kind, near, eggs)];
    for _ in 0..60 {
        wait(&mut sim, 1);
        if let Some(p) = sim.animals.ecology.nests[0].place.filter(|p| sim.world.at(*p).is_some_and(Block::is_nest)) {
            return (sim, p);
        }
    }
    panic!("there's no place for a {kind:?}'s nest");
}

/// The player stands by a nest on the ground and looks at it.
fn look_at(sim: &mut Sim, p: IVec3) {
    let at = p.as_vec3() + Vec3::new(0.5, 0.1, 0.5);
    sim.player.pos = Point::from(at + Vec3::new(0.0, 0.4, 1.0));
    sim.player.previous_pos = sim.player.pos;
    sim.player.look_at(at);
}

#[test]
fn nests_far_away_are_there_when_the_player_comes() {
    for kind in [Kind::Grouse, Kind::Jay, Kind::GreatTit, Kind::Eagle, Kind::Owl] {
        let (sim, p) = at_nest(kind, 3);
        assert_eq!(sim.world.at(p), Some(Block::Nest3), "{kind:?}");
        let on = sim.world.at(p - IVec3::Y).unwrap();
        assert_eq!(on.is_leaves() || on.is_log(), kind.nests() != Some(Site::Ground), "{kind:?} {on:?}");
        let loaded = load(&sim.save(), 5).unwrap();
        let place = |s: &Sim| s.animals.ecology.nests.iter().map(|n| (n.place, n.eggs.clone())).collect::<Vec<_>>();
        assert_eq!(place(&loaded), place(&sim));
    }
}

#[test]
fn birds_lay_eggs_everywhere() {
    let mut e = Ecology::on(common::land());
    e.advance(&Vec2::ZERO.into(), 20.0 * DAY, &Crowd::default());
    e.advance(&Vec2::ZERO.into(), THAWED, &Crowd::default());
    let is_common = |k: &Kind| !k.is_raptor() && !matches!(k, Kind::Goose | Kind::IceDragon);
    for kind in Kind::ALL.into_iter().filter(|k| k.nests().is_some() && is_common(k)) {
        let far = e
            .nests
            .iter()
            .filter(|n| n.kind == kind && !n.eggs.is_empty() && n.pos.distance(Vec2::ZERO) > 150.0)
            .count();
        // These have only just come back, to the few trees that they like.
        let few = matches!(kind, Kind::Warbler | Kind::Chaffinch | Kind::Robin);
        assert!(far > if few { 0 } else { 3 }, "{kind:?} {far}");
    }
    e.advance(&Vec2::ZERO.into(), 34.0 * DAY, &Crowd::default());
    assert!(e.nests.iter().all(|n| n.eggs.is_empty()), "none are laid that late");
    assert!(e.nests.iter().all(|n| e.roamers.iter().any(|r| r.life.id == n.mother)), "the rest are gone by winter");
}

#[test]
fn without_eggs_there_are_no_chicks() {
    let chicks = |taken: bool| {
        let mut e = Ecology::on(common::land());
        for i in 0..80 {
            e.advance(&Vec2::ZERO.into(), 20.0 * DAY + f64::from(i) * DAY / 32.0, &Crowd::default());
            if taken {
                e.nests.iter_mut().for_each(|n| n.eggs.clear());
            }
        }
        e.roamers.iter().filter(|r| r.kind.nests().is_some() && r.life.is_young()).count()
    };
    assert_eq!(chicks(true), 0);
    assert!(chicks(false) > 20);
}

#[test]
fn eggs_are_taken_and_eaten() {
    let (mut sim, p) = at_nest(Kind::Grouse, 3);
    look_at(&mut sim, p);
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!(sim.inventory.count(Item::Egg), 3);
    assert_eq!(sim.world.at(p), Some(Block::Nest));
    assert!(sim.animals.ecology.nests[0].eggs.is_empty());
    sim.tick(&Input::default());
    sim.vitals.food = 50.0;
    sim.player.look(0.0, 3.0);
    for _ in 0..70 {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    assert_eq!(sim.inventory.count(Item::Egg), 2);
    assert!(sim.vitals.food > 54.0);
}

#[test]
fn chicks_hatch_in_the_nest_and_stay_until_they_fly() {
    let (mut sim, p) = at_nest(Kind::Jay, 2);
    sim.animals.spawning = true;
    wait(&mut sim, 1);
    // The land has its animals now. They'd get in the way.
    sim.animals.all.clear();
    sim.animals.ecology.roamers.clear();
    sim.animals.ecology.nests.retain(|n| n.mother == MOTHER.id);
    let mut mother = Animal::at(Kind::Jay, p.as_vec3() + Vec3::new(0.5, 0.1, 0.5));
    (mother.life, mother.food) = (MOTHER, 0.6);
    sim.animals.all.push(mother);
    sim.animals.ecology.nests[0].eggs = vec![Egg::warmed(HATCHES); 2];
    let hers =
        |sim: &Sim| sim.animals.all.iter().filter(|a| a.life.mother == MOTHER.id).map(|a| a.pos).collect::<Vec<_>>();
    for _ in 0..120 {
        wait(&mut sim, 1);
        if hers(&sim).len() == 2 {
            break;
        }
    }
    let in_nest = |p2: &Point| p2.distance(p.as_vec3() + Vec3::new(0.5, 0.1, 0.5)) < 0.5;
    assert_eq!(hers(&sim).iter().filter(|p| in_nest(p)).count(), 2, "{:?}", hers(&sim));
    // She may have laid another since.
    assert!(sim.animals.ecology.nests[0].eggs.iter().all(|egg| egg.warmed < HATCHES));
    sim.animals.spawning = false;
    sim.animals.all.retain(|a| a.life.id == MOTHER.id || a.life.mother == MOTHER.id);
    wait(&mut sim, 20);
    assert_eq!(hers(&sim).iter().filter(|p| in_nest(p)).count(), 2, "{:?}", hers(&sim));
    for chick in sim.animals.all.iter_mut().filter(|a| a.life.mother == MOTHER.id) {
        chick.life.age = FLEDGES;
    }
    let flew = (0..240).any(|_| {
        wait(&mut sim, 1);
        !hers(&sim).iter().all(in_nest)
    });
    assert!(flew);
}

#[test]
fn a_bird_comes_back_to_its_eggs() {
    let (mut sim, p) = at_nest(Kind::Jay, 2);
    let far = sim.player.pos + Vec3::new(45.0, 0.0, 5.0);
    let pos = sim.world.prepare(far.x.floor() as i32, far.z.floor() as i32);
    let mut mother = Animal::at(Kind::Jay, pos);
    mother.life = MOTHER;
    sim.animals.all.push(mother);
    let there = (0..120).any(|_| {
        wait(&mut sim, 1);
        sim.animals.all[0].in_nest
    });
    assert!(there, "{} {p}", sim.animals.all[0].pos);
}

#[test]
fn nests_do_not_float() {
    let (mut sim, p) = at_nest(Kind::Grouse, 2);
    sim.world.set(p - IVec3::Y, Block::Air);
    wait(&mut sim, 1);
    assert!(!sim.world.at(p).unwrap().is_nest() && sim.animals.ecology.nests.is_empty());
}

#[test]
fn nests_hold_as_many_eggs_as_they_look() {
    let eggs: Vec<_> = Block::ALL.iter().filter_map(|b| Some((b.laid()?, b.eggs()?))).collect();
    let of_birds = || (0..=CLUTCH).map(|count| (Item::Egg, count));
    let of_dragons = (0..=1).map(|count| (Item::DragonEgg, count));
    // In a goose's bed, and in a nest.
    assert_eq!(eggs, of_birds().chain(of_birds()).chain(of_dragons).collect::<Vec<_>>());
}
