//! What the player does with their hands: dig, till, pick, place, eat, grind grain, pump bellows and tend fires and engines.

use crate::bees::out_of_combs;
use crate::block::Stairs;
use crate::blows::{Arm, Blow, Moved, SWING, go_on};
use crate::boats::BoatPart;
use crate::chunk::HEIGHT;
use crate::engines::Engine;
use crate::food::{ARMFUL, Batch, HANDFUL, Holder};
use crate::inventory::{Inventory, worn_in};
use crate::item::{ICE, Item};
use crate::limits::{Doing, Limits, reaches};
use crate::litter::Litter;
use crate::metal::Tool;
use crate::places::same;
use crate::players::{Motion, Person};
use crate::shape::Part;
use crate::sleds::{SledKind, SledPart};
use crate::sound::Material;
use crate::stats::{Stat, Stats};
use crate::tame::AnimalClick;
use crate::vitals::{MOST, Vitals};
use crate::{Block, ChunkPos, EggOf, Input, OpenChest, Setting, Sim, Sound, Sown, TICK, Turn};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
pub use taiga_matter::digging::*;
pub use taiga_matter::feeding::FLOUR_PER_DOUGH;
use taiga_matter::mowing::stroke_reach;
pub use taiga_matter::placing::*;
pub(crate) use taiga_matter::rays::{Step, march};

/// How far the player can reach, in blocks.
pub(crate) const REACH: f32 = 5.0;
/// Seconds between blocks placed while the button is held.
const PLACE_INTERVAL: f32 = 0.14;
/// Seconds the button is held before more is taken out of a crate or off a rack, so that a click isn't.
const TAKE_MORE: f32 = 0.4;
/// Seconds between hits.
pub(crate) const HIT_INTERVAL: f32 = 0.5;
/// Seconds between the sounds of digging, and the least from one to that of something breaking.
pub(crate) const DIG_SOUND: f32 = 0.25;
const BREAK_SOUND: f32 = 0.1;
/// Seconds between grains ground while the button is held: one to each swing of the arm.
const GRIND_INTERVAL: f32 = SWING;
/// Seconds that the button is held to take a bite of food or drink a potion, after how many of them it's chewed, and how
/// long that takes each time, as it sounds.
const EAT_TIME: f32 = 1.0;
const CHEW_FROM: f32 = 0.25;
const CHEW_TIME: f32 = 0.2;
const CHEWS: f32 = 3.0;
/// Seconds that it takes to raise a hand to the mouth, and to lower it.
const TO_MOUTH: f32 = 0.2;
const FROM_MOUTH: f32 = 0.3;
/// The most a campfire holds, in seconds: more than a night.
pub const MAX_FUEL: f32 = 960.0;

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hands {
    digging: Option<IVec3>,
    /// How far along that is, 0 to 1.
    pub progress: f32,
    /// The tool it's being dug with, if that helps.
    with: Option<Item>,
    /// The tool that what's being dug can't be dug without, if it's not in hand, or what lights the campfire or
    /// engine that's being used.
    pub needs: Option<Item>,
    /// Whether the button was down.
    pub(crate) use_held: bool,
    pub(crate) until_next_use: f32,
    /// What the other button is for.
    pub(crate) arm: Arm,
    /// Seconds until a shield can be raised again, after it took a hit.
    pub(crate) shield_rests: f32,
    /// The crate or rack that things are being taken from, for as long as the button is held.
    taking_from: Option<Holder>,
    /// Whether a sled or part of a boat was taken, or what's on one, for as long as the button is held.
    lifted: bool,
    /// Whether a birch was peeled, for as long as the button is held.
    peeled: bool,
    /// What a fire last made, for as long as the button is held: that doesn't go back in,
    /// as stone bricks would crack, nor is it placed.
    roasted: Option<Item>,
    /// Whether something was picked, for as long as the button is held: more is, but nothing is placed there.
    picking: bool,
    /// Whether an animal was fed, for as long as the button is held: it gets more.
    pub(crate) feeding: bool,
    /// What's being eaten, and for how many seconds it has been.
    eating: Option<(Item, f32)>,
    /// Whether the button was pressed to eat. Then it does nothing else for as long as it's held.
    pressed_to_eat: bool,
    /// Whether what's eaten, or last was, is in the off-hand.
    pub eats_from_off_hand: bool,
    /// How far that hand is raised to the mouth, 0 to 1, at the last tick and at this one.
    at_mouth: [f32; 2],
    /// How soon the player's client can say that they're through with something else.
    pub(crate) limits: Limits,
    until_dig_sound: f32,
    /// For a client: whether they dig something, and only the server knows what comes of it.
    #[serde(skip)]
    digs_there: bool,
    /// Seconds since the arm began to swing to use something, if it's swinging for that.
    pub(crate) swing: Option<f32>,
}

impl Hands {
    /// Leave out what only the server goes by, and changes all the time.
    pub(crate) fn thin(&mut self) {
        (self.until_next_use, self.until_dig_sound, self.limits) = (0.0, 0.0, Limits::default());
        self.arm.until_next_hit = 0.0;
    }

    /// What's being dug, and how far along that is, 0 to 1.
    pub fn digging(&self) -> Option<(IVec3, f32)> {
        self.digging.map(|pos| (pos, self.progress))
    }

    /// How far along the swing of the arm is, 0 to 1, `t` (0 to 1) of the way from the last tick to this one.
    pub fn swing(&self, t: f32) -> f32 {
        let uses = || self.swing.map_or(0.0, |time| (time - TICK * (1.0 - t)).max(0.0) / SWING);
        self.arm.swing(t).unwrap_or_else(uses)
    }

    /// Whether they only just hit someone, and can't yet again.
    pub fn hit_lately(&self) -> bool {
        self.arm.until_next_hit > 0.0
    }

    /// Seconds since the arm began to swing, if it does. At the tick in which it hits, that's 0.
    pub fn swings_for(&self) -> Option<f32> {
        self.arm.swings_for()
    }

    /// The same, of the other arm.
    pub fn off_hand_swing(&self, t: f32) -> f32 {
        if self.arm.both_swing() { self.swing(t) } else { 0.0 }
    }

    /// How far the arm is raised to throw, 0 to 1, `t` (0 to 1) of the way from the last tick to this one.
    pub fn aim(&self, t: f32) -> f32 {
        self.arm.aim(t)
    }

    /// How far the bow is drawn, 0 to 1, `t` (0 to 1) of the way from the last tick to this one.
    pub fn draw(&self, t: f32) -> f32 {
        self.arm.draw(t)
    }

    /// How far a shield is held up, 0 to 1, `t` (0 to 1) of the way from the last tick to this one.
    pub fn guard(&self, t: f32) -> f32 {
        self.arm.guard.up(t)
    }

    /// How far a hand is raised to the mouth, 0 to 1, `t` (0 to 1) of the way from the last tick to this one.
    pub fn at_mouth(&self, t: f32) -> f32 {
        let [from, to] = self.at_mouth;
        from + (to - from) * t
    }

    /// How far what's being eaten is bitten into, 0 to 1 and back each time, `t` (0 to 1) of the way from the last tick to
    /// this one.
    pub fn chew(&self, t: f32) -> f32 {
        let chews = self.eating.map_or(0.0, |(_, time)| (time - TICK * (1.0 - t) - CHEW_FROM) / CHEW_TIME);
        if (0.0..CHEWS).contains(&chews) { (chews * PI).sin().abs() } else { 0.0 }
    }

    /// Whether they're about to throw or shoot.
    pub(crate) fn takes_aim(&self) -> bool {
        self.arm.takes_aim()
    }

    /// Don't throw or shoot after all, nor hold up a shield.
    pub fn lower(&mut self) {
        self.arm.lower();
        self.arm.guard.let_go();
    }

    fn stop_digging(&mut self) {
        (self.digging, self.progress) = (None, 0.0);
    }

    /// For a client: what its player's hands do is for this side to say, unless they dig what only the server can.
    pub(crate) fn go_on_from(&mut self, mine: Self) {
        self.arm = mine.arm;
        self.until_dig_sound = mine.until_dig_sound;
        self.digs_there = mine.digs_there;
        if !self.digs_there {
            (self.digging, self.progress, self.with) = (mine.digging, mine.progress, mine.with);
        }
    }

    /// Whether a client has them as the server does, but for what it keeps for itself.
    #[cfg(test)]
    pub(crate) fn is_as_told(&self, told: &Self) -> bool {
        Self { digs_there: false, until_dig_sound: told.until_dig_sound, ..self.clone() } == *told
    }

    #[cfg(test)]
    pub(crate) fn is_lifted(&self) -> bool {
        self.lifted
    }

    /// For a client: they let go of the button since what the server last told.
    pub(crate) fn let_go(&mut self) {
        self.lifted = false;
    }

    /// Keep taking something off that takes so many seconds. Returns whether that's long enough.
    fn gets_off(&mut self, seconds: f32) -> bool {
        if self.digging.is_some() {
            self.stop_digging();
        }
        self.progress += TICK / seconds;
        let is_done = self.progress >= 1.0;
        if is_done {
            self.stop_digging();
        }
        is_done
    }

    /// Go on eating what's `in_hand`, which is none if the button isn't held for that. Returns how that sounds, once for each
    /// bite.
    fn eat(
        &mut self,
        in_hand: Option<Item>,
        inventory: &mut Inventory,
        health: &mut f32,
        vitals: &mut Vitals,
        stats: &mut Stats,
    ) -> Option<Sound> {
        let (item, was) = self.eating.take().filter(|&(item, _)| in_hand == Some(item))?;
        let time = was + TICK;
        // Float sums fall a little short.
        if time < EAT_TIME - TICK / 2.0 {
            self.eating = Some((item, time));
        } else if let Some(heals) = item.heals() {
            // Whoever has just been killed isn't brought back.
            if *health <= 0.0 || !inventory.take(item, 1) {
                return None;
            }
            *health = (*health + heals).min(MOST);
            // More, by the same rule as food.
            self.eating = (*health + heals <= MOST).then_some((item, 0.0));
        } else if let Some(kcal) = item.kcal() {
            let count = vitals.bite(kcal).min(inventory.count(item));
            if count == 0 || !inventory.take(item, count) {
                return None;
            }
            stats.add_of(Stat::Eaten, item.name(), count.into());
            vitals.food = (vitals.food + Vitals::filled_by(kcal * count as f32)).min(MOST);
            if let Some(empty) = item.emptied() {
                inventory.add(empty, count);
            }
            // More, for as long as none of it goes to waste.
            self.eating = (vitals.fits(kcal) >= 1).then_some((item, 0.0));
        }
        (was < CHEW_FROM && time >= CHEW_FROM).then_some(Sound::Eat)
    }

    pub(crate) fn hold_still(&mut self) {
        self.swing = None;
        self.eating = None;
        self.at_mouth = [0.0; 2];
        self.arm.hold_still();
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Target {
    pub pos: IVec3,
    /// The cell in front of the face that's looked at.
    pub front: IVec3,
}

/// What a click does, or the button that's held. See `Sim::click`.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Click {
    OfAnimal(AnimalClick),
    UseSled(usize, SledPart),
    UseBoat(usize, BoatPart),
    /// Of flour, with the water that's looked at.
    MakeDough,
    /// With the water that's looked at.
    FillPot,
    /// Open or close a door, a gate or a trapdoor: what it is, and what it becomes.
    Toggle(IVec3, Block, Block),
    Pump(IVec3),
    OpenChest(IVec3, Block),
    UseTable(IVec3),
    UseStored(IVec3, Block),
    Sleep(IVec3),
    Sit(IVec3),
    /// On a sign.
    Write(IVec3),
    /// With what's in this slot.
    Tend(usize, IVec3, Block, Tending),
    PickUp(IVec3),
    TakeEggs(IVec3, Block),
    TakeComb(IVec3, Block),
    Pick(IVec3, Block),
    Cast,
    Eat(Item),
    ThrowAway(Item),
    PutOn(Item),
    /// Hold up a shield: see `shields`.
    Guard,
    Till(Item, IVec3),
    Sow(Item, IVec3, Sown),
    /// With a bone.
    Fertilize(IVec3),
    PlaceSled(Target, SledKind),
    LayKeel(Target),
    Place(Block, Target),
    /// Take the bark off a birch.
    Peel(IVec3),
    /// Nothing more, until the button is pressed again.
    Wait,
}

/// What a player's client says that they did with their hands in a step. It shows that right away, and then the server does the
/// same. Whatever isn't in here is for the server to find out.
#[derive(Clone, Copy, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct Did {
    /// Whom they hit, or what they threw or shot.
    pub(crate) blow: Option<Blow>,
    pub(crate) dug: Option<Dug>,
    pub(crate) used: Option<Use>,
    /// Whether the button holds up a shield. What it would do instead may be elsewhere by now.
    pub(crate) guards: bool,
}

/// The chunks that something done in a cell may change something in: a bed is two blocks long.
fn chunks_around(p: IVec3) -> impl Iterator<Item = ChunkPos> {
    chunks_within(p, 2)
}

