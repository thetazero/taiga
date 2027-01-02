//! How animals go where they want to: what each gets over, when it looks for a way, and how it walks along that. The way itself
//! is found by `taiga-paths`, which all kinds use, each with its own `Gait`.

use crate::animals::{Animal, DECIDES, RAIDS, SMELLS_FOOD, SWIMS};
use crate::body::STEP;
use crate::falling::height_for;
use crate::heading;
use crate::places::PlaceSet;
use crate::species::InWater;
use crate::{Point, Setting, Sim, Turn, World};
use glam::{IVec2, IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::ops::Deref;
pub(crate) use taiga_paths::{ARRIVES, Gait, along, beside, center, columns};
use taiga_paths::{Ground, Path, Reach, aside, less_deep, rise};

mod ledges;

/// How many cells one looks at, at most: for something, and for somewhere around it to go. Once all have looked at as
/// many for something in a tick, the rest have to wait for the next.
pub(crate) const MOST: usize = 2000;
const AROUND_IT: usize = 250;
/// How many cells one looks at to stroll somewhere, at most.
const STROLLS_OVER: usize = 60;
/// Ticks between looking for a way, also for whoever is after someone that moves.
pub(crate) const LOOKS: u32 = 60;
pub(crate) const LOOKS_QUICKLY: u32 = 20;
/// And until the young that can't get to their mother look again, or geese that can't to their place in the flock: many can't
/// for long, and finding that out takes the most.
pub(crate) const LOOKS_FOR_OTHERS: u32 = 5 * LOOKS;
/// And for how long those that need room follow the way they found.
const LOOKS_FOR_ROOM: u32 = 10 * LOOKS;
/// And until a rat looks again whether it's shut in.
pub(crate) const LOOKS_FOR_WAY_OUT: u32 = 10 * LOOKS;
/// How far up or down a rat that's shut in looks for the other side of that, in blocks, as it may be in a cellar: as far off
/// as it smells food there.
pub(crate) const BEYOND_UP: i32 = SMELLS_FOOD as i32;
/// How much worse than land most find water, in tenths of blocks.
pub(crate) const WET: u32 = 30;
/// About how much speed water costs a jump out of it.
const SLOWED: f32 = 2.4;
/// How far someone may get from where a way to them ends for a digger to finish the block it's at.
const KEEPS_DIGGING: f32 = 5.0;

/// How near a lit fire wolves and bears don't go, in blocks.
pub(crate) const FEARS_FIRE: f32 = 6.0;

/// What it gets through on its way.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub(crate) enum Through {
    /// Nothing that has to be dug. Loose snow doesn't.
    #[default]
    Nothing,
    /// All that it can dig: see `digging`.
    Soft,
}

/// What an animal is on its way to.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) enum Aim {
    Away,
    Anywhere,
    Around,
    Meal,
    Store,
    Mother,
    Flock,
    Home,
    Tree,
    Prey,
    Player,
    Foe,
    Warmth,
    Perch,
    Nest,
    /// In a nest of bees, for a bear.
    Honey,
    /// The nearest dark, or the way out of it.
    Dark,
    /// On a tree or in a hoard, for a bear.
    Cones,
    /// Of where it's shut in.
    Out,
    /// Around a ledge that it's stuck on, or off that: see `ledges`. It isn't one of the `AIMS`, as it knows the way.
    Ledge,
}

pub(crate) const AIMS: usize = Aim::Out as usize + 1;

/// The way an animal goes.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Route {
    pub aim: Aim,
    path: Path,
    /// The tick when it looks again whether it's still the best.
    pub until: u32,
}

impl Deref for Route {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl Route {
    /// Finish the block that it digs before it looks again, or it would begin another hole each time that who it's after
    /// moves. Not if they're somewhere else by now.
    pub fn keep_digging(&mut self, after: Point, ticks: u32) {
        if self.end().is_some_and(|end| center(end).distance(after) < KEEPS_DIGGING) {
            self.until = self.until.max(ticks + DECIDES + 1);
        }
    }
}

impl World {
    /// What ways go over.
    pub(crate) fn paths(&self) -> Ground<'_> {
        Ground { chunks: &self.chunks, footing: &self.footing }
    }

    /// Where something stands, floats or is about to land: the cell that others go to.
    pub(crate) fn cell_under(&self, pos: Point) -> IVec3 {
        self.paths().cell_under(pos)
    }

    /// Whether the chunk is loaded that a column is in.
    pub(crate) fn is_loaded_at(&self, column: IVec2) -> bool {
        self.paths().is_loaded_at(column)
    }

    /// Look at some chunks that were loaded or changed, before anyone has to wait for that.
    pub(crate) fn look_for_footing(&mut self) {
        self.footing.look_ahead(&self.chunks);
    }
}

/// How many ticks it takes until one that found no way looks for one again.
fn gives_up_for(aim: Aim) -> u32 {
    if aim == Aim::Mother { LOOKS_FOR_OTHERS } else { LOOKS }
}

impl Animal {
    pub(crate) fn gait(&self) -> Gait {
        let in_water = self.kind.species().in_water;
        let wet = match in_water {
            InWater::Floats => Some(0),
            InWater::SweptOff if self.on_ground => None,
            // Only as much as it's slower.
            InWater::Wades => Some((10.0 / SWIMS) as u32 - 10),
            InWater::Minds | InWater::SweptOff => Some(WET),
        };
        // Those that are in it already get out wherever they can.
        let stems = (in_water == InWater::Wades && self.on_ground).then_some(RAIDS * SWIMS);
        Gait {
            tall: self.stooped(),
            fits_flaps: self.fits_flaps(),
            leaps: self.leaps(),
            leaps_out: self.leaps_out(),
            leaps_from_shallows: height_for(self.jump_speed() - SLOWED),
            wet,
            stems,
            swims: self.kind.swims(),
            claws: Some(self.kind.claws()),
            ..Gait::default()
        }
    }

    /// Whether it's in the middle of a jump or a fall, and can't change its mind.
    pub(crate) fn is_in_the_air(&self) -> bool {
        self.airborne > 0.0
    }

    /// Where it's going next, if it's on its way there.
    pub(crate) fn next_to(&self, aim: Aim) -> Option<IVec3> {
        self.route.as_ref().filter(|r| r.aim == aim)?.next()
    }

