//! Food goes bad, faster the warmer it is, and not at all while it's frozen. Crates are for leaving it
//! somewhere cold, and racks for hanging it up to dry, or in smoke, which preserve it.
//! Hides hang there too.

use crate::boats::BoatPart;
use crate::fires::Fire;
use crate::places::PlaceSet;
use crate::sleds::SledPart;
use crate::stats::Stat;
use crate::torus::off;
use crate::{Block, Boat, Inventory, Item, List, Metal, Point, Setting, Sim, Sled, Turn, Weather, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
pub use taiga_matter::food::*;
use taiga_matter::pots;

/// A fire this near may be in the same room, in blocks.
const SAME_ROOM: f32 = 16.0;

impl Inventory {
    /// Turn one of an item into what it becomes in a fire. Meat is no fresher for it.
    pub(crate) fn roast(&mut self, item: Item, roast: Item) {
        if matches!(item, Item::Meat(..)) {
            for batch in self.take_food(item, 1) {
                self.add_food(roast, batch);
            }
        } else if self.take(item, 1) {
            self.add(roast, item.roasts_into());
            if let Some(empty) = item.emptied() {
                self.add(empty, 1);
            }
        }
    }

    /// Salt a piece of the food that's carried: the first kind that can be, and the oldest of it.
    /// What has already gone bad of it stays. Returns whether there was any.
    pub(crate) fn salt_food(&mut self) -> bool {
        let mut carried = self.slots().iter().flatten();
        let Some((item, salted)) = carried.find_map(|&(item, _)| Some((item, item.salted()?))) else { return false };
        if !self.has_room_for(salted) || !self.take(Item::Salt, 1) {
            return false;
        }
        for batch in self.take_food(item, 1) {
            self.add_food(salted, batch);
        }
        true
    }

    /// Put what's in hand with what's `stored` in a block, or in a crate if that's none: of tools, only that one. Returns
    /// whether it's for that, even if it's full. In a cast, charcoal goes with ore that needs it, whichever is there first.
    fn store(&mut self, stored: &mut Option<Stored>, block: Option<Block>, is_driven: bool) -> bool {
        let Some(held) = self.held() else { return false };
        // It goes out.
        let item = held.put_out();
        let is_cast = block == Some(Block::Cast);
        if let Some(ore) = stored.as_mut().filter(|s| is_cast && item == Item::Charcoal && s.needs_charcoal()) {
            let count = self.count(item).min(CAST_HOLDS.saturating_sub(ore.charcoal));
            if self.take(item, count) {
                ore.charcoal += count;
            }
            return true;
        }
        let joins = |s: &Stored| {
            let on_charcoal = is_cast && s.item == Item::Charcoal;
            s.item == item || (on_charcoal && item.melts_into().is_some_and(Metal::needs_charcoal))
        };
        if !item.goes_in(block, is_driven) || !stored.as_ref().is_none_or(joins) {
            return false;
        }
        let mut all = match stored.take() {
            Some(stored) if stored.item == item => stored,
            Some(charcoal) => Stored { charcoal: charcoal.pile.count(), room: charcoal.room, ..Stored::new(item) },
            None => Stored::new(item),
        };
        if let Some((_, batches, worn)) = self.take_from(self.selected(), all.room(block)) {
            for batch in batches {
                all.add(batch);
            }
            all.add_wear(worn);
        }
        *stored = Some(all);
        true
    }
}

/// What things are stored in.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) enum Holder {
    /// A crate, a rack, a cast, a retort, a mill or a pot of water.
    Block(IVec3),
    /// The `id` of a sled, and which crate on it.
    Sled(u32, usize),
    /// The `id` of a boat, which section of it, and which crate there.
    Boat(u32, usize, usize),
}

/// How warm it is in something, or on it, this high up in its cell. `room` is as in `Stored`.
pub(crate) fn temperature(
    room: &mut Option<f32>,
    p: IVec3,
    up: Option<f32>,
    world: &World,
    fires: &[Fire],
    weather: &Weather,
) -> f32 {
    if let Some(holder) = world.at(p) {
        // What's under water is as warm as that.
        *room = world.room_temperature(p).filter(|_| !world.is_flooded(p, up.unwrap_or_else(|| floods_from(holder))));
    } else if !fires.iter().any(|f| off(f.pos, p).as_vec3().length() < SAME_ROOM) {
        // Whatever kept it warm has burned down.
        *room = None;
    }
    room.unwrap_or_else(|| world.temperature(weather, p))
}