/// Those with anything in them that's so many blocks from a cell, which is less than a chunk.
fn chunks_within(p: IVec3, far: i32) -> impl Iterator<Item = ChunkPos> {
    let corners = [(-far, -far), (-far, far), (far, -far), (far, far)];
    corners.into_iter().map(move |(x, z)| ChunkPos::of_block(p.x + x, p.z + z))
}

/// They're through with digging something out.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Dug {
    pub(crate) pos: IVec3,
    /// Which way they looked. A scythe cuts what's in front of them.
    pub(crate) yaw: f32,
}

/// They placed what's in hand, or opened or closed a door.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Use {
    target: Target,
    /// Whether the button was only just pressed, rather than held.
    pressed: bool,
    /// Which way they looked.
    yaw: f32,
    pitch: f32,
}

impl Use {
    pub(crate) fn chunks(&self) -> impl Iterator<Item = ChunkPos> + use<> {
        chunks_around(self.target.pos)
    }
}

/// The button that uses what's in hand, as a client knows it.
#[derive(Default)]
pub(crate) struct Button {
    is_down: bool,
    /// Whether it was pressed for something other than placing. Then nothing is placed for as long as it's held.
    is_taken: bool,
    until_next: f32,
}

impl Click {
    /// Whether a client shows it as soon as its player clicks. Anything else waits for the server.
    fn is_done_ahead(&self) -> bool {
        matches!(self, Click::Place(..) | Click::Toggle(..))
    }
}

impl Sim {
    /// The block the player is looking at, if they can reach it.
    pub fn target(&self) -> Option<Target> {
        let target = self.target_block();
        target.filter(|_| self.sled_before(target, REACH).is_none() && self.boat_to_dig(target, REACH).is_none())
    }

    /// The sled that they're looking at, and what of it.
    pub fn sled_in_reach(&self) -> Option<(usize, SledPart)> {
        self.sled_before(self.target_block(), REACH)
    }

    /// The same as `target`, through sleds and boats.
    pub(crate) fn target_block(&self) -> Option<Target> {
        self.look(REACH, false)
    }

    /// The nearest of what the player looks at, by how far each is, if it's in reach and in front of what they'd otherwise look at.
    pub(crate) fn nearest_before<T>(
        &self,
        hits: impl Iterator<Item = (usize, (f32, T))>,
        target: Option<Target>,
        reach: f32,
    ) -> Option<(usize, T)> {
        let (i, (far, part)) = hits.min_by(|a, b| a.1.0.total_cmp(&b.1.0))?;
        let (eye, direction) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
        let block = target.and_then(|t| {
            let hits = self.world.aimed_at(t.pos).into_iter().filter_map(|p| Some(p.hit(eye, direction)?.0));
            hits.min_by(f32::total_cmp)
        });
        (far <= reach && block.is_none_or(|b| far < b)).then_some((i, part))
    }

    /// The cell of the block the player is looking at, however far up to this, unless an animal, a sled or a boat is in
    /// front of it.
    pub fn looked_at(&self, reach: f32) -> Option<IVec3> {
        let (eye, dir) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
        let in_water = self.world.has_water(eye.floor().as_ivec3());
        let target = self.look(reach, !in_water)?;
        let pos = target.pos;
        let distance = eye.distance(pos.as_vec3() + 0.5);
        // They look at the ground past the head of what they ride.
        let mount = self.ridden().map(|a| a.id);
        let mut others = self.entities.living().filter(|a| Some(a.id) != mount);
        let is_behind_animal = others.any(|a| a.hit(&self.world, eye, dir).is_some_and(|at| at < distance));
        let is_behind_sled = self.sled_before(Some(target), distance).is_some();
        let is_behind_boat = self.boat_to_dig(Some(target), distance).is_some();
        (!is_behind_animal && !is_behind_sled && !is_behind_boat).then_some(pos)
    }

    /// What the player is looking at. `water` is whether that can be water, rather than what's in it.
    fn look(&self, reach: f32, water: bool) -> Option<Target> {
        let (eye, dir) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
        for Step { mut front, pos, .. } in march(eye, dir, reach) {
            let block = self.world.at(pos)?;
            if water && self.is_water_hit(pos, block, eye, dir, reach) {
                return Some(Target { pos, front });
            }
            // Rocks or sticks on snow that's less than a block.
            let above = pos + IVec3::Y;
            if block.is_thin_snow()
                && self.world.at(above).is_some_and(Block::lies_on_snow)
                && Litter::at(&self.world, above).is_some_and(|l| l.is_hit(eye, dir, reach))
            {
                return Some(Target { pos: above, front: above });
            }
            let mut hit = block.is_litter() && Litter::at(&self.world, pos).is_some_and(|l| l.is_hit(eye, dir, reach));
            // What's on a table is for that, and over it.
            let table = pos - IVec3::Y;
            let shape = self.world.aimed_at(pos);
            if self.world.at(table).is_some_and(Block::is_table)
                && let Some((at, _)) = self.thing_hit(table, eye, dir)
                && shape.iter().filter_map(|part| part.hit(eye, dir)).all(|snow| at <= snow.0)
            {
                return Some(Target { pos: table, front: pos });
            }
            if shape.contains(&Part::CELL.moved(pos.as_vec3())) {
                hit = true;
            } else if !hit
                && let Some((at, axis)) =
                    shape.iter().filter_map(|part| part.hit(eye, dir)).min_by(|a, b| a.0.total_cmp(&b.0))
            {
                hit = at <= reach;
                // The side that it's hit on.
                if let Some(axis) = axis {
                    front = pos;
                    front[axis] -= dir[axis].signum() as i32;
                }
            }
            if hit {
                return Some(Target { pos, front });
            }
        }
        None
    }

    /// Whether someone who looks into a cell sees water there, and not what's in it first.
    fn is_water_hit(&self, p: IVec3, block: Block, eye: crate::Point, dir: Vec3, reach: f32) -> bool {
        if block.is_water() || !self.world.has_water_with(p, block) {
            return block.is_water();
        }
        let water = Part::between(Vec3::ZERO, Vec3::ONE.with_y(self.world.fill(p))).moved(p.as_vec3());
        let hit = |part: &Part| part.hit(eye, dir).map(|(at, _)| at);
        let is_first = |at: f32| self.world.aimed_at(p).iter().filter_map(hit).all(|block| at < block);
        hit(&water).is_some_and(|at| at <= reach && is_first(at))
    }

    /// Take in hand what the block that's looked at is made with, or what it gives, if the player has any.
    pub fn pick_block(&mut self) {
        if !self.is_up() || self.entities.me.sleep.is_some() {
            return;
        }
        let Some((pos, block)) = self.target().and_then(|t| Some((t.pos, self.world.at(t.pos)?))) else { return };
        let block = self.engine_at(pos).map_or(block, |(_, size)| size.block());
        let same = match block.torch() {
            Some(torch) => [torch.lit, false].map(|lit| torch.kind.item(lit)),
            None => [Item::Block(block.upright()); 2],
        };
        // Of what it may give, too: that's not the same everywhere.
        let gives = self.with_its_eggs(pos, block, drops(block, pos, self.ticks)).into_iter().map(|d| d.0);
        let _ = same.into_iter().chain(gives).any(|item| self.entities.me.inventory.take_in_hand(item));
    }

    /// Go on eating, for as long as the button is held and it's in hand.
    fn eat(&mut self, input: &Input) {
        let off_hand = self.entities.me.hands.eats_from_off_hand;
        let in_hand = if off_hand { self.entities.me.inventory.off_hand() } else { self.entities.me.inventory.held() };
        let in_hand = in_hand.filter(|_| input.use_held && !input.dig);
        let Person { hands, inventory, player, vitals, stats, .. } = &mut *self.entities.me;
        if let Some(sound) = hands.eat(in_hand, inventory, &mut player.health, vitals, stats) {
            self.around.make_noise(sound, self.entities.me.player.eye(1.0));
        }
        let chewed = CHEW_FROM + CHEW_TIME * CHEWS;
        let raises = self.entities.me.hands.eating.is_some_and(|(_, time)| time < chewed);
        let by = if raises { TICK / TO_MOUTH } else { -TICK / FROM_MOUTH };
        let was = self.entities.me.hands.at_mouth[1];
        self.entities.me.hands.at_mouth = [was, (was + by).clamp(0.0, 1.0)];
    }

    #[cfg(test)]
    pub(crate) fn use_hands(&mut self, input: &Input) {
        self.use_hands_as(input, &Did::default(), Motion::of(&self.entities.me.player), 0);
    }

    /// What the player's hands do in a step. Their client may have said some of it, which they did from there. What they saw
    /// then was so many ticks ago.
    pub(crate) fn use_hands_as(&mut self, input: &Input, did: &Did, from: Motion, ago: u32) {
        self.eat(input);
        self.entities.me.hands.swing = go_on(self.entities.me.hands.swing);
        // Both are busy.
        if self.entities.me.player.is_on_face() {
            (self.entities.me.hands.arm.dig_held, self.entities.me.hands.use_held) = (input.dig, input.use_held);
            self.entities.me.hands.stop_digging();
            self.entities.me.hands.needs = None;
            self.entities.me.hands.arm.keep_swinging(false);
            self.entities.me.hands.arm.guard.put_down(input.use_held);
            return;
        }
        // Or it would keep them from hitting with what they hold by now.
        if self.entities.me.inventory.held() != Some(Item::FishingRod) {
            self.turn().take_in_line();
        }
        // Any click pulls out a fishing line, and does nothing else.
        if self.entities.me.line.is_some() {
            let pressed = (input.dig && !self.entities.me.hands.arm.dig_held)
                || (input.use_held && !self.entities.me.hands.use_held);
            (self.entities.me.hands.arm.dig_held, self.entities.me.hands.use_held) = (input.dig, input.use_held);
            self.entities.me.hands.stop_digging();
            self.entities.me.hands.needs = None;
            self.entities.me.hands.arm.keep_swinging(false);
            self.entities.me.hands.arm.guard.put_down(input.use_held);
            if pressed {
                self.pull_line();
            }
            return;
        }
        let target = self.target();
        self.entities.me.hands.until_dig_sound -= TICK;
        let Moved { aims, digs: dig, victim, blow } =
            self.move_arm(input, self.entities.me.told_uses.then_some(did.guards));
        self.entities.me.hands.lifted &= input.dig;
        // What the player's client says goes, as that's what they saw.
        if !self.entities.me.told_uses {
            blow.iter().for_each(|blow| self.deal(blow, 0));
        } else if let Some(blow) = &did.blow {
            self.deal_told(blow, from, ago);
        }
        self.entities.me.hands.needs = None;
        let digs = dig && !aims;
        match target {
            _ if victim.is_some() || self.entities.me.hands.lifted => self.entities.me.hands.stop_digging(),
            _ if let Some(i) = self.carcass_in_reach().filter(|_| digs) => {
                self.entities.me.hands.stop_digging();
                let slices = self.entities.me.hands.until_dig_sound <= 0.0;
                if slices {
                    self.entities.me.hands.until_dig_sound = DIG_SOUND;
                }
                self.cut_up(i, slices);
            }
            _ if let Some((i, part)) = self.sled_in_reach().filter(|_| digs) => {
                let takes = self.unloading_time(i, part);
                if self.entities.me.hands.gets_off(takes) {
                    self.entities.me.hands.lifted = self.unload(i, part);
                }
            }
            _ if let Some((i, part)) = self.boat_to_dig(self.target_block(), REACH).filter(|_| digs) => {
                let takes = self.dismantling_time(i, part);
                if self.entities.me.hands.gets_off(takes) {
                    self.entities.me.hands.lifted = self.dismantle(i, part);
                }
            }
            Some(Target { pos, .. }) if dig && self.sticks_out(pos) => {
                self.entities.me.hands.stop_digging();
                self.pick_up(pos);
            }
            Some(Target { pos, .. }) if digs => {
                let is_told = self.entities.me.told_uses && self.is_dug_ahead(pos);
                let since = self.noises.len();
                if self.dig(pos) && !is_told {
                    self.finish_digging(pos);
                }
                self.are_foretold(since, is_told);
            }
            _ => self.entities.me.hands.stop_digging(),
        }
        if let Some(dug) = did.dug {
            self.dig_as_told(dug, from);
        }

        if input.use_held {
            self.entities.me.hands.needs = self.lacks_fuel(target).or(self.entities.me.hands.needs);
        }
        let pressed = input.use_held && !self.entities.me.hands.use_held;
        self.entities.me.hands.use_held = input.use_held;
        self.entities.me.hands.pressed_to_eat &= input.use_held && !pressed;
        self.entities.me.hands.picking &= input.use_held && !pressed;
        self.entities.me.hands.feeding &= input.use_held && !pressed;
        self.entities.me.hands.until_next_use -= TICK;
        if did.used.is_some_and(|used| self.use_as_told(used, from)) {
            self.entities.me.hands.until_next_use = PLACE_INTERVAL;
            return;
        }
        let again =
            input.use_held && self.entities.me.hands.until_next_use <= 0.0 && !self.entities.me.hands.pressed_to_eat;
        if (pressed || again) && !self.entities.me.hands.arm.guard.holds() {
            self.entities.me.hands.until_next_use = PLACE_INTERVAL;
            // Digging may have changed what's there.
            self.use_held(self.target(), pressed);
        }
    }

