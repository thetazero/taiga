//! Thermal vision: how warm things are, for the shader.

use glam::IVec3;
use std::collections::{HashMap, HashSet};
use taiga_sim::Sim;
use taiga_sim::chunk::SIZE;

/// How many sections around the player it sees, along each axis. Past them, things are as cold as outdoors.
/// The shader knows this too.
const SECTIONS: i32 = 8;
/// How many sections it looks at again each frame.
const PER_FRAME: usize = 2;

/// How warm animals look, and the player's mittens, of 255.
pub const BODY: u8 = 255;
pub const MITTEN: u8 = 100;

#[derive(Default)]
pub struct Thermal {
    pub on: bool,
    /// The section that the player is in.
    pub center: IVec3,
    /// What's in each place of the texture. Those that are a texture's width apart share one.
    held: HashMap<IVec3, IVec3>,
    /// Which is next to be looked at again.
    next: usize,
}

impl Thermal {
    /// Catch up with the simulation.
    pub fn update(&mut self, queue: &wgpu::Queue, texture: &wgpu::Texture, sim: &Sim) {
        if !self.on {
            // It's all out of date when it's next turned on.
            for (place, _) in self.held.drain() {
                write(queue, texture, place, &vec![[0; 4]; (SIZE * SIZE * SIZE) as usize]);
            }
            return;
        }
        self.center = sim.player.pos.floor().as_ivec3().div_euclid(IVec3::splat(SIZE));
        let is_near =
            |s: &IVec3| (s - self.center).to_array().iter().all(|d| (-SECTIONS / 2..SECTIONS / 2).contains(d));
        let is_loaded = |s: &IVec3| sim.world.chunk(taiga_sim::ChunkPos::new(s.x, s.z)).is_some();
        let mut near: Vec<_> = sim.heat.sections().filter(is_near).filter(is_loaded).collect();
        near.sort_by_key(|s| s.to_array());
        let wanted: HashSet<_> = near.iter().copied().collect();
        self.held.retain(|&place, s| {
            let keep = wanted.contains(s);
            if !keep {
                write(queue, texture, place, &vec![[0; 4]; (SIZE * SIZE * SIZE) as usize]);
            }
            keep
        });
        for (i, &s) in near.iter().enumerate() {
            let place = s.rem_euclid(IVec3::splat(SECTIONS));
            let turn = (i + near.len() - self.next % near.len()) % near.len() < PER_FRAME;
            if (turn || !self.held.contains_key(&place))
                && let Some(cells) = sim.heat.seen(&sim.world, s)
            {
                let cells: Vec<_> = cells.into_iter().map(texel).collect();
                write(queue, texture, place, &cells);
                self.held.insert(place, s);
            }
        }
        self.next = (self.next + PER_FRAME) % near.len().max(1);
    }
}

/// The temperature in two bytes, in steps of 1/256 of a degree from -128, then how much like the air it looks.
fn texel(seen: Option<taiga_sim::heat::Seen>) -> [u8; 4] {
    let Some(seen) = seen else { return [0; 4] };
    let [high, low] = (((seen.temperature + 128.0) * 256.0) as u16).to_be_bytes();
    [high, low, (seen.like_air * 255.0) as u8, 255]
}

fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, place: IVec3, cells: &[[u8; 4]]) {
    let size = SIZE as u32;
    let [x, y, z] = (place * SIZE).as_uvec3().to_array();
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { origin: wgpu::Origin3d { x, y, z }, ..texture.as_image_copy() },
        bytemuck::cast_slice(cells),
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * size), rows_per_image: Some(size) },
        wgpu::Extent3d { width: size, height: size, depth_or_array_layers: size },
    );
}

pub fn texture(device: &wgpu::Device) -> wgpu::Texture {
    let width = (SECTIONS * SIZE) as u32;
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height: width, depth_or_array_layers: width },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::heat::Seen;

    #[test]
    fn temperatures_survive_packing() {
        for temperature in [-40.0, -0.5, 0.0, 23.75] {
            let [high, low, ..] = texel(Some(Seen { temperature, like_air: 1.0 }));
            let unpacked = f32::from(u16::from_be_bytes([high, low])) / 256.0 - 128.0;
            assert!((unpacked - temperature).abs() < 0.01);
        }
    }
}
