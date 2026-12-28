//! Tables and shelves have a few slots, and each holds one thing, so they're no good for storage. Candles stand and burn
//! there as they do anywhere, and the rest is only there to be looked at.

use crate::food::{Batch, Stored};
use crate::hands::REACH;
use crate::shape::{Part, SHELF_BOARDS, SHELF_DEPTH, TABLE_TOP, out_from};
use crate::torches::{Placed, TorchKind, is_wet};
use crate::{Block, Item, Point, Sim, Sound, TICK, Vessel};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// How many slots a table has, two by two: along x first, and then along z. On a shelf, from left to right, and then up.
pub const TABLE_SLOTS: usize = 4;
/// How far the middles of slots are from the sides of the cell.
const INSET: f32 = 0.26;
/// How far they are from the middle of a shelf.
const ASIDE: f32 = 0.235;
const FLAT: f32 = 0.06;

/// What's in a slot.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Thing {
    /// Only one. A candle isn't lit here, nor worn.
    pub stored: Stored,
    pub candle: Option<Placed>,
}

impl Thing {
    /// `worn` is how often it has been used.
    fn new(item: Item, batch: Batch, worn: u32) -> Self {
        let candle = item.torch().filter(|(kind, _)| kind.is_candle());
        let candle = candle.map(|(kind, lit)| Placed { kind, left: (kind.lasts() - worn) as f32, lit });
        let mut stored = Stored::new(item.put_out());
        stored.pile.add(Batch { count: 1, ..batch });
        if worn > 0 && candle.is_none() {
            stored.worn.push(worn);
        }
        Self { stored, candle }
    }

    /// With how often it has been used, as it's carried.
    fn take_up(mut self) -> Stored {
        self.stored.worn.extend(self.candle.map(Placed::uses).filter(|&uses| uses > 0));
        self.stored
    }

    /// What it looks like: it may have gone bad.
    pub fn item(&self) -> Item {
        let item = self.stored.item;
        if item.keeps().is_some() && self.stored.pile.rotten() > 0 { item.gone_bad() } else { item }
    }

    /// The block that it stands there as, if it isn't a candle, and doesn't lie there.
    pub fn block(&self) -> Option<Block> {
        match self.item() {
            Item::Milk(Vessel::Pot) => Some(Block::Pot),
            Item::Block(block) if block.is_solid() => Some(block),
            _ => None,
        }
    }

    fn is_lit(&self) -> bool {
        self.candle.is_some_and(|candle| candle.lit)
    }

    /// What can be pointed at, from the corner of the cell of what it's on.
    fn part(&self, on: Block, slot: usize) -> Part {
        let (size, spot) = (on.thing_size(), on.spot(slot));
        let (half, high) = match self.candle {
            // Not as thin as it is.
            Some(candle) => (0.1, candle.kind.tip()),
            // Pictures stand on shelves, or they'd hardly be seen.
            None if self.block().is_some() || on.shelf().is_some() => (size / 2.0, size),
            None => (size / 2.0, FLAT),
        };
        let half = Vec3::new(half, 0.0, half);
        Part { min: spot - half, max: spot + half + Vec3::Y * high, capped: false }
    }
}

impl Block {
    /// Where what's in a slot stands, from the corner of the cell of the table or shelf.
    pub fn spot(self, slot: usize) -> Vec3 {
        let (second, third) = (slot % 2 == 1, slot / 2 == 1);
        if let Some(back) = self.shelf() {
            let across = if second { ASIDE } else { -ASIDE };
            return out_from(back, SHELF_DEPTH / 2.0, SHELF_BOARDS[usize::from(third)], across);
        }
        let at = |far: bool| if far { 1.0 - INSET } else { INSET };
        Vec3::new(at(second), TABLE_TOP, at(third))
    }

    /// The slot that a place on it is in, from the corner of its cell.
    fn slot_at(self, place: Vec3) -> usize {
        if let Some(back) = self.shelf() {
            let right = back.as_vec3().cross(Vec3::Y);
            return usize::from((place - 0.5).dot(right) > 0.0) + 2 * usize::from(place.y >= SHELF_BOARDS[1] - 0.05);
        }
        usize::from(place.x > 0.5) + 2 * usize::from(place.z > 0.5)
    }

    /// The cell that things on it are in, when it's here.
    pub fn over(self, p: IVec3) -> IVec3 {
        if self.shelf().is_some() { p } else { p + IVec3::Y }
    }