    /// Do something as if the player stood there and looked that way: their yaw and pitch. Then they're back, unless that moved
    /// them.
    pub(crate) fn standing<T>(&mut self, from: Motion, way: (f32, f32), what: impl FnOnce(&mut Self) -> T) -> T {
        let (now, yaw, pitch) =
            (Motion::of(&self.entities.me.player), self.entities.me.player.yaw, self.entities.me.player.pitch);
        from.give(&mut self.entities.me.player);
        (self.entities.me.player.yaw, self.entities.me.player.pitch) = way;
        let done = what(self);
        if Motion::of(&self.entities.me.player) == from {
            now.give(&mut self.entities.me.player);
        }
        if (self.entities.me.player.yaw, self.entities.me.player.pitch) == way {
            (self.entities.me.player.yaw, self.entities.me.player.pitch) = (yaw, pitch);
        }
        done
    }

    /// The player's client makes the noises since there were this many of them by itself.
    fn are_foretold(&mut self, since: usize, is_told: bool) {
        let id = is_told.then_some(self.entities.me.id);
        self.noises[since..].iter_mut().for_each(|noise| noise.foretold = noise.foretold.or(id));
    }

    /// The player dug that out, as their client says.
    fn dig_as_told(&mut self, Dug { pos, yaw }: Dug, from: Motion) {
        if !yaw.is_finite() {
            return;
        }
        let time = self.world.outermost(pos).map(|dug| time_with(dug, self.entities.me.inventory.held()).0);
        let way = (yaw, self.entities.me.player.pitch);
        let may = reaches(self.standing(from, way, |sim| sim.entities.me.player.eye(1.0)), pos)
            && self.is_dug_ahead(pos)
            && time.is_some_and(|time| self.entities.me.hands.limits.allow(Doing::Dig, time));
        if may {
            let since = self.noises.len();
            self.standing(from, way, |sim| sim.finish_digging(pos));
            self.are_foretold(since, true);
        }
    }

    /// What's in hand was used, or a door, as the player's client says. Returns whether it's still for that to say: something else
    /// may be there by now.
    fn use_as_told(&mut self, used: Use, from: Motion) -> bool {
        if !(used.yaw + used.pitch).is_finite() {
            return false;
        }
        self.standing(from, (used.yaw, used.pitch), |sim| {
            let is_told = sim.click(Some(used.target), used.pressed).is_some_and(|click| click.is_done_ahead());
            if !is_told {
                return false;
            }
            let eye = sim.entities.me.player.eye(1.0);
            let takes = if used.pressed { 2.0 * TICK } else { PLACE_INTERVAL };
            if reaches(eye, used.target.pos)
                && reaches(eye, used.target.front)
                && sim.entities.me.hands.limits.allow(Doing::Click, takes)
            {
                let since = sim.noises.len();
                let is_silent = sim.floats_up(&used);
                sim.entities.me.told_uses = false;
                sim.use_held(Some(used.target), used.pressed);
                sim.entities.me.told_uses = true;
                sim.are_foretold(since, !is_silent);
            }
            true
        })
    }

    /// Whether that places ice in water. How it floats up is only known to the server.
    fn floats_up(&self, used: &Use) -> bool {
        self.to_place(Some(used.target), used.pressed).is_some_and(|(block, target)| {
            let floats = |(p, _): (IVec3, Block)| self.world.at(p).is_some_and(Block::is_water);
            Item::Block(block) == ICE && self.placed_ice(target).is_some_and(floats)
        })
    }

    /// For a client, after each step: whether the player places something now, or opens or closes a door, and where.
    pub(crate) fn uses_now(&self, button: &mut Button, input: &Input) -> Option<Use> {
        let pressed = input.use_held && !button.is_down;
        button.is_down = input.use_held;
        button.until_next -= TICK;
        button.is_taken &= input.use_held && !pressed;
        if !input.use_held || (!pressed && button.until_next > 0.0) {
            return None;
        }
        button.until_next = PLACE_INTERVAL;
        // A click that wakes them does nothing else.
        button.is_taken |= self.entities.me.sleep.is_some() || !self.is_up();
        let target = self.target();
        let click = self.click(target, pressed).filter(|_| !button.is_taken);
        let places = matches!(click, Some(Click::Place(..)));
        button.is_taken |= pressed && !places && self.can_use_something();
        click.filter(|click| places || (pressed && click.is_done_ahead()))?;
        Some(Use { target: target?, pressed, yaw: self.entities.me.player.yaw, pitch: self.entities.me.player.pitch })
    }

    /// For a client, after each step: whether the player is through with digging something out now, and where. The rest of what
    /// that button does is for the server.
    pub(crate) fn digs_now(&mut self, moved: Option<&Moved>) -> Option<Dug> {
        self.entities.me.hands.until_dig_sound -= TICK;
        self.entities.me.hands.digs_there = false;
        let digs = moved.is_some_and(|moved| moved.digs && !moved.aims && moved.victim.is_none());
        if !digs || self.entities.me.hands.lifted {
            self.entities.me.hands.stop_digging();
            return None;
        }
        let is_other = self.carcass_in_reach().is_some() || self.sled_in_reach().is_some();
        let target = self.target().filter(|t| !is_other && !self.sticks_out(t.pos) && self.is_dug_ahead(t.pos));
        let Some(Target { pos, .. }) = target else {
            self.entities.me.hands.digs_there = true;
            return None;
        };
        self.dig(pos).then_some(Dug { pos, yaw: self.entities.me.player.yaw })
    }

    /// Whether a client knows all that comes of digging what's in a cell, so that it doesn't wait for the server. It's only what's
    /// listed here: whatever is forgotten shows late, and not wrong.
    fn is_dug_ahead(&self, pos: IVec3) -> bool {
        let comes_off = |block: Block| !block.is_plant() && !block.needs_floor() || block.is_dug_ahead();
        self.world.buried(pos) > 0
            || (self.world.at(pos).is_some_and(Block::is_dug_ahead)
                && self.world.at(pos + IVec3::Y).is_none_or(comes_off))
    }

    /// For a client: the chunks that digging that out from there may change something in.
    pub(crate) fn chunks_dug(&self, dug: Dug, from: Motion) -> impl Iterator<Item = ChunkPos> + use<> {
        let reach = self.entities.me.inventory.held().and_then(stroke_reach);
        let feet = from.pos().floor().as_ivec3();
        chunks_around(dug.pos).chain(reach.into_iter().flat_map(move |reach| chunks_within(feet, reach)))
    }

    /// For a client: dig that out from there as the server is about to. What it drops comes with the news.
    pub(crate) fn dig_ahead(&mut self, Dug { pos, yaw }: Dug, from: Motion) {
        if self.is_dug_ahead(pos) {
            let drops = self.entities.drops.len();
            self.standing(from, (yaw, self.entities.me.player.pitch), |sim| sim.finish_digging(pos));
            self.entities.drops.truncate(drops);
        }
    }

    /// Whether the button would do something, even without anything in hand.
    fn can_use_something(&self) -> bool {
        self.target().is_some()
            || self.entities.me.line.is_some()
            || self.animal_in_reach().is_some()
            || self.sled_in_reach().is_some()
            || self.boat_in_reach().is_some()
    }

    /// For a client: place what the server is about to, or open or close that door. Returns where, if it's a sign.
    pub(crate) fn use_ahead(&mut self, used: &Use, from: Motion) -> Option<IVec3> {
        self.standing(from, (used.yaw, used.pitch), |sim| {
            if let Some(Click::Toggle(pos, block, to)) = sim.click(Some(used.target), used.pressed) {
                sim.toggle(pos, block, to);
                return None;
            }
            if sim.floats_up(used) {
                return None;
            }
            let (block, target) = sim.to_place(Some(used.target), used.pressed)?;
            let sign = if block.is_sign() { sim.placed(block, target).first().map(|&(p, _)| p) } else { None };
            if let Some((pos, placed)) = sim.put(block, target) {
                sim.block_noise(Sound::Place, placed, pos);
            }
            sign
        })
    }

    /// What would light the campfire or the engine that the player looks at, or that of an engine car that they're in or
    /// that's in reach, if it's out and there's nothing in hand to light it with.
    fn lacks_fuel(&self, target: Option<Target>) -> Option<Item> {
        let holds = |burns: fn(Item) -> bool| {
            self.hand_slots()
                .into_iter()
                .any(|slot| self.entities.me.inventory.slots()[slot].is_some_and(|(item, _)| burns(item)))
        };
        let engine = target.and_then(|t| self.engine_at(t.pos)).and_then(|(at, _)| self.engines.get(&at));
        let motor =
            self.sled_in_reach().and_then(|(i, part)| self.entities.sleds[i].motor.filter(|_| part == SledPart::Motor));
        let is_out = engine.is_some_and(|engine| !engine.burns()) || motor.is_some_and(|motor| !motor.burns());
        if is_out && !holds(|item| item.engine_fuel().is_some()) {
            return Some(Item::Coal);
        }
        let is_out = target.is_some_and(|t| self.world.at(t.pos) == Some(Block::Campfire));
        (is_out && !holds(|item| item.fuel().is_some())).then_some(Item::Stick)
    }

    /// Whether there are rocks or sticks here that snow doesn't cover.
    fn sticks_out(&self, pos: IVec3) -> bool {
        // Rocks are higher than a layer of snow, but not than two. Sticks are lower.
        let most = |b: Block| u8::from(b != Block::LoneStick);
        self.world.at(pos).is_some_and(|b| b.is_litter() && self.world.buried(pos) <= most(b))
    }

    /// Whether there's a single rock or stick here, and another in hand to put there, rather than picking it up.
    fn adds_to(&self, pos: IVec3) -> bool {
        let lone = self.world.at(pos).and_then(Block::lone);
        lone.is_some() && self.entities.me.inventory.held() == lone && self.sticks_out(pos)
    }

    /// Take rocks or sticks off the ground, unless there's no room for them.
    fn pick_up(&mut self, pos: IVec3) {
        let Some(block) = self.world.at(pos) else { return };
        if !drops(block, pos, self.ticks).iter().all(|&(item, _)| self.entities.me.inventory.has_room_for(item)) {
            return;
        }
        self.block_noise(Sound::PickUp, block, pos);
        for (item, batch) in self.turn().gather(pos, block) {
            self.entities.me.inventory.add_food(item, batch);
        }
    }

    /// Go on digging what's in a cell. Returns whether that's done, but not what comes of it.
    fn dig(&mut self, pos: IVec3) -> bool {
        // What's buried has to be dug out first.
        let Some(dug) = self.world.outermost(pos) else { return false };
        let (time, helps) = time_with(dug, self.entities.me.inventory.held());
        let with = self.entities.me.inventory.held().filter(|_| helps);
        // Changing tools starts over, or else the last blow with another would save the wear.
        if !self.entities.me.hands.digging.is_some_and(|p| same(p, pos)) || self.entities.me.hands.with != with {
            (self.entities.me.hands.digging, self.entities.me.hands.progress) = (Some(pos), 0.0);
            self.entities.me.hands.with = with;
        }
        let stays = self.is_molten(pos);
        let time = if stays { f32::INFINITY } else { time };
        if time.is_infinite() && !stays {
            self.entities.me.hands.needs = dig_time(dug).1.and_then(|t| t.0.of_stone());
        }
        // What's about to break, or does at once, only breaks.
        let left = time * (1.0 - self.entities.me.hands.progress);
        if left > BREAK_SOUND + TICK && self.entities.me.hands.until_dig_sound <= 0.0 {
            self.entities.me.hands.until_dig_sound = DIG_SOUND;
            self.block_noise(Sound::Dig, dug, pos);
        }
        // It stays there until the player's client says that it's done.
        self.entities.me.hands.progress = (self.entities.me.hands.progress + TICK / time).min(1.0);
        self.entities.me.hands.progress >= 1.0
    }

    /// Whether something can't be dug out yet: metal doesn't come out of a cast before it has set.
    fn is_molten(&self, pos: IVec3) -> bool {
        self.crates.get(&pos).is_some_and(|stored| stored.molten().is_some())
    }

    /// Be through with digging what's in a cell.
    pub(crate) fn finish_digging(&mut self, pos: IVec3) {
        self.entities.me.hands.stop_digging();
        let Some(dug) = self.world.outermost(pos) else { return };
        if self.is_molten(pos) {
            return;
        }
        let tool = self.entities.me.inventory.held().filter(|&held| time_with(dug, Some(held)).1 && wears_tools(dug));
        self.sound_broken(dug, pos);
        if let Some(reach) = tool.and_then(stroke_reach).filter(|_| dug.is_mown()) {
            self.mow(pos, reach);
        } else {
            self.count_dug(dug, pos);
            self.turn().dig_out(pos);
        }
        if let Some(tool) = tool {
            self.wear_tool(tool, 1);
        }
    }

