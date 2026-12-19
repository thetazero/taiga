//! Shingles and what's made of planks come in each kind of wood, which differ in looks only. So rules ask about the one of
//! spruce.

use crate::Block;
use crate::block::Table;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// A kind of wood that there are planks of.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum Wood {
    #[default]
    Spruce,
    Pine,
    Larch,
    Birch,
    /// Weathered.
    Dead,
}

/// What there is of each wood but the planks, of spruce. The blocks of every other wood follow each other in this order.
const MADE: [Block; 59] = [
    Block::Stairs,
    Block::StairsEast,
    Block::StairsSouth,
    Block::StairsWest,
    Block::UpsideDownStairs,
    Block::UpsideDownStairsEast,
    Block::UpsideDownStairsSouth,
    Block::UpsideDownStairsWest,
    Block::Slab,
    Block::TopSlab,
    Block::Fence,
    Block::Gate,
    Block::OpenGate,
    Block::Ladder,
    Block::LadderEast,
    Block::LadderSouth,
    Block::LadderWest,
    Block::Door,
    Block::DoorTop,
    Block::OpenDoor,
    Block::OpenDoorTop,
    Block::Window,
    Block::Crate,
    Block::Rack,
    Block::Chest,
    Block::Chair,
    Block::ChairEast,
    Block::ChairSouth,
    Block::ChairWest,
    Block::Table,
    Block::LitTable,
    Block::Shelf,
    Block::ShelfEast,
    Block::ShelfSouth,
    Block::ShelfWest,
    Block::LitShelf,
    Block::LitShelfEast,
    Block::LitShelfSouth,
    Block::LitShelfWest,
    Block::Trapdoor,
    Block::TrapdoorEast,
    Block::TrapdoorSouth,
    Block::TrapdoorWest,
    Block::OpenTrapdoor,
    Block::OpenTrapdoorEast,
    Block::OpenTrapdoorSouth,
    Block::OpenTrapdoorWest,
    Block::Shingles,
    Block::ShingleStairs,
    Block::ShingleStairsEast,
    Block::ShingleStairsSouth,
    Block::ShingleStairsWest,
    Block::ShingleUpsideDownStairs,
    Block::ShingleUpsideDownStairsEast,
    Block::ShingleUpsideDownStairsSouth,
    Block::ShingleUpsideDownStairsWest,
    Block::ShingleSlab,
    Block::ShingleTopSlab,
    Block::Flap,
];

impl Wood {
    pub const ALL: [Self; 5] = [Wood::Spruce, Wood::Pine, Wood::Larch, Wood::Birch, Wood::Dead];

    pub fn planks(self) -> Block {
        match self {
            Wood::Spruce => Block::Planks,
            Wood::Pine => Block::PinePlanks,
            Wood::Larch => Block::LarchPlanks,
            Wood::Birch => Block::BirchPlanks,
            Wood::Dead => Block::DeadPlanks,
        }
    }

    pub fn shingles(self) -> Block {
        Block::Shingles.of_wood(self)
    }

    /// The first block that's made of it, unless it's spruce.
    fn first(self) -> Option<Block> {
        match self {
            Wood::Spruce => None,
            Wood::Pine => Some(Block::PineStairs),
            Wood::Larch => Some(Block::LarchStairs),
            Wood::Birch => Some(Block::BirchStairs),
            Wood::Dead => Some(Block::DeadStairs),
        }
    }

    /// The same as `MADE[i]`, of this wood.
    fn made(self, i: usize) -> Block {
        self.first().map_or(MADE[i], |first| first.plus(i as u8))
    }
}

impl Block {
    /// The wood of planks, and of what comes in the look of each kind of them.
    pub fn wood(self) -> Option<Wood> {
        // It's asked all the time, as is the next.
        static WOODS: LazyLock<Table<Option<Wood>>> = LazyLock::new(|| {
            Block::table(|block| {
                let is_of = |wood: &Wood| wood.planks() == block || (0..MADE.len()).any(|i| wood.made(i) == block);
                Wood::ALL.into_iter().find(is_of)
            })
        });
        WOODS[self as usize]
    }

    /// The same of spruce, which it's just like in all but looks. Anything that doesn't come in kinds of wood is as it is.
    #[inline]
    pub fn in_spruce(self) -> Self {
        static IN_SPRUCE: LazyLock<Table<Block>> = LazyLock::new(|| Block::table(|block| block.of_wood(Wood::Spruce)));
        IN_SPRUCE[self as usize]
    }

