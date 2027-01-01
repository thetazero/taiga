//! What can be put into a screenshot that takes more than a block: boats with people in them, and people who fish.

use crate::feats::Page;
use glam::Vec2;
use taiga_sim::advancements::Feats;
use taiga_sim::boats::{Boat, Fitting, Hull, Section, WIDEST};
use taiga_sim::food::{Batch, CRATE_HOLDS, Stored};
use taiga_sim::sleds::Loaded;
use taiga_sim::{Advancements, Block, Input, Item, PlayerId, Sim, Stat, Stats, TICK};

/// What's on the hook of those who fish.
const BAIT: &str = "small raw meat";

/// A number that may have a height, like `3.5@60`.
pub fn with_height(s: &str) -> Option<(f32, Option<f32>)> {
    match s.split_once('@') {
        Some((x, y)) => Some((x.parse().ok()?, Some(y.parse().ok()?))),
        None => Some((s.parse().ok()?, None)),
    }
}

/// What someone may have done who played for some weeks, in a world with advancements or without.
pub fn some_feats(advancements: bool) -> Page {
    let mut stats = Stats::default();
    let totals = [
        (Stat::Played, 95_000.0),
        (Stat::Winters, 1.0),
        (Stat::Died, 4.0),
        (Stat::Walked, 38_250.0),
        (Stat::Skied, 6_420.0),
        (Stat::Swum, 310.0),
        (Stat::Boated, 740.0),
    ];
    totals.into_iter().for_each(|(stat, count)| stats.add(stat, count));
    for (stat, of, count) in [
        (Stat::Killed, "deer", 23.0),
        (Stat::Killed, "hare", 11.0),
        (Stat::Killed, "wolf", 5.0),
        (Stat::Killed, "bear", 1.0),
        (Stat::Tamed, "deer", 3.0),
        (Stat::Tamed, "wolf", 1.0),
        (Stat::Dug, "stone", 912.0),
        (Stat::Dug, "spruce log", 401.0),
        (Stat::Placed, "spruce planks", 640.0),
        (Stat::Placed, "stone", 288.0),
        (Stat::Placed, "torch", 57.0),
        (Stat::Crafted, "spruce planks", 820.0),
        (Stat::Crafted, "stone pick", 9.0),
        (Stat::Crafted, "copper pick", 2.0),
        (Stat::Smelted, "copper ingot", 17.0),
        (Stat::Eaten, "blueberries", 210.0),
        (Stat::Eaten, "flatbread", 34.0),
    ] {
        stats.add_of(stat, of, count);
    }
    if !advancements {
        return Page::of(Feats { stats, ..Feats::default() });
    }
    let all = Advancements::default();
    let earned = all.all().filter(|one| one.is_reached(|stat, of| stats.total(stat, of))).map(|one| one.name.clone());
    let earned = earned.collect();
    Page::of(Feats { stats, lines: all.lines().to_vec(), earned })
}

/// A boat to put somewhere.
#[derive(Debug, PartialEq)]
pub struct Moored {
    at: Vec2,
    /// Degrees.
    yaw: f32,
    sections: Vec<Section>,
    /// Which seats have someone in them: the section, and which block of it.
    taken: Vec<(usize, usize)>,
}

impl Moored {
    /// Like `10,20,90,wood,-.r-.lf.s-`. The last part is its sections from bow to stern, and what's in each block of
    /// those: nothing, a seat, a seat with a rower, or a crate of logs or fish.
    pub fn parse(s: &str) -> Option<Self> {
        let [x, z, yaw, hull, layout] = s.split(',').collect::<Vec<_>>()[..] else { return None };
        let hull = match hull {
            "wood" => Hull::Wood,
            "hide" => Hull::Hide,
            _ => return None,
        };
        let (mut sections, mut taken) = (Vec::new(), Vec::new());
        for (n, row) in layout.split('.').enumerate() {
            if row.is_empty() || row.len() > WIDEST {
                return None;
            }
            let mut section = Section { width: row.len(), hull: Some(hull), ..Default::default() };
            for (i, what) in row.chars().enumerate() {
                section.room[i] = match what {
                    '-' => None,
                    's' => Some(Fitting::Seat),
                    'r' => {
                        taken.push((n, i));
                        Some(Fitting::Seat)
                    }
                    'l' => Some(Fitting::Crate(full_crate(Item::Block(Block::SpruceLog)))),
                    'f' => Some(Fitting::Crate(full_crate(Item::named("medium raw fish")?))),
                    _ => return None,
                };
            }
            sections.push(section);
        }
        Some(Self { at: Vec2::new(x.parse().ok()?, z.parse().ok()?), yaw: yaw.parse().ok()?, sections, taken })
    }

    /// Put it on the water. `rowers` are who's left to sit in the boats.
    pub fn launch(&self, sim: &mut Sim, rowers: &mut impl Iterator<Item = PlayerId>) {
        sim.world.prepare(self.at.x.floor() as i32, self.at.y.floor() as i32);
        let place = sim.world.place_to_float(self.at.into()).expect("there's no water for the boat");
        let mut boat = Boat::at(place, self.yaw.to_radians());
        boat.sections = self.sections.clone();
        boat.rowers =
            self.taken.iter().map(|&seat| (rowers.next().expect("there aren't enough friends to row"), seat)).collect();
        sim.entities.boats.push(boat);
    }
}

pub fn full_crate(item: Item) -> Loaded {
    let mut stored = Stored::new(item);
    stored.pile.add(Batch { rot: 0.0, count: (CRATE_HOLDS / item.weight()) as u32 });
    Loaded { stored: Some(stored), chest: None, ..Default::default() }
}

/// Cast the rod that a player holds, and wait.
pub fn cast(sim: &mut Sim, id: PlayerId, seconds: f32) {
    sim.as_player(id, |sim| {
        sim.entities.me.inventory.add(Item::named(BAIT).expect("it's an item"), 1);
        sim.tick(&Input { use_held: true, ..Default::default() });
        (0..(seconds / TICK) as u32).for_each(|_| sim.tick(&Input::default()));
        let line = sim.entities.me.line.as_ref().expect("they have no rod, or pulled it out");
        println!("a float is at {}, {}", line.pos, if line.floats { "in water" } else { "not in water" });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boats_are_laid_out_from_bow_to_stern() {
        let boat = Moored::parse("10,-20.5,90,wood,-.r-.lf.sr").unwrap();
        assert_eq!((boat.at, boat.yaw), (Vec2::new(10.0, -20.5), 90.0));
        assert_eq!(boat.sections.iter().map(|s| s.width).collect::<Vec<_>>(), [1, 2, 2, 2]);
        assert_eq!(boat.taken, [(1, 0), (3, 1)]);
        assert_eq!(boat.sections[3].room[..2], [Some(Fitting::Seat), Some(Fitting::Seat)]);
        assert!(matches!(boat.sections[2].room[0], Some(Fitting::Crate(_))));
    }

    #[test]
    fn boats_that_cant_be_built_are_refused() {
        for wrong in ["1,2,3,wood,-----", "1,2,3,stone,--", "1,2,3,wood,x", "1,2,wood,-", "1,2,3,wood,-..-"] {
            assert_eq!(Moored::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn heights_are_optional() {
        assert_eq!(with_height("-3.5@60"), Some((-3.5, Some(60.0))));
        assert_eq!(with_height("7"), Some((7.0, None)));
        assert_eq!(with_height("7@"), None);
    }
}
