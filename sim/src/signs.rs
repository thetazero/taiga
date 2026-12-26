//! Signs: they stand on the ground, turned any way, or hang flat on a wall, and anyone can write on them. What they say is
//! in `Sim::signs`.

use crate::block::WAYS;
use crate::character::fits_name;
use crate::hands::REACH;
use crate::schematic::spin;
use crate::{Block, Player, Sim, Target};
use glam::{IVec3, Vec3};
use std::f32::consts::TAU;

/// How many rows fit on one, and how many letters in each.
pub const ROWS: usize = 4;
pub const LETTERS: usize = 15;

/// How many ways one on the ground can face.
const TURNS: u8 = 16;
/// How far away someone may be from the sign they write on, in blocks: they may drift off a bit since they began.
const WRITES: f32 = REACH + 2.0;

/// How a sign is put.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sign {
    /// Where the wall is that it's on, unless it stands on the ground.
    pub on: Option<IVec3>,
    /// How far it's turned to the right, seen from above, in sixteenths, from facing south.
    turn: u8,
}

impl Sign {
    /// How far it's turned to the right, seen from above, from facing south, in radians.
    pub fn angle(self) -> f32 {
        f32::from(self.turn) / f32::from(TURNS) * TAU
    }
}

/// What a sign on the ground is turned by, to face this way as well as it can.
fn turned_to(way: Vec3) -> u8 {
    let turn = (-way.x).atan2(way.z) / TAU * f32::from(TURNS);
    (turn.round() as i32).rem_euclid(TURNS.into()) as u8
}

impl Block {
    pub fn sign(self) -> Option<Sign> {
        let block = self.in_spruce();
        if let Some(turn) = block.nth(Block::Sign, Block::SignSse) {
            return Some(Sign { on: None, turn });
        }
        // They face away from the wall.
        let i = block.nth(Block::SignOnNorth, Block::SignOnWest)?;
        Some(Sign { on: Some(WAYS[usize::from(i)]), turn: i * TURNS / 4 })
    }

    pub fn is_sign(self) -> bool {
        self.sign().is_some()
    }

    /// The same sign, standing on the ground.
    fn sign_turned(self, turn: u8) -> Self {
        self.in_its_wood(|_| Block::Sign.plus(turn % TURNS))
    }

    /// The same sign, on a wall that's that way from it.
    fn sign_on(self, on: IVec3) -> Self {
        let i = WAYS.iter().position(|&way| way == on).expect("it's one of the four ways");
        self.in_its_wood(|_| Block::SignOnNorth.plus(i as u8))
    }

    /// The same sign after some quarter turns to the right, seen from above.
    pub(crate) fn sign_spun(self, turns: u8) -> Self {
        match self.sign() {
            Some(Sign { on: Some(on), .. }) => self.sign_on(spin(on, turns)),
            Some(Sign { turn, .. }) => self.sign_turned(turn + turns % 4 * (TURNS / 4)),
            None => self,
        }
    }
}

/// Break a text into rows of at most so many letters: at line breaks, and between words, unless one is longer than that.
pub fn rows(text: &str, letters: usize) -> Vec<String> {
    let mut rows = Vec::new();
    for line in text.split('\n') {
        let line: Vec<char> = line.chars().collect();
        let mut rest = &line[..];
        while rest.len() > letters {
            let space = rest[..=letters].iter().rposition(|&c| c == ' ').filter(|&i| i > 0);
            let (row, after) = rest.split_at(space.unwrap_or(letters));
            rows.push(row.iter().collect());
            rest = if space.is_some() { &after[1..] } else { after };
        }
        rows.push(rest.iter().collect());
    }
    rows
}

/// Add to what's on a sign what can be on one, and fits.
pub fn type_on(text: &mut String, typed: &str) {
    for c in typed.chars().filter(|&c| c == '\n' || fits_name(c)) {
        text.push(c);
        if rows(text, LETTERS).len() > ROWS {
            text.pop();
        }
    }
}