impl Sim {
    pub(crate) fn spoil_food(&mut self, dt: f32) {
        self.spoil_chests(dt);
        self.each(|sim| {
            let air = sim.air();
            sim.entities.me.inventory.spoil(air, dt);
        });
        // In older worlds, wood was charred in pots.
        let is_pot = |&&p: &&IVec3| self.world.at(p) == Some(Block::Pot);
        let pots: Vec<_> = self.crates.keys().filter(is_pot).copied().collect();
        pots.into_iter().for_each(|p| self.world.set(p, Block::Retort));
        self.heat_pots(dt);
        let weather = self.weather();
        let fires: Vec<_> = self.all_fires().filter(Fire::is_big).collect();
        let (world, pots) = (&self.around.world, &self.around.pots);
        self.around.crates.retain(|&p, stored| {
            let block = world.at(p).map(Block::in_spruce);
            let air = temperature(&mut stored.room, p, None, world, &fires, &weather);
            let around = Around {
                block,
                temperature: air,
                smoke: if block == Some(Block::Rack) { world.smoke_passing(&fires, p) } else { 0.0 },
                rain: weather.at(p.as_vec3()).rain,
                open: block.is_some() && !world.is_covered(p),
                flooded: world.is_flooded(p, HANGS),
                water: (block == Some(Block::PotOfWater)).then(|| pots.get(&p).copied().unwrap_or(air)),
            };
            stored.leave(around, dt);
            block.is_none_or(Block::holds_things)
        });
        for (&p, laid) in &mut self.around.tables {
            let on = world.at(p);
            let things = laid.0.iter_mut().enumerate().filter_map(|(slot, thing)| Some((slot, thing.as_mut()?)));
            for (slot, Stored { item, pile, room, .. }) in things.map(|(slot, thing)| (slot, &mut thing.stored)) {
                let up = on.map(|on| on.spot(slot).y);
                pile.spoil(*item, temperature(room, p, up, world, &fires, &weather), dt);
            }
        }
        // There may be no slot for what has gone bad.
        let mut spilled = Vec::new();
        for sled in &mut self.entities.sleds {
            let p = sled.cell();
            for stored in sled.crates.iter_mut().flatten().filter_map(|l| l.stored.as_mut()) {
                let temperature = temperature(&mut stored.room, p, None, world, &fires, &weather);
                stored.pile.spoil(stored.item, temperature, dt);
            }
            let at = sled.pos;
            for chest in sled.crates.iter_mut().flatten().filter_map(|l| l.chest.as_mut()) {
                let outdoors = temperature(&mut chest.room, p, None, world, &fires, &weather);
                chest.items.spoil(outdoors, dt);
                spilled.extend(chest.items.take_spilled().into_iter().map(|(item, batch)| (item, batch, at)));
            }
        }
        for boat in &mut self.entities.boats {
            let p = (boat.pos + Vec3::Y * 0.1).floor().as_ivec3();
            for stored in boat.stored_mut() {
                let temperature = temperature(&mut stored.room, p, None, world, &fires, &weather);
                stored.pile.spoil(stored.item, temperature, dt);
            }
        }
        for drop in &mut self.entities.drops {
            drop.spoil(world.temperature(&weather, drop.pos.floor().as_ivec3()), dt);
        }
        for (item, batch, at) in spilled {
            self.turn().drop_item(item, batch, at + Vec3::Y);
        }
    }

    /// Let water in pots get warmer over a fire, and colder without one.
    fn heat_pots(&mut self, dt: f32) {
        let over_fires = self.fires.keys().map(|&fire| fire + IVec3::Y);
        let places: PlaceSet<IVec3> = over_fires.chain(self.pots.keys().copied()).collect();
        let after = |&p: &IVec3| {
            // Where it isn't loaded, or has been dug out, it's forgotten.
            self.world.at(p).filter(|&block| block == Block::PotOfWater)?;
            let (air, fire) = (self.temperature(p), self.fire_temperature(p - IVec3::Y));
            let food = self.crates.get(&p).map_or(0.0, Stored::weight);
            let water = pots::after(self.pots.get(&p).copied().unwrap_or(air), food, fire, air, dt);
            (fire.is_some() || !pots::is_as_warm_as(water, air)).then_some((p, water))
        };
        self.pots = places.iter().filter_map(after).collect();
    }
}

