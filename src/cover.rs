//! How much snow lies in the far view, and how thick the ice is: what the shader gets of what's known of the whole world.

use crate::far;
use glam::{IVec2, Vec2, Vec3};
pub use taiga_sim::cover::{Cover, HEIGHTS, LOWEST};
use taiga_sim::grid::grid;

/// The shader gets it at this many blocks apart along x and z, for as far as you can ever see, and at four heights.
pub const SPACING: f32 = taiga_sim::cover::SPACING as f32;
pub const SIZE: usize = 2 * REACH as usize + 2;
const REACH: i32 = (far::MAX_DISTANCE / SPACING) as i32 + 1;

/// What's around the player, as it was given to the shader last.
#[derive(Default)]
pub struct Around {
    of: Cover,
    /// In spots.
    corner: IVec2,
}

impl Around {
    /// Catch up with where the player is, and with what's known. If that's anything new, returns all of it: snow
    /// everywhere, then ice everywhere, as `Cover::spot` has it.
    pub fn update(&mut self, cover: &Cover, pos: Vec3) -> Option<Vec<[u8; 4]>> {
        let corner = (Vec2::new(pos.x, pos.z) / SPACING).floor().as_ivec2() - REACH;
        if !cover.is_known() || (corner == self.corner && cover.is_same(&self.of)) {
            return None;
        }
        (self.of, self.corner) = (cover.clone(), corner);
        let all = || grid(0..SIZE as i32, 0..SIZE as i32).map(|(z, x)| IVec2::new(x, z));
        let part = |from: usize| all().map(move |p| std::array::from_fn(|i| cover.spot(corner + p)[from + i]));
        Some(part(0).chain(part(4)).collect())
    }

    /// In blocks, along x and z.
    pub fn corner(&self) -> Vec2 {
        self.corner.as_vec2() * SPACING
    }

    /// Whether the shader has anything yet.
    pub fn is_known(&self) -> bool {
        self.of.is_known()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::climate::WINTER;

    #[test]
    fn the_shader_gets_what_is_around_the_player_when_it_is_new() {
        let mut around = Around::default();
        assert!(around.update(&Cover::default(), Vec3::ZERO).is_none() && !around.is_known());
        let cover = Cover::all_like(1, WINTER, Vec2::new(0.0, -7000.0));
        let all = around.update(&cover, Vec3::ZERO).unwrap();
        let spot = cover.spot(IVec2::ZERO);
        assert!(all.len() == 2 * SIZE * SIZE && all[0] == spot[..4] && all[SIZE * SIZE] == spot[4..]);
        assert!(around.update(&cover, Vec3::splat(200.0)).is_none());
        assert!(around.update(&cover, Vec3::splat(300.0)).is_some());
        assert_eq!(around.corner(), Vec2::splat((1 - REACH) as f32 * SPACING));
    }
}
