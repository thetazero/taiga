//! What each player has done in a world, all counted up. It's for fun, and for `advancements`, which go by nothing else.
//!
//! The server counts, as it does what players do. Clients ask for their own player's: see `Question::Stats`.

use crate::animals::Kind;
use crate::hands::drops;
use crate::methods::METHODS;
use crate::sleds::SledKind;
use crate::torus::AROUND;
use crate::{Block, Item, Point, RECIPES, Sim, TICK};
use glam::{IVec3, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

/// What a count is in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unit {
    Times,
    Seconds,
    Blocks,
}

/// What a stat is counted by, besides altogether.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum By {
    Nothing,
    /// The kind of animal, or `PLAYER`.
    Animal,
    Item,
    /// One of `WAYS`.
    Way,
}

macro_rules! stats {
    ($($(#[$about:meta])* $stat:ident = $name:literal, $by:ident, $unit:ident;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
        pub enum Stat {
            $($(#[$about])* $stat,)*
        }

        impl Stat {
            pub const ALL: [Self; [$($name),*].len()] = [$(Self::$stat),*];

            /// What it's called on the screen, in saves and in files with advancements.
            pub fn name(self) -> &'static str {
                match self { $(Self::$stat => $name,)* }
            }

            pub fn by(self) -> By {
                match self { $(Self::$stat => By::$by,)* }
            }

            pub fn unit(self) -> Unit {
                match self { $(Self::$stat => Unit::$unit,)* }
            }
        }
    };
}

stats! {
    /// How long they were there, and alive.
    Played = "played", Nothing, Seconds;
    Winters = "winters survived", Nothing, Times;
    Died = "died", Nothing, Times;
    Walked = "walked", Nothing, Blocks;
    Skied = "skied", Nothing, Blocks;
    Swum = "swum", Nothing, Blocks;
    /// On an animal.
    Ridden = "ridden", Nothing, Blocks;
    /// In or on a boat.
    Boated = "boated", Nothing, Blocks;
    /// On sleds, carts and trains.
    Driven = "driven", Nothing, Blocks;
    Around = "around the world", Way, Times;
    Killed = "killed", Animal, Times;
    Caught = "caught", Animal, Times;
    Tamed = "tamed", Animal, Times;
    Dug = "dug", Item, Times;
    Placed = "placed", Item, Times;
    Crafted = "crafted", Item, Times;
    /// Metal that they took out of a cast, which was ore as it went in, or another metal.
    Smelted = "smelted", Item, Times;
    Eaten = "eaten", Item, Times;
}

/// What a player is among those `Killed`.
pub const PLAYER: &str = "player";
/// The ways around the world: along x and along z.
pub const WAYS: [&str; 2] = ["east to west", "north to south"];

/// What there's a way to get, by what it's counted as once it's placed: by digging, by hand, or in the world. Not water, or a
/// crop as it grows.
static COME_BY: LazyLock<HashSet<Item>> = LazyLock::new(|| {
    // Some things only come of a block in some places, or at some times.
    let tries = || (0..32).map(|i| (IVec3::new(i, 64 + i / 4, 3 * i), i as u32));
    let dug = Block::ALL.iter().flat_map(|&block| tries().flat_map(move |(p, now)| drops(block, p, now)));
    let made = METHODS.iter().flat_map(|method| method.gives.iter().copied());
    let crafted = RECIPES.iter().map(|recipe| recipe.makes);
    let all = dug.chain(made).chain(crafted).filter(|&(_, count)| count > 0);
    all.map(|(item, _)| item.places().map_or(item, Block::counted_as)).collect()
});

impl Stat {
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|stat| stat.name() == name)
    }

    /// Whether it's ever counted for something that's called this.
    pub fn is_of(self, name: &str) -> bool {
        match self.by() {
            By::Nothing => false,
            By::Animal if self == Self::Killed && name == PLAYER => true,
            By::Animal => Kind::named(name).is_some_and(|kind| match self {
                Self::Caught => kind.swims(),
                Self::Tamed => kind.is_tamable(),
                _ => true,
            }),
            // By the block, as an item may have the same name, like mushrooms.
            // Litter is picked up, not dug.
            By::Item if self == Self::Dug => Block::ALL.iter().any(|b| !b.is_litter() && b.counted_as().name() == name),
            // Not by a name that it once had, as it isn't counted by that.
            By::Item => Item::named(name).filter(|item| item.name() == name).is_some_and(|item| match (self, item) {
                (Self::Placed, Item::Keel) => true,
                (Self::Placed, _) if SledKind::of(item).is_some() => true,
                (Self::Placed, _) => {
                    item.places().is_some_and(|block| block.counted_as() == item) && COME_BY.contains(&item)
                }
                (Self::Crafted, _) => RECIPES.iter().any(|recipe| recipe.makes.0 == item),
                (Self::Smelted, _) => matches!(item, Item::Ingot(metal) if metal.melts_at().is_some()),
                _ => item.kcal().is_some(),
            }),
            By::Way => WAYS.contains(&name),
        }
    }
}

/// How much of something there was: altogether, and of each.
#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct Count {
    pub all: f64,
    pub of: BTreeMap<String, f64>,
}

