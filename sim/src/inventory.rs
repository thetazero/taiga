//! What the player carries.

use crate::chests::CHEST_SLOTS;
use crate::food::{Batch, CHEST_HOLDS};
use crate::{CLOTHES, FUR_CLOTHES, Item, Metal, Need, Recipe, Tool};
use serde::{Deserialize, Serialize};
use taiga_matter::pile::Stack;

/// How many slots are at hand, on the keys 1 to 0.
pub const HOTBAR: usize = 10;
/// How many slots there are, starting with the hotbar.
pub const SLOTS: usize = 40;
/// One more slot, after those: what's held in the other hand. Nothing gets there by itself.
pub const OFF_HAND: usize = SLOTS;
/// Then those of what's worn, which each take only that.
pub const CLOTHES_FROM: usize = OFF_HAND + 1;
/// The last of those, for boots, or skis instead.
const FEET: usize = CLOTHES_FROM + 3;
/// Then that of armor, which is worn over them.
pub const ARMOR: usize = CLOTHES_FROM + CLOTHES.len();
pub const ALL_SLOTS: usize = ARMOR + 1;
/// And last, what the cursor holds while the inventory is open. Nothing gets there by itself either.
pub const ON_CURSOR: usize = ALL_SLOTS;
/// While a chest is open, its slots come after that.
pub const CHEST_FROM: usize = ON_CURSOR + 1;
const WITH_CURSOR: usize = ON_CURSOR + 1;

/// Slots that stay as they are until the player moves things. A slot takes any number of an item,
/// except for tools, clothes and armor, which have one each. None are ever zero.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inventory {
    #[serde(with = "crate::wire::array")]
    slots: [Option<Stack>; WITH_CURSOR],
    /// Which slot of the hotbar is in hand.
    selected: usize,
    /// What there was no slot for. It's dropped in the next tick.
    spilled: Vec<(Item, Batch)>,
    /// How many of the slots things get to by themselves.
    size: usize,
    /// The weight of what fits in it, if it's the open chest.
    pub(crate) holds: f32,
    /// The open chest, while things are moved: see `Sim::with_chest`.
    pub(crate) chest: Option<Box<Inventory>>,
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            slots: [const { None }; WITH_CURSOR],
            selected: 0,
            spilled: Vec::new(),
            size: SLOTS,
            holds: CHEST_HOLDS,
            chest: None,
        }
    }
}

impl Inventory {
    /// What's in an empty chest.
    pub(crate) fn of_chest() -> Self {
        Self { size: CHEST_SLOTS, ..Self::default() }
    }

    /// What's in the open chest.
    pub fn chest(&self) -> Option<&Inventory> {
        self.chest.as_deref()
    }

    /// The weight of what fits in it, if it's what's in a chest.
    pub fn capacity(&self) -> f32 {
        self.holds
    }

    /// What's in a slot, which can be the open chest's.
    pub fn stack(&self, slot: usize) -> Option<&Stack> {
        match slot.checked_sub(CHEST_FROM) {
            Some(i) => self.chest()?.slots[i].as_ref(),
            None => self.slots[slot].as_ref(),
        }
    }

    pub(crate) fn stack_mut(&mut self, slot: usize) -> Option<&mut Stack> {
        match slot.checked_sub(CHEST_FROM) {
            Some(i) => self.chest.as_mut()?.slots[i].as_mut(),
            None => self.slots[slot].as_mut(),
        }
    }

    /// Only what it is, and how many.
    pub fn at(&self, slot: usize) -> Option<(Item, u32)> {
        self.stack(slot).map(|s| (s.item, s.count()))
    }

    /// The same of all of them, with what's on the cursor.
    pub fn slots(&self) -> [Option<(Item, u32)>; WITH_CURSOR] {
        std::array::from_fn(|slot| self.at(slot))
    }

    /// All there is in the slots.
    pub(crate) fn stacks(&self) -> impl Iterator<Item = &Stack> {
        self.slots.iter().flatten()
    }

    /// Whether there's some of an item in one of its own slots.
    fn has_in(&self, slot: usize, item: Item) -> bool {
        self.slots[slot].as_ref().is_some_and(|s| s.item == item)
    }

    /// The first slot with some, other than the cursor.
    fn find(&self, item: Item) -> Option<usize> {
        (0..ALL_SLOTS).find(|&i| self.has_in(i, item))
    }

    /// The first slot with some of those for what's carried: not worn, nor in the other hand.
    fn find_carried(&self, item: Item) -> Option<usize> {
        (0..SLOTS).find(|&i| self.has_in(i, item))
    }

    /// The slot of the one that's being used: in hand, if there's one.
    pub(crate) fn in_use(&self, item: Item) -> Option<usize> {
        let hands = [self.selected, OFF_HAND].into_iter();
        hands.chain(self.find(item)).chain([ON_CURSOR]).find(|&i| self.has_in(i, item))
    }

    /// The first empty slot.
    fn empty(&self) -> Option<usize> {
        self.slots[..self.size].iter().position(Option::is_none)
    }

    pub fn count(&self, item: Item) -> u32 {
        self.stacks().filter(|s| s.item == item).map(Stack::count).sum()
    }

