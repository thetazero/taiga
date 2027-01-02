//! Takes pictures of scenes, and of worlds that were saved. It only has options for how to look at them: what's there
//! is up to the scene. See `scenes`.

use crate::chat::Chat;
use crate::cold::Glow;
use crate::graphics::Graphics;
use crate::hud::Screen;
use crate::perspective::Perspective;
use crate::render::{Renderer, open_gpu};
use crate::screenshot::{FORMAT, FRAMES_PER_TICK, SIZE, Viewer, develop, numbers, picture};
use crate::settings::{Setting, Settings};
use glam::Vec3;
use scenes::Set;
use taiga_sim::client::Seen;
use taiga_sim::news::Teller;
use taiga_sim::{LOAD_RADIUS, chunk};

pub mod scenes;

pub const USAGE: &str = "\
taiga scenes
       (lists what there's to take pictures of)
       taiga picture SCENE|WORLD.taiga FILE.png [OPTION VALUE]...
       (draws that without a window)
         --eye X,Y,Z             where to look from
         --look YAW,PITCH        which way, in degrees: a yaw of 0 is to -z, and 90 to +x
         --perspective WHICH     behind or facing, to see the player
         --field-of-view DEGREES
         --view-distance BLOCKS
         --size WIDTH,HEIGHT     in pixels
         --frames COUNT          a clip, at 60 per second: FILE-000.png, and so on";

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
                "--eye" => options.eye = Some(numbers(value)?),
                "--look" => options.look = Some(numbers(value)?),
                "--perspective" => {
                    options.perspective = match value.as_str() {
                        "behind" => Perspective::Behind,
                        "facing" => Perspective::Facing,
                        _ => return None,
                    }
                }
                "--field-of-view" => options.field_of_view = Some(value.parse().ok()?),
                "--view-distance" => options.view_distance = Some(value.parse().ok()?),
                "--size" => options.size = Some(numbers(value)?),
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
    } else {
        let scene = scenes::named(&options.what);
        (scene.ok_or_else(|| format!("there's no scene {}: see `taiga scenes`", options.what))?.build)(far)
    };
    set.eye = options.eye.map(Vec3::from).or(set.eye);
    if let Some([yaw, pitch]) = options.look {
        set.sim.entities.me.player.look(yaw.to_radians(), pitch.to_radians());
    }
    set.place_eye();
    set.sim.notice_move();

    let [width, height] = options.size.unwrap_or(SIZE.into());
    let (adapter, device, queue) = open_gpu(&wgpu::Instance::default(), None);
    let seen = Seen::new(LOAD_RADIUS);
    let mut renderer = Renderer::new(device.clone(), queue.clone(), &seen.world.land, FORMAT, width, height);
    (renderer.settings, renderer.perspective) = (settings, options.perspective);
    renderer.graphics = Graphics { card: adapter.get_info().name, missed: None };
    let mut viewer = Viewer { renderer, teller: Teller::default(), seen };
    viewer.settle(&set.sim);
    // It has no time to fade.
    viewer.renderer.glow = Glow::default();
    viewer.update(&set.sim);
    let player = &set.sim.entities.me.player;
    println!("at {} looking {}", player.pos, player.look_direction());

    let texture = picture(&device, (width, height));
    let view = texture.create_view(&Default::default());
    let draw = |set: &Set, viewer: &mut Viewer, t: f32, file: &str| {
        let Viewer { renderer, seen, .. } = viewer;
        let camera = renderer.camera(seen, t, set.screen.as_ref().is_some_and(Screen::is_in_world));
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