#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct Stats(BTreeMap<Stat, Count>);

impl Stats {
    pub fn get(&self, stat: Stat) -> Option<&Count> {
        self.0.get(&stat)
    }

    /// How much it is of this, or altogether.
    pub fn total(&self, stat: Stat, of: Option<&str>) -> f64 {
        let count = self.get(stat);
        count.map_or(0.0, |count| of.map_or(count.all, |of| count.of.get(of).copied().unwrap_or(0.0)))
    }

    pub fn add(&mut self, stat: Stat, count: f64) {
        if count > 0.0 {
            self.0.entry(stat).or_default().all += count;
        }
    }

    pub fn add_of(&mut self, stat: Stat, of: &str, count: f64) {
        if count > 0.0 {
            self.add(stat, count);
            let each = &mut self.0.entry(stat).or_default().of;
            match each.get_mut(of) {
                Some(all) => *all += count,
                None => drop(each.insert(of.into(), count)),
            }
        }
    }

    /// All of it, with an empty name for what isn't counted by anything.
    pub(crate) fn rows(&self) -> impl Iterator<Item = (Stat, &str, f64)> {
        self.0.iter().flat_map(|(&stat, count)| {
            let whole = (stat.by() == By::Nothing).then_some((stat, "", count.all));
            whole.into_iter().chain(count.of.iter().map(move |(of, count)| (stat, of.as_str(), *count)))
        })
    }

    /// Add one of those again.
    pub(crate) fn add_row(&mut self, stat: Stat, of: &str, count: f64) {
        if stat.by() == By::Nothing { self.add(stat, count) } else { self.add_of(stat, of, count) }
    }
}

/// How far someone got along x or z since they set out, and the farthest that was each way, in blocks. Unlike coordinates, it goes
/// on counting past the seam.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub(crate) struct Trek {
    pub at: f64,
    pub from: f64,
    pub to: f64,
}

impl Trek {
    /// Go on by this far. Returns whether they've now been everywhere on the way around the world. Then it starts over.
    fn go(&mut self, by: f32) -> bool {
        self.at += f64::from(by);
        (self.from, self.to) = (self.from.min(self.at), self.to.max(self.at));
        let is_around = self.to - self.from >= f64::from(AROUND);
        if is_around {
            *self = Self::default();
        }
        is_around
    }
}

/// How someone gets about.
#[derive(Clone, Copy)]
struct Goes {
    rides: bool,
    drives: bool,
    boated: bool,
    swims: bool,
    skis: bool,
}

impl Goes {
    fn stat(self) -> Stat {
        match self {
            Self { rides: true, .. } => Stat::Ridden,
            Self { drives: true, .. } => Stat::Driven,
            Self { boated: true, .. } => Stat::Boated,
            Self { swims: true, .. } => Stat::Swum,
            Self { skis: true, .. } => Stat::Skied,
            _ => Stat::Walked,
        }
    }
}