    /// To where there is some already, or else to the first empty slot. If there's none, it's dropped.
    pub fn add(&mut self, item: Item, count: u32) {
        self.add_batch(item, Batch::new(count));
    }

    /// The same, for what may not be fresh or new.
    pub(crate) fn add_batch(&mut self, mut item: Item, mut batch: Batch) {
        if item.is_food() && batch.rot >= 1.0 {
            (item, batch.rot) = (item.gone_bad(), 0.0);
        }
        if item.is_single() {
            while batch.count > 0
                && let Some(i) = self.empty()
            {
                self.add_in(i, item, Batch { count: 1, ..batch });
                batch.count -= 1;
            }
        } else if let Some(i) = self.find(item).or_else(|| self.empty()) {
            return self.add_in(i, item, batch);
        }
        if batch.count > 0 {
            self.spilled.push((item, batch));
        }
    }

    /// Add to one of its own slots, which has to accept it.
    fn add_in(&mut self, slot: usize, item: Item, batch: Batch) {
        match &mut self.slots[slot] {
            Some(stack) => stack.pile.add_of(item, batch),
            None => self.slots[slot] = (batch.count > 0).then(|| Stack::new(item, batch)),
        }
    }

    /// Take as much as that from one of its own slots, or all of it, the most worn and the oldest first.
    fn take_in(&mut self, slot: usize, most: u32) -> Vec<Batch> {
        let Some(stack) = &mut self.slots[slot] else { return Vec::new() };
        let taken = stack.pile.take(most);
        self.slots[slot].take_if(|s| s.pile.is_empty());
        taken
    }

    /// Add what lay in the world, if there's room for it. Returns whether there was.
    pub(crate) fn pick_up(&mut self, item: Item, batch: Batch) -> bool {
        let room = self.has_room_for(item);
        if room {
            self.add_batch(item, batch);
        }
        room
    }

    pub(crate) fn spilled(&self) -> &[(Item, Batch)] {
        &self.spilled
    }

    pub(crate) fn take_spilled(&mut self) -> Vec<(Item, Batch)> {
        std::mem::take(&mut self.spilled)
    }

    pub(crate) fn has_room_for(&self, item: Item) -> bool {
        (!item.is_single() && self.find(item).is_some()) || self.empty().is_some()
    }

    /// Put an item in an empty slot. Returns whether that was possible.
    pub(crate) fn put(&mut self, slot: usize, item: Item, count: u32) -> bool {
        let fits = fits_in(slot, item) && (count == 1 || !item.is_single());
        let possible = count > 0 && fits && self.slots.get(slot).is_some_and(Option::is_none);
        if possible {
            self.add_in(slot, item, Batch::new(count));
        }
        possible
    }

    /// What's in hand, if it's better to hit with than bare hands.
    pub(crate) fn weapon(&self) -> Option<Item> {
        self.held().filter(|i| matches!(i.tool(), Some(Tool::Spear | Tool::Sword | Tool::Axe | Tool::Knife)))
    }

    /// The knife in the other hand, if there's one in each: both are hit with.
    pub(crate) fn second_knife(&self) -> Option<Item> {
        let is_knife = |item: &Item| item.tool() == Some(Tool::Knife);
        self.held().filter(is_knife).and(self.off_hand()).filter(is_knife)
    }

    /// The climbing picks in both hands, if there's one in each.
    pub fn climbing_picks(&self) -> Option<[Item; 2]> {
        let is_one = |item: &Item| item.tool() == Some(Tool::ClimbingPick);
        Some([self.held().filter(is_one)?, self.off_hand().filter(is_one)?])
    }

    /// Wear what's in both hands by this much. Returns whether any of it broke.
    pub(crate) fn wear_both_hands(&mut self, by: u32) -> bool {
        [self.selected, OFF_HAND].into_iter().fold(false, |broke, i| self.wear_in(i, by) || broke)
    }

    /// Use a tool this many times: see `wear_in`.
    pub fn wear(&mut self, tool: Item, uses: u32) {
        if let Some(i) = self.in_use(tool) {
            self.wear_in(i, uses);
        }
    }

    /// How much is left of the tool that's being used, 0 to 1, if the item is one.
    pub fn condition(&self, item: Item) -> Option<f32> {
        let durability = item.durability()?;
        Some(1.0 - self.uses(item) as f32 / durability as f32)
    }

    /// The same, of what's in a slot.
    pub fn condition_in(&self, slot: usize) -> Option<f32> {
        let durability = self.stack(slot)?.item.durability()?;
        Some(1.0 - self.uses_in(slot) as f32 / durability as f32)
    }

    /// How often the tool that's being used has been.
    pub(crate) fn uses(&self, tool: Item) -> u32 {
        self.in_use(tool).map_or(0, |i| self.uses_in(i))
    }

    /// How often what's in a slot has been used. Of several torches, one has.
    pub(crate) fn uses_in(&self, slot: usize) -> u32 {
        self.stack(slot).map_or(0, |s| s.pile.worn())
    }

    /// Returns whether there's something in the slot that wears.
    pub fn set_worn_in(&mut self, slot: usize, uses: u32) -> bool {
        let Some(stack) = self.slots.get_mut(slot).and_then(Option::as_mut) else { return false };
        let Some(durability) = stack.item.durability() else { return false };
        stack.pile.set_worn(uses.min(durability - 1));
        true
    }