    /// What the player is about to dig out goes into their stats, and so does metal that comes out of a cast with it.
    pub(crate) fn count_dug(&mut self, dug: Block, pos: IVec3) {
        let dug = self.engine_at(pos).map_or(dug, |(_, size)| size.block());
        if dug.once_picked().is_none() {
            self.entities.me.stats.add_of(Stat::Dug, dug.counted_as().name(), 1.0);
        }
        // Not if it was only snow on it.
        if self.world.buried(pos) == 0
            && let Some(stored) = self.around.crates.get(&pos)
        {
            self.entities.me.stats.add_of(Stat::Smelted, stored.item.name(), stored.smelted.into());
        }
    }

    /// Unless it would be a rattle, as when shoveling layers of snow.
    fn sound_broken(&mut self, block: Block, pos: IVec3) {
        if self.entities.me.hands.until_dig_sound <= DIG_SOUND - BREAK_SOUND {
            self.entities.me.hands.until_dig_sound = DIG_SOUND;
            self.block_noise(Sound::Break, block, pos);
        }
    }
}

impl Turn<'_> {
    /// Take away what has to be dug first in a cell, and leave what it gives lying there: the block, or a layer of snow.
    pub(crate) fn dig_out(&mut self, pos: IVec3) {
        let buried = self.world.buried(pos);
        if buried == 0 {
            if let Some(block) = self.world.at(pos) {
                self.break_block(pos, block);
            }
            return;
        }
        let from = pos.as_vec3() + Vec3::new(0.5, f32::from(buried) / 8.0, 0.5);
        self.drop_item(Item::Block(Block::Snow1), Batch { rot: 0.0, count: 1 }, from);
        self.world.bury(pos, buried - 1);
        // So that it's drawn anew.
        self.world.log_change(pos, false);
        if self.world.at(pos + IVec3::Y).is_some_and(Block::is_thin_snow) {
            self.world.set(pos + IVec3::Y, Block::Air);
        }
    }

    /// Remove a block, and leave what it gives lying there.
    pub(crate) fn break_block(&mut self, pos: IVec3, block: Block) {
        for (item, batch) in self.gather(pos, block) {
            self.drop_item(item, batch, pos.as_vec3() + 0.5);
        }
        self.drop_torch(pos);
    }

    /// Remove a block. Returns what it gives.
    pub(crate) fn gather(&mut self, mut pos: IVec3, mut block: Block) -> Vec<(Item, Batch)> {
        // All of grass or reeds, whichever part was cut.
        if let Some(bottom) = self.under_grass_top(pos) {
            pos.y -= 1;
            block = bottom;
        }
        // All of an engine, whichever block of it was broken.
        if let Some((at, size)) = self.engine_at(pos) {
            self.take_apart(at, size);
            (pos, block) = (at, size.block());
        }
        // Whoever takes them apart wakes the one they're of.
        if block == Block::BoneHeap {
            self.world.disturb_bones(pos);
            return Vec::new();
        }
        let mut given = self.with_its_eggs(pos, block, drops(block, pos, self.ticks));
        if block.combs().is_some()
            && let Some(combs) = self.break_hive(pos).filter(|_| block.is_hive())
        {
            // More than it looks like.
            given = out_of_combs(combs).into();
        }
        let given: Vec<_> = given.into_iter().map(|(item, count)| (item, Batch { rot: 0.0, count })).collect();
        self.spill(pos);
        // Over all of a door.
        let above = self.world.door_at(pos).map_or(pos, |other| pos.max(other)) + IVec3::Y;
        let left = match (block.snow(), block.snowy_grass()) {
            (Some((layers, false)), _) => Block::of_snow(layers - 1),
            (_, Some(layers)) => Block::of_snow(layers),
            _ if let Some(picked) = block.once_picked() => picked,
            _ => self.world.left_without(pos),
        };
        if block.is_ice() {
            let count = self.world.mine_ice(pos).into();
            return vec![(ICE, Batch { rot: 0.0, count })];
        }
        if block.is_small_bed() {
            self.lose_eggs(pos);
        }
        self.world.set(pos, left);
        if block.is_ripe_crop() {
            self.use_up_bone(pos);
        }
        // Ice that was around it stays.
        let left = self.world.at(pos).unwrap_or(left);
        self.fires.remove(&pos);
        // Rocks and sticks have come down by themselves, and nests of bees hang on trunks.
        let breaks =
            |b: Block| (b.is_plant() && !b.lies_on_snow() && !b.is_hive() && b != Block::Web) || b.needs_floor();
        if !left.is_solid() {
            let comes_off = |b: &Block| breaks(*b) || b.is_thin_snow() || b.is_dug_out();
            if self.world.at(above) == Some(Block::BoneHeap) {
                self.world.disturb_bones(above);
            } else if let Some(on_it) = self.world.at(above).filter(comes_off) {
                let given = self.with_its_eggs(above, on_it, all_drops(on_it, above, self.ticks));
                for (item, count) in given.into_iter().filter(|_| breaks(on_it)) {
                    self.drop_item(item, Batch { rot: 0.0, count }, above.as_vec3() + 0.5);
                }
                if on_it.is_small_bed() {
                    self.lose_eggs(above);
                }
                self.world.set(above, Block::Air);
                self.fires.remove(&above);
            }
            self.world.bury(above, 0);
        }
        given
    }
}

impl Setting {
    /// The bottom of the grass or reeds that a cell has the top of, unless snow buried the grass.
    pub(crate) fn under_grass_top(&self, p: IVec3) -> Option<Block> {
        let bottom = self.world.at(p - IVec3::Y)?;
        if bottom == Block::Reeds && self.world.at(p)? == Block::ReedsTop {
            return Some(bottom);
        }
        let is_grass = bottom.is_tall_grass() || bottom.snowy_grass().is_some();
        (is_grass && self.world.at(p)?.is_grass_top()).then_some(bottom)
    }
}

impl Sim {
    /// What the button does, if anything, when it's used on this target. `pressed` is whether it was only just pressed,
    /// rather than held. Only this decides it: `use_held` does it, and a client goes by it to place blocks ahead of the server.
    /// The first of these that there is comes first.
    fn click(&self, target: Option<Target>, pressed: bool) -> Option<Click> {
        // Any click only pulls that out, and only holds on to a face. See `use_hands`.
        if self.is_fishing() || self.entities.me.player.is_on_face() {
            return None;
        }
        if self.entities.me.hands.arm.guard.holds() && !pressed {
            return Some(Click::Guard);
        }
        self.click_on_animal()
            .map(Click::OfAnimal)
            .or_else(|| self.sled_in_reach().map(|(i, part)| Click::UseSled(i, part)))
            .or_else(|| self.boat_in_reach().map(|(i, part)| Click::UseBoat(i, part)))
            // Before what's seen through the water.
            .or_else(|| self.click_at_water(self.entities.me.inventory.held()?))
            .or_else(|| self.click_on_block(target?.pos, pressed))
            .or_else(|| self.eats_from_other_hand().map(Click::Eat))
            .or_else(|| self.click_with_held(target, pressed))
            // What's in the other hand is used if what's in this one is of no use by itself, as most tools are.
            .or_else(|| self.click_to_peel(target, pressed))
            .or_else(|| self.click_with(self.entities.me.inventory.off_hand()?, target, pressed))
    }

    /// What's eaten out of the other hand, though there's something to eat in this one, as only that is of use now: a potion for
    /// someone who's hurt but full, or food for someone who's hungry but well.
    fn eats_from_other_hand(&self) -> Option<Item> {
        let (held, other) = (self.entities.me.inventory.held()?, self.entities.me.inventory.off_hand()?);
        let of_use = |item: Item| self.entities.me.vitals.have_use_for(self.entities.me.player.health, item);
        (held.is_eaten() && !of_use(held) && other.is_eaten() && of_use(other)).then_some(other)
    }

    /// Whether pressing the button now raises a shield.
    pub(crate) fn clicks_shield(&self) -> bool {
        self.click(self.target(), true) == Some(Click::Guard)
    }

    /// The sign that the button would write on now.
    pub(crate) fn clicked_sign(&self) -> Option<IVec3> {
        match self.click(self.target(), true)? {
            Click::Write(pos) => Some(pos),
            _ => None,
        }
    }

    /// What the button does with the block that's looked at, rather than with what's in hand by itself.
    fn click_on_block(&self, pos: IVec3, pressed: bool) -> Option<Click> {
        let block = self.world.at(pos)?;
        // What's buried has to be dug out first.
        let in_sight = self.world.buried(pos) < 8;
        let held = self.entities.me.inventory.held();
        let covers = held == Some(Item::Block(Block::Snow1));
        // An axle or a wheel is put against bellows, rather than pumping them.
        let turns = matches!(held, Some(Item::Block(held)) if held.turner().is_some());
        let tends = |slot: usize| {
            let how = block.tended_with(self.entities.me.inventory.slots()[slot]?.0)?;
            let works = match how {
                // Snow only melts over a fire.
                Tending::FillPot => self.fire_temperature(pos - IVec3::Y).is_some(),
                // Not if there's food in the water.
                Tending::MakeDough => in_sight && !self.crates.contains_key(&pos),
                _ => true,
            };
            works.then_some(Click::Tend(slot, pos, block, how))
        };
        let makes_dough = || tends(self.entities.me.inventory.selected()).filter(|_| block == Block::PotOfWater);
        let picks = (pressed || self.entities.me.hands.picking) && in_sight && !self.adds_to(pos);
        Some(match block {
            _ if let Some(to) = block.toggled().filter(|_| in_sight) => Click::Toggle(pos, block, to),
            Block::Bellows if !turns => Click::Pump(pos),
            _ if block.is_chest() && in_sight => Click::OpenChest(pos, block),
            _ if block.has_slots() && in_sight => Click::UseTable(pos),
            _ if let Some(click) = makes_dough() => click,
            _ if self.holds_things_at(pos) && in_sight => Click::UseStored(pos, block),
            _ if block.bed().is_some() && !covers => Click::Sleep(pos),
            _ if block.is_chair() && !covers => Click::Sit(pos),
            _ if block.is_sign() && in_sight => Click::Write(pos),
            _ if let Some(click) = self.hand_slots().into_iter().find_map(tends) => click,
            _ if block.is_litter() && picks => Click::PickUp(pos),
            // The nest stays, and something is only placed there with another click.
            _ if block.eggs().is_some_and(|eggs| eggs > 0 || !pressed) && in_sight => Click::TakeEggs(pos, block),
            _ if block.combs().is_some() => Click::TakeComb(pos, block),
            _ if block.is_picked() && picks => Click::Pick(pos, block),
            _ => return None,
        })
    }

    /// Whether a click does something with what's in the main hand by itself, if there's a block in reach to do it to.
    pub(crate) fn uses_held(&self) -> bool {
        let anywhere = Target { pos: IVec3::ZERO, front: IVec3::ZERO };
        self.click_with_held(Some(anywhere), true).is_some()
    }

    /// What the button does with what's in the main hand by itself.
    fn click_with_held(&self, target: Option<Target>, pressed: bool) -> Option<Click> {
        match self.entities.me.inventory.held()? {
            Item::FishingRod => Some(Click::Cast),
            held => self.click_with(held, target, pressed),
        }
    }

    /// What the button does with an item at water that's looked at.
    fn click_at_water(&self, item: Item) -> Option<Click> {
        let click = match item {
            Item::Flour => Click::MakeDough,
            Item::Block(Block::Pot) => Click::FillPot,
            _ => return None,
        };
        self.looks_at_water().then_some(click)
    }

    /// What the button does with an item that's in either hand, if that's of use by itself here.
    /// It goes by whether there's a target, never by where that is, as `uses_held` has none to give.
    fn click_with(&self, item: Item, target: Option<Target>, pressed: bool) -> Option<Click> {
        Some(match item {
            _ if item.is_eaten() => Click::Eat(item),
            _ if item.is_shield() => Click::Guard,
            _ if worn_in(item).is_some() => Click::PutOn(item),
            _ if let Some(click) = self.click_at_water(item) => click,
            Item::Rotten => Click::ThrowAway(item),
            _ if item.tool() == Some(Tool::Hoe) => Click::Till(item, target?.pos),
            _ if let Some(sown) = item.sows() => Click::Sow(item, target?.pos, sown),
            Item::Bone => Click::Fertilize(target?.pos),
            _ if let Some(kind) = SledKind::of(item) => Click::PlaceSled(target?, kind),
            Item::Keel => Click::LayKeel(target?),
            _ => {
                let (block, target) = (item.places()?, target?);
                // Or else it would be planted again right after it's pulled up. Nor is it a row of torches.
                let is_new = self.entities.me.hands.picking || self.entities.me.hands.roasted == Some(item);
                let goes_on = !(block.is_put_singly() || block.torch().is_some() || is_new);
                if pressed || goes_on { Click::Place(block, target) } else { Click::Wait }
            }
        })
    }

    /// Whether the button peels a birch, or did since it was pressed.
    fn click_to_peel(&self, target: Option<Target>, pressed: bool) -> Option<Click> {
        if !pressed {
            return self.entities.me.hands.peeled.then_some(Click::Wait);
        }
        target.filter(|t| self.world.bark_at(t.pos).is_some()).map(|t| Click::Peel(t.pos))
    }

