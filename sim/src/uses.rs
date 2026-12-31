//! What things do that are of use by themselves, in a sentence or two, for the recipe viewer. What's made of them, and how they
//! burn, isn't said here, nor is anything of what's only to build with.

use crate::block::EngineSize;
use crate::metal::Tool;
use crate::sleds::SledKind;
use crate::torches::TorchKind;
use crate::{Block, Item, Metal, worn_in};

/// What something is for, if it does anything.
pub fn does(item: Item) -> Option<&'static str> {
    if let Some(tool) = item.tool() {
        return Some(tool_does(tool));
    }
    if let Some(kind) = SledKind::of(item) {
        return Some(kind.does());
    }
    Some(match item {
        Item::Block(block) => return block_does(block),
        Item::Armor(_) => "Worn over clothes. It takes some of the harm out of bites and blows, but isn't warm.",
        Item::Skis => "Worn instead of boots, to glide over snow and ice. They're fast downhill, but not warm.",
        Item::MinersHelmet => "Worn, it lights what's around, and takes half the harm out of falling blocks.",
        _ if worn_in(item).is_some() => "Worn, it keeps you warmer. Fur is the warmest, then wool, leather and linen.",
        Item::Bow => "Hold the left button to draw it, and let go to shoot an arrow.",
        Item::Arrow => "Shot with a bow.",
        Item::FishingRod => {
            "With meat or berries as bait, cast it into water with the right button. Press it again when a fish bites."
        }
        Item::Keel => "Put it down to start a boat, and add more to make it longer.",
        Item::Ribs => "Put on a keel. More of them make a boat wider.",
        Item::HidePanel => "Covers the ribs of a boat, and patches torn hide. Rocks and ice can tear it.",
        Item::WoodPanel => "Covers the ribs of a boat. Unlike hide, it doesn't tear.",
        Item::Seat => "Goes in a boat, to sit on and row, or on a sled, to drive the animals that pull it.",
        _ if item.is_shield() => {
            "Hold the right button to raise it. It stops bites and blows from the front, and then is down for a moment."
        }
        Item::WeakPotion => "Drink it to get some health back.",
        Item::Bone => "Use it on tilled soil, and what's sown there grows faster until it's harvested.",
        Item::Saddle => "Put it on a tame, grown moose to ride it.",
        Item::Shears => "Shear a tame, grown sheep to get wool. It grows back while the sheep is well fed.",
        Item::Bucket => "Holds the milk of a tame deer.",
        _ => return None,
    })
}

fn tool_does(tool: Tool) -> &'static str {
    match tool {
        Tool::Axe => "Cuts down trees, and takes apart what's made of wood. It's a fair weapon too.",
        Tool::Pick => "Breaks stone, ore, coal, bricks and ice.",
        Tool::Shovel => "Digs earth, sand and snow quickly.",
        Tool::Hoe => "Tills the ground, so that seeds can be sown.",
        Tool::Spear => {
            "Reaches farther than other weapons. Hold the left button and let go to throw it. It also gets fish."
        }
        Tool::Knife => "Cuts up dead animals, and cuts through webs. It's a bad weapon.",
        Tool::Sword => "The weapon that hurts the most up close.",
        Tool::ClimbingPick => {
            "With one in each hand, hold the right button to climb faces of rock and ice. Let go, and you fall."
        }
    }
}

impl SledKind {
    fn does(self) -> &'static str {
        match self {
            SledKind::Sled => {
                "Carries up to 4 crates or chests with what's in them. Pull it by its rope, or tie it to tame animals. \
                 It glides on snow and ice."
            }
            SledKind::BigSled => {
                "Carries up to 8 crates or chests with what's in them. Pull it by its rope, or tie it to tame animals. \
                 It glides on snow and ice."
            }
            SledKind::Cart => "Carries up to 4 crates or chests on rails. You can ride in it while it's empty.",
            SledKind::EngineCar => {
                "Pulls a train on rails. It needs a medium steam engine put in it, and wood, charcoal or coal."
            }
            SledKind::TrainCar => {
                "Carries up to 8 crates or chests on rails. Couple it to an engine car, or to others."
            }
        }
    }
}