    /// Returns whether there were enough; if not, nothing is taken.
    pub fn take(&mut self, item: Item, count: u32) -> bool {
        if self.count(item) < count {
            return false;
        }
        self.take_batches(item, count);
        true
    }

    /// Take as much of something as that, or all there is.
    pub(crate) fn take_batches(&mut self, item: Item, most: u32) -> Vec<Batch> {
        let (mut taken, mut more) = (Vec::new(), most);
        while let Some(i) = self.in_use(item).filter(|_| more > 0) {
            let here = self.take_in(i, more);
            more -= here.iter().map(|b| b.count).sum::<u32>();
            taken.extend(here);
        }
        taken
    }

    /// Take as much as that of what's in a slot, or all of it, the most worn and the oldest first. Returns what it is.
    pub(crate) fn take_from(&mut self, slot: usize, most: u32) -> Option<(Item, Vec<Batch>)> {
        if let Some(i) = slot.checked_sub(CHEST_FROM) {
            return self.chest.as_mut()?.take_from(i, most);
        }
        let item = self.slots[slot].as_ref().filter(|_| most > 0)?.item;
        Some((item, self.take_in(slot, most)))
    }

    /// Take all there is, also what there was no slot for.
    pub(crate) fn take_all(&mut self) -> Vec<(Item, Batch)> {
        let mut all = self.take_spilled();
        for stack in self.slots.iter_mut().filter_map(Option::take) {
            all.extend(stack.pile.batches().iter().map(|&batch| (stack.item, batch)));
        }
        all
    }

    /// Add something to a slot that accepts it.
    pub(crate) fn add_to(&mut self, slot: usize, item: Item, batches: Vec<Batch>) {
        if let Some(i) = slot.checked_sub(CHEST_FROM) {
            if let Some(chest) = &mut self.chest {
                chest.add_to(i, Item::put_out(item), batches);
            }
            return;
        }
        batches.into_iter().for_each(|batch| self.add_in(slot, item, batch));
    }

    /// Let food go bad for a while.
    pub fn spoil(&mut self, temperature: f32, dt: f32) {
        let mut bad = Vec::new();
        for slot in 0..WITH_CURSOR {
            let Some(stack) = &mut self.slots[slot] else { continue };
            stack.pile.spoil(stack.item, temperature, dt);
            bad.push((Item::Rotten, stack.pile.take_bad_bait()));
            let (item, count) = (stack.item, stack.pile.rotten());
            if item.is_food() && count > 0 {
                // The oldest, which are the bad ones.
                self.take_in(slot, count);
                bad.push((item.gone_bad(), count));
            }
        }
        for (item, count) in bad {
            self.add(item, count);
        }
    }

    /// How old the food in a slot is, the oldest first, if it goes bad.
    pub fn ages_in(&self, slot: usize) -> &[Batch] {
        self.stack(slot).filter(|s| s.item.goes_bad()).map_or(&[], |s| s.pile.batches())
    }

    /// How bad the oldest food in a slot is, 0 to 1.
    pub fn rot_in(&self, slot: usize) -> f32 {
        self.stack(slot).map_or(0.0, |s| s.pile.rot())
    }

    /// How bad the oldest of a food is, 0 to 1.
    pub fn rot(&self, item: Item) -> f32 {
        self.stacks().filter(|s| s.item == item).map(|s| s.pile.rot()).fold(0.0, f32::max)
    }

    /// Some of the food that's fresh isn't, in whichever slots it is.
    pub(crate) fn set_old(&mut self, item: Item, mut old: Batch) {
        for stack in self.slots.iter_mut().flatten().filter(|s| s.item == item) {
            old.count -= stack.pile.make_old(old);
        }
    }

    /// Exchange what's in two slots, unless that would wear what isn't clothes, or be too heavy for a chest.
    pub fn swap(&mut self, a: usize, b: usize) {
        let fits = |from: usize, to: usize| self.at(from).is_none_or(|s| fits_in(to, s.0));
        if !fits(a, b) || !fits(b, a) {
            return;
        }
        match (a.checked_sub(CHEST_FROM), b.checked_sub(CHEST_FROM)) {
            (None, None) => {}
            (Some(a), Some(b)) => {
                if let Some(chest) = &mut self.chest {
                    chest.swap(a, b);
                }
                return;
            }
            (Some(_), None) => return self.swap_with_chest(b, a),
            (None, Some(_)) => return self.swap_with_chest(a, b),
        }
        self.slots.swap(a, b);
    }

    /// The same, for a slot of the player's and one of the open chest's.
    fn swap_with_chest(&mut self, own: usize, theirs: usize) {
        let Some(chest) = self.chest() else { return };
        let weight = |slot: usize| self.stack(slot).map_or(0.0, |s| s.pile.weight(Item::put_out(s.item)));
        let heavier = weight(own) - weight(theirs);
        if heavier > 0.0 && chest.weight() + heavier > chest.holds + 0.001 {
            return;
        }
        let (put, taken) = (self.take_from(own, u32::MAX), self.take_from(theirs, u32::MAX));
        for (to, moved) in [(theirs, put), (own, taken)] {
            if let Some((item, batches)) = moved {
                self.add_to(to, item, batches);
            }
        }
    }