impl Sim {
    /// Count the tick that just passed for a player who's up, and how far they got in it.
    pub(crate) fn count_tick(&mut self) {
        self.entities.me.stats.add(Stat::Played, TICK.into());
        let went = self.went(self.entities.me.player.previous_pos);
        // Their body stays where it is while they fly around.
        if went == Vec2::ZERO || self.entities.me.player.is_spectating() {
            return;
        }
        let id = self.entities.me.id;
        let goes = Goes {
            rides: self.entities.me.player.rides.is_some(),
            drives: self.entities.sleds.iter().any(|sled| sled.rider == Some(id)),
            boated: self.entities.me.player.aboard
                || self.entities.boats.iter().any(|boat| boat.rowers.iter().any(|(who, _)| *who == id)),
            swims: self.entities.me.here.in_water,
            skis: self.entities.me.player.skis,
        };
        self.entities.me.stats.add(goes.stat(), went.length().into());
        for (i, way) in WAYS.into_iter().enumerate() {
            if self.entities.me.treks[i].go(went[i]) {
                self.entities.me.stats.add_of(Stat::Around, way, 1.0);
            }
        }
    }

    fn went(&self, from: Point) -> Vec2 {
        self.entities.me.player.pos.xz() - from.xz()
    }

    /// How much a stat of the player is of this, or altogether, also if it's kept elsewhere.
    pub(crate) fn total(&self, stat: Stat, of: Option<&str>) -> f64 {
        match stat {
            Stat::Winters => self.entities.me.winters.into(),
            Stat::Died => self.entities.me.times_died.into(),
            _ => self.entities.me.stats.total(stat, of),
        }
    }