    /// `pressed` is whether the button was only just pressed, rather than held.
    fn use_held(&mut self, target: Option<Target>, pressed: bool) {
        let click = self.click(target, pressed);
        if pressed {
            self.entities.me.hands.peeled = matches!(click, Some(Click::Peel(_)));
            self.entities.me.hands.roasted = None;
        }
        let Some(click) = click else { return };
        match click {
            // These go on for as long as the button is held, or some of what they do does.
            Click::OfAnimal(click) => self.use_animal(click, pressed),
            Click::UseSled(i, part) => self.use_sled(i, part, pressed),
            Click::UseBoat(i, part) => self.use_boat(i, part, pressed),
            Click::MakeDough => {
                self.make_dough();
            }
            Click::FillPot => {
                if self.entities.me.inventory.take(Item::Block(Block::Pot), 1) {
                    self.entities.me.inventory.add(Item::Block(Block::PotOfWater), 1);
                    self.around.make_noise(Sound::Place(Material::Water), self.entities.me.player.eye(1.0));
                }
            }
            Click::Pump(pos) => self.pump(pos),
            Click::UseStored(pos, block) => self.use_stored(Holder::Block(pos), block, pos, pressed),
            Click::Tend(slot, pos, block, how) => self.tend(slot, pos, block, how, pressed),
            Click::PickUp(pos) => {
                self.entities.me.hands.picking = true;
                self.pick_up(pos);
            }
            Click::Pick(pos, block) => {
                self.entities.me.hands.picking = true;
                self.block_noise(Sound::Break, block, pos);
                // Picked by hand, so that's where it goes.
                for (item, batch) in self.turn().gather(pos, block) {
                    self.entities.me.inventory.add_food(item, batch);
                }
            }
            Click::Till(hoe, pos) => {
                if let Some((ground, is_frozen)) = self.to_till(pos) {
                    self.entities.me.hands.swing = Some(0.0);
                    self.entities.me.hands.until_next_use = PLACE_INTERVAL / hoe.speed();
                    if is_frozen {
                        // It's as hard as rock.
                        self.block_noise(Sound::Dig, Block::Stone, ground);
                        return;
                    }
                    self.till(ground);
                    self.wear_tool(hoe, 1);
                    self.block_noise(Sound::Dig, Block::Soil, ground);
                }
            }
            Click::Sow(seed, pos, sown) => {
                if self.sow(pos, sown) {
                    self.entities.me.inventory.take(seed, 1);
                    self.block_noise(Sound::Place, Block::Soil, pos);
                }
            }
            Click::Fertilize(pos) => {
                if self.fertilize(pos) {
                    self.entities.me.inventory.take(Item::Bone, 1);
                    self.block_noise(Sound::Place, Block::Soil, pos);
                }
            }
            Click::Place(block, target) => {
                // Or else the player's client says when, and where.
                if !self.entities.me.told_uses {
                    self.place(block, target);
                }
            }
            // The rest takes a click for each.
            _ if !pressed => {}
            Click::Toggle(pos, block, to) => {
                // The same goes for that.
                if !self.entities.me.told_uses {
                    self.toggle(pos, block, to);
                }
            }
            Click::OpenChest(pos, block) => {
                self.unseal(pos);
                self.entities.me.open_chest = Some(OpenChest::At(pos));
                self.block_noise(Sound::Place, block, pos);
            }
            Click::UseTable(pos) => self.use_table(pos),
            Click::Sleep(pos) => self.go_to_sleep(pos),
            Click::Sit(pos) => self.sit_down(pos),
            // Whoever clicked says what, once they've typed it.
            Click::Write(_) => {}
            Click::TakeEggs(pos, block) => {
                self.block_noise(Sound::PickUp, block, pos);
                let egg = self.egg_in(pos, block).unwrap_or(Item::Egg(EggOf::Goose));
                let (eggs, feathers) = self.take_eggs(pos);
                self.entities.me.inventory.add(egg, eggs);
                self.entities.me.inventory.add(Item::Feather, feathers);
            }
            Click::TakeComb(pos, block) => {
                // The hive stays.
                if block.combs() > Some(0) {
                    self.turn().anger_bees(pos);
                }
                let combs = self.take_comb(pos);
                if combs > 0 {
                    self.block_noise(Sound::PickUp, block, pos);
                    for (item, count) in out_of_combs(combs) {
                        self.entities.me.inventory.add(item, count);
                    }
                }
            }
            Click::Cast => self.cast(),
            Click::Eat(item) => {
                // It takes a click, as it may only just have been roasted or picked.
                if self.entities.me.vitals.have_use_for(self.entities.me.player.health, item) {
                    self.entities.me.hands.eating = Some((item, 0.0));
                    self.entities.me.hands.pressed_to_eat = true;
                    self.entities.me.hands.eats_from_off_hand = self.entities.me.inventory.held() != Some(item);
                }
            }
            Click::ThrowAway(item) => {
                let all = self.entities.me.inventory.count(item);
                self.entities.me.inventory.take(item, all);
            }
            Click::PutOn(item) => {
                self.entities.me.inventory.put_on(item);
            }
            Click::PlaceSled(target, kind) => self.place_sled(target, kind),
            Click::LayKeel(target) => self.lay_keel(target),
            Click::Peel(pos) => {
                self.peel(pos);
                self.entities.me.hands.swing = Some(0.0);
            }
            // The arm does that: see `move_shield`.
            Click::Guard | Click::Wait => {}
        }
    }

    /// Whether water is in reach, in front of anything else.
    fn looks_at_water(&self) -> bool {
        let is_water = |t: Target| {
            let (eye, dir) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
            self.world.at(t.pos).is_some_and(|block| self.is_water_hit(t.pos, block, eye, dir, REACH))
        };
        self.look(REACH, true).is_some_and(is_water)
    }

    /// Make dough of flour and water. Returns whether there was enough flour.
    fn make_dough(&mut self) -> bool {
        let is_enough = self.entities.me.inventory.take(Item::Flour, FLOUR_PER_DOUGH);
        if is_enough {
            self.entities.me.inventory.add(Item::Dough, 1);
            self.around.make_noise(Sound::Place(Material::Water), self.entities.me.player.eye(1.0));
        }
        is_enough
    }

    /// Do this with what's in a slot, and the block that's looked at.
    fn tend(&mut self, slot: usize, pos: IVec3, block: Block, how: Tending, pressed: bool) {
        let Some((item, _)) = self.entities.me.inventory.slots()[slot] else { return };
        match how {
            Tending::Roast(_) if self.entities.me.hands.roasted == Some(item) => {}
            Tending::Roast(roast) => {
                self.entities.me.inventory.roast(item, roast);
                self.entities.me.hands.roasted = Some(roast);
            }
            Tending::Grind => {
                if self.world.mill_is_clear(pos) && self.entities.me.inventory.take(item, 1) {
                    self.entities.me.inventory.add(Item::Flour, 1);
                    self.entities.me.hands.until_next_use = GRIND_INTERVAL;
                    self.entities.me.hands.swing = Some(0.0);
                    self.block_noise(Sound::Dig, block, pos);
                }
            }
            // For as long as the button is held, as big ones hold a lot.
            Tending::Stoke => {
                if self.stoke(pos, item) {
                    self.block_noise(Sound::Place, Block::Campfire, pos);
                }
            }
            _ if !pressed => {}
            // That takes all of the water.
            Tending::MakeDough => {
                if self.make_dough() {
                    self.world.set(pos, Block::Pot);
                }
            }
            Tending::FillPot => {
                if self.entities.me.inventory.take(item, 1) {
                    self.world.set(pos, Block::PotOfWater);
                    self.block_noise(Sound::Place, Block::Snow1, pos);
                }
            }
            Tending::Fuel(fuel) => {
                let left = self.fires.get(&pos).map_or(0.0, |left| left.max(0.0));
                if left + fuel <= MAX_FUEL && self.entities.me.inventory.take(item, 1) {
                    self.fires.insert(pos, left + fuel);
                    let block = Block::of_fire(left + fuel);
                    self.world.set(pos, block);
                    self.block_noise(Sound::Place, block, pos);
                }
            }
            Tending::Light | Tending::LightBlock => {
                let in_hand = how == Tending::Light;
                let is_lit =
                    if in_hand { self.entities.me.inventory.light_torch(slot) } else { self.set_lit(pos, true) };
                if is_lit {
                    self.block_noise(Sound::Place, Block::Torch, pos);
                }
            }
        }
    }

    /// Put what's in hand in a crate or on a rack, or else take some: more as long as the button is held.
    pub(crate) fn use_stored(&mut self, holder: Holder, block: Block, p: IVec3, pressed: bool) {
        if pressed {
            self.entities.me.hands.taking_from = None;
            if self.store(holder) {
                return self.block_noise(Sound::Place, block, p);
            }
            // What's taken may end up in hand, and shouldn't go back in.
            self.entities.me.hands.taking_from = Some(holder);
            self.entities.me.hands.until_next_use = TAKE_MORE;
        }
        let part = if pressed { 0 } else { self.count_in(holder) / ARMFUL };
        if self.entities.me.hands.taking_from == Some(holder) && self.take_stored(holder, HANDFUL.max(part)) {
            self.block_noise(Sound::Place, block, p);
        }
    }

    /// Where something is placed, if not just at what's looked at.
    pub(crate) fn place_at(&self, mut target: Target) -> Target {
        // In place of grass or reeds, on the ground it grows on.
        let deep = || self.world.buried(target.pos - IVec3::Y) == 8;
        let of_reeds = || self.world.at(target.pos) == Some(Block::ReedsTop) && !deep();
        if self.world.at(target.pos).is_some_and(Block::is_tall_grass) || of_reeds() {
            target.pos.y -= i32::from(self.under_grass_top(target.pos).is_some());
            target.front = target.pos;
        }
        // In place of sticks, or of the snow they lie on.
        if self.world.at(target.pos) == Some(Block::Sticks) {
            let on_snow = self.world.at(target.pos - IVec3::Y).is_some_and(Block::is_thin_snow);
            target.pos.y -= i32::from(on_snow);
            target.front = target.pos;
        }
        target
    }

    /// Place a block that's in hand, if there's room.
    pub(crate) fn place(&mut self, block: Block, target: Target) {
        let way = self.engine_way(self.place_at(target));
        let had = self.entities.me.inventory.count(block.placed_from());
        let Some((pos, placed)) = self.put(block, target) else { return };
        // Of ice, that's as much as there was room for.
        let count = had.saturating_sub(self.entities.me.inventory.count(block.placed_from()));
        self.entities.me.stats.add_of(Stat::Placed, block.counted_as().name(), count.into());
        if block.engine().is_some() {
            self.engines.insert(pos, Engine::new(way, 0.0));
        }
        if block.is_sapling() {
            self.world.plant(pos, block);
        }
        if block == Block::Beehive {
            self.put_beehive(pos);
        }
        self.block_noise(Sound::Place, placed, pos);
    }

    /// All of that which a client does too, before it's told. Returns what was placed, and where.
    fn put(&mut self, block: Block, target: Target) -> Option<(IVec3, Block)> {
        match Item::Block(block) {
            item if item.torch().is_some() => return self.put_torch(item, target),
            ICE => return self.put_ice(target),
            _ if block == Block::Snow1 => return self.put_layer(self.place_at(target)),
            _ => {}
        }
        let blocks = self.placed(block, target);
        let first = *blocks.first()?;
        if !self.entities.me.inventory.take(block.placed_from(), 1) {
            return None;
        }
        for (p, block) in blocks {
            self.world.set(p, block);
            self.chill(p);
        }
        Some(first)
    }

    /// Where ice would be put, and the block there would be: as much as there's room for, or as there is. In water, it
    /// floats up from there.
    fn placed_ice(&self, target: Target) -> Option<(IVec3, Block)> {
        let has = self.entities.me.inventory.count(ICE).min(8) as u8;
        let Target { pos, front } = self.place_at(target);
        let layers = |p: IVec3| self.world.at(p).filter(|b| b.is_low_ice()).and_then(Block::ice_layers);
        if let Some((p, lying)) = [pos, front].into_iter().find_map(|p| Some((p, layers(p)?))) {
            let block = Block::of_ice(lying + has.min(8 - lying));
            return (!self.is_occupied(p, block)).then_some((p, block));
        }
        let &(p, _) = self.placed(Block::IceLayer1, target).first()?;
        if self.world.at(p).is_some_and(Block::is_water) && self.is_occupied(self.world.floats_to(p).0, Block::IceBlock)
        {
            return None;
        }
        Some((p, Block::of_ice(has)))
    }

    fn put_ice(&mut self, target: Target) -> Option<(IVec3, Block)> {
        let (p, block) = self.placed_ice(target)?;
        let before = self.world.at(p).unwrap_or_default();
        let layers = block.ice_layers().unwrap_or(0);
        let added = layers - before.ice_layers().unwrap_or(0);
        if added == 0 || !self.entities.me.inventory.take(ICE, added.into()) {
            return None;
        }
        if before.is_water() {
            self.world.float_ice(p, layers);
        } else {
            self.world.set(p, block);
            if before.ice_layers().is_none() {
                self.chill(p);
            }
        }
        Some((p, block))
    }

