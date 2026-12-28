//! How long the GPU takes for the parts of a frame. Only `bench` asks for it.

use std::sync::mpsc::{Receiver, Sender, channel};

/// What a frame is made of, in the order it's drawn in. Each is timed from when the one before it is done.
pub const PARTS: [&str; 9] = [
    "hand",
    "chunks",
    "creatures and items",
    "snow in the air",
    "far view",
    "sky",
    "water, rain, smoke",
    // Four samples for each pixel are made into one. That's done as its pass ends, so after what's drawn in it.
    "smoothing edges",
    "frost and HUD",
];
const COUNT: u32 = PARTS.len() as u32 + 1;
const BYTES: u64 = COUNT as u64 * wgpu::QUERY_SIZE as u64;

pub struct GpuTimes {
    set: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    /// Nanoseconds in each step of the GPU's clock.
    period: f32,
    read: Sender<wgpu::Buffer>,
    ready: Receiver<wgpu::Buffer>,
}

impl GpuTimes {
    /// What the GPU has to be opened with.
    pub const FEATURES: wgpu::Features =
        wgpu::Features::TIMESTAMP_QUERY.union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES);

    /// `None` if the GPU can't tell, or wasn't opened for that.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        if !device.features().contains(Self::FEATURES) {
            return None;
        }
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: None,
            ty: wgpu::QueryType::Timestamp,
            count: COUNT,
        });
        let resolved = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: BYTES,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let (read, ready) = channel();
        Some(Self { set, resolved, period: queue.get_timestamp_period(), read, ready })
    }

    /// Say that a pass gets to where so many of `PARTS` are done.
    pub fn done(&self, pass: &mut wgpu::RenderPass, parts: u32) {
        pass.write_timestamp(&self.set, parts);
    }

    /// Have the times of a frame read, once it's drawn.
    pub fn finish(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder) {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: BYTES,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.resolve_query_set(&self.set, 0..COUNT, &self.resolved, 0);
        encoder.copy_buffer_to_buffer(&self.resolved, 0, &buffer, 0, BYTES);
        let (read, mapped) = (self.read.clone(), buffer.clone());
        encoder.map_buffer_on_submit(&buffer, wgpu::MapMode::Read, .., move |result| {
            if result.is_ok() {
                let _ = read.send(mapped);
            }
        });
    }

    /// Those of all frames that are done since the last time, in milliseconds for each of `PARTS`.
    pub fn take(&self) -> Vec<[f32; PARTS.len()]> {
        let of_frame = |buffer: wgpu::Buffer| {
            let bytes = buffer.get_mapped_range(..).expect("it's mapped");
            let at: Vec<u64> = bytes.chunks_exact(8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).collect();
            apart(&at).map(|steps| steps as f32 * self.period / 1e6)
        };
        self.ready.try_iter().map(of_frame).collect()
    }
}

/// How long each part took, by when the GPU was done with what's before it and with it. Parts may overlap. One that's done
/// before the one before it took nothing, and the next is timed from the latest so far, so that they add up to the whole.
fn apart(done: &[u64]) -> [u64; PARTS.len()] {
    let mut latest = done[0];
    std::array::from_fn(|i| {
        let before = latest;
        latest = latest.max(done[i + 1]);
        latest - before
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_add_up_to_the_whole_frame_if_they_overlap() {
        let done = [5, 15, 10, 25, 25, 26, 30, 31, 35, 40];
        let parts = apart(&done);
        assert_eq!(parts, [10, 0, 10, 0, 1, 4, 1, 4, 5]);
        assert_eq!(parts.iter().sum::<u64>(), 40 - 5);
    }
}
