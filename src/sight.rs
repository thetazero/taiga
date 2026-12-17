//! The ways to see the world: as it looks, or what can't be seen of it otherwise.

use glam::IVec3;
use std::collections::HashMap;
use taiga_sim::ChunkPos;

/// How the world is seen. The shader gets them by number.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Sight {
    #[default]
    Plain,
    /// How warm things are.
    Thermal,
    /// How close blocks are to falling.
    Stress,
    /// How water flows.
    Flow,
}

impl Sight {
    /// What to see once someone asks for this one: that, or if they do already, how things look.
    pub fn toggled(self, to: Self) -> Self {
        if self == to { Self::Plain } else { to }
    }
}

/// A part of the world that has a place in the texture of `Nearby`.
pub trait Part: Copy {
    /// Where it is, in parts.
    fn at(self) -> IVec3;
}

/// A section.
impl Part for IVec3 {
    fn at(self) -> IVec3 {
        self
    }
}

impl Part for ChunkPos {
    fn at(self) -> IVec3 {
        IVec3::new(self.x, 0, self.z)
    }
}

/// Something about every cell near the player, in a texture for the shader. Where nothing is known, it's all 0.
pub struct Nearby<P> {
    texture: wgpu::Texture,
    /// How many parts there's room for along each axis, and how many cells there are in each.
    parts: IVec3,
    cells: IVec3,
    /// What's in each place of the texture. Those that are a texture's width apart share one.
    held: HashMap<IVec3, P>,
}

impl<P: Part> Nearby<P> {
    pub fn new(device: &wgpu::Device, parts: IVec3, cells: IVec3, format: wgpu::TextureFormat) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent(parts * cells),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        Self { texture, parts, cells, held: HashMap::new() }
    }

    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    fn place(&self, part: P) -> IVec3 {
        part.at().rem_euclid(self.parts)
    }

    /// Whether something is in a part's place: that part, if only those near the player are kept.
    pub fn has(&self, part: P) -> bool {
        self.held.contains_key(&self.place(part))
    }

    /// Forget about all others.
    pub fn keep(&mut self, queue: &wgpu::Queue, is_kept: impl Fn(&P) -> bool) {
        let gone: Vec<_> = self.held.extract_if(|_, part| !is_kept(part)).collect();
        for (place, _) in gone {
            let bytes = self.cells.element_product() as usize * self.bytes_each();
            self.write(queue, place, &vec![0; bytes]);
        }
    }

    /// Put in what's known of a part: of each cell along x, then y, then z.
    pub fn put(&mut self, queue: &wgpu::Queue, part: P, cells: &[u8]) {
        let place = self.place(part);
        self.write(queue, place, cells);
        self.held.insert(place, part);
    }

    fn bytes_each(&self) -> usize {
        self.texture.format().block_copy_size(None).expect("it's one of colors") as usize
    }

    fn write(&self, queue: &wgpu::Queue, place: IVec3, cells: &[u8]) {
        let [x, y, z] = (place * self.cells).as_uvec3().to_array();
        let size = extent(self.cells);
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.width * self.bytes_each() as u32),
            rows_per_image: Some(size.height),
        };
        let to = wgpu::TexelCopyTextureInfo { origin: wgpu::Origin3d { x, y, z }, ..self.texture.as_image_copy() };
        queue.write_texture(to, cells, layout, size);
    }
}

fn extent(size: IVec3) -> wgpu::Extent3d {
    let [width, height, depth_or_array_layers] = size.as_uvec3().to_array();
    wgpu::Extent3d { width, height, depth_or_array_layers }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asking_for_the_same_sight_again_turns_it_off() {
        assert_eq!(Sight::Plain.toggled(Sight::Flow), Sight::Flow);
        assert_eq!(Sight::Flow.toggled(Sight::Stress), Sight::Stress);
        assert_eq!(Sight::Stress.toggled(Sight::Stress), Sight::Plain);
    }
}