    /// The same of another wood.
    pub fn of_wood(self, wood: Wood) -> Self {
        let Some(now) = self.wood() else { return self };
        match (0..MADE.len()).find(|&i| now.made(i) == self) {
            Some(i) => wood.made(i),
            None => wood.planks(),
        }
    }

    /// What `change` makes of the one of spruce, in its own wood.
    pub fn in_its_wood(self, change: impl FnOnce(Self) -> Self) -> Self {
        let changed = change(self.in_spruce());
        self.wood().map_or(changed, |wood| changed.of_wood(wood))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::Material;
    use crate::{Item, RECIPES};

    #[test]
    fn kinds_of_wood_differ_in_looks_only() {
        let about = |block: Block| {
            let item = Item::Block(block);
            let burns = (item.fuel(), item.engine_fuel(), item.weight(), block.weight(), block.reach());
            let light = (block.is_opaque(), block.blocks_light(), block.is_wall());
            let holds = (block.is_solid(), block.standing_height(), block.stands_in_snow(), block.holds_things());
            let parts = (block.stairs(), block.is_low_slab(), block.is_top_slab(), block.in_fence(), block.is_fence());
            let looks = (block.ladder(), block.is_door(), block.is_door_top(), block.is_open_door(), block.trapdoor());
            (burns, light, holds, parts, looks, Material::of(block))
        };
        for &block in Block::ALL {
            assert_eq!(about(block), about(block.in_spruce()), "{block:?}");
        }
    }

    #[test]
    fn everything_made_of_wood_keeps_its_wood() {
        for wood in Wood::ALL {
            let all: Vec<_> = Block::ALL.iter().filter(|b| b.wood() == Some(wood)).collect();
            assert_eq!(all.len(), MADE.len() + 1);
            for &block in all {
                assert_eq!(block.in_spruce().of_wood(wood), block);
                assert_eq!(block.toggled().map(Block::in_spruce), block.in_spruce().toggled());
                for other in [Some(block.whole()), Some(block.as_carried()), block.toggled()].into_iter().flatten() {
                    assert_eq!(other.wood(), Some(wood), "{block:?} became {other:?}");
                }
                // Its name is that of the one of spruce, with that of the wood.
                let names = block.name().replace(wood.planks().name().trim_end_matches(" planks"), "spruce");
                let spruce = block.in_spruce().name();
                assert_eq!(names.replace("spruce ", ""), spruce.replace("spruce ", ""));
            }
        }
    }

    #[test]
    fn it_is_made_of_its_wood_and_takes_as_much_as_of_spruce() {
        for recipe in RECIPES {
            let (Item::Block(made), count) = recipe.makes else { continue };
            let Some(wood) = made.wood().filter(|_| !made.is_planks()) else { continue };
            // Thin logs give less.
            let of_spruce = (Item::Block(made.in_spruce()), count);
            let of_spruce = RECIPES.iter().find(|r| r.makes == of_spruce).expect("as many are made of spruce");
            let burns = |recipe: &crate::Recipe| {
                recipe.needs.iter().filter_map(|(need, n)| Some(need.items()[0].fuel()? * *n as f32)).sum::<f32>()
            };
            assert_eq!(burns(recipe), burns(of_spruce), "{made:?}");
            let blocks = |&item: &Item| if let Item::Block(block) = item { Some(block) } else { None };
            let mut takes = recipe.needs.iter().flat_map(|(need, _)| need.items()).filter_map(blocks);
            let (from, other) = (takes.next().unwrap(), takes.next());
            let is_right = match made.whole().is_shingles() {
                // Those are split from logs, which planks of the same wood are from.
                true if made.is_shingles() => RECIPES.iter().any(|r| {
                    r.makes.0 == Item::Block(wood.planks()) && r.needs[0].0.items().contains(&Item::Block(from))
                }),
                true => from == wood.shingles(),
                false => from == wood.planks(),
            };
            assert!(is_right && other.is_none(), "{made:?} is made of {from:?}");
        }
    }

    #[test]
    fn what_was_made_before_there_were_kinds_of_it_is_of_spruce() {
        for (before, now) in [
            ("stairs", Block::Stairs),
            ("slab", Block::Slab),
            ("fence", Block::Fence),
            ("fence gate", Block::Gate),
            ("door", Block::Door),
            ("crate", Block::Crate),
            ("chest", Block::Chest),
            ("rawhide window", Block::Window),
            ("rack", Block::Rack),
            ("ladder", Block::Ladder),
        ] {
            assert_eq!((Block::named(before), Item::named(before)), (Some(now), Some(Item::Block(now))));
        }
    }
}