    /// The blocks there would be if one is placed, if it can be.
    fn placed(&self, block: Block, target: Target) -> Vec<(IVec3, Block)> {
        if let Some(pair) = block.with_another().filter(|_| self.world.at(target.pos) == Some(block)) {
            return if self.sticks_out(target.pos) { vec![(target.pos, pair)] } else { Vec::new() };
        }
        if let Some((p, more)) = self.higher_stack(block, target) {
            return if self.is_occupied(p, more) { Vec::new() } else { vec![(p, more)] };
        }
        let target = self.place_at(target);
        if self.is_in_the_way(target.pos) {
            return Vec::new();
        }
        let replaces = self.world.at(target.pos).is_some_and(Block::is_junk);
        let pos = if replaces { target.pos } else { target.front };
        if block.lone().is_some() {
            return self.placed_lone(block, pos).into_iter().collect();
        }
        let top = block.is_cut() && !replaces && self.is_high(target);
        if block.is_slab()
            && let Some(p) = self.completed(if top { block.other_slab() } else { block }, target)
        {
            let whole = block.whole();
            return if self.is_occupied(p, whole) { Vec::new() } else { vec![(p, whole)] };
        }
        let in_water = self.world.at(pos).is_some_and(Block::is_water);
        let on_floor = || !in_water && self.world.at(pos - IVec3::Y).is_some_and(Block::is_level);
        match block {
            _ if block.is_ladder() => return self.placed_ladder(block, target, pos).into_iter().collect(),
            _ if !self.has_room(pos) => return Vec::new(),
            _ if block.is_sign() => return self.placed_sign(block, target, pos).into_iter().collect(),
            _ if block.is_antlers() => return self.placed_antlers(target, pos).into_iter().collect(),
            _ if block.is_tooth() => return self.placed_tooth(target, pos).into_iter().collect(),
            Block::Bed => return self.placed_bed(pos),
            Block::LargeBed => return self.placed_large_bed(pos),
            _ if block.in_spruce() == Block::Door => return self.placed_door(block, pos),
            _ if let Some(size) = block.engine() => {
                let rest = size.rest(self.engine_way(target)).map(|d| (pos + d, Block::EnginePart));
                let blocks: Vec<_> = std::iter::once((pos, block)).chain(rest).collect();
                return if blocks.iter().all(|&(p, block)| self.fits(p, block)) { blocks } else { Vec::new() };
            }
            _ if block.is_solid() && self.is_occupied(pos, if top { block.other_slab() } else { block }) => {
                return Vec::new();
            }
            _ if block.needs_floor() && !on_floor() => return Vec::new(),
            _ if block.has_to_root() && (in_water || !self.world.can_root(pos)) => return Vec::new(),
            _ => {}
        }
        // Logs point away from what they're placed against, and stand on what they replace.
        let block = match block {
            // They go up away from the player.
            _ if block.is_stairs() => block.put_as(Stairs { way: self.entities.me.player.way(), upside_down: top }),
            // It faces the player.
            _ if block.is_chair() || block.forge_door().is_some() => block.put_to(self.entities.me.player.way()),
            // Against the wall that's looked at, or else across from the player.
            _ if block.trapdoor().is_some() || block.shelf().is_some() => {
                let on = target.pos - target.front;
                let on = if replaces || on.y != 0 || on == IVec3::ZERO { self.entities.me.player.way() } else { on };
                block.put_to(on)
            }
            _ if block.rails().is_some() => block.rails_along(self.entities.me.player.way()),
            // Axles go on from the side of what they're placed against, or else away from the player.
            _ if block.turner().is_some() => block.turned(self.engine_way(target)),
            _ if top => block.other_slab(),
            _ if replaces => block,
            _ => block.turned(target.front - target.pos),
        };
        if self.world.lets_turn(pos, block) { vec![(pos, block)] } else { Vec::new() }
    }

    /// Whether a block could be built here, if nobody is in the way.
    pub(crate) fn has_room(&self, p: IVec3) -> bool {
        (0..HEIGHT).contains(&p.y) && self.world.at(p).is_some_and(|b| b.is_water() || b.has_room())
    }

    fn fits(&self, p: IVec3, block: Block) -> bool {
        self.has_room(p) && !self.is_occupied(p, block)
    }

    /// The stack that an ingot goes on, and what that becomes: the one that's looked at, or that's on what's looked at.
    fn higher_stack(&self, ingot: Block, Target { pos, front }: Target) -> Option<(IVec3, Block)> {
        let (metal, _) = ingot.ingots()?;
        // What's buried has to be dug out first.
        [pos, front].into_iter().filter(|&p| self.world.buried(p) < 8).find_map(|p| {
            let stack = self.world.at(p).filter(|b| b.ingots().is_some_and(|(of, _)| of == metal))?;
            Some((p, stack.with_another_ingot()?))
        })
    }

    /// Where a rock or stick would lie: on the ground, or on the snow there. Sticks that fell aren't lost to it.
    fn placed_lone(&self, block: Block, mut pos: IVec3) -> Option<(IVec3, Block)> {
        pos.y += i32::from(self.world.at(pos)?.is_thin_snow());
        let has_room = self.world.at(pos).is_some_and(|b| b.has_room() && !b.is_litter());
        let lies = self.world.at(pos - IVec3::Y).is_some_and(Block::holds_lone);
        ((0..HEIGHT).contains(&pos.y) && has_room && lies).then_some((pos, block))
    }

    /// Whether something worth having is here, so that nothing is built there, nor against it. Under a whole block of snow
    /// it's only snow to build on. Nor is anything built over webs, or it would be easy to get out of them, but they can be
    /// built against.
    pub(crate) fn is_in_the_way(&self, p: IVec3) -> bool {
        self.world.at(p).is_some_and(|b| b.is_worth_having() && !b.is_spun()) && self.world.buried(p) < 8
    }

    /// Which way an engine, an axle or a wheel faces that's put there: away from the side of what it's against, or else from
    /// the player.
    fn engine_way(&self, target: Target) -> IVec3 {
        let out = target.front - target.pos;
        let replaces = self.world.at(target.pos).is_some_and(Block::is_junk);
        if replaces || out.y != 0 || out == IVec3::ZERO { self.entities.me.player.way() } else { out }
    }

    /// Whether a slab put there goes in the upper half of its cell, and stairs are upside down: under something, or against the upper half of it.
    fn is_high(&self, target: Target) -> bool {
        let up = (target.front - target.pos).y;
        if up != 0 {
            return up < 0;
        }
        let (eye, dir) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
        let hits = self.world.aimed_at(target.pos).into_iter().filter_map(|part| part.hit(eye, dir));
        let nearest = hits.map(|hit| hit.0).reduce(f32::min);
        nearest.is_some_and(|at| eye.y + dir.y * at > target.pos.y as f32 + 0.5)
    }

    /// The slab of the same that this one makes a whole block of, if it's put there.
    fn completed(&self, slab: Block, Target { pos, front }: Target) -> Option<IVec3> {
        let at = self.world.at(pos)?;
        let open = if at.is_low_slab() { IVec3::Y } else { IVec3::NEG_Y };
        if at.is_slab() && at.whole() == slab.whole() && front == pos + open {
            return Some(pos);
        }
        (self.world.at(front) == Some(slab.other_slab())).then_some(front)
    }

    /// A door here, up from this cell or else from the one below, if there's room.
    fn placed_door(&self, door: Block, pos: IVec3) -> Vec<(IVec3, Block)> {
        let bottom = [pos, pos - IVec3::Y].into_iter().find(|&p| self.fits(p, door) && self.fits(p + IVec3::Y, door));
        bottom.map_or_else(Vec::new, |p| vec![(p, door), (p + IVec3::Y, door.in_its_wood(|_| Block::DoorTop))])
    }

    /// What the button would place now, if there's room, and what it would be placed at.
    fn to_place(&self, target: Option<Target>, pressed: bool) -> Option<(Block, Target)> {
        match self.click(target, pressed)? {
            Click::Place(block, target) => Some((block, target)),
            _ => None,
        }
    }

    /// What the player is about to place: the blocks that would hold, or have to be held.
    pub fn placing(&self) -> Vec<(IVec3, Block)> {
        let Some((block, target)) = self.to_place(self.target(), true) else { return Vec::new() };
        if block.torch().is_some() || block == Block::Snow1 {
            return Vec::new();
        }
        let in_water = |p: IVec3| self.world.at(p).is_some_and(Block::is_water);
        let mut blocks = match Item::Block(block) {
            // It floats.
            ICE => self.placed_ice(target).filter(|b| !in_water(b.0)).into_iter().collect(),
            _ => self.placed(block, target),
        };
        blocks.retain(|b| b.1.holds());
        blocks
    }

    /// Whether someone is where a block would be.
    pub(crate) fn is_occupied(&self, pos: IVec3, block: Block) -> bool {
        // Fences are higher than their block.
        let cells = [Some(pos), block.is_fence().then_some(pos + IVec3::Y)];
        // Someone may lean out over what's lower than its cell.
        let height = block.standing_height();
        let top = pos.y as f32 + if height > 0.0 { height } else { 1.0 };
        cells.into_iter().flatten().any(|p| {
            let sled = self.entities.sleds.iter().any(|s| s.overlaps(p));
            let boat = self.entities.boats.iter().any(|b| b.overlaps(p));
            self.entities.me.someone_overlaps_under(p, top) || self.entities.animal_overlaps(p) || sled || boat
        })
    }

    fn carries_snow(&self, p: IVec3) -> bool {
        self.world.buried(p) == 8
            || self.world.at(p).is_some_and(|b| (b.is_solid() && !b.stands_in_snow()) || self.world.is_iced_with(p, b))
    }

    /// Add a layer of snow to what's there.
    fn put_layer(&mut self, target: Target) -> Option<(IVec3, Block)> {
        let around = [target.pos, target.front].into_iter().find(|&p| {
            let room = self.world.at(p).is_some_and(Block::stands_in_snow) && self.world.buried(p) < 8;
            let ground = p - IVec3::Y;
            let on_step = self.world.at(p).is_some_and(Block::has_step);
            room && !self.world.is_soaked(p)
                && (on_step || self.world.is_firm(ground) || self.world.buried(ground) == 8)
        });
        if let Some(p) = around {
            if !self.entities.me.inventory.take(Item::Block(Block::Snow1), 1) {
                return None;
            }
            self.around.world.bury(p, self.around.world.buried(p) + 1);
            self.world.log_change(p, false);
            return Some((p, Block::Snow1));
        }
        let on_snow = self.world.at(target.pos).is_some_and(Block::is_thin_snow);
        let pos = if on_snow { target.pos } else { target.front };
        let there = self.world.at(pos)?;
        let gives_way = there == Block::Air || there == Block::Sticks || there.is_tall_grass();
        let block = match there.snow().filter(|_| there.is_thin_snow()) {
            Some((layers, _)) => Block::of_snow(layers + 1),
            None if gives_way && self.carries_snow(pos - IVec3::Y) => Block::Snow1,
            None => return None,
        };
        let in_the_way = self.entities.me.someone_overlaps_under(pos, pos.y as f32 + block.standing_height());
        if !(0..HEIGHT).contains(&pos.y) || in_the_way || !self.entities.me.inventory.take(Item::Block(Block::Snow1), 1)
        {
            return None;
        }
        self.world.set(pos, block);
        self.chill(pos);
        Some((pos, block))
    }