    /// The player's stats, with those that are kept elsewhere.
    pub fn all_stats(&self) -> Stats {
        let mut stats = self.entities.me.stats.clone();
        [Stat::Winters, Stat::Died].into_iter().for_each(|stat| stats.add(stat, self.total(stat, None)));
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::{By, Harm};
    use crate::food::{Batch, Holder, Stored};
    use crate::{Action, Animal, Berry, Bush, Input, Metal, Move, PlayerId, made};
    use glam::Vec3;

    #[test]
    fn flying_around_with_cheats_gets_nobody_anywhere() {
        let mut sim = made::sim(1, 1);
        let mut went = |flies: bool| {
            if flies {
                sim.entities.me.player.spectate();
            }
            sim.entities.me.player.hold_still();
            sim.entities.me.player.pos += Vec3::X;
            sim.count_tick();
            sim.entities.me.stats.total(Stat::Walked, None)
        };
        assert_eq!([went(false), went(true)], [1.0, 1.0]);
    }

    #[test]
    fn it_counts_altogether_and_of_each() {
        let mut stats = Stats::default();
        stats.add_of(Stat::Killed, "deer", 2.0);
        stats.add_of(Stat::Killed, "wolf", 1.0);
        stats.add(Stat::Walked, 2.5);
        stats.add(Stat::Swum, 0.0);
        assert_eq!([None, Some("deer"), Some("bear")].map(|of| stats.total(Stat::Killed, of)), [3.0, 2.0, 0.0]);
        assert!(stats.get(Stat::Swum).is_none());
        let mut again = Stats::default();
        stats.rows().for_each(|(stat, of, count)| again.add_row(stat, of, count));
        assert_eq!(again, stats);
    }

    #[test]
    fn each_has_its_own_name() {
        for stat in Stat::ALL {
            assert_eq!(Stat::named(stat.name()), Some(stat));
        }
        assert!(Stat::Killed.is_of("ice dragon") && Stat::Killed.is_of(PLAYER) && !Stat::Tamed.is_of(PLAYER));
        assert!(Stat::Smelted.is_of("copper ingot") && !Stat::Smelted.is_of("deer") && !Stat::Walked.is_of("deer"));
    }

    #[test]
    fn around_the_world_is_all_the_way_from_anywhere_on_it() {
        let (mut trek, tenth) = (Trek::default(), AROUND as f32 / 10.0);
        let mut go = |tenths: i32| (0..tenths.abs()).any(|_| trek.go(tenth * tenths.signum() as f32));
        // There and back isn't.
        assert!(!go(6) && !go(-6));
        // They've been six tenths that way already, so it's only four more this way.
        assert!(!go(-3) && go(-1));
        assert!(!go(9) && go(1));
    }

    #[test]
    fn how_someone_goes_is_only_one_thing() {
        let walks = Goes { rides: false, drives: false, boated: false, swims: false, skis: false };
        assert_eq!(walks.stat(), Stat::Walked);
        assert_eq!(Goes { skis: true, ..walks }.stat(), Stat::Skied);
        assert_eq!(Goes { skis: true, swims: true, ..walks }.stat(), Stat::Swum);
        assert_eq!(Goes { boated: true, swims: true, ..walks }.stat(), Stat::Boated);
        assert_eq!(Goes { rides: true, swims: true, ..walks }.stat(), Stat::Ridden);
    }

    #[test]
    fn walking_counts_but_dying_and_starting_again_does_not() {
        let mut sim = made::sim(1, 2);
        sim.animals.spawning = false;
        let ahead = Input { walk: Vec2::Y, ..Input::default() };
        (0..60).for_each(|_| sim.tick(&ahead));
        let walked = sim.entities.me.stats.total(Stat::Walked, None);
        assert!((1.0..6.0).contains(&walked), "{walked}");
        assert!((sim.entities.me.stats.total(Stat::Played, None) - 1.0).abs() < 0.1);
        assert!(sim.entities.me.treks.iter().any(|trek| trek.at != 0.0));
        sim.respawn();
        assert_eq!(sim.entities.me.treks, <[Trek; 2]>::default());
        sim.tick(&Input::default());
        assert!(sim.entities.me.stats.total(Stat::Walked, None) - walked < 0.5);
    }

    #[test]
    fn whoever_strikes_the_last_blow_killed_it() {
        let mut sim = made::sim(1, 1);
        let other = PlayerId(5);
        sim.join(other);
        let mut deer = Animal::at(Kind::Deer, sim.entities.me.player.pos);
        let blow = |amount| Harm::weapon(amount, Point::from(Vec3::ZERO), Vec3::X);
        let me = sim.entities.me.id;
        sim.around.wound(&mut sim.entities.me, &mut deer, &By::Player(me), &blow(1.0));
        assert_eq!(sim.entities.me.stats.total(Stat::Killed, None), 0.0);
        sim.around.wound(&mut sim.entities.me, &mut deer, &By::Player(other), &blow(1000.0));
        assert_eq!(sim.entities.me.stats.total(Stat::Killed, None), 0.0);
        let killed = sim.as_player(other, |sim| sim.entities.me.stats.total(Stat::Killed, Some("deer")));
        assert_eq!(killed, Some(1.0));
    }

    #[test]
    fn what_is_crafted_counts() {
        let mut sim = made::sim(1, 1);
        let recipe = RECIPES.iter().position(|r| r.makes.0 == Item::Block(Block::Planks)).unwrap();
        sim.entities.me.inventory.add(RECIPES[recipe].needs[0].0.items()[0], 3 * RECIPES[recipe].needs[0].1);
        sim.act(&Action::Move(Move::Craft { recipe, all: true }));
        let made = 3 * RECIPES[recipe].makes.1;
        assert_eq!(sim.entities.me.stats.total(Stat::Crafted, Some("spruce planks")), f64::from(made));
        sim.act(&Action::Move(Move::Craft { recipe, all: false }));
        assert_eq!(sim.entities.me.stats.total(Stat::Crafted, None), f64::from(made), "there was nothing left");
    }

    #[test]
    fn what_is_dug_and_placed_counts_by_its_plain_name() {
        let mut sim = made::sim(1, 1);
        let at = sim.entities.me.player.pos.floor().as_ivec3() + glam::IVec3::X * 2;
        sim.world.set(at, Block::OpenDoor);
        sim.count_dug(Block::OpenDoor, at);
        assert_eq!(sim.entities.me.stats.total(Stat::Dug, Some(Block::Door.name())), 1.0);
        assert!(Stat::Dug.is_of(Block::Door.name()) && !Stat::Dug.is_of(Block::OpenDoor.name()));

        // Only its berries come off first.
        let bush = |state| Berry::Blueberry.bush(state);
        [Bush::Ripe, Bush::Bare].map(bush).into_iter().for_each(|block| sim.count_dug(block, at));
        assert_eq!(sim.entities.me.stats.total(Stat::Dug, Some(bush(Bush::Bare).name())), 1.0);

        // A cast that's dug out gives its metal, too.
        let ingot = Item::Ingot(Metal::Copper);
        sim.crates.insert(at, Stored { smelted: 2, ..Stored::new(ingot) });
        sim.count_dug(Block::Cast, at);
        assert_eq!(sim.entities.me.stats.total(Stat::Smelted, Some(ingot.name())), 2.0);

        // Ice is put down as much at once as there's room for.
        let ice = Block::IceLayer1.counted_as();
        sim.entities.me.inventory.add(ice, 5);
        let ground = at - glam::IVec3::Y;
        [(ground, Block::Stone), (at, Block::Air)].into_iter().for_each(|(p, block)| sim.world.set(p, block));
        sim.place(Block::IceLayer1, crate::hands::Target { pos: ground, front: at });
        assert_eq!(
            (sim.entities.me.stats.total(Stat::Placed, Some(ice.name())), sim.entities.me.inventory.count(ice)),
            (5.0, 0)
        );
        sim.world.set(at, Block::Air);
        sim.entities.me.inventory.add(Item::Sled, 1);
        sim.place_sled(crate::hands::Target { pos: ground, front: at }, SledKind::Sled);
        assert_eq!((sim.entities.me.stats.total(Stat::Placed, Some("sled")), sim.entities.sleds.len()), (1.0, 1));
    }

    #[test]
    fn what_never_happens_is_no_goal() {
        for (stat, can, cannot) in [
            (Stat::Dug, "mushroom", "open door"),
            (Stat::Dug, "reeds", "rock"),
            (Stat::Dug, "copper ingot", "titanium ingot"),
            (Stat::Dug, "stone", Block::Pebbles.name()),
            (Stat::Placed, "sled", "wool"),
            (Stat::Placed, "keel", "barley grain"),
            (Stat::Placed, "stone", "sprouting barley"),
            (Stat::Placed, "rock", "water"),
            // It's a young one that's planted.
            (Stat::Placed, "blueberry bush", "ripe barley"),
            (Stat::Placed, "spruce planks", "mushroom"),
            (Stat::Smelted, "steel ingot", "titanium ingot"),
            (Stat::Smelted, "iron ingot", "stick"),
            (Stat::Crafted, "bow", "rotten food"),
            (Stat::Eaten, "flatbread", "saddle"),
            (Stat::Eaten, "medium raw meat", "raw meat"),
            (Stat::Caught, "pike", "bear"),
            (Stat::Tamed, "wolf", "pike"),
        ] {
            assert!(stat.is_of(can) && !stat.is_of(cannot), "{stat:?}");
        }
    }

    #[test]
    fn metal_counts_as_smelted_only_once() {
        let mut sim = made::sim(1, 1);
        let ingot = Item::Ingot(Metal::Copper);
        let holder = Holder::Block(glam::IVec3::ZERO);
        let mut cast = Stored { smelted: 2, ..Stored::new(ingot) };
        // One of them was put there as it is.
        cast.pile.add(Batch { rot: 0.0, count: 3 });
        sim.crates.insert(glam::IVec3::ZERO, cast);
        let mut smelted = || {
            assert!(sim.take_stored(holder, 1));
            sim.entities.me.stats.total(Stat::Smelted, Some(ingot.name()))
        };
        assert_eq!([smelted(), smelted(), smelted()], [1.0, 2.0, 2.0]);
    }
}
