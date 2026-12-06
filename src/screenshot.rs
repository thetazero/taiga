//! Draws one frame to a file, without a window.

use crate::hud::{self, Open, Screen};
use crate::render::{Camera, Renderer, open_gpu};
use crate::{LOAD_RADIUS, SEED};
use std::time::Duration;
use taiga_sim::{DAY, Input, Player, Sim};

const WIDTH: u32 = 1600;
const HEIGHT: u32 = 900;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

#[derive(Default)]
pub struct Options {
    file: String,
    at: Option<(f32, f32)>,
    /// Degrees.
    look: (f32, f32),
    /// The game to load.
    save: Option<String>,
    hour: Option<f32>,
    /// Layers of snow on the ground.
    snow: Option<f32>,
    /// Hours that grass has been growing.
    grass: Option<f64>,
    /// How far along digging what's looked at is, 0 to 1.
    dig: Option<f32>,
    hud: Option<Screen>,
}

impl Options {
    pub fn parse(args: &[String]) -> Option<Self> {
        let pair = |s: &str| {
            let (a, b) = s.split_once(',')?;
            Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?))
        };
        let mut options = Self::default();
        for arg in args.chunks(2) {
            let [name, value] = arg else { return None };
            match name.as_str() {
                "--screenshot" => options.file = value.clone(),
                "--at" => options.at = Some(pair(value)?),
                "--look" => options.look = pair(value)?,
                "--save" => options.save = Some(value.clone()),
                "--hour" => options.hour = Some(value.parse().ok()?),
                "--snow" => options.snow = Some(value.parse().ok()?),
                "--grass" => options.grass = Some(value.parse().ok()?),
                "--dig" => options.dig = Some(value.parse().ok()?),
                "--hud" => {
                    options.hud = Some(match value.as_str() {
                        "play" => Screen::Playing,
                        "inventory" => Screen::Inventory(Open::default()),
                        _ => return None,
                    });
                }
                _ => return None,
            }
        }
        (!options.file.is_empty()).then_some(options)
    }
}

pub fn take(options: &Options) {
    let mut sim = match &options.save {
        Some(file) => {
            let save = std::fs::read_to_string(file).expect("couldn't read the save");
            Sim::load(&save, LOAD_RADIUS).expect("couldn't load the save")
        }
        None => Sim::new(SEED, LOAD_RADIUS),
    };
    if let Some(hour) = options.hour {
        sim.time = f64::from(hour) / 24.0 * DAY;
    }
    if let Some(layers) = options.snow {
        sim.world.snow_cover = layers;
    }
    if let Some(hours) = options.grass {
        sim.world.grass_age = hours / 24.0 * DAY;
    }
    if let Some((x, z)) = options.at {
        sim.player = Player::at(sim.world.prepare(x as i32, z as i32));
    }
    sim.player.look(options.look.0.to_radians(), options.look.1.to_radians());

    let (_, device, queue) = open_gpu(&wgpu::Instance::default(), None);
    let mut renderer = Renderer::new(device.clone(), queue.clone(), sim.world.seed(), FORMAT, WIDTH, HEIGHT);
    loop {
        sim.tick(&Input::default());
        renderer.update(&sim);
        if sim.world.is_settled() && renderer.is_settled() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    if let Some(progress) = options.dig {
        while sim.hands.progress < progress {
            sim.tick(&Input { dig: true, ..Default::default() });
            assert!(sim.hands.progress > 0.0, "there's nothing to dig, or it broke");
        }
        renderer.update(&sim);
    }
    println!("at {} looking {}", sim.player.pos, sim.player.look_direction());

    let size = wgpu::Extent3d { width: WIDTH, height: HEIGHT, depth_or_array_layers: 1 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    renderer.draw(&texture.create_view(&Default::default()), &Camera::of_player(&sim, 1.0), |size, view| {
        options.hud.map_or_else(Vec::new, |screen| hud::paint(&sim, screen, size, view))
    });

    // 1600 pixels of 4 bytes is already a multiple of the 256 that rows are aligned to.
    let bytes_per_row = WIDTH * 4;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(bytes_per_row * HEIGHT),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: None };
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo { buffer: &buffer, layout },
        size,
    );
    queue.submit([encoder.finish()]);
    buffer.map_async(wgpu::MapMode::Read, .., |result| result.expect("couldn't read the picture back"));
    device.poll(wgpu::PollType::wait_indefinitely()).expect("the GPU failed");
    let pixels = buffer.get_mapped_range(..).expect("couldn't read the picture back");

    let file = std::fs::File::create(&options.file).expect("couldn't create the file");
    let mut encoder = png::Encoder::new(file, WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("couldn't write the file");
    writer.write_image_data(&pixels).expect("couldn't write the file");
}