    /// How wide things are there, at most, and how high.
    pub fn thing_size(self) -> f32 {
        if self.shelf().is_some() { 0.4 } else { 0.46 }
    }
}

/// What's on a table or a shelf, by slot.
#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct Laid(pub [Option<Thing>; TABLE_SLOTS]);

impl Laid {
    fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    pub fn weight(&self) -> f32 {
        self.0.iter().flatten().map(|thing| thing.stored.weight()).sum()
    }

    /// The first food on it.
    pub(crate) fn food(&self) -> Option<Item> {
        self.0.iter().flatten().map(|thing| thing.stored.item).find(|item| item.keeps().is_some())
    }

    /// The candles on it, and in which slots they are.
    pub fn candles(&self) -> impl Iterator<Item = (usize, Placed)> {
        self.0.iter().enumerate().filter_map(|(slot, thing)| Some((slot, thing.as_ref()?.candle?)))
    }

    /// The same on a table, after some quarter turns to the right, seen from above.
    pub(crate) fn turned(mut self, turns: u8) -> Self {
        for _ in 0..turns % 4 {
            // What was along z is along x now, from the other end.
            let [a, b, c, d] = self.0;
            self.0 = [c, a, d, b];
        }
        self
    }
}

/// Whether things on a table have room, with this over it.
fn has_room(over: Block) -> bool {
    over == Block::Air || over.is_thin_snow() || over.torch().is_some()
}

impl Sim {
    /// Lay something on a table, if there's room there. Returns whether there was.
    pub fn lay_on_table(&mut self, p: IVec3, slot: usize, item: Item, batch: Batch, worn: u32) -> bool {
        let is_free = self.tables.get(&p).is_none_or(|laid| laid.0[slot].is_none());
        if !is_free || !self.has_room_on(p) {
            return false;
        }
        self.tables.entry(p).or_default().0[slot] = Some(Thing::new(item, batch, worn));
        self.show_lit(p);
        true
    }

    fn has_room_on(&self, p: IVec3) -> bool {
        match self.world.at(p) {
            Some(block) if block.is_table() => self.world.at(p + IVec3::Y).is_none_or(has_room),
            block => block.is_some_and(Block::has_slots),
        }
    }

    /// Have the table be one that gives light, or not, as the candles on it do.
    fn show_lit(&mut self, p: IVec3) {
        let Some(block) = self.world.at(p).filter(|b| b.has_slots()) else { return };
        let lit = self.tables.get(&p).is_some_and(|laid| laid.candles().any(|(_, candle)| candle.lit));
        let now = block.with_lit_slots(lit);
        if now != block {
            self.world.set(p, now);
        }
    }