    /// Whether some of an item can be added to what's in a slot.
    fn accepts(&self, slot: usize, item: Item) -> bool {
        if let Some(i) = slot.checked_sub(CHEST_FROM) {
            return self.chest().is_some_and(|c| c.accepts(i, Item::put_out(item)));
        }
        fits_in(slot, item) && self.slots[slot].as_ref().is_none_or(|s| s.item == item && !item.is_single())
    }

    /// Move as much as that from a slot to another, or all of it, if it can be added there. What's the most worn or the
    /// oldest goes last.
    fn shift(&mut self, from: usize, to: usize, most: u32) {
        let Some(stack) = self.stack(from) else { return };
        let (item, mut count) = (stack.item, stack.count().min(most));
        if from == to || !self.accepts(to, item) {
            return;
        }
        if to >= CHEST_FROM && from < CHEST_FROM {
            let each = stack.pile.weight(Item::put_out(item)) / stack.count() as f32;
            count = count.min(self.room_in_chest(each));
        }
        let Some(stack) = self.stack_mut(from) else { return };
        let batches = stack.pile.take_newest(count);
        let slot = match from.checked_sub(CHEST_FROM) {
            Some(i) => self.chest.as_mut().map(|chest| &mut chest.slots[i]),
            None => Some(&mut self.slots[from]),
        };
        slot.and_then(|slot| slot.take_if(|s| s.pile.is_empty()));
        self.add_to(to, item, batches);
    }

    /// How many more of what weighs this much the open chest can hold.
    fn room_in_chest(&self, each: f32) -> u32 {
        // Not one less for rounding.
        let room = |chest: &Inventory| (chest.holds - chest.weight()) / each + 0.01;
        self.chest().map_or(0, |chest| room(chest).max(0.0) as u32)
    }

    /// What the cursor holds.
    pub fn on_cursor(&self) -> Option<(Item, u32)> {
        self.at(ON_CURSOR)
    }

    /// Take what's in a slot on the empty cursor, or half of it, rounded up. Instead of half a fishing rod, that's its bait.
    pub fn lift(&mut self, slot: usize, half: bool) {
        let count = self.at(slot).map_or(0, |s| s.1);
        if self.on_cursor().is_none() && !(half && self.lift_bait(slot)) {
            self.shift(slot, ON_CURSOR, if half { count.div_ceil(2) } else { count });
        }
    }

    /// Put what the cursor holds in a slot, or only one of it. It's exchanged for something else that's there,
    /// unless it's bait for a fishing rod, which goes on that.
    pub fn put_down(&mut self, slot: usize, one: bool) {
        let Some((item, count)) = self.on_cursor() else { return };
        if self.put_bait(slot, one) {
            return;
        }
        if self.accepts(slot, item) {
            self.shift(ON_CURSOR, slot, if one { 1 } else { count });
        } else {
            self.swap(ON_CURSOR, slot);
        }
    }

    /// Whether what the cursor holds can be spread to a slot, and to this many others.
    pub fn can_spread(&self, slot: usize, others: usize) -> bool {
        self.on_cursor().is_some_and(|(item, count)| {
            let has_room = slot < CHEST_FROM || self.room_in_chest(Item::put_out(item).weight()) > 0;
            others < count as usize && has_room && self.accepts(slot, item)
        })
    }

    /// Put as much of what the cursor holds in each of some slots, or only one. The cursor keeps the rest.
    pub fn spread(&mut self, slots: &[usize], one: bool) {
        let Some((_, count)) = self.on_cursor() else { return };
        let each = if one { 1 } else { (count / slots.len().max(1) as u32).max(1) };
        for &slot in slots {
            self.shift(ON_CURSOR, slot, each);
        }
    }

    /// Add all there is of what the cursor holds to it.
    pub fn gather(&mut self) {
        let chest = if self.chest.is_some() { CHEST_FROM..CHEST_FROM + CHEST_SLOTS } else { 0..0 };
        for i in (0..ALL_SLOTS).chain(chest) {
            if self.at(i).map(|s| s.0) == self.on_cursor().map(|s| s.0) {
                self.shift(i, ON_CURSOR, u32::MAX);
            }
        }
    }

    /// Only what others see of it: what's in the hands, and what's worn.
    pub(crate) fn shown(&self) -> Self {
        let mut shown = Self { selected: self.selected, ..Self::default() };
        for i in [self.selected, OFF_HAND].into_iter().chain(CLOTHES_FROM..ALL_SLOTS) {
            shown.slots[i] = self.slots[i].clone();
        }
        shown
    }

    /// Put what the cursor holds back in the slots, if there's room.
    pub(crate) fn clear_cursor(&mut self) {
        let Some((item, count)) = self.on_cursor() else { return };
        let same = self.find(item).filter(|_| !item.is_single());
        if let Some(to) = same.or_else(|| self.empty()) {
            self.shift(ON_CURSOR, to, count);
        }
    }