    /// Go on with the way it's on: how it moves.
    pub(crate) fn walk(&mut self, world: &World, speed: f32) -> Vec3 {
        let deep = self.floats_deep();
        let pos = self.pos;
        let on = self.route.as_mut().and_then(|r| r.path.go_on(&world.chunks, pos, deep));
        let Some((next, way)) = on else { return Vec3::ZERO };
        let is_over = (center(next) - self.pos).with_y(0.0).length() <= ARRIVES;
        // Ways are on the ground. In snow that's deep, it floats over that, and only goes down to what it wants there, or
        // where something is in its way up here.
        let is_wanted = self.route.as_ref().is_some_and(|r| r.is_for(next)) && is_over;
        if self.pos.y > next.y as f32 && (is_wanted || self.blocked) {
            self.level = Some(next.y as f32);
        }
        if is_wanted && self.level.is_some() {
            // Not onto the edge of what's next to it.
            return ((center(next) - self.pos).with_y(0.0) * 4.0).clamp_length_max(speed);
        }
        self.hops = self.rise_to(world, next) > STEP || self.can_get_over(world, Vec3::ZERO, way);
        way * speed
    }

    /// Run straight away from a point, and only aside for what's right ahead: how it moves. It doesn't look for a way, so it
    /// may get cornered.
    pub(crate) fn run_from(&mut self, world: &World, from: Point, speed: f32) -> Vec3 {
        self.route = None;
        let away = (self.pos - from).with_y(0.0).try_normalize().unwrap_or(heading::ahead(self.heading));
        let (gait, width) = (self.gait(), self.size().0);
        let at = (self.pos, width);
        let Some(way) = world.paths().way_off(&gait, at, away, self.velocity) else { return Vec3::ZERO };
        // As in `walk`: what's in its way over the snow may not be on the ground.
        if self.blocked
            && let Some(under) = world.paths().start(&gait, at).filter(|p| self.pos.y > p.y as f32)
        {
            self.level = Some(under.y as f32);
        }
        // What only one side of it runs into is in its way too.
        let aside = aside(way, width);
        self.hops = [Vec3::ZERO, aside, -aside].into_iter().any(|side| self.can_get_over(world, side, way));
        way * speed
    }

    /// How far up a cell is, on top of loose snow from where it floats under that.
    pub(crate) fn rise_to(&self, world: &World, p: IVec3) -> f32 {
        rise(&world.chunks, self.pos, p, self.floats_deep())
    }

    /// The same for where someone is, who may also be in the snow.
    pub(crate) fn rise_to_someone(&self, world: &World, at: Point) -> f32 {
        let (p, up) = ((at + Vec3::Y * 0.1).floor().as_ivec3(), at.y - self.pos.y);
        let is_snowy = [p, p - IVec3::Y].into_iter().any(|p| world.is_full_of_loose_snow(p));
        if is_snowy { less_deep(up, self.floats_deep()) } else { up }
    }

    /// Whether what's right ahead isn't too high, as seen from so far to a side of its middle.
    fn can_get_over(&self, world: &World, side: Vec3, way: Vec3) -> bool {
        let gait = self.gait();
        let ahead = (self.pos + side + way * (self.size().0 / 2.0 + 0.3)).floor().as_ivec3();
        let leaps = if self.is_deep_in(world) { gait.leaps_out } else { gait.leaps };
        world.paths().is_low_enough(&gait, self.pos, ahead, leaps)
    }

    /// Set off to about a point nearby, to a cell that suits it. Where it can't get there, it's as close as it finds.
    /// From where it doesn't suit it, as in a lake, it looks all around for the way out.
    pub(crate) fn amble(&mut self, world: &World, to: Point, until: u32, suits: impl Fn(IVec3) -> bool) {
        if self.is_in_the_air() {
            return;
        }
        let (gait, at) = (self.gait(), (self.pos, self.size().0));
        let score =
            |p: IVec3, way: f32| -(center(p) - to).with_y(0.0).length() - 0.3 * way - if suits(p) { 0.0 } else { 20.0 };
        if world.paths().start(&gait, at).is_some_and(|start| !suits(start)) {
            return self.pick(world, &gait, Aim::Anywhere, until, score);
        }
        let cell = to.floor().as_ivec3();
        let there = world.paths().nearest_in_column(&gait, cell, &suits);
        let reach = Reach::toward(world.paths(), &gait, at, (there.unwrap_or(cell), there.is_some()), STROLLS_OVER);
        self.route = reach.and_then(|r| {
            let end = r.found.or_else(|| r.best(score))?;
            // It's not after anything there.
            Some(Route { aim: Aim::Anywhere, path: r.path(world.paths(), &gait, end).for_nothing(), until })
        });
    }

    /// Go wherever scores the most of the places around it, given how many blocks it is to them.
    pub(crate) fn pick(&mut self, world: &World, gait: &Gait, aim: Aim, until: u32, score: impl Fn(IVec3, f32) -> f32) {
        if self.is_in_the_air() {
            return;
        }
        let reach = Reach::look(world.paths(), gait, (self.pos, self.size().0), &PlaceSet::default(), AROUND_IT);
        self.route = reach.and_then(|r| Some(Route { aim, path: r.path(world.paths(), gait, r.best(score)?), until }));
    }

    /// The way through the air until its middle is at a point, if there's one: where it turns, and that point.
    pub(crate) fn way_by_air(&self, world: &World, to: Point) -> Option<Vec<Point>> {
        world.paths().way_by_air(self.middle(), self.size(), to, MOST)
    }

    /// Whether it gets to one of these cells, as far as it can tell from here.
    pub(crate) fn could_reach(&self, world: &World, goals: &PlaceSet<IVec3>) -> bool {
        if goals.is_empty() {
            return false;
        }
        let reach = Reach::look(world.paths(), &self.gait(), (self.pos, self.size().0), goals, MOST);
        reach.is_some_and(|r| r.found.is_some() || !r.knows)
    }

    /// Whether it would look for a way now, rather than go on with the one it's on or wait.
    pub(crate) fn looks_again(&self, aim: Aim, ticks: u32) -> bool {
        let on_it = self.route.as_ref().is_some_and(|r| r.aim == aim && ticks < r.until && !r.is_through_a_part());
        !on_it && ticks >= self.looked[aim as usize]
    }

    /// Keep to the way it's on until this tick, before it looks for a better one.
    pub(crate) fn go_on_until(&mut self, tick: u32) {
        if let Some(route) = &mut self.route {
            route.until = tick;
        }
    }

