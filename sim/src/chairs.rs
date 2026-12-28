//! Chairs: to sit in, which is only for looks.

use crate::block::WAYS;
use crate::body::GAP;
use crate::places::same;
use crate::{Block, Point, Sim, World};
use glam::{IVec3, Vec3};

/// How high the seat is. Like a bed, that's too high to walk onto without jumping.
pub const SEAT: f32 = 0.53;
/// Where who sits in one is, from the middle of its bottom: how far up, and towards its back. Their hips are higher.
const SITS_AT: (f32, f32) = (0.24, 0.06);
/// More layers of snow than this bury the seat.
const BURIED: u8 = 4;

impl Block {
    /// Which way the back of a chair is. It faces the other way.
    pub fn chair(self) -> Option<IVec3> {
        Some(WAYS[usize::from(self.in_spruce().nth(Block::Chair, Block::ChairWest)?)])
    }

    pub fn is_chair(self) -> bool {
        self.chair().is_some()
    }

    /// The same chair, with its back that way.
    pub(crate) fn backed_to(self, back: IVec3) -> Self {
        let i = WAYS.iter().position(|&way| way == back).expect("it's one of the four ways");
        self.in_its_wood(|_| Block::Chair.plus(i as u8))
    }
}

impl World {
    /// Whether someone can sit in a chair here: if it's there, not buried or under water, and has room over it.
    fn lets_sit(&self, p: IVec3) -> bool {
        let has_room = self.at(p + IVec3::Y).is_none_or(|b| !b.is_solid()) && !self.has_water(p + IVec3::Y);
        self.at(p).is_some_and(Block::is_chair) && self.buried(p) <= BURIED && has_room && !self.is_flooded(p, SEAT)
    }
}

impl Sim {
    /// Sit down in a chair, facing away from its back, if nobody else sits there.
    pub(crate) fn sit_down(&mut self, p: IVec3) {
        let Some(back) = self.world.at(p).and_then(Block::chair) else { return };
        let is_taken = self.everyone().any(|someone| someone.player.chair.is_some_and(|chair| same(chair, p)));
        // Who crouches would get up again at once.
        if is_taken || self.doing.crouch || !self.world.lets_sit(p) {
            return;
        }
        self.let_go();
        self.give_up_seat();
        (self.player.seated, self.player.chair) = (true, Some(p));
        // They looked down at the seat.
        self.player.look_along(-back.as_vec3());
    }

    /// Where the player sits, if it's in a chair that's loaded.
    pub(crate) fn chair_seat(&self) -> Option<Point> {
        let p = self.player.chair?;
        let back = self.world.at(p)?.chair()?;
        let (up, along) = SITS_AT;
        Some((p.as_vec3() + Vec3::new(0.5, up, 0.5) + back.as_vec3() * along).into())
    }

    /// Whether the player sits in a chair that broke, was buried, or the like.
    pub(crate) fn lost_chair(&self) -> bool {
        self.player.chair.is_some_and(|p| self.world.at(p).is_some() && !self.world.lets_sit(p))
    }

    /// Get up from a chair: in front of it or beside it, or else onto it. Returns whether they were in one.
    pub(crate) fn leave_chair(&mut self) -> bool {
        let Some(p) = self.player.chair else { return false };
        self.give_up_seat();
        self.player.velocity = Vec3::ZERO;
        // If it's gone, they're left where they were, over what's under it.
        let Some(back) = self.world.at(p).and_then(Block::chair) else { return true };
        let side = back.cross(IVec3::Y);
        let room = |way: IVec3| {
            let middle = (p + way).as_vec3() + Vec3::new(0.5, 0.0, 0.5);
            self.dry_ground(middle.into()).find(|to| same(to.floor().as_ivec3(), p + way))
        };
        let top = p.as_vec3() + Vec3::new(0.5, SEAT, 0.5);
        self.player.pos = [-back, side, -side].into_iter().find_map(room).unwrap_or(top.into()) + Vec3::Y * GAP;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, Item, Player, made};

