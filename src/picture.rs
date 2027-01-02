//! Takes pictures of scenes, and of worlds that were saved. It only has options for how to look at them: what's there
//! is up to the scene. See `scenes`.

use crate::chat::Chat;
use crate::cold::{Cold, Glow};
use crate::edit::numbers;
use crate::graphics::Graphics;
use crate::hud::Screen;
use crate::perspective::Perspective;
use crate::render::{Renderer, open_gpu};
use crate::settings::{Setting, Settings};
use crate::sight::Sight;
use crate::stress::Stress;
use crate::thermal::Thermal;
use glam::Vec3;
use scenes::Set;
use std::time::Duration;
use taiga_sim::client::Seen;
use taiga_sim::news::Teller;
use taiga_sim::{DAY, LOAD_RADIUS, Origin, Sim, TICK, chunk};

pub mod scenes;

pub const USAGE: &str = "\
taiga scenes
       (lists what there's to take pictures of)
       taiga picture SCENE|WORLD.taiga|SEED FILE.png [OPTION VALUE]...
       (draws that without a window)
         --eye X,Y,Z             where to look from
         --look YAW,PITCH        which way, in degrees: a yaw of 0 is to -z, and 90 to +x
         --perspective WHICH     behind or facing, to see the player
         --field-of-view DEGREES
         --view-distance BLOCKS
         --size WIDTH,HEIGHT     in pixels
         --frames COUNT          a clip, at 60 per second: FILE-000.png, and so on";

/// In pixels.
const SIZE: (u32, u32) = (1600, 900);
/// In a clip.
const FRAMES_PER_TICK: u32 = 3;
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

#[derive(Debug, Default, PartialEq)]
pub struct Options {
    what: String,
    file: String,
    eye: Option<[f32; 3]>,
    look: Option<[f32; 2]>,
    perspective: Perspective,
    field_of_view: Option<f32>,
    view_distance: Option<f32>,
    size: Option<[u32; 2]>,
    frames: u32,
}

impl Options {
    /// What comes after `taiga picture`.
    pub fn parse(args: &[String]) -> Option<Self> {
        let [what, file, rest @ ..] = args else { return None };
        if !file.ends_with(".png") {
            return None;
        }
        let mut options = Self { what: what.clone(), file: file.clone(), ..Self::default() };
        for option in rest.chunks(2) {
            let [name, value] = option else { return None };
            match name.as_str() {
                "--eye" => options.eye = Some(numbers(value).ok()?),
                "--look" => options.look = Some(numbers(value).ok()?),
                "--perspective" => {
                    options.perspective = match value.as_str() {
                        "behind" => Perspective::Behind,
                        "facing" => Perspective::Facing,
                        _ => return None,
                    }
                }
                "--field-of-view" => options.field_of_view = Some(value.parse().ok()?),
                "--view-distance" => options.view_distance = Some(value.parse().ok()?),
                "--size" => options.size = Some(numbers(value).ok()?),
                "--frames" => options.frames = value.parse().ok()?,
                _ => return None,
            }
        }
        Some(options)
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::default();
        self.field_of_view.into_iter().for_each(|degrees| settings.set(Setting::FieldOfView, degrees));
        self.view_distance.into_iter().for_each(|blocks| settings.set(Setting::ViewDistance, blocks));
        settings
    }
}

/// Print what there's to take pictures of.
pub fn list() {
    scenes::ALL.iter().for_each(|scene| println!("{:16} {}", scene.name, scene.about));
}

pub fn take(options: &Options) -> Result<(), String> {
    let settings = options.settings();
    let far = settings.view_distance() as i32 / chunk::SIZE + 1;
    let mut set = if options.what.ends_with(".taiga") {
        Set::of(crate::edit::open(&options.what)?, far)
    } else if let Ok(origin) = options.what.parse::<Origin>() {
        Set::of(Sim::new(origin, LOAD_RADIUS), far)
    } else {
        let scene = scenes::named(&options.what);
        (scene.ok_or_else(|| format!("there's no scene {}: see `taiga scenes`", options.what))?.build)(far)?
    };
    set.eye = options.eye.map(Vec3::from).or(set.eye);
    if let Some([yaw, pitch]) = options.look {
        let player = &mut set.sim.entities.me.player;
        (player.yaw, player.pitch) = (0.0, 0.0);
        player.look(yaw.to_radians(), pitch.to_radians());
    }
    set.place_eye();
    set.load();
    // Only now is it known what's there.
    set.place_eye();
    set.sim.notice_move();

    let [width, height] = options.size.unwrap_or(SIZE.into());
    let (adapter, device, queue) = open_gpu(&wgpu::Instance::default(), None);
    let seen = Seen::new(LOAD_RADIUS);
    let mut renderer = Renderer::new(device.clone(), queue.clone(), &seen.world.land, FORMAT, width, height);
    (renderer.settings, renderer.perspective, renderer.sight) = (settings, options.perspective, set.sight);
    renderer.graphics = Graphics { card: adapter.get_info().name, missed: None };
    let mut viewer = Viewer { renderer, teller: Teller::default(), seen };
    viewer.seen.force_weather(set.sim.forced_weather);
    viewer.settle(&set.sim);
    // It has no time to fade.
    viewer.renderer.glow = Glow::default();
    let updates = match set.sight {
        Sight::Stress => Stress::UPDATES,
        Sight::Thermal => Thermal::UPDATES,
        Sight::Plain | Sight::Flow => 1,
    };
    (0..updates).for_each(|_| viewer.update(&set.sim));
    let player = &set.sim.entities.me.player;
    println!("at {} looking {}", player.pos, player.look_direction());

    let texture = picture(&device, (width, height));
    let view = texture.create_view(&Default::default());
    let draw = |set: &Set, viewer: &mut Viewer, t: f32, file: &str| {
        let Viewer { renderer, seen, .. } = viewer;
        let mut camera = renderer.camera(seen, t, set.screen.as_ref().is_some_and(Screen::is_in_world));
        if set.eye.is_some() {
            // It isn't the player who's looking.
            camera.cold = Cold::default();
        }
        renderer.show(&view, &camera, seen, set.screen.as_ref(), &Chat::default());
        develop(file, &device, &queue, &texture);
    };
    draw(&set, &mut viewer, 1.0, &options.file);
    let name = options.file.trim_end_matches(".png");
    for frame in 0..options.frames {
        let part = frame % FRAMES_PER_TICK;
        if part == 0 {
            set.go_on();
            viewer.update(&set.sim);
        }
        draw(&set, &mut viewer, (part + 1) as f32 / FRAMES_PER_TICK as f32, &format!("{name}-{frame:03}.png"));
    }
    Ok(())
}

/// What draws the pictures. It's told of the world like in the game.
struct Viewer {
    renderer: Renderer,
    teller: Teller,
    seen: Seen,
}

impl Viewer {
    fn update(&mut self, sim: &Sim) {
        self.seen.learn(self.teller.tell(sim, Vec::new(), usize::MAX));
        // However long it really took.
        self.renderer.update(&self.seen, TICK);
        for question in self.renderer.ask(&self.seen) {
            self.renderer.learn(&sim.answer(&question));
        }
        self.renderer.finish_uploads();
    }

    /// Wait until everything is drawn as it is now.
    fn settle(&mut self, sim: &Sim) {
        loop {
            self.update(sim);
            if self.renderer.is_settled() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// What to draw into.
pub fn picture(device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// Write what was drawn to a file.
fn develop(file: &str, device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) {
    let size = texture.size();
    let (width, height) = (size.width, size.height);
    let bytes_per_row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(bytes_per_row * height),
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

    // Without what rows are filled up with.
    let rows = pixels.chunks(bytes_per_row as usize).flat_map(|row| &row[..width as usize * 4]);
    write(file, (width, height), &rows.copied().collect::<Vec<_>>());
}

/// How wide maps of the whole world are.
const WORLD: u32 = 1000;

/// Draw how high the ground is in the whole world.
pub fn take_heights(file: &str, origin: Origin) {
    let pixels = crate::map::draw_heights(&taiga_sim::Land::new(origin), WORLD as usize);
    write(file, (WORLD, WORLD), bytemuck::cast_slice(&pixels));
}

/// Draw where animals can walk in the whole world.
pub fn take_ways(file: &str, origin: Origin) {
    let pixels = crate::map::draw_ways(&taiga_sim::Land::new(origin), WORLD as usize);
    write(file, (WORLD, WORLD), bytemuck::cast_slice(&pixels));
}

/// Draw how much heat there is in the ground of the whole world, and the hot springs. Tells where those are, too.
pub fn take_geothermal(file: &str, origin: Origin) {
    let springs = origin.all_springs();
    let hot: Vec<_> = springs.iter().filter(|s| s.tier == taiga_sim::rivers::Tier::Hot).collect();
    println!("{} of {} springs are hot", hot.len(), springs.len());
    for s in &hot {
        println!("{},{},{}", s.x, s.y, s.z);
    }
    let hot: Vec<_> = hot.into_iter().map(|s| glam::IVec2::new(s.x, s.z)).collect();
    let pixels = crate::map::draw_geothermal(&taiga_sim::Land::new(origin), &hot, WORLD as usize);
    write(file, (WORLD, WORLD), bytemuck::cast_slice(&pixels));
}

/// Draw a map of the whole world, after so many hours.
pub fn take_world(file: &str, origin: Origin, hour: f64) {
    let land = taiga_sim::Land::new(origin);
    let pixels = crate::map::draw_world(&land, hour / 24.0 * DAY, WORLD as usize);
    write(file, (WORLD, WORLD), bytemuck::cast_slice(&pixels));
}

/// Draw the weather of the whole world, after so many hours.
pub fn take_weather(file: &str, origin: Origin, hour: f64) {
    let pixels = crate::map::draw_weather(origin, hour / 24.0 * DAY, WORLD as usize);
    write(file, (WORLD, WORLD), bytemuck::cast_slice(&pixels));
}

pub fn write(file: &str, (width, height): (u32, u32), pixels: &[u8]) {
    let file = std::fs::File::create(file).expect("couldn't create the file");
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("couldn't write the file");
    writer.write_image_data(pixels).expect("couldn't write the file");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &str) -> Option<Options> {
        Options::parse(&args.split(' ').map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn options_only_say_how_to_look_at_it() {
        let options = parse("angry-bees out.png --eye 1,2,3 --size 800,600").unwrap();
        assert_eq!((options.eye, options.size), (Some([1.0, 2.0, 3.0]), Some([800, 600])));
        assert_eq!(parse("angry-bees"), None, "it has to go somewhere");
        assert_eq!(parse("angry-bees out.png --hour 12"), None, "that's up to the scene");
    }
}