    /// Move what's in a slot to the hotbar, or from there to the rest: to more of the same, or else the first empty slot. If the
    /// hotbar is full, it trades places with what's in hand. Clothes are put on, unless others are, or taken off.
    /// With a chest open, it's moved into that, or out of it.
    pub fn send_across(&mut self, from: usize) {
        if self.chest.is_some() {
            return self.send_to_chest(from);
        }
        if from >= CLOTHES_FROM {
            let mut slots = (HOTBAR..SLOTS).chain(0..HOTBAR);
            if let Some(to) = slots.find(|&i| self.slots[i].is_none()) {
                self.swap(from, to);
            }
            return;
        }
        let worn_in = self.at(from).and_then(|s| worn_in(s.0));
        if let Some(to) = worn_in.filter(|&i| self.slots[i].is_none()) {
            return self.swap(from, to);
        }
        let Some((item, count)) = self.at(from) else { return };
        let to_hotbar = from >= HOTBAR;
        let mut there = if to_hotbar { 0..HOTBAR } else { HOTBAR..SLOTS };
        let is_same = |&i: &usize| self.has_in(i, item) && !item.is_single();
        if let Some(to) = there.clone().find(is_same) {
            return self.shift(from, to, count);
        }
        let empty = there.find(|&i| self.slots[i].is_none());
        if let Some(to) = empty.or(to_hotbar.then_some(self.selected)) {
            self.swap(from, to);
        }
    }