    /// Open or close a door or gate, and those right above and below it, or only a trapdoor or the door of a forge.
    fn toggle(&mut self, pos: IVec3, block: Block, to: Block) {
        let mut doors = vec![pos];
        for step in [IVec3::Y, IVec3::NEG_Y].into_iter().filter(|_| block.is_door() || block.in_fence()) {
            doors.extend((1..8).map(|i| pos + step * i).take_while(|&p| {
                let is_same = |b: Block| {
                    b.in_spruce() == block.in_spruce()
                        || (b.is_door() && block.is_door() && b.is_solid() == block.is_solid())
                };
                self.world.at(p).is_some_and(is_same)
            }));
        }
        if to.is_solid() && doors.iter().any(|&p| self.is_occupied(p, to)) {
            return;
        }
        let is_clay = block.forge_door().is_some();
        self.make_noise(if is_clay { Sound::Place(Material::Stone) } else { Sound::Door }, pos.as_vec3() + 0.5);
        for p in doors {
            if let Some(to) = self.world.at(p).and_then(Block::toggled) {
                self.world.set(p, to);
            }
        }
        if !to.is_solid() {
            self.world.sink(pos.x, pos.z);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::milk::Vessel;
    use crate::{Cure, Meat, Metal, Piece};
    use taiga_matter::ingots::MOST_INGOTS;

    #[test]
    fn nobody_can_be_told_to_look_nowhere() {
        let mut sim = crate::made::sim(1, 1);
        let pos = sim.entities.me.player.pos.floor().as_ivec3() - IVec3::Y;
        let target = Target { pos, front: pos + IVec3::Y };
        let from = Motion::of(&sim.entities.me.player);
        assert!(!sim.use_as_told(Use { target, pressed: true, yaw: f32::NAN, pitch: 0.0 }, from));
        assert!(sim.entities.me.player.yaw.is_finite());
    }

    #[test]
    fn water_around_a_block_is_seen_past_it_and_not_from_within() {
        let mut sim = crate::made::sim(1, 1);
        let eye = sim.entities.me.player.eye(1.0).floor().as_ivec3();
        (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (0.0, 0.0);
        let ahead = sim.entities.me.player.look_direction().round().as_ivec3();
        for y in -1..=1 {
            (0..4).for_each(|far| sim.world.set(eye + ahead * far + IVec3::Y * y, Block::Air));
        }
        sim.world.set(eye + ahead * 3, Block::Stone);
        // It's under or over where they look.
        let slab = if sim.entities.me.player.eye(1.0).y.fract() > 0.5 { Block::Slab } else { Block::TopSlab };
        sim.world.set_soaked(eye + ahead * 2, slab, Some(14));
        assert!(sim.looks_at_water());
        assert_eq!(sim.looked_at(9.0), Some(eye + ahead * 2));
        sim.world.set_soaked(eye, Block::OpenDoor, Some(14));
        assert_eq!(sim.looked_at(9.0), Some(eye + ahead * 3), "it's in the water itself");
    }

    #[test]
    fn ice_around_a_block_stops_a_look_and_keeps_its_snow_without_the_block() {
        let mut sim = crate::made::sim(1, 1);
        let p = sim.entities.me.player.eye(1.0).floor().as_ivec3() - IVec3::Y * 2;
        (0..=2).for_each(|up| sim.world.set(p + IVec3::Y * up, Block::Air));
        sim.world.set(p - IVec3::Y, Block::Stone);
        sim.world.set_soaked(p, Block::Fence, Some(14));
        // Past the post.
        sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.1, 0.3, 0.1));
        sim.world.freeze(p, Block::Ice);
        assert_eq!(sim.look(9.0, false).map(|t| t.pos), Some(p));
        sim.world.pile(p, 3);
        sim.turn().gather(p, Block::Fence);
        assert_eq!((sim.world.at(p), sim.world.snow_on(p)), (Some(Block::Ice), 3));
    }

    /// A slab that's looked at from above, under as much water as that.
    fn over_slab(fill: u8) -> bool {
        let mut sim = crate::made::sim(1, 1);
        let p = sim.entities.me.player.eye(1.0).floor().as_ivec3() - IVec3::Y * 2;
        (0..=2).for_each(|up| sim.world.set(p + IVec3::Y * up, Block::Air));
        sim.world.set_soaked(p, Block::Slab, Some(fill));
        sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.5, 0.5));
        assert_eq!(sim.target().map(|t| t.pos), Some(p));
        sim.looks_at_water()
    }

    #[test]
    fn a_block_comes_before_the_water_at_its_foot_but_not_before_what_covers_it() {
        assert!(over_slab(14));
        assert!(!over_slab(1));
    }

    #[test]
    fn bites_go_on_until_no_more_fits_and_none_is_wasted() {
        let (mut hands, mut inventory, mut vitals) =
            (Hands::default(), Inventory::default(), Vitals { food: 85.0, ..Vitals::default() });
        inventory.add(Item::Cone, 100);
        for (left, food) in [(80, 95.0), (70, 100.0)] {
            hands.eating = Some((Item::Cone, EAT_TIME));
            hands.eat(Some(Item::Cone), &mut inventory, &mut 100.0, &mut vitals, &mut Stats::default());
            assert_eq!(inventory.count(Item::Cone), left);
            assert!((vitals.food - food).abs() < 1e-3);
            assert_eq!(hands.eating.is_some(), left == 80, "it goes on only while there's room");
        }
    }

    #[test]
    fn a_fire_makes_pots_cheese_and_roasts() {
        const ROAST_MEAT: Item = Item::Meat(Meat::Game(Piece::Small), Cure::Roast);
        let [pot, bucket] = Vessel::ALL.map(Vessel::empty);
        let [potful, bucketful] = Vessel::ALL.map(Item::Milk);
        for (from, makes) in [
            (Item::UnfiredPot, &[(pot, 1)][..]),
            (potful, &[(Item::Cheese, 1), (pot, 1)]),
            (bucketful, &[(Item::Cheese, 2), (bucket, 1)]),
            (Item::Turnip, &[(Item::RoastTurnip, 1)]),
            (Item::Meat(Meat::Game(Piece::Small), Cure::Raw), &[(ROAST_MEAT, 1)]),
            (Item::Meat(Meat::Game(Piece::Small), Cure::Salted), &[(ROAST_MEAT, 1)]),
        ] {
            let Some(Tending::Roast(roast)) = Block::LitCampfire.tended_with(from) else { panic!("{from:?}") };
            let mut inventory = Inventory::default();
            inventory.add(from, 1);
            inventory.roast(from, roast);
            assert_eq!(inventory.count(from), 0, "{from:?}");
            assert!(makes.iter().all(|&(item, count)| inventory.count(item) == count), "{from:?}");
        }
        assert!(Item::RoastTurnip.kcal() > Item::Turnip.kcal());
        let dried = Item::Meat(Meat::Game(Piece::Small), Cure::Dried);
        assert_eq!(Block::LitCampfire.tended_with(dried), None, "drying is final");
    }

    #[test]
    fn a_pot_in_hand_is_filled_at_water_and_not_put_down_by_the_same_click() {
        let mut sim = crate::made::sim(1, 1);
        let p = sim.entities.me.player.eye(1.0).floor().as_ivec3() - IVec3::Y * 2;
        (1..=2).for_each(|up| sim.world.set(p + IVec3::Y * up, Block::Air));
        sim.world.set(p, Block::Water);
        sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.5, 0.5));
        let [pot, full] = [Block::Pot, Block::PotOfWater].map(Item::Block);
        // Also if there's something of use in the water.
        for under in [Block::Stone, Block::Crate] {
            sim.world.set(p - IVec3::Y, under);
            sim.entities.me.inventory = Inventory::default();
            sim.entities.me.inventory.add(pot, 1);
            for pressed in [true, false] {
                sim.use_held(sim.target(), pressed);
                assert_eq!(
                    [pot, full].map(|item| sim.entities.me.inventory.count(item)),
                    [0, 1],
                    "{under:?} {pressed}"
                );
            }
        }
    }

    #[test]
    fn snow_fills_a_pot_over_a_fire_and_digging_that_pours_it_out() {
        let mut sim = looking_at(Block::Pot);
        let [snow, pot] = [Block::Snow1, Block::Pot].map(Item::Block);
        sim.entities.me.inventory = Inventory::default();
        sim.entities.me.inventory.add(snow, 2);
        let at = sim.target().unwrap().pos;
        let fills = |sim: &Sim| matches!(sim.click(sim.target(), true), Some(Click::Tend(.., Tending::FillPot)));
        assert!(!fills(&sim), "it doesn't melt");
        light_under(&mut sim, at);
        assert!(fills(&sim));
        for _ in 0..2 {
            sim.use_held(sim.target(), true);
            assert_eq!((sim.world.at(at), sim.entities.me.inventory.count(snow)), (Some(Block::PotOfWater), 1));
        }
        assert_eq!(drops(Block::PotOfWater, at, 0), [(pot, 1)]);
    }

    fn light_under(sim: &mut Sim, pot: IVec3) {
        sim.world.set(pot - IVec3::Y, Block::LitCampfire);
        sim.fires.insert(pot - IVec3::Y, 900.0);
    }

    #[test]
    fn flour_in_a_pot_of_water_makes_dough_and_takes_the_water() {
        let mut sim = looking_at(Block::PotOfWater);
        let at = sim.target().unwrap().pos;
        sim.entities.me.inventory = Inventory::default();
        let has = |sim: &Sim| {
            (sim.world.at(at).unwrap(), [Item::Flour, Item::Dough].map(|item| sim.entities.me.inventory.count(item)))
        };
        sim.entities.me.inventory.add(Item::Flour, FLOUR_PER_DOUGH - 1);
        sim.use_held(sim.target(), true);
        assert_eq!(has(&sim), (Block::PotOfWater, [FLOUR_PER_DOUGH - 1, 0]), "that's too little");
        sim.entities.me.inventory.add(Item::Flour, FLOUR_PER_DOUGH + 1);
        for _ in 0..2 {
            sim.use_held(sim.target(), true);
            assert_eq!(has(&sim), (Block::Pot, [FLOUR_PER_DOUGH, 1]));
        }
    }

    #[test]
    fn flour_does_not_go_in_water_with_food_in_it() {
        let mut sim = looking_at(Block::PotOfWater);
        let at = sim.target().unwrap().pos;
        sim.entities.me.inventory = Inventory::default();
        sim.entities.me.inventory.add(Item::Mushroom, 1);
        assert!(sim.store(Holder::Block(at)));
        sim.entities.me.inventory.add(Item::Flour, FLOUR_PER_DOUGH);
        sim.entities.me.inventory.take_in_hand(Item::Flour);
        let makes_dough = |sim: &Sim| matches!(sim.click_on_block(at, true), Some(Click::Tend(.., Tending::MakeDough)));
        assert!(!makes_dough(&sim));
        // Nor if snow is all around it.
        sim.world.bury(at, 8);
        assert!(sim.world.buried(at) == 8 && !makes_dough(&sim));
        sim.world.bury(at, 0);
        // The press that takes the food out doesn't go on to make dough.
        sim.use_held(sim.target(), true);
        (0..3).for_each(|_| sim.use_held(sim.target(), false));
        assert_eq!([Item::Mushroom, Item::Dough].map(|item| sim.entities.me.inventory.count(item)), [1, 0]);
        assert!(sim.world.at(at) == Some(Block::PotOfWater) && makes_dough(&sim));
    }

    #[test]
    fn stone_bricks_only_crack_with_another_press() {
        let mut sim = looking_at(Block::LitCampfire);
        let [stone, bricks, cracked] = [Block::Stone, Block::StoneBricks, Block::CrackedStoneBricks].map(Item::Block);
        sim.entities.me.inventory = Inventory::default();
        sim.entities.me.inventory.add(stone, 1);
        for (pressed, made) in [(true, bricks), (false, bricks), (true, cracked), (false, cracked)] {
            sim.use_held(sim.target(), pressed);
            assert_eq!(sim.entities.me.inventory.held(), Some(made), "pressed: {pressed}");
        }
    }

    #[test]
    fn eating_is_heard_once_for_each_bite_and_the_pot_of_milk_stays() {
        let (berries, milk) = (Item::Berries(crate::Berry::Blueberry), Item::Milk(Vessel::Pot));
        for (item, feeds, left) in [(berries, 0.0, None), (milk, 4.0, Some(Vessel::Pot.empty()))] {
            let mut hands = Hands { eating: Some((item, 0.0)), ..Hands::default() };
            let (mut inventory, mut vitals) = (Inventory::default(), Vitals { food: 50.0, ..Vitals::default() });
            inventory.add(item, 1);
            let ticks = (1.5 / TICK) as u32;
            let heard: Vec<_> = (0..ticks)
                .filter_map(|_| {
                    hands.eat(inventory.held(), &mut inventory, &mut 100.0, &mut vitals, &mut Stats::default())
                })
                .collect();
            assert_eq!((heard, inventory.held()), (vec![Sound::Eat], left));
            assert!(inventory.count(item) == 0 && vitals.food > 50.0 + feeds);
        }
    }

    #[test]
    fn a_potion_heals_once_it_is_drunk_and_only_who_is_hurt() {
        let potion = Item::WeakPotion;
        let mut sim = crate::made::sim(1, 1);
        sim.entities.me.inventory = Inventory::default();
        sim.entities.me.inventory.add(potion, 3);
        let hold = |sim: &mut Sim, health: f32, seconds: f32| {
            sim.entities.me.player.health = health;
            sim.entities.me.hands.hold_still();
            sim.use_held(None, true);
            let input = Input { use_held: true, ..Input::default() };
            (0..(seconds / TICK) as u32).for_each(|_| sim.eat(&input));
            (sim.entities.me.player.health, sim.entities.me.inventory.count(potion))
        };
        assert_eq!(hold(&mut sim, 100.0, 1.5), (100.0, 3), "it's not wasted");
        assert_eq!(hold(&mut sim, 40.0, 0.8), (40.0, 3), "it isn't instant");
        assert_eq!(hold(&mut sim, 90.0, 1.5), (100.0, 2));
        assert_eq!(hold(&mut sim, 0.0, 1.5), (0.0, 2), "it doesn't bring back the dead");
        assert_eq!(hold(&mut sim, 20.0, 2.5), (80.0, 0));
        assert!(crate::RECIPES.iter().all(|recipe| recipe.makes.0 != potion));
    }

    #[test]
    fn whichever_hand_has_what_is_of_use_now_is_eaten_from() {
        let (potion, turnip) = (Item::WeakPotion, Item::Turnip);
        let mut sim = crate::made::sim(1, 1);
        for (held, other) in [(potion, turnip), (turnip, potion)] {
            sim.entities.me.inventory = Inventory::default();
            sim.entities.me.inventory.add(other, 1);
            sim.entities.me.inventory.swap_hands();
            sim.entities.me.inventory.add(held, 1);
            for (health, food, eaten) in [(20.0, 100.0, potion), (100.0, 20.0, turnip), (20.0, 20.0, held)] {
                (sim.entities.me.player.health, sim.entities.me.vitals.food) = (health, food);
                assert_eq!(sim.click(None, true), Some(Click::Eat(eaten)), "{held:?} {health} {food}");
            }
        }
    }

    #[test]
    fn nothing_is_built_where_something_worth_having_is() {
        use crate::item::TORCH;

        let mut sim = crate::made::sim(1, 2);
        sim.animals.spawning = false;
        let feet = sim.entities.me.player.pos.floor().as_ivec3();
        for (x, y, z) in (-4..=4).flat_map(|x| (-1..4).flat_map(move |y| (-4..=4).map(move |z| (x, y, z)))) {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
        }
        let (bush, next) = (feet - IVec3::Z * 2, feet - IVec3::new(1, 0, 2));
        let on = |pos: IVec3, way: IVec3| Target { pos, front: pos + way };
        // At it, at the ground under it, and from beside it.
        let aims = [on(bush, IVec3::Y), on(bush, IVec3::Z), on(bush - IVec3::Y, IVec3::Y), on(next, IVec3::X)];
        sim.world.set(bush, Block::BlueberryBush);
        sim.world.set(next, Block::Stone);
        for item in
            [Block::Planks, Block::Door, Block::Bed, Block::Campfire].map(Item::Block).into_iter().chain([TORCH])
        {
            sim.entities.me.inventory.add(item, 1);
            let Item::Block(block) = item else { unreachable!() };
            for aim in aims {
                assert_eq!(sim.put(block, aim), None, "{item:?} at {aim:?}");
                assert_eq!(
                    (sim.world.at(bush), sim.entities.me.inventory.count(item)),
                    (Some(Block::BlueberryBush), 1)
                );
            }
        }
        // What's deep in snow can be built on.
        sim.world.bury(bush, 8);
        assert_eq!(sim.put(Block::Planks, aims[0]), Some((bush + IVec3::Y, Block::Planks)));
        assert_eq!(sim.world.at(bush), Some(Block::BlueberryBush));
        // And shrubs are built over.
        sim.world.set(bush, Block::Shrub);
        sim.entities.me.inventory.add(Item::Block(Block::Planks), 1);
        assert_eq!(sim.put(Block::Planks, aims[0]), Some((bush, Block::Planks)));
    }

    #[test]
    fn coal_and_anything_made_of_wood_burn() {
        let burns = |item| match Block::Campfire.tended_with(item) {
            Some(Tending::Fuel(seconds)) => seconds,
            _ => 0.0,
        };
        let [plank, stick] = [Item::Block(Block::Planks), Item::Stick].map(burns);
        assert!(plank > 0.0 && stick > 0.0);
        let blocks = [
            (Block::Door, 3.0 * plank),
            (Block::Trapdoor, 2.0 * plank),
            (Block::Bed, 3.0 * plank),
            (Block::Stairs, 0.75 * plank),
            (Block::Slab, 0.5 * plank),
            (Block::Fence, 0.5 * plank + stick),
            (Block::Gate, 2.0 * plank + 2.0 * stick),
            (Block::Crate, 4.0 * plank + 2.0 * stick),
            (Block::Rack, 2.0 * plank),
            (Block::Window, 2.0 * plank),
            (Block::Rails, 0.5 * plank + stick),
            (Block::Ladder, plank),
        ];
        let things = blocks.map(|(block, fuel)| (Item::Block(block), fuel)).into_iter();
        for (item, fuel) in things.chain([(Item::Sled, 4.0 * plank + 6.0 * stick), (Item::Coal, 12.0 * plank)]) {
            assert!((burns(item) - fuel).abs() < 0.1, "{item:?} burns for {}, not {fuel}", burns(item));
        }
        use Block::*;
        let stony = [PackedSnow, Campfire, Mill, Bellows, ClayStairs, StoneWall];
        let metal = [CopperRails, SteelRails, WaterWheel, Windmill, SmallEngine];
        let others = [Item::Hatchet, Item::Spear, crate::LIT_TORCH, Item::Cart];
        for item in others.into_iter().chain(stony.into_iter().chain(metal).map(Item::Block)) {
            assert_eq!(item.fuel(), None, "{item:?}");
        }
    }

    /// Stairs, slabs and walls are made of bricks, hold like them, and come back as they were when they're dug.
    #[test]
    fn bricks_come_in_shapes() {
        use Block::*;
        for (whole, shapes) in
            [(ClayBricks, [ClayStairs, ClaySlab, ClayWall]), (StoneBricks, [StoneStairs, StoneSlab, StoneWall])]
        {
            for shape in shapes {
                let item = Item::Block(shape);
                let recipe = crate::RECIPES.iter().find(|r| r.makes.0 == item).expect("it can be made");
                assert!(recipe.needs.iter().all(|need| need.0 == crate::Need::One(Item::Block(whole))), "{shape:?}");
                assert!(shape.is_bricks() && shape.whole() == whole && dig_time(shape) == dig_time(whole));
            }
            for block in Block::ALL.iter().copied().filter(|b| b.whole() == whole && *b != whole) {
                let given = drops(block, IVec3::ZERO, 0);
                assert!(given.len() == 1 && shapes.map(|s| (Item::Block(s), 1)).contains(&given[0]), "{block:?}");
                assert_eq!(block.is_stairs(), given[0].0 == Item::Block(shapes[0]), "{block:?}");
            }
        }
        assert_eq!(drops(UpsideDownStairsEast, IVec3::ZERO, 0), [(Item::Block(Stairs), 1)]);
    }

    #[test]
    fn a_full_chest_or_crate_breaks_and_drops_what_is_in_it() {
        for block in [Block::Chest, Block::Crate, Block::StoneChest, Block::StoneCrate] {
            let mut sim = crate::made::sim(1, 1);
            let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::new(0, 0, -2);
            sim.world.set(p, block);
            if block.is_chest() {
                let mut chest = crate::Chest::default();
                chest.items.add(Item::Rock, 3);
                sim.chests.insert(p, chest);
            } else {
                let mut stored = crate::food::Stored::new(Item::Rock);
                stored.pile.add(Batch { rot: 0.0, count: 3 });
                sim.crates.insert(p, stored);
            }
            // It doesn't go on that.
            sim.entities.sleds.push(crate::Sled::at(p.as_vec3() + Vec3::new(2.0, 0.0, 0.5), 0.0));
            sim.finish_digging(p);
            let count = |item| sim.entities.drops.iter().filter(|d| d.item == item).map(|d| d.batch.count).sum::<u32>();
            assert_eq!((count(Item::Block(block)), count(Item::Rock)), (1, 3), "{block:?}");
            assert_eq!((sim.world.at(p), sim.entities.sleds[0].crates[0].is_none()), (Some(Block::Air), true));
            assert!(sim.chests.is_empty() && sim.crates.is_empty());
        }
    }

    #[test]
    fn molten_metal_stays_in_its_cast_and_any_part_of_an_engine_is_picked() {
        let mut sim = crate::made::sim(1, 1);
        sim.collapses = false;
        let pick = Item::Tool(crate::Tool::Pick, crate::Metal::Steel);
        sim.entities.me.inventory.add(pick, 1);
        sim.entities.me.inventory.add(Item::Block(Block::MediumEngine), 1);
        sim.tick(&Input::default());
        let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::new(0, 1, -2);
        sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.3, 0.5));
        sim.world.set(p, Block::Cast);
        for (temperature, stays) in [(5000.0, true), (0.0, false)] {
            let mut stored = crate::food::Stored::new(Item::Ingot(crate::Metal::Copper));
            stored.pile.add(Batch { rot: 0.0, count: 2 });
            stored.temperature = temperature;
            sim.crates.insert(p, stored);
            for _ in 0..120 {
                // Nothing here keeps it hot.
                sim.crates.values_mut().for_each(|stored| stored.temperature = temperature);
                sim.tick(&Input { dig: true, ..Default::default() });
            }
            assert_eq!(sim.world.at(p) == Some(Block::Cast), stays, "{temperature}");
        }

        let engine = crate::engines::Engine::new(IVec3::X, 0.0);
        let rest = crate::block::EngineSize::Medium.rest(engine.way).next().unwrap();
        sim.put_engine(p - rest, crate::block::EngineSize::Medium, engine);
        assert_eq!((sim.world.at(p), sim.entities.me.inventory.held()), (Some(Block::EnginePart), Some(pick)));
        sim.pick_block();
        assert_eq!(sim.entities.me.inventory.held(), Some(Item::Block(Block::MediumEngine)));
    }

    /// What the button does with the block that someone looks at, with these in hand.
    fn click_at(block: Block, held: Item, off_hand: Option<Item>, pressed: bool) -> Option<Click> {
        let mut sim = looking_at(block);
        if let Some(item) = off_hand {
            sim.entities.me.inventory.add(item, 1);
            sim.entities.me.inventory.swap_hands();
        }
        sim.entities.me.inventory.add(held, 1);
        assert_eq!((sim.entities.me.inventory.held(), sim.entities.me.inventory.off_hand()), (Some(held), off_hand));
        sim.click(sim.target(), pressed)
    }

    fn looking_at(block: Block) -> Sim {
        let mut sim = crate::made::sim(1, 1);
        sim.animals.spawning = false;
        let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::new(0, 1, -2);
        sim.world.set(p, block);
        // Low enough for what doesn't fill its cell, like a campfire.
        sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.25, 0.5));
        assert_eq!(sim.target().map(|t| t.pos), Some(p));
        sim
    }

    #[test]
    fn what_is_looked_at_is_used_before_what_is_in_hand() {
        let (planks, pot, stick) = (Item::Block(Block::Planks), Item::Block(Block::Pot), Item::Stick);
        let places = |click, block| matches!(click, Some(Click::Place(b, _)) if b == block);
        let clay = Item::Block(Block::Clay);
        assert!(places(click_at(Block::Stone, planks, Some(clay), true), Block::Planks), "the main hand comes first");
        assert!(places(click_at(Block::Stone, planks, None, false), Block::Planks), "more of them");
        assert_eq!(click_at(Block::Stone, pot, None, false), Some(Click::Wait), "one for each click");
        assert!(matches!(click_at(Block::Chest, planks, None, true), Some(Click::OpenChest(..))));
        let burns = click_at(Block::Campfire, planks, None, true);
        assert!(matches!(burns, Some(Click::Tend(.., Tending::Fuel(_)))), "{burns:?}");
        assert!(matches!(click_at(Block::Bellows, planks, None, true), Some(Click::Pump(_))));
        // A tool is of no use by itself, but what's eaten is, even by who isn't hungry.
        assert!(places(click_at(Block::Stone, Item::Hatchet, Some(stick), true), Block::LoneStick));
        assert_eq!(click_at(Block::Stone, Item::Turnip, Some(stick), true), Some(Click::Eat(Item::Turnip)));
    }

    #[test]
    fn ingots_are_stacked_on_the_floor_and_only_on_those_of_the_same_metal() {
        let (copper, iron) = (Item::Ingot(Metal::Copper), Item::Ingot(Metal::Iron));
        let mut sim = looking_at(Block::Stone);
        let on = sim.target().unwrap().pos;
        let top = Target { pos: on, front: on + IVec3::Y };
        sim.entities.me.inventory.add(copper, u32::from(MOST_INGOTS) + 2);
        sim.entities.me.inventory.add(iron, 1);
        let one = copper.places().unwrap();
        sim.place(one, top);
        assert_eq!(sim.world.at(top.front), Some(one));
        let stack = Target { pos: top.front, front: top.front + IVec3::Y };
        sim.place(iron.places().unwrap(), stack);
        assert_eq!((sim.world.at(top.front), sim.entities.me.inventory.count(iron)), (Some(one), 1));
        (0..=MOST_INGOTS).for_each(|_| sim.place(one, stack));
        assert_eq!(sim.world.at(top.front), Block::of_ingots(Metal::Copper, MOST_INGOTS));
        assert_eq!(
            (sim.world.at(stack.front), sim.entities.me.inventory.count(copper)),
            (Block::of_ingots(Metal::Copper, 2), 0),
            "on top of a full one"
        );
    }

    #[test]
    fn the_click_after_peeling_a_birch_places_again() {
        let mut sim = looking_at(Block::Stone);
        sim.entities.me.inventory.add(Item::Block(Block::Planks), 1);
        sim.entities.me.inventory.swap_hands();
        sim.entities.me.hands.peeled = true;
        assert_eq!(sim.to_place(sim.target(), false), None, "it's still held");
        assert!(sim.to_place(sim.target(), true).is_some());
    }
}