    /// Whether it's in the air, so that it goes on as it does.
    fn cant_turn(&self) -> bool {
        self.is_in_the_air() && !self.kind.swims()
    }

    pub(crate) fn is_under_way(&self, aim: Aim) -> bool {
        self.next_to(aim).is_some()
    }
}

impl Setting {
    /// What's in an animal's way to the cell it goes to next.
    pub(crate) fn obstacle(&self, animal: &Animal, next: IVec3) -> Option<IVec3> {
        self.world.paths().obstacle(&animal.gait(), animal.pos, next)
    }
}

impl Sim {
    /// The nearest by foot of some cells that an animal gets to. If it's too far to tell, it's the nearest one.
    pub(crate) fn nearest_reached(&self, animal: &Animal, goals: &PlaceSet<IVec3>) -> Option<IVec3> {
        let looks = &self.animals.looks;
        if self.have_looked_enough() || animal.is_in_the_air() {
            return None;
        }
        let reach = Reach::look(self.world.paths(), &animal.gait(), (animal.pos, animal.size().0), goals, MOST)?;
        looks.set(looks.get() + reach.looked);
        let far = |p: &IVec3| center(*p).distance(animal.pos);
        let nearest = || goals.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)));
        reach.goal.or_else(|| nearest().filter(|_| !reach.knows))
    }
}

impl Turn<'_> {
    /// Set an animal on its way to a point, or at least closer. Returns whether it can.
    pub(crate) fn gets_to(&self, animal: &mut Animal, aim: Aim, at: Point) -> bool {
        let goal = || PlaceSet::from_iter([self.world.cell_under(at)]);
        self.finds_way(animal, aim, (Through::Nothing, true), goal) == Some(true)
    }
}

impl Setting {
    /// Set an animal that's wider than a block on its way to the nearest spot that `suits` it, given the cell that its feet are
    /// in there. It only goes where all of it fits.
    pub(crate) fn finds_room(&self, animal: &mut Animal, aim: Aim, suits: impl Fn(IVec3) -> bool) {
        let is_fresh = animal.is_under_way(aim) && animal.route.as_ref().is_some_and(|r| self.ticks < r.until);
        if is_fresh || self.ticks < animal.looked[aim as usize] || self.has_to_wait(animal) {
            return;
        }
        animal.looked[aim as usize] = self.ticks + LOOKS;
        let at = (animal.pos, animal.size().0);
        let Some((path, looked)) = Reach::to_room(self.world.paths(), &animal.gait(), at, suits, MOST) else { return };
        self.animals.looks.set(self.animals.looks.get() + looked);
        animal.route = path.map(|path| Route { aim, path, until: self.ticks + LOOKS_FOR_ROOM });
    }

    /// Whether all animals have looked at so much in this tick that the rest have to wait for the next.
    pub(crate) fn have_looked_enough(&self) -> bool {
        self.animals.looks.get() >= MOST
    }

    /// Whether an animal can't look for a new way in this tick: it's in the air, or others have looked at so much already.
    pub(crate) fn has_to_wait(&self, animal: &Animal) -> bool {
        animal.cant_turn() || self.have_looked_enough()
    }
}