    fn send_to_chest(&mut self, from: usize) {
        let Some((item, count)) = self.at(from) else { return };
        let out = from >= CHEST_FROM;
        let there = if out { 0..SLOTS } else { CHEST_FROM..CHEST_FROM + CHEST_SLOTS };
        let same = there.clone().find(|&i| self.at(i).is_some() && self.accepts(i, item));
        if let Some(to) = same.or_else(|| there.clone().find(|&i| self.at(i).is_none())) {
            self.shift(from, to, count);
        }
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn held(&self) -> Option<Item> {
        self.slots[self.selected].as_ref().map(|s| s.item)
    }

    /// What's in the other hand.
    pub fn off_hand(&self) -> Option<Item> {
        self.slots[OFF_HAND].as_ref().map(|s| s.item)
    }

    /// Whether it's in either hand.
    pub fn holds(&self, item: Item) -> bool {
        [self.held(), self.off_hand()].contains(&Some(item))
    }

    /// Exchange what's in the two hands.
    pub fn swap_hands(&mut self) {
        self.swap(self.selected, OFF_HAND);
    }

    /// Whether it's worn.
    pub fn wears(&self, clothes: Item) -> bool {
        worn_in(clothes).is_some_and(|i| self.has_in(i, clothes))
    }

    /// Put on clothes or armor in hand, in exchange for what's worn there.
    pub(crate) fn put_on(&mut self, clothes: Item) {
        if let (Some(from), Some(to)) = (self.in_use(clothes), worn_in(clothes)) {
            self.swap(from, to);
        }
    }

    /// How much of the heat that a body would lose it does, with what's worn, 0 to 1.
    pub fn heat_lost(&self) -> f32 {
        1.0 - self.slots[CLOTHES_FROM..ARMOR].iter().flatten().map(|s| s.item.insulates()).sum::<f32>()
    }

    /// How much what's worn insulates, compared to the best clothes, 0 to 1.
    pub fn insulation(&self) -> f32 {
        (1.0 - self.heat_lost()) / FUR_CLOTHES.iter().map(|c| c.insulates()).sum::<f32>()
    }

    /// How much of what a falling block does gets through what's on the head, 0 to 1.
    pub(crate) fn lets_falling_through(&self) -> f32 {
        if self.wears(Item::MinersHelmet) { 0.5 } else { 1.0 }
    }

    /// How much of what hits the player the armor that's worn keeps off, compared to the best armor, 0 to 1.
    pub fn protection(&self) -> f32 {
        let keeps_off = |armor: Item| 1.0 - armor.lets_through();
        let best = Metal::ALL.into_iter().map(|m| keeps_off(Item::Armor(m))).fold(0.0, f32::max);
        self.slots[ARMOR].as_ref().map_or(0.0, |s| keeps_off(s.item) / best)
    }

    /// Wear clothes for a second. Returns whether any wore out.
    pub(crate) fn wear_clothes(&mut self) -> bool {
        let warm = |item: Item| item.clothes().is_some();
        let worn = (CLOTHES_FROM..ARMOR).filter(|&i| self.at(i).is_some_and(|s| warm(s.0))).collect::<Vec<_>>();
        worn.into_iter().fold(false, |tore, i| self.wear_in(i, 1) || tore)
    }

    /// Wear skis by this much, if they're worn. Returns whether they broke.
    pub(crate) fn wear_skis(&mut self, by: u32) -> bool {
        self.wears(Item::Skis) && self.wear_in(FEET, by)
    }

    /// What armor lets through of something that hits the player, which wears it by all of the damage. Also returns whether
    /// that was its last.
    pub(crate) fn take_hit(&mut self, damage: f32) -> (f32, bool) {
        let Some((armor, _)) = self.at(ARMOR) else { return (damage, false) };
        (damage * armor.lets_through(), self.wear_in(ARMOR, (damage * 10.0).round() as u32))
    }

    /// Wear what's in a slot by this much. If that wears it out, it's gone, but for what remains of it and the bait on it, and
    /// another that's carried takes its place, if it was worn or in hand. Returns whether it did.
    pub(crate) fn wear_in(&mut self, slot: usize, by: u32) -> bool {
        let Some(stack) = &mut self.slots[slot] else { return false };
        let item = stack.item;
        let Some(broke) = item.durability().and_then(|lasts| stack.pile.wear(by, lasts)) else { return false };
        self.slots[slot].take_if(|s| s.pile.is_empty());
        let is_used = slot == self.selected || (OFF_HAND..ON_CURSOR).contains(&slot);
        // The main hand keeps its own.
        let is_spare = |&i: &usize| self.has_in(i, item) && (slot != OFF_HAND || i != self.selected);
        if is_used
            && self.slots[slot].is_none()
            && let Some(spare) = (0..SLOTS).find(is_spare)
        {
            self.swap(slot, spare);
        }
        // Only now, or it'd be in the way of the spare one.
        if let Some(remains) = item.remains() {
            self.add(remains, 1);
        }
        if let Some(bait) = broke.bait {
            self.add_batch(bait.item, bait.batch());
        }
        true
    }

    /// Take the tool or torch that's being used.
    pub(crate) fn take_used(&mut self, tool: Item) -> Option<Batch> {
        self.take_batches(tool, 1).pop()
    }

    /// Light one of the torches or candles in a slot. It joins those that burn already. If there are none, it stays
    /// there, and the others go elsewhere. Returns whether there's one, and room.
    pub(crate) fn light_torch(&mut self, slot: usize) -> bool {
        let Some((unlit, count)) = self.at(slot) else { return false };
        let Some((kind, false)) = unlit.torch() else { return false };
        let burning = kind.item(true);
        let (lit, empty) = (self.find(burning), self.empty());
        if lit.is_none() && count > 1 && empty.is_none() {
            return false;
        }
        let Some(one) = self.take_in(slot, 1).pop() else { return false };
        if let Some(lit) = lit {
            self.add_in(lit, burning, one);
        } else {
            let others = self.slots[slot].replace(Stack::new(burning, one));
            if let Some(empty) = empty.filter(|_| others.is_some()) {
                self.slots[empty] = others;
            }
        }
        true
    }

    /// Put out all torches and candles.
    pub(crate) fn douse_torches(&mut self) {
        for i in 0..WITH_CURSOR {
            let Some((item, count)) = self.at(i).filter(|s| s.0.put_out() != s.0) else { continue };
            let others = self.find(item.put_out()).filter(|_| i != ON_CURSOR);
            self.slots[i].iter_mut().for_each(|s| s.item = item.put_out());
            if let Some(to) = others {
                self.shift(i, to, count);
            }
        }
    }

    pub fn select(&mut self, i: usize) {
        if i < HOTBAR {
            self.selected = i;
        }
    }

    pub fn scroll(&mut self, by: i32) {
        self.selected = (self.selected as i32 + by % HOTBAR as i32).rem_euclid(HOTBAR as i32) as usize;
    }

    /// How many there are of what does for something in a recipe, all kinds together.
    pub fn count_for(&self, need: &Need) -> u32 {
        need.items().iter().map(|&item| self.count(item)).sum()
    }

    /// Whether there's enough of all that something takes.
    pub fn has(&self, needs: &[(Need, u32)]) -> bool {
        needs.iter().all(|(need, count)| self.count_for(need) >= *count)
    }

    pub fn can_craft(&self, recipe: &Recipe) -> bool {
        self.has(recipe.needs)
    }

    pub fn craft(&mut self, recipe: &Recipe) -> bool {
        if !self.can_craft(recipe) {
            return false;
        }
        let (makes, count) = recipe.makes;
        let mut made = vec![Batch::new(count)];
        for (need, count) in recipe.needs {
            let mut left = *count;
            for &item in need.items() {
                let taken = self.take_batches(item, left);
                left -= taken.iter().map(|batch| batch.count).sum::<u32>();
                // It's no fresher for it.
                if item.salted() == Some(makes) {
                    made = taken;
                }
            }
        }
        for batch in made {
            self.add_batch(makes, batch);
        }
        true
    }

    /// As often as there's enough for, and room for what's made. Returns how often that was.
    pub fn craft_all(&mut self, recipe: &Recipe) -> u32 {
        let mut times = 0;
        while self.craft(recipe) {
            times += 1;
            if !self.has_room_for(recipe.makes.0) {
                break;
            }
        }
        times
    }

    /// Take something that's carried in hand: from the hotbar, or else it's moved there first. Returns whether there's any.
    pub fn take_in_hand(&mut self, item: Item) -> bool {
        if self.held() == Some(item) {
            return true;
        }
        let Some(from) = self.find_carried(item) else { return false };
        if from < HOTBAR {
            self.selected = from;
            return true;
        }
        // What's in hand only makes way if it has to.
        if self.held().is_some()
            && let Some(empty) = self.empty().filter(|&i| i < HOTBAR)
        {
            self.selected = empty;
        }
        self.swap(from, self.selected);
        true
    }
}

/// The slot that something is worn in, if it's clothes or armor.
pub fn worn_in(item: Item) -> Option<usize> {
    match item {
        Item::Armor(_) => Some(ARMOR),
        Item::Skis => Some(FEET),
        Item::MinersHelmet => Some(CLOTHES_FROM),
        _ => item.clothes().map(|i| CLOTHES_FROM + i),
    }
}

/// Whether something can be in a slot.
fn fits_in(slot: usize, item: Item) -> bool {
    !(CLOTHES_FROM..ALL_SLOTS).contains(&slot) || worn_in(item) == Some(slot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::{PLANKS, THICK_LOGS, THIN_LOGS};
    use crate::{Block, RECIPES};

    #[test]
    fn a_miners_helmet_helps_against_falling_blocks_only_where_it_is_worn_and_nobody_makes_one() {
        let mut inventory = Inventory::default();
        inventory.add(Item::MinersHelmet, 1);
        assert_eq!(inventory.lets_falling_through(), 1.0);
        inventory.put_on(Item::MinersHelmet);
        assert!(inventory.wears(Item::MinersHelmet) && inventory.lets_falling_through() == 0.5);
        assert!(!inventory.wear_clothes() && inventory.heat_lost() == 1.0, "it doesn't wear out, or keep one warm");
        assert!(RECIPES.iter().all(|recipe| recipe.makes.0 != Item::MinersHelmet));
    }

    #[test]
    fn spare_climbing_picks_go_into_both_hands() {
        let pick = Item::Tool(Tool::ClimbingPick, Metal::Copper);
        let mut inventory = Inventory::default();
        inventory.add(pick, 1);
        inventory.swap_hands();
        inventory.add(pick, 3);
        assert_eq!(inventory.climbing_picks(), Some([pick; 2]));
        let lasts = pick.durability().unwrap();
        assert!(!inventory.wear_both_hands(lasts - 1) && inventory.wear_both_hands(1));
        assert_eq!((inventory.climbing_picks(), inventory.count(pick)), (Some([pick; 2]), 2));
        assert!(inventory.wear_both_hands(lasts) && inventory.climbing_picks().is_none());
    }

    #[test]
    fn only_the_stack_is_taken_from() {
        let mut inventory = Inventory::default();
        inventory.add(Item::Stick, 8);
        inventory.lift(0, true);
        inventory.put_down(20, false);
        let mut take = |most| {
            let (item, batches) = inventory.take_from(20, most).expect("there are some");
            (item, batches.iter().map(|b| b.count).sum::<u32>(), inventory.slots()[20], inventory.slots()[0])
        };
        let rest = Some((Item::Stick, 4));
        assert_eq!(take(1), (Item::Stick, 1, Some((Item::Stick, 3)), rest));
        assert_eq!(take(u32::MAX), (Item::Stick, 3, None, rest));
    }

    #[test]
    fn a_chest_holds_many_kinds_up_to_a_weight() {
        let planks = Item::Block(Block::Planks);
        let mut inventory = Inventory { chest: Some(Box::new(Inventory::of_chest())), ..Inventory::default() };
        for (item, count) in [(Item::Stick, 20), (Item::Rock, 5), (Item::Hatchet, 2), (planks, 50)] {
            inventory.add(item, count);
        }
        (0..5).for_each(|slot| inventory.send_across(slot));
        let hatchet = Some((Item::Hatchet, 1));
        // Sticks, rocks and hatchets weigh 3.96.
        let held = [Some((Item::Stick, 20)), Some((Item::Rock, 5)), hatchet, hatchet, Some((planks, 6))];
        assert_eq!([0, 1, 2, 3, 4].map(|i| inventory.at(CHEST_FROM + i)), held);
        assert!(inventory.count(planks) == 44 && inventory.chest().unwrap().weight() <= CHEST_HOLDS);
        // Nor by swapping, but that's fine for something lighter.
        inventory.swap(4, CHEST_FROM);
        assert_eq!(inventory.at(CHEST_FROM), held[0]);
        inventory.add(Item::Salt, 3);
        inventory.swap(0, CHEST_FROM);
        assert_eq!((inventory.at(CHEST_FROM), inventory.at(0)), (Some((Item::Salt, 3)), held[0]));
        // Back out.
        (0..5).for_each(|i| inventory.send_across(CHEST_FROM + i));
        assert!((0..CHEST_SLOTS).all(|i| inventory.at(CHEST_FROM + i).is_none()));
        assert_eq!((inventory.count(planks), inventory.count(Item::Hatchet)), (50, 2));
    }

    #[test]
    fn each_kind_of_log_gives_its_own_planks() {
        for log in THICK_LOGS.items.iter().chain(THIN_LOGS.items) {
            let mut inventory = Inventory::default();
            inventory.add(*log, 1);
            let makeable = |r: &&Recipe| inventory.can_craft(r) && PLANKS.items.contains(&r.makes.0);
            let made: Vec<_> = RECIPES.iter().filter(makeable).map(|r| r.makes.0.name()).collect();
            let wood = log.name().trim_start_matches("thin ").trim_end_matches(" log");
            let wood = if wood == "dead" { "weathered" } else { wood };
            assert_eq!(made, [format!("{wood} planks")], "{log:?}");
        }
    }

    #[test]
    fn fur_is_scraped_into_hide_for_good() {
        let mut inventory = Inventory::default();
        inventory.add(Item::Fur, 1);
        assert!(inventory.craft(RECIPES.iter().find(|r| r.makes.0 == Item::Hide).unwrap()));
        assert_eq!([Item::Fur, Item::Hide].map(|item| inventory.count(item)), [0, 1]);
        assert!(RECIPES.iter().all(|r| r.makes.0 != Item::Fur));
    }

    #[test]
    fn what_takes_planks_takes_some_of_each_kind() {
        let sled = RECIPES.iter().find(|r| r.makes.0 == Item::Sled).unwrap();
        let mut inventory = Inventory::default();
        for item in [Item::Stick, Item::Fiber] {
            inventory.add(item, 6);
        }
        for block in [Block::BirchPlanks, Block::LarchPlanks, Block::DeadPlanks] {
            inventory.add(Item::Block(block), 1);
        }
        assert!(!inventory.can_craft(sled));
        inventory.add(Item::Block(Block::PinePlanks), 1);
        assert!(inventory.craft(sled) && PLANKS.items.iter().all(|&planks| inventory.count(planks) == 0));
    }

    fn armored(metal: Metal) -> Inventory {
        let mut inventory = Inventory::default();
        inventory.add(Item::Armor(metal), 1);
        inventory.send_across(0);
        assert!(inventory.wears(Item::Armor(metal)));
        inventory
    }

    #[test]
    fn a_second_knife_takes_one_in_each_hand() {
        let copper = Item::Tool(Tool::Knife, Metal::Copper);
        for (held, off_hand, second) in [
            (Some(Item::Knife), Some(copper), Some(copper)),
            (Some(Item::Knife), Some(Item::Knife), Some(Item::Knife)),
            (Some(Item::Knife), None, None),
            (Some(Item::Knife), Some(Item::Hatchet), None),
            (Some(Item::Spear), Some(Item::Knife), None),
            (None, Some(Item::Knife), None),
        ] {
            let mut inventory = Inventory::default();
            for (slot, item) in [(0, held), (OFF_HAND, off_hand)] {
                assert!(item.is_none_or(|item| inventory.put(slot, item, 1)));
            }
            assert_eq!(inventory.second_knife(), second, "{held:?} and {off_hand:?}");
        }
    }

    #[test]
    fn armor_that_wears_out_leaves_an_ingot_and_makes_way_for_a_spare() {
        let armor = Item::Armor(Metal::Copper);
        let mut inventory = armored(Metal::Copper);
        // In hand, and not what's hit.
        inventory.add(armor, 1);
        // As a wolf bites.
        assert_eq!((1..=2000).find(|_| inventory.take_hit(16.0).1), Some(1200));
        assert!(inventory.wears(armor) && inventory.condition_in(ARMOR) == Some(1.0));
        assert_eq!((inventory.count(armor), inventory.count(Item::Ingot(Metal::Copper))), (1, 1));
    }

    #[test]
    fn armor_wears_by_the_damage_before_it_takes_any_off() {
        let wears = |metal: Metal, damage: f32| {
            let mut inventory = armored(metal);
            inventory.take_hit(damage);
            inventory.uses_in(ARMOR)
        };
        // A sting, a wolf and a bear, and what hardly hurts.
        assert_eq!([3.0, 16.0, 25.0, 0.1].map(|damage| wears(Metal::Copper, damage)), [30, 160, 250, 1]);
        assert_eq!(wears(Metal::Steel, 25.0), 250);
        let lasts = |metal| Item::Armor(metal).durability().unwrap();
        assert!(Metal::ALL.windows(2).all(|m| lasts(m[1]) == 2 * lasts(m[0])));
    }

    #[test]
    fn skis_and_boots_trade_places_and_skis_only_wear_by_themselves() {
        let mut inventory = Inventory::default();
        for item in [Item::FurBoots, Item::Skis] {
            inventory.add(item, 1);
        }
        inventory.put_on(Item::FurBoots);
        inventory.put_on(Item::Skis);
        assert!(inventory.wears(Item::Skis) && inventory.slots()[1] == Some((Item::FurBoots, 1)));
        inventory.wear_clothes();
        assert_eq!(inventory.uses_in(FEET), 0);
        assert!(!inventory.wear_skis(5) && inventory.uses_in(FEET) == 5);
        inventory.put_on(Item::FurBoots);
        assert!(inventory.wears(Item::FurBoots) && !inventory.wear_skis(5));
        assert_eq!(inventory.condition_in(FEET), Some(1.0));
    }

    #[test]
    fn armor_is_worn_with_all_clothes_and_is_not_warm() {
        let mut inventory = armored(Metal::Iron);
        let bare = inventory.heat_lost();
        for item in FUR_CLOTHES {
            inventory.add(item, 1);
            inventory.send_across(0);
        }
        assert!(FUR_CLOTHES.into_iter().all(|c| inventory.wears(c)) && inventory.wears(Item::Armor(Metal::Iron)));
        assert_eq!(bare, 1.0);
        // The cold wears only clothes.
        inventory.wear_clothes();
        assert!(inventory.condition_in(ARMOR) == Some(1.0) && inventory.condition_in(CLOTHES_FROM) < Some(1.0));
    }
}
