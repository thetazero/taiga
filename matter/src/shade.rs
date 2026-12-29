//! How much light trees leave to what grows under them.

use glam::IVec3;

/// Up to how much open sky around it a bush is in deep shade, where it dies: see `crops::next`.
pub const DEEP_SHADE: f32 = 0.2;

/// Whether it's too dark for bushes, given how much of the sky is open around a place, or `None` under a roof.
pub fn is_deep_shade(sky: Option<f32>) -> bool {
    sky.is_none_or(|open| open <= DEEP_SHADE)
}

/// How far around a plant trees shade it, in blocks.
pub const SHADED_FROM: i32 = 3;

/// How much of the sky around a place isn't behind leaves, 0 to 1, given how high up the highest leaves in each column
/// around it are.
pub fn open_sky(p: IVec3, leaves: &dyn Fn(i32, i32) -> i32) -> f32 {
    let reach = -SHADED_FROM..=SHADED_FROM;
    let around = reach.clone().flat_map(|x| reach.clone().map(move |z| (x, z)));
    let (mut open, mut all) = (0, 0);
    for (x, z) in around.filter(|(x, z)| x * x + z * z <= SHADED_FROM * SHADED_FROM) {
        all += 1;
        open += i32::from(leaves(p.x + x, p.z + z) <= p.y);
    }
    open as f32 / all as f32
}