impl Turn<'_> {
    /// Whom an animal keeps away from on its way to something, or it would go by them and be scared off again and again.
    /// If one is right by its lodge, it gets by them anyway. If one is close to it already, it can still go away from them.
    fn shunned_by(&self, animal: &Animal, aim: Aim, goals: &PlaceSet<IVec3>) -> Vec<(Point, f32)> {
        let works = animal.kind.has_lodge() && animal.fear <= 0.0 && matches!(aim, Aim::Tree | Aim::Store | Aim::Home);
        if !works || animal.life.tame {
            return Vec::new();
        }
        let far = animal.kind.keeps_off();
        let is_by_goal = |at: Point| goals.iter().any(|g| center(*g).distance(at) < far);
        let players = self.entities.me.those_up().map(|p| p.player.pos);
        let shunned = players.filter(|&at| aim != Aim::Home || !is_by_goal(at));
        shunned.map(|at| (at, far.min(at.distance(animal.pos) - 1.0))).collect()
    }

    /// Set an animal on its way to the nearest of some goals. Returns whether it gets there, or at least `closer`, if it
    /// can tell already.
    pub(crate) fn finds_way(
        &self,
        animal: &mut Animal,
        aim: Aim,
        (through, closer): (Through, bool),
        goals: impl FnOnce() -> PlaceSet<IVec3>,
    ) -> Option<bool> {
        let quick = matches!(aim, Aim::Prey | Aim::Player | Aim::Foe);
        // Not all at once.
        let apart = (animal.habit * LOOKS_QUICKLY as f32) as u32;
        let until = self.ticks + apart + if quick { LOOKS_QUICKLY } else { LOOKS };
        let is_on_it = animal.route.as_ref().is_some_and(|r| r.aim == aim);
        if animal.cant_turn() {
            return is_on_it.then_some(true);
        }
        let is_fresh = |r: &&Route| r.aim == aim && self.ticks < r.until && !r.is_through_a_part();
        if let Some(route) = animal.route.as_ref().filter(is_fresh) {
            return Some(route.arrives || route.next().is_some());
        }
        // It knows that it can't.
        if self.ticks < animal.looked[aim as usize] {
            return Some(false);
        }
        let looks = &self.animals.looks;
        if self.have_looked_enough() {
            return is_on_it.then_some(true);
        }
        animal.looked[aim as usize] = self.ticks + apart + gives_up_for(aim);
        let goals = goals();
        // Only looked for if they matter to it, as there may be many.
        let fires = animal.fears_fires().then(|| self.burning()).into_iter().flatten().map(|fire| (fire, FEARS_FIRE));
        // Those that would work their way to something also get at it without.
        let reaches_in = through != Through::Nothing;
        let gait = Gait {
            shuns: self.shunned_by(animal, aim, &goals).into_iter().chain(fires).collect(),
            reaches_in,
            digs_up: matches!(aim, Aim::Player | Aim::Prey | Aim::Foe),
            ..animal.gait()
        };
        let at = (if gait.flies { animal.middle() } else { animal.pos }, animal.size().0);
        let look = |digs: bool| {
            let reach = if digs { Reach::dig } else { Reach::look }(self.world.paths(), &gait, at, &goals, MOST);
            looks.set(looks.get() + reach.as_ref().map_or(0, |r| r.looked));
            reach
        };
        let mut reach = if goals.is_empty() { None } else { look(false) };
        // Only if it knows that it can't walk there, however far that is.
        if reaches_in && reach.as_ref().is_some_and(|r| r.found.is_none() && r.knows) {
            reach = look(true).filter(|r| r.found.is_some()).or(reach);
        }
        let closest = |reach: &Reach| if closer { reach.closest(&goals) } else { None };
        let to = reach.as_ref().and_then(|reach| reach.found.or_else(|| closest(reach)));
        let route =
            reach.zip(to).map(|(reach, to)| Route { aim, path: reach.path(self.world.paths(), &gait, to), until });
        let found = route.is_some();
        if found || is_on_it {
            animal.route = route;
        }
        // It may look again at once if it has gone another way since.
        if found {
            animal.looked[aim as usize] = 0;
        }
        Some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::body::{Body, GAP};
    use crate::snow::DEEPEST;
    use crate::torus::off;
    use crate::{Block, made};

    #[test]
    fn nobody_plans_to_go_through_packed_snow_that_lies_on_loose_snow() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let here = IVec3::new(3, made::GROUND + 20, 3);
        // One column of loose snow, with stone all around.
        for p in columns((-1..=1).flat_map(|x| (-1..=1).map(move |z| here + IVec3::new(x, 0, z))), 1, 1) {
            let is_open = (p.x, p.z) == (here.x, here.z) && p.y >= here.y;
            world.set(p, if is_open { Block::Snow } else { Block::Stone });
        }
        let up = PlaceSet::from_iter([here + IVec3::Y]);
        let beaver = Animal::at(Kind::Beaver, center(here));
        assert!(beaver.could_reach(&world, &up));
        world.set(here + IVec3::Y, Block::PackedSnow);
        assert!(!beaver.could_reach(&world, &up));
    }

    #[test]
    fn it_goes_down_through_loose_snow_to_what_is_under_it() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        let middle = IVec3::Y * (made::GROUND + 1);
        for (x, z) in (-5..=5).flat_map(|x| (-5..=5).map(move |z| (x, z))) {
            (-1..6).for_each(|y| {
                let block = [Block::Stone, Block::Snow, Block::Snow][(y + 1).min(2) as usize];
                sim.world.set(middle + IVec3::new(x, y, z), if y < 2 { block } else { Block::Air });
            });
        }
        for kind in [Kind::Hare, Kind::Rat, Kind::Deer, Kind::Bear] {
            let mut animal = Animal::at(kind, center(middle + IVec3::Y * 2));
            let goals = || PlaceSet::from_iter([middle + IVec3::X * 2]);
            let gets_there = (0..60 * 60).any(|_| {
                sim.ticks += 1;
                sim.animals.looks.set(0);
                sim.turn().finds_way(&mut animal, Aim::Meal, (Through::Nothing, false), goals);
                let wanted = animal.walk(&sim.world, 1.2);
                animal.step(&sim.world, wanted, animal.hops);
                (animal.pos - center(middle + IVec3::X * 2)).length() < ARRIVES + 0.05
            });
            assert!(gets_there, "{kind:?}: {}", animal.pos);
        }
    }

    #[test]
    fn it_ambles_to_where_it_wants_and_not_into_water_or_through_walls() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let middle = IVec3::Y * (made::GROUND + 1);
        for (x, z) in (-7..=7).flat_map(|x| (-7..=7).map(move |z| (x, z))) {
            (-2..5).for_each(|y| {
                let is_lake = x > 3 && y == -1;
                let block = if is_lake {
                    Block::Water
                } else if y < 0 {
                    Block::Stone
                } else {
                    Block::Air
                };
                world.set(middle + IVec3::new(x, y, z), block);
            });
            // A wall on the other side.
            if x == -3 {
                (0..4).for_each(|y| world.set(middle + IVec3::new(x, y, z), Block::Stone));
            }
        }
        let ends = |to: IVec3| {
            let mut deer = Animal::at(Kind::Deer, center(middle));
            deer.amble(&world, center(middle + to), 100, |p| !world.at(p).is_some_and(Block::is_water));
            off(deer.route.as_ref().and_then(|r| r.end()).unwrap(), middle)
        };
        assert_eq!(ends(IVec3::Z * 6), IVec3::Z * 6);
        // Wherever it wants to go up or down.
        assert_eq!(ends(IVec3::new(2, 2, -5)), IVec3::new(2, 0, -5));
        assert_eq!(ends(IVec3::X * 6), IVec3::X * 3, "up to the shore");
        assert_eq!(ends(IVec3::X * -6), IVec3::X * -2, "up to the wall");
    }

    #[test]
    fn it_ambles_out_of_a_lake_also_if_the_shore_is_behind_it() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let middle = IVec3::Y * (made::GROUND + 1);
        for (x, z) in (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z))) {
            let ground = if x > -5 { Block::Water } else { Block::Stone };
            world.set(middle + IVec3::new(x, -2, z), Block::Stone);
            world.set(middle + IVec3::new(x, -1, z), ground);
            (0..5).for_each(|y| world.set(middle + IVec3::new(x, y, z), Block::Air));
        }
        let mut deer = Animal::at(Kind::Deer, center(middle - IVec3::Y));
        deer.amble(&world, center(middle + IVec3::X * 6), 100, |p| !world.at(p).is_some_and(Block::is_water));
        let end = deer.route.as_ref().and_then(|r| r.end()).unwrap();
        assert_eq!(off(end, middle), IVec3::X * -5);
    }

    #[test]
    fn it_finishes_a_block_unless_who_it_is_after_is_gone() {
        let end = IVec3::new(3, 20, 3);
        let until = |after: IVec3| {
            let mut route = Route { aim: Aim::Prey, path: Path::through(center(end), vec![end]), until: 10 };
            route.keep_digging(center(after), 50);
            route.until
        };
        assert!(until(end + IVec3::X * 2) > 50);
        assert_eq!(until(end + IVec3::X * 9), 10);
    }

    #[test]
    fn young_that_cannot_get_to_their_mother_wait_before_they_look_again() {
        let mut sim = made::sim(1, 1);
        let mut hare = Animal::at(crate::animals::Kind::Hare, sim.world.prepare(8, 8));
        // Nothing to get to.
        let mut looks = |sim: &mut Sim| {
            let mut looked = false;
            sim.turn().finds_way(&mut hare, Aim::Mother, (Through::Nothing, true), || {
                looked = true;
                PlaceSet::default()
            });
            looked
        };
        assert!(looks(&mut sim) && !looks(&mut sim));
        sim.ticks += LOOKS_FOR_OTHERS - 1;
        assert!(!looks(&mut sim));
        sim.ticks += 1 + LOOKS_QUICKLY;
        assert!(looks(&mut sim));
    }

    #[test]
    fn nobody_steps_up_with_its_head_under_a_branch() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let (here, side) = (IVec3::new(3, made::GROUND + 20, 3), IVec3::X);
        for p in columns((-2..=4).flat_map(|x| (-2..=2).map(move |z| here + IVec3::new(x, 0, z))), 1, 3) {
            world.set(p, if p.y < here.y { Block::Stone } else { Block::Air });
        }
        // There's only one way out, up half a block.
        for p in [here - IVec3::X, here + IVec3::Z, here - IVec3::Z].into_iter().flat_map(|p| columns([p], 0, 2)) {
            world.set(p, Block::Stone);
        }
        world.set(here + side, Block::Slab);
        let wolf = Animal::at(Kind::Wolf, center(here));
        let goals = PlaceSet::from_iter([here + side * 3]);
        assert!(wolf.could_reach(&world, &goals));
        world.set(here + IVec3::Y, Block::SpruceLeaves);
        assert!(!wolf.could_reach(&world, &goals));
        // A hare is low enough.
        assert!(Animal::at(Kind::Hare, center(here)).could_reach(&world, &goals));
    }

    /// A floor of stone in the sky with nothing on it, `WIDE` blocks to each side of the cell that's returned.
    fn bare() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 3);
        while !sim.world.is_settled() {
            sim.stream();
        }
        let middle = IVec3::Y * (made::GROUND + 30);
        let all = (-WIDE..=WIDE).flat_map(|x| (-WIDE..=WIDE).map(move |z| middle + IVec3::new(x, -1, z)));
        all.for_each(|p| sim.world.put(p, Block::Stone));
        (sim, middle)
    }

    const WIDE: i32 = 30;

    /// Put something in all columns of a line along z, so many blocks high.
    fn wall(sim: &mut Sim, foot: IVec3, zs: std::ops::RangeInclusive<i32>, high: i32, block: Block) {
        zs.flat_map(|z| (0..high).map(move |y| foot + IVec3::new(0, y, z))).for_each(|p| sim.world.put(p, block));
    }

    /// Where a deer gets to from the middle of a floor in some seconds, as it runs from what's west of it.
    fn runs(sim: &Sim, middle: IVec3, seconds: f32) -> Vec3 {
        let mut deer = Animal::at(Kind::Deer, center(middle));
        let from = center(middle - IVec3::X * 5);
        for _ in 0..(seconds * crate::TICK_RATE) as u32 {
            let wanted = deer.run_from(&sim.world, from, 6.0);
            deer.step(&sim.world, wanted, deer.hops);
        }
        assert!(deer.route.is_none(), "it plans nothing");
        deer.pos - center(middle)
    }

    #[test]
    fn a_deer_runs_straight_away_and_around_whats_ahead() {
        let (mut sim, middle) = bare();
        let open = runs(&sim, middle, 3.0);
        assert!(open.x > 12.0 && open.z.abs() < 0.1, "{open}");
        // A trunk, and something to jump onto.
        wall(&mut sim, middle + IVec3::X * 6, 0..=0, 4, Block::Stone);
        wall(&mut sim, middle + IVec3::X * 10, -20..=20, 1, Block::Stone);
        let past = runs(&sim, middle, 4.0);
        assert!(past.x > 12.0, "{past}");
    }

    #[test]
    fn a_deer_jumps_onto_what_only_its_side_runs_into() {
        let (mut sim, middle) = bare();
        // It runs along the middle of the cells at z = 0, half a block from this.
        wall(&mut sim, middle + IVec3::X * 4, 1..=1, 1, Block::Stone);
        let mut deer = Animal::at(Kind::Deer, center(middle) + Vec3::new(3.0, 0.0, 0.3));
        deer.run_from(&sim.world, deer.pos + Vec3::X * -5.0, 6.0);
        assert!(deer.hops);
    }

    #[test]
    fn a_deer_right_at_a_wall_runs_along_it() {
        let (mut sim, middle) = bare();
        wall(&mut sim, middle + IVec3::X, -10..=10, 4, Block::Stone);
        let mut deer = Animal::at(Kind::Deer, center(middle));
        let by = 0.5 - deer.size().0 / 2.0 - GAP;
        deer.pos += Vec3::X * by;
        let way = deer.run_from(&sim.world, deer.pos + Vec3::X * -5.0, 6.0);
        assert!(way.z.abs() > 5.9, "{way}");
    }

    #[test]
    fn a_deer_runs_on_past_a_drop_beside_it() {
        let (mut sim, middle) = bare();
        // One that's a block wide, over a floor far below, and only under its side.
        sim.world.put(middle + IVec3::new(2, -1, 1), Block::Air);
        sim.world.put(middle + IVec3::new(2, -9, 1), Block::Stone);
        let mut deer = Animal::at(Kind::Deer, center(middle) + Vec3::Z * 0.3);
        let way = deer.run_from(&sim.world, deer.pos + Vec3::X * -5.0, 6.0);
        assert!(way.x > 5.9, "{way}");
    }

    #[test]
    fn a_deer_never_runs_into_lava() {
        let (mut sim, middle) = bare();
        // All along the east, over a floor.
        for (x, z) in (2..=12).flat_map(|x| (-20..=20).map(move |z| (x, z))) {
            sim.world.put(middle + IVec3::new(x, -4, z), Block::Stone);
            (-3..0).for_each(|y| sim.world.put(middle + IVec3::new(x, y, z), Block::Lava));
        }
        let mut deer = Animal::at(Kind::Deer, center(middle + IVec3::X));
        let way = deer.run_from(&sim.world, deer.pos + Vec3::X * -5.0, 1.0);
        assert!(way.x < 0.1 && way.length() > 0.9, "{way}");
    }

    #[test]
    fn a_deer_that_runs_along_lava_keeps_its_sides_out_of_it() {
        let (mut sim, middle) = bare();
        for (x, z) in (-5..=12).flat_map(|x| (1..=5).map(move |z| (x, z))) {
            sim.world.put(middle + IVec3::new(x, -1, z), Block::Lava);
        }
        let mut deer = Animal::at(Kind::Deer, center(middle));
        // Straight on, only its side would get over the lava.
        let way = deer.run_from(&sim.world, deer.pos + Vec3::new(-5.0, 0.0, -0.8), 3.0);
        assert!(way.length() > 2.9, "{way}");
        for part in 0..=10 {
            let there = Body { pos: deer.pos + way * (part as f32 / 10.0), ..deer.body() };
            assert_eq!(sim.world.fire_at(&there), None, "{way}");
        }
    }

    #[test]
    fn a_deer_runs_out_of_a_fire_and_never_farther_into_lava() {
        let (mut sim, middle) = bare();
        sim.world.put(middle, Block::LitCampfire);
        let runs = |sim: &Sim, at: Point, from: Vec3| Animal::at(Kind::Deer, at).run_from(&sim.world, at + from, 3.0);
        let out = runs(&sim, center(middle), Vec3::X * -5.0);
        assert!(out.length() > 2.9, "{out}");
        // With one side over a pool.
        sim.world.put(middle, Block::Air);
        for (x, z) in (1..=12).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
            sim.world.put(middle + IVec3::new(x, -1, z), Block::Lava);
        }
        let back = runs(&sim, center(middle) + Vec3::X * 0.4, Vec3::new(-5.0, 0.0, -5.0));
        assert!(back.length() > 2.9 && back.x < 0.0, "{back}");
    }

    #[test]
    fn a_deer_only_runs_into_water_if_it_has_to_and_gets_out_where_its_near() {
        let (mut sim, middle) = bare();
        // Water all along the east, over a floor.
        for (x, z) in (2..=12).flat_map(|x| (-20..=20).map(move |z| (x, z))) {
            sim.world.put(middle + IVec3::new(x, -2, z), Block::Stone);
            sim.world.put(middle + IVec3::new(x, -1, z), Block::Water);
        }
        let way = |sim: &Sim, at: IVec3, from: IVec3| {
            let mut deer = Animal::at(Kind::Deer, center(at));
            deer.run_from(&sim.world, center(at + from), 1.0)
        };
        let along = way(&mut sim, middle + IVec3::X, IVec3::X * -5);
        assert!(along.x < 0.1 && along.length() > 0.9, "{along}");
        // The bank is only so long.
        for z in [-2, 2] {
            wall(&mut sim, middle + IVec3::X, z..=z, 4, Block::Stone);
        }
        let narrow = way(&mut sim, middle + IVec3::X, IVec3::X * -5);
        assert!(narrow.x < 0.1 && narrow.length() > 0.9, "{narrow}");
        // From in there, with the danger to the south, land is to the west.
        let out = way(&mut sim, middle + IVec3::new(3, -1, 10), IVec3::Z * 5);
        assert!(out.x < -0.5, "{out}");
    }

    #[test]
    fn a_deer_runs_along_a_wall_and_not_off_a_cliff() {
        let (mut sim, middle) = bare();
        wall(&mut sim, middle + IVec3::X * 6, -6..=6, 4, Block::Stone);
        let past = runs(&sim, middle, 5.0);
        assert!(past.x > 7.0, "{past}");
        let edge = runs(&sim, middle, 15.0);
        assert!(edge.y > -1.0, "{edge}");
    }

    /// The way that an animal finds, after looking once.
    fn way(sim: &mut Sim, animal: &mut Animal, through: Through, goal: IVec3) -> Option<Route> {
        sim.animals.looks.set(0);
        (animal.route, animal.looked) = (None, Default::default());
        sim.turn().finds_way(animal, Aim::Meal, (through, false), || PlaceSet::from_iter([goal]));
        animal.route.clone()
    }

    #[test]
    fn it_finds_the_way_through_a_maze_however_long_that_is() {
        let (mut sim, middle) = bare();
        // From one end of each wall to the other.
        for (i, x) in (-24..=24).step_by(6).enumerate() {
            let zs = if i % 2 == 0 { -WIDE..=WIDE - 3 } else { 3 - WIDE..=WIDE };
            wall(&mut sim, middle + IVec3::X * x, zs, 3, Block::Stone);
        }
        let goal = middle + IVec3::X * 28;
        let mut hare = Animal::at(Kind::Hare, center(middle - IVec3::X * 28));
        assert!(hare.could_reach(&sim.world, &PlaceSet::from_iter([goal])));
        // It plans only some of the way at a time.
        let plans = (1..200).find(|_| {
            let route = way(&mut sim, &mut hare, Through::Nothing, goal).expect("there's a way");
            assert_eq!(route.goal(), Some(goal));
            hare.pos = center(route.end().unwrap());
            route.end() == Some(goal)
        });
        assert!(plans.is_some_and(|plans| plans > 5), "{plans:?}");
    }

    #[test]
    fn it_looks_for_the_rest_of_the_way_as_soon_as_it_is_through_a_part() {
        let (mut sim, middle) = bare();
        for (i, x) in (-24..=24).step_by(6).enumerate() {
            let zs = if i % 2 == 0 { -WIDE..=WIDE - 3 } else { 3 - WIDE..=WIDE };
            wall(&mut sim, middle + IVec3::X * x, zs, 3, Block::Stone);
        }
        let goal = middle + IVec3::X * 28;
        let mut hare = Animal::at(Kind::Hare, center(middle - IVec3::X * 28));
        let mut route = way(&mut sim, &mut hare, Through::Nothing, goal).expect("there's a way");
        assert!(route.ends_partway() && !route.is_through_a_part() && !hare.looks_again(Aim::Meal, sim.ticks));
        for p in route.points().to_vec() {
            hare.pos = center(p);
            route.path.go_on(&sim.world.chunks, hare.pos, 0.0);
        }
        hare.route = Some(route);
        assert!(hare.looks_again(Aim::Meal, sim.ticks));
        sim.animals.looks.set(0);
        let goals = || PlaceSet::from_iter([goal]);
        assert_eq!(sim.turn().finds_way(&mut hare, Aim::Meal, (Through::Nothing, false), goals), Some(true));
        assert!(hare.is_under_way(Aim::Meal));
    }

    #[test]
    fn it_digs_only_if_it_cannot_walk_there() {
        let (mut sim, middle) = bare();
        wall(&mut sim, middle + IVec3::X * 3, -WIDE..=WIDE - 1, 3, Block::Dirt);
        let goal = middle + IVec3::X * 6;
        let mut wolf = Animal::at(Kind::Wolf, center(middle));
        let goes_through = |sim: &mut Sim, wolf: &mut Animal| {
            let route = way(sim, wolf, Through::Soft, goal).expect("there's a way");
            route.points().iter().all(|p| p.z.abs() < 10)
        };
        assert!(!goes_through(&mut sim, &mut wolf), "it can go around, though that's far");
        wall(&mut sim, middle + IVec3::X * 3, WIDE..=WIDE, 3, Block::Dirt);
        assert!(goes_through(&mut sim, &mut wolf));
        assert!(way(&mut sim, &mut wolf, Through::Nothing, goal).is_none());
    }

    #[test]
    fn snowfall_changes_no_ways_and_they_swim_through_it_but_lower_under_a_lintel() {
        let (mut sim, middle) = bare();
        // The only way is through a doorway.
        wall(&mut sim, middle, -WIDE..=WIDE, 4, Block::Stone);
        wall(&mut sim, middle, 0..=0, 2, Block::Air);
        let goal = middle + IVec3::X * 8;
        let mut deer = Animal::at(Kind::Deer, center(middle - IVec3::X * 8));
        let turns = |route: Route| route.points()[..route.points().len() - 1].to_vec();
        let before = way(&mut sim, &mut deer, Through::Nothing, goal).map(turns);
        for x in (-WIDE..=WIDE).filter(|x| *x != 0) {
            wall(&mut sim, middle + IVec3::X * x, -5..=5, 3, Block::Snow);
        }
        wall(&mut sim, middle, 0..=0, 2, Block::Snow);
        let top = goal + IVec3::Y * 3;
        deer.pos.y += 3.0;
        assert_eq!(way(&mut sim, &mut deer, Through::Nothing, top).map(turns), before);
        let (mut lowest, mut highest) = (f32::INFINITY, f32::NEG_INFINITY);
        let gets_there = (0..60 * 60).any(|_| {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.turn().finds_way(&mut deer, Aim::Meal, (Through::Nothing, false), || PlaceSet::from_iter([top]));
            let wanted = deer.walk(&sim.world, 2.0);
            deer.step(&sim.world, wanted, deer.hops);
            let up = deer.pos.y - middle.y as f32;
            (lowest, highest) = if deer.pos.x.floor() == 0.0 { (lowest.min(up), highest) } else { (lowest, up) };
            (deer.pos - center(top)).with_y(0.0).length() < 0.5
        });
        assert!(gets_there && lowest < 0.6 && (1.7..1.9).contains(&highest), "{} {lowest} {highest}", deer.pos);
    }

    #[test]
    fn wolves_get_into_a_hole_unless_its_in_stone_with_a_hard_lid() {
        let (mut sim, middle) = bare();
        let mut wolf = Animal::at(Kind::Wolf, center(middle + IVec3::X * 5));
        let hole = middle - IVec3::Y * 3;
        let mut gets_in = |ground: Block, lid: Block| {
            for (x, y, z) in (-2..=2).flat_map(|x| (-4..0).flat_map(move |y| (-2..=2).map(move |z| (x, y, z)))) {
                sim.world.put(middle + IVec3::new(x, y, z), ground);
            }
            (0..2).for_each(|up| sim.world.put(hole + IVec3::Y * up, Block::Air));
            sim.world.put(middle - IVec3::Y, lid);
            sim.animals.looks.set(0);
            (wolf.route, wolf.looked) = (None, Default::default());
            sim.turn().finds_way(&mut wolf, Aim::Player, (Through::Soft, false), || PlaceSet::from_iter([hole]))
        };
        let holes = [(Block::Stone, Block::Dirt), (Block::Dirt, Block::Planks), (Block::Stone, Block::Planks)];
        assert_eq!(holes.map(|(ground, lid)| gets_in(ground, lid)), [Some(true), Some(true), Some(false)]);
    }

    #[test]
    fn rats_get_at_no_food_through_a_floor_or_on_a_high_shelf() {
        let (mut sim, middle) = bare();
        let mut rat = Animal::at(Kind::Rat, center(middle));
        let mut finds = |foot: Block, up: i32| {
            let goal = middle + IVec3::new(5, up, 0);
            sim.world.put(goal - IVec3::Y, foot);
            sim.world.put(goal, Block::Crate);
            let finds = way(&mut sim, &mut rat, Through::Soft, goal).is_some();
            sim.world.put(goal, Block::Air);
            finds
        };
        assert!(finds(Block::Stone, 0));
        assert!(!finds(Block::Stone, 4) && !finds(Block::Stone, -3));
    }

    #[test]
    fn a_wild_beaver_at_work_shuns_players() {
        let mut sim = made::sim(1, 1);
        let mut beaver = Animal::at(Kind::Beaver, sim.entities.me.player.pos);
        let here = PlaceSet::from_iter([sim.entities.me.player.pos.floor().as_ivec3()]);
        let shuns = |sim: &mut Sim, beaver: &Animal, aim| !sim.turn().shunned_by(beaver, aim, &here).is_empty();
        assert!(shuns(&mut sim, &beaver, Aim::Tree) && !shuns(&mut sim, &beaver, Aim::Meal));
        assert!(!shuns(&mut sim, &beaver, Aim::Home), "it still gets home");
        assert_eq!(sim.turn().shunned_by(&beaver, Aim::Home, &PlaceSet::default()).len(), 1);
        let far_at = |sim: &mut Sim, away: f32| {
            let beaver = Animal::at(Kind::Beaver, sim.entities.me.player.pos + Vec3::X * away);
            sim.turn().shunned_by(&beaver, Aim::Tree, &here)[0].1
        };
        assert!(
            far_at(&mut sim, 5.0) < 5.0 && far_at(&mut sim, 20.0) == Kind::Beaver.keeps_off(),
            "it can always leave"
        );
        beaver.life.tame = true;
        assert!(!shuns(&mut sim, &beaver, Aim::Tree));
    }

    #[test]
    fn a_rat_digs_its_way_to_food_deep_in_the_snow() {
        let (mut sim, middle) = bare();
        wall(&mut sim, middle + IVec3::X * 3, -WIDE..=WIDE, 3, Block::Dirt);
        (4..8).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -3..=3, 3, Block::Snow));
        let goal = middle + IVec3::X * 5;
        let mut rat = Animal::at(Kind::Rat, center(middle));
        let route = way(&mut sim, &mut rat, Through::Soft, goal).expect("it digs");
        assert_eq!((route.end(), route.goal()), (Some(goal), Some(goal)));
    }

    #[test]
    fn they_wade_on_the_ground_and_swim_with_their_head_out_where_snow_is_deeper() {
        for (kind, deep) in [(Kind::Deer, 1), (Kind::Deer, 3), (Kind::Hare, 1), (Kind::Bear, 1), (Kind::Wolf, 4)] {
            let (mut sim, middle) = bare();
            (-3..=3).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -3..=3, deep, Block::Snow));
            for from in [0.0, deep as f32] {
                let mut animal = Animal::at(kind, center(middle) + Vec3::Y * from);
                (0..60 * 5).for_each(|_| animal.step(&sim.world, Vec3::ZERO, false));
                let (up, tall) = (animal.pos.y - middle.y as f32, animal.size().1);
                let expected = (deep as f32 - 0.8 * tall).max(0.0);
                assert!((up - expected).abs() < 0.01, "{kind:?} in {deep} from {from}: {up}, not {expected}");
                assert!(animal.on_ground && !animal.is_in_the_air());
            }
        }
    }

    #[test]
    fn what_is_in_snow_is_in_the_cell_that_it_floats_in() {
        let (mut sim, middle) = bare();
        (-2..=2).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -2..=2, 3, Block::Snow));
        let under = |up: f32| sim.world.cell_under(center(middle) + Vec3::Y * up).y - middle.y;
        assert_eq!([0.0, 1.5, 2.95, 3.0].map(under), [0, 1, 3, 3]);
        let hare = Animal::at(Kind::Hare, center(middle + IVec3::X * 6));
        assert!(hare.could_reach(&sim.world, &PlaceSet::from_iter([middle + IVec3::Y * 3])));
    }

    #[test]
    fn it_finds_the_way_onto_snow_as_deep_as_it_gets() {
        let (mut sim, middle) = bare();
        (-1..=1).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -1..=1, DEEPEST, Block::Snow));
        let hare = Animal::at(Kind::Hare, center(middle + IVec3::X * 6));
        assert!(hare.could_reach(&sim.world, &PlaceSet::from_iter([middle + IVec3::Y * DEEPEST])));
    }

    #[test]
    fn it_arrives_on_top_of_snow_without_a_jump() {
        for kind in [Kind::Wolf, Kind::Deer, Kind::Bear] {
            let (mut sim, middle) = bare();
            (-6..=6).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -3..=3, 2, Block::Snow));
            let top = middle + IVec3::new(3, 2, 0);
            let mut animal = Animal::at(kind, center(middle + IVec3::new(-3, 2, 0)));
            (0..60).for_each(|_| animal.step(&sim.world, Vec3::ZERO, false));
            sim.turn().finds_way(&mut animal, Aim::Player, (Through::Soft, true), || PlaceSet::from_iter([top]));
            assert!(animal.is_under_way(Aim::Player));
            let arrives = (0..60 * 10).any(|_| {
                let wanted = animal.walk(&sim.world, 2.0);
                animal.step(&sim.world, wanted, animal.hops);
                assert!(!animal.is_in_the_air(), "{kind:?}");
                !animal.is_under_way(Aim::Player)
            });
            assert!(arrives, "{kind:?}: {}", animal.pos);
            assert!(animal.rise_to_someone(&sim.world, center(top)).abs() < 0.1, "{kind:?}");
        }
    }

    #[test]
    fn it_jumps_into_a_low_opening_with_snow_in_it() {
        let (mut sim, middle) = bare();
        // Only through there, a step up, with 2 blocks of room.
        (0..3).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -WIDE..=WIDE, 5, Block::Stone));
        for x in 0..3 {
            sim.world.put(middle + IVec3::new(x, 1, 0), Block::Snow5);
            sim.world.put(middle + IVec3::new(x, 2, 0), Block::Air);
        }
        let mut deer = Animal::at(Kind::Deer, center(middle - IVec3::X * 4));
        let goal = middle + IVec3::X * 6;
        let gets_there = (0..20 * 60).any(|_| {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.turn().finds_way(&mut deer, Aim::Meal, (Through::Nothing, false), || PlaceSet::from_iter([goal]));
            let wanted = deer.walk(&sim.world, 2.0);
            deer.step(&sim.world, wanted, deer.hops);
            deer.pos.distance(center(goal)) < 0.5
        });
        assert!(gets_there, "{}", deer.pos);
    }

    #[test]
    fn nobody_digs_out_what_is_over_a_doorway_that_it_can_duck_through() {
        let (mut sim, middle) = bare();
        wall(&mut sim, middle, -3..=3, 4, Block::Dirt);
        wall(&mut sim, middle, 0..=0, 2, Block::Air);
        (-4..0).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -3..=3, 2, Block::Snow));
        let wolf = Animal::at(Kind::Wolf, center(middle + IVec3::new(-1, 2, 0)));
        assert_eq!(sim.obstacle(&wolf, middle), None);
        sim.world.put(middle, Block::Dirt);
        assert_eq!(sim.obstacle(&wolf, middle), Some(middle));
    }

    #[test]
    #[ignore = "a report"]
    fn report_longest_look_of_a_herd() {
        let mut sim = made::sim(1, crate::LOAD_RADIUS);
        let from = sim.world.prepare(8, 8);
        while !sim.world.is_settled() {
            sim.stream();
        }
        let world = &mut sim.world;
        println!("{} chunks", world.chunks.loaded().count());
        let gait = Animal::at(Kind::Deer, from).gait();
        while world.footing.is_behind() {
            world.look_for_footing();
        }
        // Nobody gets so near to anywhere.
        for (name, to, near) in [("nothing", 100.0, -1.0), ("nearby", 60.0, 10.0), ("off land", 2000.0, 10.0)] {
            let start = std::time::Instant::now();
            let (way, looked) = world.paths().way_over_land(&gait, from, glam::Vec2::new(to, 0.0).into(), near);
            let took = start.elapsed().as_secs_f64() * 1000.0;
            println!("{name}: found {}, looked at {looked}, {took:.1} ms", way.is_some());
        }
    }
}