    /// A chair with its back to the north, on a floor in the air, and the player in it.
    fn sitting() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        sim.collapses = false;
        let p = IVec3::new(0, 120, 0);
        sim.world.prepare(0, 0);
        for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
            sim.world.set(p + IVec3::new(x, -1, z), Block::Planks);
        }
        sim.world.set(p, Block::PineChair);
        sim.player = Player::at(p.as_vec3() + Vec3::new(0.5, 0.0, 1.5));
        sim.sit_down(p);
        (sim, p)
    }

    #[test]
    fn who_sits_faces_away_from_the_back_until_they_crouch() {
        let (mut sim, p) = sitting();
        sim.tick_boats();
        assert!(sim.player.seated && sim.player.look_direction().z > 0.99);
        assert_eq!(sim.player.pos.floor().as_ivec3(), p);
        sim.doing = Input { crouch: true, ..Input::default() };
        sim.tick_boats();
        assert!(!sim.player.seated && sim.player.chair.is_none());
        assert_eq!(sim.player.pos.floor().as_ivec3(), p + IVec3::Z);
        assert!(!sim.player.is_stuck(&sim.world));
    }

    #[test]
    fn nobody_sits_in_water_that_gets_to_the_seat() {
        let (mut sim, p) = sitting();
        sim.world.set_soaked(p, Block::PineChair, Some(4));
        assert!(!sim.lost_chair());
        sim.world.set_soaked(p, Block::PineChair, Some(14));
        assert!(sim.lost_chair());
    }

    #[test]
    fn it_is_put_facing_the_player_and_a_click_sits_down_whatever_is_in_hand() {
        let (mut sim, p) = sitting();
        sim.leave_seat();
        sim.world.set(p, Block::Air);
        sim.inventory.add(Item::Block(Block::LarchChair), 2);
        let click = |sim: &mut Sim, at: Vec3| {
            sim.player.look_at(at);
            sim.use_hands(&Input { use_held: true, ..Input::default() });
            sim.use_hands(&Input::default());
        };
        click(&mut sim, p.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        assert_eq!(sim.world.at(p), Some(Block::LarchChair));
        click(&mut sim, p.as_vec3() + Vec3::new(0.5, SEAT, 0.5));
        assert_eq!((sim.player.chair, sim.inventory.count(Item::Block(Block::LarchChair))), (Some(p), 1));
    }

    #[test]
    fn they_get_up_beside_it_or_onto_it_if_there_is_no_room_in_front() {
        let (mut sim, p) = sitting();
        sim.world.set(p + IVec3::Z, Block::Planks);
        sim.leave_seat();
        assert_eq!((sim.player.pos.floor().as_ivec3() - p).abs(), IVec3::X);
        sim.sit_down(p);
        [IVec3::X, IVec3::NEG_X].into_iter().for_each(|side| sim.world.set(p + side, Block::Planks));
        sim.leave_seat();
        assert_eq!(sim.player.pos.floor().as_ivec3(), p);
        assert!(!sim.player.is_stuck(&sim.world));
    }

    #[test]
    fn nobody_stays_in_a_chair_that_is_gone_or_has_no_room() {
        for (at, block) in [(IVec3::ZERO, Block::Air), (IVec3::Y, Block::Stone), (IVec3::Y, Block::Water)] {
            let (mut sim, p) = sitting();
            sim.world.set(p + at, block);
            sim.tick_boats();
            assert!(!sim.player.seated, "{block:?}");
            sim.sit_down(p);
            assert!(!sim.player.seated, "{block:?}");
        }
    }

    #[test]
    fn the_chair_is_saved() {
        let (mut sim, p) = sitting();
        sim.tick_boats();
        let mut saved = made::load(&sim.save(), 2).unwrap();
        assert_eq!((saved.player.seated, saved.player.chair), (true, Some(p)));
        saved.tick_boats();
        assert_eq!(saved.player.pos, sim.player.pos);
    }

    #[test]
    fn who_sits_weighs_on_the_chair() {
        let (sim, p) = sitting();
        let loads = sim.loads_that_strain();
        assert_eq!(loads[0].blocks, [(p, sim.inventory.weight_with_body())]);
    }

    #[test]
    fn it_turns_with_its_wood() {
        for back in WAYS {
            let chair = Block::BirchChair.backed_to(back);
            assert_eq!((chair.chair(), chair.as_carried()), (Some(back), Block::BirchChair));
        }
    }
}