impl Setting {
    fn stored_in<'a>(&'a self, sleds: &'a List<Sled>, boats: &'a List<Boat>, holder: Holder) -> Option<&'a Stored> {
        match holder {
            Holder::Block(p) => self.crates.get(&p),
            Holder::Sled(id, n) => sleds.by_id(id)?.crates[n].as_ref()?.stored.as_ref(),
            Holder::Boat(id, s, n) => boats.by_id(id)?.loaded(s, n)?.stored.as_ref(),
        }
    }
}

impl Sim {
    fn stored_in(&self, holder: Holder) -> Option<&Stored> {
        self.around.stored_in(&self.entities.sleds, &self.entities.boats, holder)
    }

    /// How much is in there.
    pub(crate) fn count_in(&self, holder: Holder) -> u32 {
        self.stored_in(holder).map_or(0, |s| s.pile.count())
    }
}

impl Turn<'_> {
    /// Take everything out, to put it back with `put_stored`.
    fn take_all(&mut self, holder: Holder) -> Option<Stored> {
        match holder {
            Holder::Block(p) => self.crates.remove(&p),
            Holder::Sled(id, n) => self.entities.sleds.by_id_mut(id)?.crates[n].as_mut()?.stored.take(),
            Holder::Boat(id, s, n) => self.entities.boats.by_id_mut(id)?.loaded_mut(s, n)?.stored.take(),
        }
    }

    fn put_stored(&mut self, holder: Holder, mut stored: Stored) {
        if stored.pile.count() == 0 {
            if stored.charcoal == 0 {
                return;
            }
            // That's all that's left.
            let batch = Batch { rot: 0.0, count: stored.charcoal };
            stored = Stored { temperature: stored.temperature, room: stored.room, ..Stored::new(Item::Charcoal) };
            stored.pile.add(batch);
        }
        match holder {
            Holder::Block(p) => {
                self.crates.insert(p, stored);
            }
            Holder::Sled(id, n) => {
                if let Some(loaded) = self.entities.sleds.by_id_mut(id).and_then(|sled| sled.crates[n].as_mut()) {
                    loaded.stored = Some(stored);
                }
            }
            Holder::Boat(id, s, n) => {
                if let Some(loaded) = self.entities.boats.by_id_mut(id).and_then(|boat| boat.loaded_mut(s, n)) {
                    loaded.stored = Some(stored);
                }
            }
        }
    }
}

impl Sim {
    /// Put what's in hand in a crate, a cast, a retort or a mill, or on a rack. Returns whether it's for that, even if it's full.
    pub(crate) fn store(&mut self, holder: Holder) -> bool {
        // Sleds and boats have crates.
        let block = if let Holder::Block(p) = holder { self.world.at(p).map(Block::in_spruce) } else { None };
        let is_driven = matches!(holder, Holder::Block(p) if self.world.driven_from(p).is_some());
        let mut stored = self.turn().take_all(holder);
        let weight = |stored: &Option<Stored>| stored.as_ref().map_or(0.0, Stored::weight);
        let before = weight(&stored);
        let is_for_it = self.entities.me.inventory.store(&mut stored, block, is_driven);
        if let Holder::Block(p) = holder
            && let Some(water) = self.pots.get_mut(&p)
        {
            *water = pots::with(*water, before, weight(&stored) - before);
        }
        if let Some(stored) = stored {
            self.turn().put_stored(holder, stored);
        }
        is_for_it
    }

    /// What's in the crate, the cast, the retort or the mill, or on the rack, that the player is looking at, and which of
    /// those it is, of spruce, if they can reach it.
    pub fn stored_in_reach(&self) -> Option<(Block, &Stored)> {
        if self.animal_in_reach().is_some() {
            return None;
        }
        if let Some((i, SledPart::Crate(n))) = self.sled_in_reach() {
            return Some((Block::Crate, self.stored_in(Holder::Sled(self.entities.sleds[i].id, n))?));
        }
        if let Some((i, BoatPart::Fitting(s, n))) = self.boat_in_reach() {
            return Some((Block::Crate, self.stored_in(Holder::Boat(self.entities.boats[i].id, s, n))?));
        }
        let p = self.target()?.pos;
        let block = self.world.at(p).filter(|b| b.holds_things() && self.world.buried(p) < 8)?;
        Some((block.in_spruce(), self.crates.get(&p)?))
    }

    /// Whether something can be put in what's there, or taken out. A mill that nothing drives is turned by hand, and only
    /// has what's left from when it was driven.
    pub(crate) fn holds_things_at(&self, p: IVec3) -> bool {
        match self.world.at(p) {
            Some(Block::Mill) => self.crates.contains_key(&p) || self.world.driven_from(p).is_some(),
            block => block.is_some_and(Block::holds_things),
        }
    }
}