/// What a sign says, as it may be in a world, whatever a client says.
fn checked(text: &str) -> String {
    let mut checked = String::new();
    // No more than that can fit, with line breaks.
    let most = ROWS * (LETTERS + 1);
    text.chars().take(most).for_each(|c| type_on(&mut checked, c.encode_utf8(&mut [0; 4])));
    checked.truncate(checked.trim_end().len());
    checked
}

impl Player {
    /// What a sign is turned by that faces them.
    fn sign_turn(&self) -> u8 {
        turned_to(-self.look_direction())
    }
}

impl Sim {
    /// The sign there would be if one is placed: flat on the wall that's looked at, or else on the ground, facing the player.
    pub(crate) fn placed_sign(&self, held: Block, target: Target, pos: IVec3) -> Option<(IVec3, Block)> {
        let on = target.pos - pos;
        if WAYS.contains(&on) && self.world.at(target.pos).is_some_and(Block::holds_ladder) {
            return Some((pos, held.sign_on(on)));
        }
        let stands = self.world.at(pos - IVec3::Y).is_some_and(Block::is_level);
        stands.then(|| (pos, held.sign_turned(self.player.sign_turn())))
    }

    /// The sign that's looked at, if the button that uses things would write on it.
    pub fn sign_to_write(&self) -> Option<IVec3> {
        let is_free = self.is_up() && self.sleep.is_none() && !self.hands.takes_aim();
        self.clicked_sign().filter(|&p| is_free && self.is_writable(p))
    }

    /// Whether the player can write on a sign here: if there's one, and they're near it.
    pub fn is_writable(&self, p: IVec3) -> bool {
        self.is_up()
            && self.world.at(p).is_some_and(Block::is_sign)
            && self.player.pos.distance(p.as_vec3() + 0.5) <= WRITES
    }

    /// Have a sign say that from now on, or nothing.
    pub(crate) fn write_sign(&mut self, p: IVec3, text: &str) {
        if !self.is_writable(p) {
            return;
        }
        match checked(text) {
            text if text.is_empty() => self.signs.remove(&p),
            text => self.signs.insert(p, text),
        };
    }