fn block_does(block: Block) -> Option<&'static str> {
    if let Some(torch) = block.torch() {
        return Some(match torch.kind {
            TorchKind::Torch => {
                "Light it at a fire. It gives light for a while, held or put up, and wolves and bears stay away from it. \
                 Rain puts it out."
            }
            TorchKind::Candle => "Light it at a fire. It's dimmer than a torch, but lasts far longer.",
            TorchKind::Tallow => {
                "Light it at a fire. It lasts longer than a torch, but not as long as wax, and smokes."
            }
        });
    }
    if let Some(size) = block.engine() {
        return Some(match size {
            EngineSize::Small => "Burns wood, charcoal or coal to turn axles. The rest becomes heat.",
            EngineSize::Medium => "Turns axles harder than a small one, and burns more. It also fits in an engine car.",
            EngineSize::Large => "Turns axles the hardest, and burns the most.",
        });
    }
    if block.rails().is_some() {
        return Some(match block.rail_metal() {
            None => "Carts and trains roll on them. Those of wood only hold about a cart with one full crate.",
            Some(Metal::Copper) => {
                "Carts and trains roll on them. They hold more than wooden ones, and less than iron."
            }
            Some(Metal::Iron) => "Carts and trains roll on them. They hold more than copper ones, and less than steel.",
            Some(_) => "Carts and trains roll on them. They hold the most, and slow things down the least.",
        });
    }
    Some(match block.in_spruce() {
        Block::Crate => "Holds a lot of one kind of thing. It can go on sleds, carts, train cars and boats.",
        Block::Chest => "Holds many kinds of things, but little in all. It can go on sleds, carts and train cars.",
        Block::StoneCrate => {
            "Holds more than a wooden crate, of one kind of thing. Rats can't get in, but it's too heavy to go on a sled."
        }
        Block::StoneChest => {
            "Holds more than a wooden chest, of many kinds. Rats can't get in, but it's too heavy to go on a sled."
        }
        Block::IronBoundCrate => {
            "Holds the most of one kind of thing. Rats can't get in, but it's too heavy to go on a sled."
        }
        Block::IronBoundChest => "Holds the most of many kinds. Rats can't get in, but it's too heavy to go on a sled.",
        Block::ForgeDoor => "Goes in the wall of a forge. Open it to light the fire and feed it, and shut it again.",
        Block::PaleLantern => "Gives a pale light, in hand or put down.",
        Block::DragonTooth => "Hangs on a wall or stands on the floor, as a trophy.",
        Block::Campfire => {
            "Feed it wood for warmth, light and cooking. Wolves and bears stay away from the flames. Indoors, it smokes."
        }
        Block::Rack => "Hang up food or hides to dry. Over a fire, the smoke cures them instead.",
        Block::Pot => "Holds the milk of a tame deer, or water to boil food in.",
        Block::PotOfWater => "Put it on a burning campfire to boil food in it.",
        Block::Cast => "Goes in the wall of a closed forge. Nuggets in it are melted into ingots.",
        Block::Retort => "Goes in the wall of a closed forge. Wood in it becomes charcoal, as no air gets in.",
        Block::Bellows => {
            "Hold the right button on them to make a fire next to them burn hotter and faster. An axle can do it for you."
        }
        Block::Mill => "Grinds grain into flour, by hand or driven by an axle.",
        Block::Axle => "Carries the turning of a wheel, windmill or engine to a mill or bellows at its end.",
        Block::WaterWheel => "Turns axles where water flows past its paddles. It's stuck if they freeze in.",
        Block::Windmill => "Turns axles when the wind blows. Put it out in the open.",
        Block::Beehive => "Bees move in if there are enough flowers near, and make honey and wax.",
        Block::Bed => "Sleep through the night. If you die, you're back at the last bed you slept in.",
        Block::SmallBed => "A tame goose or hare sleeps here. They only have young if there's a free bed.",
        Block::LargeBed => "A tame deer, sheep or moose sleeps here. They only have young if there's a free bed.",
        Block::Flap => "Small animals get through, up to a wolf. It keeps the cold, rain and light out.",
        Block::Door | Block::Trapdoor => "Opens and closes. Shut, it keeps the warmth in.",
        Block::Fence => "Most animals can't get over it. Wolves and bears can.",
        Block::Gate => "A piece of fence that opens.",
        Block::Window => "Lets light in, but more warmth out than a wall does.",
        Block::Glass => "Lets all light in and can be seen through, but lets more warmth out than a wall does.",
        Block::Thatch => "Keeps warmth in better than wood, so it's good for roofs.",
        Block::Ladder => "Hangs on a wall. Walk into it to climb.",
        Block::Table | Block::Shelf => "Shows a few things, one in each place. Candles burn there too.",
        Block::Sign => "Stands or hangs on a wall. Write on it with the right button.",
        Block::Chair => "Sit down on it with the right button.",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RECIPES;

    #[test]
    fn everything_that_is_used_by_itself_says_what_for() {
        let all = RECIPES.iter().map(|recipe| recipe.makes.0);
        let is_used = |item: &Item| match *item {
            Item::Block(b) => b.holds_things() || b.toggled().is_some() || b.turner().is_some() || b.torch().is_some(),
            _ => item.is_single() || SledKind::of(*item).is_some(),
        };
        let silent: Vec<_> = all.filter(|item| is_used(item) && does(*item).is_none()).collect();
        assert_eq!(silent, []);
        assert_eq!(does(Item::Block(Block::Planks)), None);
        // It's worn, but not for warmth.
        assert!(does(Item::MinersHelmet).is_some_and(|text| text.contains("lights")));
    }

    #[test]
    fn what_is_said_of_how_much_fits_is_true() {
        for kind in SledKind::ALL.into_iter().filter(|kind| kind.holds() > 0) {
            assert!(kind.does().contains(&format!("up to {} crates", kind.holds())), "{kind:?}");
        }
    }
}