impl Setting {
    /// Some food in a crate or on a rack that rats can get at.
    pub(crate) fn stored_feeds_rats(&self, p: IVec3) -> Option<Item> {
        let food = self.crates.get(&p).map(|s| s.item).filter(|item| item.keeps().is_some())?;
        (!self.world.at(p).is_some_and(Block::is_sturdy_store)).then_some(food)
    }
}

impl Turn<'_> {
    /// What's in a crate or on a rack, or some food in a chest on a sled: what `lose_stored` removes a piece of.
    pub(crate) fn held_in(&self, holder: Holder) -> Option<Item> {
        if let Holder::Sled(id, n) = holder
            && let Some(chest) = &self.entities.sleds.by_id(id)?.crates[n].as_ref()?.chest
        {
            return chest.food();
        }
        Some(self.around.stored_in(self.entities.sleds, self.entities.boats, holder)?.item)
    }

    /// Remove a piece of what's in a crate or on a rack, the oldest.
    pub(crate) fn lose_stored(&mut self, holder: Holder) {
        if let Holder::Sled(id, n) = holder
            && let Some(sled) = self.entities.sleds.by_id_mut(id)
            && let Some(chest) = sled.crates[n].as_mut().and_then(|l| l.chest.as_mut())
        {
            return chest.lose_food();
        }
        if let Some(mut stored) = self.take_all(holder) {
            stored.pile.take(1);
            self.put_stored(holder, stored);
        }
    }
}

impl Sim {
    /// Take this much out of a crate, a cast, a retort or a mill, or off a rack, and all that's gone bad, but nothing molten.
    /// Tools are taken one by one. Returns whether there was any, and room for it.
    pub(crate) fn take_stored(&mut self, holder: Holder, count: u32) -> bool {
        if !self
            .stored_in(holder)
            .is_some_and(|s| s.molten().is_none() && self.entities.me.inventory.has_room_for(s.item))
        {
            return false;
        }
        let Some(mut stored) = self.turn().take_all(holder) else { return false };
        let count = if stored.item.is_single() { 1 } else { count };
        // The bad food is the oldest, so it comes out first.
        let taken = stored.pile.take(stored.pile.rotten().saturating_add(count));
        let (item, worn) = (stored.item, stored.take_wear());
        let smelted = stored.smelted.min(taken.iter().map(|batch| batch.count).sum());
        stored.smelted -= smelted;
        self.entities.me.stats.add_of(Stat::Smelted, item.name(), smelted.into());
        self.turn().put_stored(holder, stored);
        for batch in taken {
            let becomes = if item.keeps().is_some() && batch.rot >= 1.0 { item.gone_bad() } else { item };
            if !self.entities.me.inventory.pick_up(becomes, batch, worn) {
                let at = self.entities.me.player.pos + Vec3::Y * 0.5;
                self.turn().drop_worn(item, batch, worn, at);
            }
        }
        true
    }
}