    /// What signs said that are gone is forgotten.
    pub(crate) fn tick_signs(&mut self) {
        self.signs.retain(|p, _| self.world.at(*p).is_none_or(Block::is_sign));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wood::Wood;
    use crate::{Action, Input, Item, made};

    #[test]
    fn signs_know_how_they_are_put() {
        for wood in [Block::Sign, Block::DeadSign] {
            for turn in 0..TURNS {
                let sign = wood.sign_turned(turn);
                assert_eq!((sign.sign(), sign.as_carried()), (Some(Sign { on: None, turn }), wood));
            }
            for way in WAYS {
                let sign = wood.sign_on(way);
                assert_eq!((sign.sign().unwrap().on, sign.as_carried()), (Some(way), wood));
                // It faces away from the wall.
                assert_eq!(sign.sign().unwrap().turn, turned_to(-way.as_vec3()));
            }
        }
        let all = Wood::ALL.len() * (usize::from(TURNS) + WAYS.len());
        assert_eq!(Block::ALL.iter().filter(|b| b.is_sign()).count(), all);
    }

    #[test]
    fn they_are_turned_with_what_they_are_in() {
        assert_eq!(Block::SignSsw.sign_spun(1), Block::SignWnw);
        assert_eq!(Block::PineSignSse.sign_spun(1), Block::PineSignWsw);
        assert_eq!(Block::SignOnNorth.sign_spun(3), Block::SignOnWest);
    }

    #[test]
    fn they_face_who_puts_them() {
        assert_eq!([Vec3::Z, Vec3::NEG_X, Vec3::NEG_Z, Vec3::X].map(turned_to), [0, 4, 8, 12]);
        assert_eq!(turned_to(Vec3::new(-0.4, 0.7, 1.0)), 1);
        assert_eq!(turned_to(Vec3::new(0.05, 0.0, 1.0)), 0);
    }

    #[test]
    fn only_what_fits_is_written() {
        assert_eq!(rows("To the lake\nand the mill by it", LETTERS), ["To the lake", "and the mill by", "it"]);
        assert_eq!(checked("  Home \n\n"), "  Home");
        assert_eq!(checked("a\tb\u{430}\u{1F43A}c"), "abc");
        let long = checked(&"é".repeat(1000));
        assert_eq!(long.chars().count(), ROWS * LETTERS);
        assert_eq!(rows(&checked(&"\nx".repeat(50)), LETTERS).len(), ROWS);
    }

    /// Someone who looks at the top of a stone in the air, and where a sign goes on that.
    fn builder() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 1);
        sim.collapses = false;
        let p = IVec3::new(0, made::GROUND + 20, 0);
        for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
            (0..4).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Air));
            sim.world.set(p + IVec3::new(x, -1, z), Block::Stone);
        }
        sim.player = Player::at(p.as_vec3() + Vec3::new(0.5, 0.0, 2.5));
        sim.inventory.add(Item::Block(Block::LarchSign), 2);
        (sim, p)
    }

    fn click(sim: &mut Sim, at: Vec3) {
        sim.player.look_at(at);
        sim.use_hands(&Input { use_held: true, ..Input::default() });
        sim.use_hands(&Input::default());
    }

    #[test]
    fn one_is_put_up_written_on_and_forgotten_when_it_comes_down() {
        let (mut sim, p) = builder();
        let bottom = p.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
        sim.player.look_at(bottom);
        assert_eq!(sim.sign_to_write(), None);
        click(&mut sim, bottom);
        assert_eq!(sim.world.at(p), Some(Block::LarchSign));
        assert!(sim.is_writable(p));
        // A click on it is for writing, whatever is in hand.
        sim.player.look_at(bottom + Vec3::Y * 0.7);
        assert_eq!(sim.sign_to_write(), Some(p));
        click(&mut sim, bottom + Vec3::Y * 0.7);
        assert_eq!(sim.inventory.count(Item::Block(Block::LarchSign)), 1);
        sim.act(&Action::Write(p, "Home".into()));
        assert_eq!(sim.signs.get(&p).map(String::as_str), Some("Home"));
        let saved = made::load(&sim.save(), 1).unwrap();
        assert_eq!((&saved.signs, saved.world.at(p)), (&sim.signs, Some(Block::LarchSign)));
        // From too far away, nobody can.
        sim.player.pos += Vec3::Z * 20.0;
        sim.act(&Action::Write(p, "Away".into()));
        assert_eq!(sim.signs.get(&p).map(String::as_str), Some("Home"));
        // Without what it stands on, it falls.
        sim.break_block(p - IVec3::Y, Block::Stone);
        sim.tick_signs();
        assert!(sim.world.at(p) == Some(Block::Air) && sim.signs.is_empty());
    }

    #[test]
    fn in_water_it_stays_and_falls_once_without_its_ground() {
        let (mut sim, p) = builder();
        sim.world.set(p, Block::Water);
        sim.world.set(p, Block::LarchSign);
        sim.signs.insert(p, "Deep".into());
        assert!(sim.world.has_water(p));
        sim.tick_signs();
        assert_eq!(sim.signs.len(), 1);
        sim.break_block(p - IVec3::Y, Block::Stone);
        sim.drop_broken();
        assert_eq!(sim.world.at(p), Some(Block::Water));
        let signs = sim.drops.iter().filter(|drop| drop.item == Item::Block(Block::LarchSign));
        assert_eq!(signs.map(|drop| drop.batch.count).sum::<u32>(), 1);
    }

    #[test]
    fn on_a_wall_it_hangs_until_that_is_gone() {
        let (mut sim, p) = builder();
        let wall = p + IVec3::new(0, 1, -1);
        sim.world.set(wall, Block::Planks);
        click(&mut sim, wall.as_vec3() + Vec3::new(0.5, 0.5, 1.0));
        assert_eq!(sim.world.at(p + IVec3::Y), Some(Block::LarchSignOnNorth));
        sim.world.set(wall, Block::Air);
        sim.tick_ladders();
        assert_eq!(sim.world.at(p + IVec3::Y), Some(Block::Air));
        assert!(sim.drops.iter().any(|drop| drop.item == Item::Block(Block::LarchSign)));
    }
}