    /// How far along a ray the first thing on a table or a shelf is, and its slot.
    pub(crate) fn thing_hit(&self, table: IVec3, from: Point, way: Vec3) -> Option<(f32, usize)> {
        let on = self.world.at(table)?;
        let things = self.tables.get(&table)?.0.iter().enumerate();
        let hits = things.filter_map(|(slot, thing)| {
            let part = thing.as_ref()?.part(on, slot).moved(table.as_vec3());
            Some((part.hit(from, way)?.0, slot))
        });
        hits.filter(|hit| hit.0 <= REACH).min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Which slot of a table the player looks at.
    fn slot_looked_at(&self, p: IVec3) -> Option<usize> {
        let (eye, way, on) = (self.player.eye(1.0), self.player.look_direction(), self.world.at(p)?);
        let thing = self.thing_hit(p, eye, way);
        if on.shelf().is_some() {
            // What's pointed at is all of it, so a thing is always behind that. But it may be behind a board too.
            let boards = self.world.shape(p).into_iter().filter_map(|part| Some(part.hit(eye, way)?.0));
            let board = boards.min_by(f32::total_cmp).unwrap_or(f32::INFINITY);
            if let Some((_, slot)) = thing.filter(|thing| thing.0 < board) {
                return Some(slot);
            }
        }
        let table = self.world.aimed_at(p).into_iter().filter_map(|part| Some(part.hit(eye, way)?.0));
        let table =
            table.min_by(f32::total_cmp).map(|at| (at, on.slot_at((eye + way * at) - Point::from(p.as_vec3()))));
        let thing = thing.filter(|_| on.is_table());
        thing.into_iter().chain(table).min_by(|a, b| a.0.total_cmp(&b.0)).map(|hit| hit.1)
    }

    /// Light a candle on a table with what's in hand, or the other way around. Or else take what's in the slot that's
    /// looked at, or put one of what's in hand there.
    pub(crate) fn use_table(&mut self, p: IVec3) {
        let (Some(slot), Some(block)) = (self.slot_looked_at(p), self.world.at(p)) else { return };
        if self.kindle(p, slot) {
            return self.block_noise(Sound::Place, Block::Torch, p);
        }
        let is_taken = self.tables.get(&p).is_some_and(|laid| laid.0[slot].is_some());
        if if is_taken { self.take_thing(p, slot) } else { self.lay_held(p, slot) } {
            self.block_noise(Sound::Place, block, p);
        }
    }

    /// Whether a candle is what's looked at there.
    pub(crate) fn looks_at_candle(&self, p: IVec3) -> bool {
        let thing = self.slot_looked_at(p).and_then(|slot| self.tables.get(&p)?.0[slot].as_ref());
        thing.is_some_and(|thing| thing.candle.is_some())
    }

    /// Returns whether something was lit.
    fn kindle(&mut self, p: IVec3, slot: usize) -> bool {
        let thing = self.tables.get(&p).and_then(|laid| laid.0[slot].as_ref());
        let Some(candle) = thing.and_then(|thing| thing.candle) else { return false };
        for hand in self.hand_slots() {
            match self.inventory.slots()[hand].and_then(|s| s.0.torch()) {
                Some((_, false)) if candle.lit => return self.inventory.light_torch(hand),
                Some((_, true)) if !candle.lit => {
                    self.set_candle_lit(p, slot, true);
                    self.show_lit(p);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn set_candle_lit(&mut self, p: IVec3, slot: usize, lit: bool) {
        let thing = self.tables.get_mut(&p).and_then(|laid| laid.0[slot].as_mut());
        thing.and_then(|thing| thing.candle.as_mut()).into_iter().for_each(|candle| candle.lit = lit);
    }

    /// A candle goes out.
    fn take_thing(&mut self, p: IVec3, slot: usize) -> bool {
        let Some(thing) = self.thing(p, slot) else { return false };
        if !self.inventory.has_room_for(thing.item()) {
            return false;
        }
        let item = thing.item();
        if let Some(stored) = self.remove_thing(p, slot).map(Thing::take_up) {
            let worn = stored.worn.first().copied().unwrap_or(0);
            for &batch in stored.pile.batches() {
                self.inventory.pick_up(item, batch, worn);
            }
        }
        true
    }

    fn lay_held(&mut self, p: IVec3, slot: usize) -> bool {
        if !self.has_room_on(p) {
            return false;
        }
        let Some(item) = self.inventory.held() else { return false };
        let Some((_, batches, worn)) = self.inventory.take_from(self.inventory.selected(), 1) else { return false };
        batches.first().is_some_and(|&batch| self.lay_on_table(p, slot, item, batch, worn))
    }

    fn thing(&self, p: IVec3, slot: usize) -> Option<&Thing> {
        self.tables.get(&p)?.0[slot].as_ref()
    }

    fn remove_thing(&mut self, p: IVec3, slot: usize) -> Option<Thing> {
        let laid = self.tables.get_mut(&p)?;
        let thing = laid.0[slot].take();
        if laid.is_empty() {
            self.tables.remove(&p);
        }
        self.show_lit(p);
        thing
    }

    /// A piece of food is eaten off a table.
    pub(crate) fn lose_from_table(&mut self, p: IVec3) {
        let is_food = |thing: &Option<Thing>| thing.as_ref().is_some_and(|t| t.stored.item.keeps().is_some());
        if let Some(slot) = self.tables.get(&p).and_then(|laid| laid.0.iter().position(is_food)) {
            self.remove_thing(p, slot);
        }
    }

    /// Have all that's on a table or a shelf fall off.
    pub(crate) fn clear_table(&mut self, p: IVec3) {
        let Some(laid) = self.tables.remove(&p) else { return };
        // It may be gone already.
        let on = self.world.at(p).filter(|b| b.has_slots());
        for (slot, thing) in laid.0.into_iter().enumerate() {
            if let Some(thing) = thing {
                self.spill_stored(thing.take_up(), p.as_vec3() + on.map_or(Vec3::splat(0.5), |on| on.spot(slot)));
            }
        }
        self.show_lit(p);
    }

    /// Candles on tables and shelves burn down, and rain and snow put them out. `look_at_weather` is whether those may do
    /// that now. What has no table or no room anymore falls.
    pub(crate) fn tick_tables(&mut self, look_at_weather: bool) {
        let weather = self.weather();
        for p in self.tables.keys().copied().collect::<Vec<_>>() {
            // Where it isn't loaded, it just burns.
            if self.world.at(p).is_some() && !self.has_room_on(p) {
                self.clear_table(p);
                continue;
            }
            let Some(laid) = self.tables.get_mut(&p) else { continue };
            for thing in &mut laid.0 {
                if let Some(candle) = thing.as_mut().and_then(|t| t.candle.as_mut()).filter(|c| c.lit) {
                    candle.left -= TICK;
                }
                thing.take_if(|t| t.candle.is_some_and(|candle| candle.left <= 0.0));
            }
            let any_lit = laid.0.iter().flatten().any(Thing::is_lit);
            if laid.is_empty() {
                self.tables.remove(&p);
            }
            if any_lit
                && look_at_weather
                && let Some(on) = self.world.at(p)
            {
                let over = on.over(p);
                let rained_on = is_wet(&weather.at(over.as_vec3())) && !self.is_covered(over);
                for slot in 0..TABLE_SLOTS {
                    let in_water = self.world.is_in_water(p.as_vec3() + on.spot(slot));
                    let layers = self.snow_around(p, on, slot);
                    let candle = self.thing(p, slot).and_then(|thing| thing.candle);
                    if candle.is_some_and(|c| rained_on || in_water || layers >= c.kind.buried()) {
                        self.set_candle_lit(p, slot, false);
                    }
                }
            }
            self.show_lit(p);
        }
    }

    /// How many layers of snow there are from the bottom of what's in a slot.
    fn snow_around(&self, p: IVec3, on: Block, slot: usize) -> u8 {
        if on.shelf().is_none() {
            return self.world.at(on.over(p)).and_then(Block::snow).map_or(0, |(layers, _)| layers);
        }
        self.world.buried(p).saturating_sub((on.spot(slot).y * 8.0) as u8)
    }

    /// The candles on tables and shelves: the cell that each is in, the middle of its bottom, and the candle.
    pub fn candles_on_tables(&self) -> impl Iterator<Item = (IVec3, Vec3, Placed)> {
        self.tables.iter().flat_map(|(&p, laid)| {
            let on = self.world.at(p).unwrap_or(Block::Table);
            laid.candles().map(move |(slot, candle)| (on.over(p), p.as_vec3() + on.spot(slot), candle))
        })
    }
}

impl TorchKind {
    /// Whether it stands on a table, rather than just lie there.
    fn is_candle(self) -> bool {
        self != TorchKind::Torch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::WAYS;
    use crate::{CANDLE, LIT_CANDLE, LIT_TORCH, TALLOW_CANDLE, TORCH, made};

    const FRESH: Batch = Batch { rot: 0.0, count: 1 };

    /// A player who looks down at a slot of a table, and where that is.
    fn at_table(slot: usize) -> (Sim, IVec3) {
        let mut sim = made::sim(1, 1);
        let p = sim.player.pos.floor().as_ivec3() + IVec3::new(0, 20, 0);
        for (x, y, z) in (-2..3).flat_map(|x| (-1..4).flat_map(move |y| (-2..3).map(move |z| (x, y, z)))) {
            sim.world.set(p + IVec3::new(x, y, z), if y < 0 { Block::Planks } else { Block::Air });
        }
        sim.world.set(p, Block::PineTable);
        look_at(&mut sim, p, slot);
        (sim, p)
    }

    fn look_at(sim: &mut Sim, p: IVec3, slot: usize) {
        sim.player.pos = Point::from(p.as_vec3() + Vec3::new(0.5, 0.0, 1.8));
        sim.player.previous_pos = sim.player.pos;
        let way = (Point::from(p.as_vec3() + sim.world.at(p).unwrap().spot(slot)) - sim.player.eye(1.0)).normalize();
        (sim.player.yaw, sim.player.pitch) = (0.0, 0.0);
        let ahead = sim.player.look_direction();
        sim.player.look(way.x.atan2(-way.z) - ahead.x.atan2(-ahead.z), way.y.asin() - ahead.y.asin());
    }

    #[test]
    fn slots_are_where_they_are_pointed_at() {
        for slot in 0..TABLE_SLOTS {
            for on in WAYS.map(|way| Block::BirchShelf.shelf_on(way)).into_iter().chain([Block::Table]) {
                assert_eq!(on.slot_at(on.spot(slot)), slot, "{on:?}");
            }
        }
    }

    #[test]
    fn each_slot_holds_one_thing_until_it_is_taken() {
        let (mut sim, p) = at_table(0);
        sim.inventory.add(Item::Rock, 5);
        for slot in 0..TABLE_SLOTS {
            look_at(&mut sim, p, slot);
            assert_eq!(sim.target().map(|t| t.pos), Some(p));
            sim.use_table(p);
            assert_eq!(sim.inventory.count(Item::Rock), 4 - slot as u32);
        }
        // It's full, so one comes off.
        sim.use_table(p);
        assert_eq!(sim.inventory.count(Item::Rock), 2);
        assert_eq!(sim.tables[&p].0.iter().flatten().count(), 3);
    }

    #[test]
    fn a_client_leaves_taking_a_candle_to_the_server_as_it_may_be_nearly_burned_down() {
        for (item, is_told) in [(Item::Rock, true), (CANDLE, false)] {
            let (mut sim, p) = at_table(0);
            sim.inventory = crate::Inventory::default();
            assert!(sim.lay_on_table(p, 0, item, FRESH, 0));
            sim.finds = crate::deeds::Finds::ForServer;
            let did = sim.use_hands(&crate::Input { use_held: true, ..Default::default() });
            assert_eq!(!did.uses.is_empty(), is_told, "{item:?}");
        }
    }

    #[test]
    fn tools_are_as_worn_as_before() {
        let (mut sim, p) = at_table(1);
        assert!(sim.inventory.pick_up(Item::Hatchet, FRESH, 7));
        sim.use_table(p);
        assert_eq!(sim.inventory.count(Item::Hatchet), 0);
        sim.use_table(p);
        assert_eq!((sim.inventory.uses(Item::Hatchet), sim.tables.len()), (7, 0));
    }

    #[test]
    fn candles_burn_on_it_and_torches_only_lie_there() {
        let (mut sim, p) = at_table(0);
        assert!(sim.lay_on_table(p, 0, LIT_TORCH, FRESH, 0) && sim.world.at(p) == Some(Block::PineTable));
        assert!(sim.thing(p, 0).is_some_and(|t| t.candle.is_none() && t.item() == TORCH));
        assert!(sim.lay_on_table(p, 1, LIT_CANDLE, FRESH, 100) && sim.world.at(p) == Some(Block::PineLitTable));
        assert_eq!(Block::PineLitTable.glow(), Block::LitCandle.glow());
        let left = sim.thing(p, 1).unwrap().candle.unwrap().left;
        sim.tick_tables(false);
        assert!(sim.thing(p, 1).unwrap().candle.unwrap().left < left);
        // It's as much shorter once it's taken.
        assert!(sim.take_thing(p, 1) && sim.world.at(p) == Some(Block::PineTable));
        assert_eq!((sim.inventory.count(CANDLE), sim.inventory.uses(CANDLE)), (1, 100));
    }

    #[test]
    fn a_candle_is_lit_with_another_and_goes_once_it_has_burned_down() {
        let (mut sim, p) = at_table(2);
        assert!(sim.lay_on_table(p, 2, TALLOW_CANDLE, FRESH, TorchKind::Tallow.lasts() - 1));
        sim.inventory.add(LIT_CANDLE, 1);
        sim.use_table(p);
        assert_eq!(sim.world.at(p), Some(Block::PineLitTable));
        (0..=crate::TICK_RATE as u32).for_each(|_| sim.tick_tables(false));
        assert_eq!((sim.world.at(p), sim.tables.len()), (Some(Block::PineTable), 0));
    }

    #[test]
    fn things_fall_without_a_table_or_room_over_it() {
        for (at, block) in [(IVec3::ZERO, Block::Air), (IVec3::Y, Block::Planks)] {
            let (mut sim, p) = at_table(0);
            assert!(sim.lay_on_table(p, 0, LIT_CANDLE, FRESH, 0) && sim.lay_on_table(p, 3, Item::Egg, FRESH, 0));
            sim.world.set(p + at, block);
            sim.tick_tables(false);
            let mut items: Vec<_> = sim.drops.iter().map(|d| d.item.name()).collect();
            items.sort_unstable();
            assert_eq!((items, sim.tables.len()), (vec!["candle", "egg"], 0));
            assert!(!sim.lay_on_table(p, 0, Item::Egg, FRESH, 0));
        }
    }

    #[test]
    fn snow_that_lies_high_enough_puts_candles_out() {
        for (layers, stays) in [(1, true), (TorchKind::Candle.buried(), false)] {
            let (mut sim, p) = at_table(0);
            assert!(sim.lay_on_table(p, 0, LIT_CANDLE, FRESH, 0));
            sim.world.set(p + IVec3::Y, Block::of_snow(layers));
            // Under a roof, so that it's only that.
            sim.world.set(p + IVec3::Y * 2, Block::Planks);
            sim.tick_tables(true);
            assert_eq!(sim.world.at(p) == Some(Block::PineLitTable), stays, "{layers}");
        }
    }

    #[test]
    fn things_keep_their_place_when_a_table_is_turned() {
        let thing = || Some(Thing::new(Item::Rock, FRESH, 0));
        // North-west, north-east, south-east and south-west.
        let turned = |turns| Laid([thing(), None, None, None]).turned(turns).0.iter().position(Option::is_some);
        assert_eq!([0, 1, 2, 3].map(turned), [Some(0), Some(1), Some(3), Some(2)]);
    }

    #[test]
    fn shelves_know_their_back() {
        for (way, lit) in WAYS.into_iter().flat_map(|way| [(way, false), (way, true)]) {
            for shelf in [Block::Shelf, Block::LarchShelf] {
                let put = shelf.shelf_on(way).with_lit_slots(lit);
                assert_eq!((put.shelf(), put.glow() > 0.0, put.as_carried()), (Some(way), lit, shelf));
                assert_eq!(put.shelf_on(IVec3::X), shelf.shelf_on(IVec3::X).with_lit_slots(lit));
            }
        }
    }

    #[test]
    fn each_slot_of_a_shelf_is_filled_and_emptied() {
        let (mut sim, p) = at_table(0);
        sim.world.set(p, Block::PineShelf);
        sim.inventory.add(Item::Rock, TABLE_SLOTS as u32);
        for left in [true, false] {
            for slot in 0..TABLE_SLOTS {
                look_at(&mut sim, p, slot);
                assert_eq!(sim.target().map(|t| t.pos), Some(p));
                sim.use_table(p);
                assert_eq!(sim.thing(p, slot).is_some(), left, "{slot}");
            }
            // Unlike on a table, they stay with something right over it.
            sim.world.set(p + IVec3::Y, Block::Planks);
            sim.tick_tables(false);
            assert_eq!(sim.tables.contains_key(&p), left);
            sim.world.set(p + IVec3::Y, Block::Air);
        }
        assert_eq!((sim.inventory.count(Item::Rock), sim.tables.len()), (TABLE_SLOTS as u32, 0));
    }

    #[test]
    fn water_puts_out_only_the_candles_that_it_gets_to() {
        let (mut sim, p) = at_table(0);
        for (block, lit) in [(Block::PineTable, [true, true]), (Block::BirchShelf, [false, true])] {
            sim.world.set(p, block);
            [0, 2].map(|slot| assert!(sim.lay_on_table(p, slot, LIT_CANDLE, FRESH, 100)));
            sim.world.set_soaked(p, sim.world.at(p).unwrap(), Some(6));
            sim.tick_tables(true);
            assert_eq!([0, 2].map(|slot| sim.thing(p, slot).unwrap().is_lit()), lit, "{block:?}");
            sim.tables.clear();
        }
    }

    #[test]
    fn snow_puts_out_the_lower_candles_of_a_shelf_first() {
        let (mut sim, p) = at_table(0);
        sim.world.set(p, Block::PineShelf);
        sim.world.set(p + IVec3::Y, Block::Planks);
        assert!(sim.lay_on_table(p, 0, LIT_CANDLE, FRESH, 0) && sim.lay_on_table(p, 2, LIT_CANDLE, FRESH, 0));
        for (layers, lit) in [(1, [true, true]), (TorchKind::Candle.buried(), [false, true]), (8, [false, false])] {
            sim.world.bury(p, layers);
            sim.tick_tables(true);
            assert_eq!([0, 2].map(|slot| sim.thing(p, slot).unwrap().is_lit()), lit, "{layers}");
        }
        assert_eq!(sim.world.at(p), Some(Block::PineShelf));
    }
}