impl Turn<'_> {
    /// Have all that's in a crate or a chest, or on a rack, a table or a shelf, fall out of it.
    pub(crate) fn spill(&mut self, p: IVec3) {
        if let Some(stored) = self.crates.remove(&p) {
            self.spill_stored(stored, Point::from(p.as_vec3() + 0.5));
        }
        self.spill_chest(p);
        self.clear_table(p);
    }

    /// The same, for what was in one.
    pub(crate) fn spill_stored(&mut self, mut stored: Stored, from: impl Into<Point>) {
        let from = from.into();
        for batch in stored.pile.batches().to_vec() {
            // Tools each by themselves, as worn as they are.
            let (times, count) = if stored.item.is_single() { (batch.count, 1) } else { (1, batch.count) };
            for _ in 0..times {
                let worn = stored.take_wear();
                self.drop_worn(stored.item, Batch { count, ..batch }, worn, from);
            }
        }
        if stored.charcoal > 0 {
            self.drop_worn(Item::Charcoal, Batch { rot: 0.0, count: stored.charcoal }, 0, from);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Berry, Cure, DAY, EggOf, Noodles};
    use crate::{LIT_TORCH, Meat, Piece, TORCH};
    use taiga_matter::pots::{BOILS, POT_HOLDS};

    const RAW: Item = Item::Meat(Meat::Game(Piece::Medium), Cure::Raw);

    /// What's in a block after these are put there one after the other.
    fn stored(block: Block, items: &[(Item, u32)]) -> (Item, u32) {
        let mut stored = None;
        for &(item, count) in items {
            let mut inventory = Inventory::default();
            inventory.add(item, count);
            assert!(inventory.store(&mut stored, Some(block), false));
        }
        stored.map(|s| (s.item, s.pile.count())).expect("there's something in it")
    }

    #[test]
    fn a_stone_crate_holds_a_fifth_more_than_a_wooden_one_and_a_rack_little() {
        let planks = Item::Block(Block::Planks);
        assert_eq!(
            [Block::Crate, Block::StoneCrate, Block::IronBoundCrate].map(|b| stored(b, &[(planks, 100)]).1),
            [40, 48, 60]
        );
        assert_eq!(stored(Block::Rack, &[(RAW, RACK_HOLDS + 3)]), (RAW, RACK_HOLDS));
    }

    #[test]
    fn charcoal_and_ore_go_in_a_cast_whichever_is_first() {
        let (ore, charcoal) = (Item::Block(Block::IronOre), Item::Charcoal);
        for items in [[(ore, 3), (charcoal, 4)], [(charcoal, 4), (ore, 3)]] {
            let mut in_cast = None;
            for (item, count) in items {
                let mut inventory = Inventory::default();
                inventory.add(item, count);
                assert!(inventory.store(&mut in_cast, Some(Block::Cast), false));
                assert_eq!(inventory.count(item), 0);
            }
            let in_cast = in_cast.expect("they're in it");
            assert_eq!((in_cast.item, in_cast.pile.count(), in_cast.charcoal), (ore, 3, 4));
            let mut sim = crate::made::sim(1, 1);
            let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::X * 2;
            sim.world.set(p, Block::Cast);
            sim.crates.insert(p, in_cast);
            assert_eq!(crate::made::load(&sim.save(), 1).expect("it loads").crates[&p], sim.crates[&p]);
        }
    }

    #[test]
    fn charcoal_that_was_not_needed_is_left_once_the_ingots_are_out() {
        let mut sim = crate::made::sim(1, 1);
        let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::X * 2;
        let mut iron = Stored { charcoal: 2, ..Stored::new(Item::Ingot(Metal::Iron)) };
        iron.add(Batch { rot: 0.0, count: 3 });
        sim.crates.insert(p, iron);
        assert!(sim.take_stored(Holder::Block(p), 3));
        assert_eq!(sim.entities.me.inventory.count(Item::Ingot(Metal::Iron)), 3);
        assert_eq!((sim.crates[&p].item, sim.crates[&p].pile.count()), (Item::Charcoal, 2));
    }

    #[test]
    fn a_pot_with_wood_in_it_from_an_older_world_becomes_a_retort() {
        let mut sim = crate::made::sim(1, 1);
        let [full, empty] = [4, 6].map(|x| IVec3::new(x, 300, 4));
        [full, empty].into_iter().for_each(|p| sim.world.set(p, Block::Pot));
        let mut logs = Stored::new(Item::Block(Block::SpruceLog));
        logs.add(Batch { rot: 0.0, count: 4 });
        sim.crates.insert(full, logs);
        sim.spoil_food(1.0);
        assert_eq!([full, empty].map(|p| sim.world.at(p)), [Some(Block::Retort), Some(Block::Pot)]);
        assert_eq!(sim.crates[&full].pile.count(), 4);
    }

    #[test]
    fn noodles_in_a_pot_over_a_campfire_are_done_once_the_water_boils() {
        let mut sim = crate::made::sim(1, 1);
        let [over_fire, elsewhere] = [4, 8].map(|x| IVec3::new(x, 301, 4));
        sim.world.set(over_fire - IVec3::Y, Block::LitCampfire);
        sim.fires.insert(over_fire - IVec3::Y, 900.0);
        let [raw, boiled] = [Noodles::Raw, Noodles::Boiled].map(|noodles| Item::Noodles(EggOf::Goose, noodles));
        sim.entities.me.inventory = Inventory::default();
        sim.entities.me.inventory.add(raw, 2 * POT_HOLDS + 1);
        for p in [over_fire, elsewhere] {
            sim.world.set(p, Block::PotOfWater);
            assert!(sim.store(Holder::Block(p)));
        }
        assert_eq!(sim.entities.me.inventory.count(raw), 1);
        sim.spoil_food(1.0);
        assert_eq!(sim.crates[&over_fire].item, raw, "it isn't hot yet");
        (0..180).for_each(|_| sim.spoil_food(1.0));
        assert_eq!([over_fire, elsewhere].map(|p| sim.crates[&p].item), [boiled, raw]);
        // More of it is cold.
        assert!(sim.take_stored(Holder::Block(over_fire), POT_HOLDS));
        assert!(sim.entities.me.inventory.count(boiled) == POT_HOLDS && sim.pots[&over_fire] == BOILS);
        sim.entities.me.inventory.take_in_hand(raw);
        assert!(sim.store(Holder::Block(over_fire)) && sim.pots[&over_fire] < BOILS);
        // It cools down once the fire is gone.
        sim.fires.clear();
        sim.world.set(over_fire - IVec3::Y, Block::Air);
        sim.spoil_food(3000.0);
        assert!(sim.pots.is_empty());
        let warm = |sim: &Sim| sim.crates[&over_fire].temperature;
        assert!(warm(&sim) < BOILS / 2.0, "{}", warm(&sim));
        // Also if it was forgotten while it was hot, as when its land unloads.
        sim.crates.get_mut(&over_fire).unwrap().temperature = 60.0;
        sim.spoil_food(1.0);
        assert!(warm(&sim) < BOILS / 2.0, "{}", warm(&sim));
    }

    #[test]
    fn food_in_a_crate_rots_as_warm_as_it_is_there() {
        let rotten = |day: f64| {
            let mut sim = crate::made::sim(1, 1);
            sim.time = day * DAY;
            let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::X * 2;
            sim.world.set(p, Block::Crate);
            let mut meat = Stored::new(RAW);
            meat.add(Batch { rot: 0.0, count: 4 });
            sim.crates.insert(p, meat);
            sim.spoil_food(2.0 * DAY as f32);
            sim.crates[&p].pile.rotten()
        };
        assert_eq!([rotten(1.5), rotten(14.5)], [4, 0], "in summer and in winter");
    }

    #[test]
    fn torches_go_out_in_crates() {
        assert_eq!(stored(Block::Crate, &[(TORCH, 1), (LIT_TORCH, 1)]), (TORCH, 2));
    }

    #[test]
    fn salting_uses_up_salt_and_food_then_keeps_much_longer() {
        let (berries, salted) = (Item::Berries(Berry::Blueberry), Item::Meat(Meat::Game(Piece::Medium), Cure::Salted));
        let mut inventory = Inventory::default();
        inventory.add(Item::Salt, 3);
        inventory.add(berries, 1);
        assert!(!inventory.salt_food() && inventory.count(Item::Salt) == 3, "it stays without anything to salt");
        inventory.add(RAW, 4);
        inventory.spoil(WARM, 0.2 * DAY as f32);
        let rot = inventory.rot(RAW);
        assert_eq!([(); 4].map(|()| inventory.salt_food()), [true, true, true, false]);
        assert_eq!([Item::Salt, RAW, salted, berries].map(|i| inventory.count(i)), [0, 1, 3, 1]);
        assert!(rot > 0.0 && inventory.rot(salted) >= rot, "it's no fresher for it");
        inventory.spoil(WARM, 2.0 * DAY as f32);
        assert_eq!([RAW, salted].map(|i| inventory.count(i)), [0, 3]);
        assert_eq!(Item::named(salted.name()), Some(salted), "it's saved by its name");
    }

    #[test]
    fn roasting_makes_meat_no_fresher() {
        let roast = RAW.roasted().expect("it can be");
        let mut inventory = Inventory::default();
        inventory.add_food(RAW, Batch { rot: 0.5, count: 2 });
        inventory.roast(RAW, roast);
        assert_eq!([RAW, roast].map(|i| (inventory.count(i), inventory.rot(i))), [(1, 0.5); 2]);
        let kept = [Cure::Roast, Cure::Smoked, Cure::Dried];
        assert!(kept.iter().all(|&cure| Item::Meat(Meat::Game(Piece::Medium), cure).roasted().is_none()));
    }

    #[test]
    fn cabbage_is_salted() {
        let mut inventory = Inventory::default();
        inventory.add(Item::Cabbage, 1);
        inventory.add(Item::Salt, 1);
        assert!(inventory.salt_food());
        assert_eq!([Item::Cabbage, Item::Salt, Item::Sauerkraut].map(|i| inventory.count(i)), [0, 0, 1]);
        assert!(Item::Sauerkraut.keeps() > Item::Cabbage.keeps());
    }
}
