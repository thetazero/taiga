//! The window, the input and the game loop.

use crate::hud;
use crate::render::{Camera, Renderer};
use crate::{LOAD_RADIUS, SEED};
use glam::Vec2;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use taiga_sim::{ChunkPos, Input, RECIPES, Sim, TICK};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

/// Radians per unit of mouse movement.
const MOUSE_SENSITIVITY: f32 = 0.0022;

const SAVE: &str = "saves/world.txt";
const SAVE_INTERVAL: Duration = Duration::from_secs(60);

/// The saved game, or a new one if there's none. A save that can't be read is
/// left alone, rather than overwritten with a new game.
fn load() -> Sim {
    let result = match std::fs::read_to_string(SAVE) {
        Ok(save) => Sim::load(&save, LOAD_RADIUS),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Sim::new(SEED, LOAD_RADIUS),
        Err(error) => Err(error.to_string()),
    };
    result.unwrap_or_else(|error| {
        eprintln!("Couldn't load {SAVE}: {error}. Move it away to start a new game.");
        std::process::exit(1);
    })
}

fn save(sim: &Sim) -> std::io::Result<()> {
    let path = Path::new(SAVE);
    std::fs::create_dir_all(path.parent().expect("it's in a folder"))?;
    // All or nothing, whatever happens meanwhile.
    let unfinished = path.with_extension("unfinished");
    std::fs::write(&unfinished, sim.save())?;
    std::fs::rename(unfinished, path)
}

pub fn run() {
    let event_loop = EventLoop::new().expect("couldn't connect to the display");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        sim: load(),
        screen: None,
        keys: HashSet::new(),
        buttons: HashSet::new(),
        mouse_captured: false,
        mode: hud::Screen::Paused,
        last_save: Instant::now(),
        last_frame: Instant::now(),
        unsimulated: 0.0,
    };
    event_loop.run_app(&mut app).expect("the window failed");
}

struct Screen {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
}

struct App {
    sim: Sim,
    screen: Option<Screen>,
    keys: HashSet<KeyCode>,
    buttons: HashSet<MouseButton>,
    mode: hud::Screen,
    last_save: Instant,
    mouse_captured: bool,
    last_frame: Instant,
    /// Seconds that have passed but haven't been simulated yet.
    unsimulated: f32,
}

impl Screen {
    fn open(event_loop: &ActiveEventLoop, seed: u32) -> Self {
        let attributes = Window::default_attributes().with_title("taiga").with_inner_size(LogicalSize::new(1280, 720));
        let window = Arc::new(event_loop.create_window(attributes).expect("couldn't open a window"));
        let display = Box::new(event_loop.owned_display_handle());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(display));
        let surface = instance.create_surface(window.clone()).expect("couldn't draw to the window");
        let (adapter, device, queue) = crate::render::open_gpu(&instance, Some(&surface));
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .expect("the GPU can't draw to the window");
        let formats = surface.get_capabilities(&adapter).formats;
        config.format = formats.iter().copied().find(|f| f.is_srgb()).unwrap_or(config.format);
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &config);
        let renderer = Renderer::new(device, queue, seed, config.format, config.width, config.height);
        Self { window, surface, config, renderer }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            (self.config.width, self.config.height) = (width, height);
            self.surface.configure(self.renderer.device(), &self.config);
            self.renderer.resize(width, height);
        }
    }

    fn draw(&mut self, sim: &Sim, mode: hud::Screen, t: f32) {
        use wgpu::CurrentSurfaceTexture as Frame;
        self.renderer.update(&sim.world, &sim.player);
        let frame = match self.surface.get_current_texture() {
            Frame::Success(frame) | Frame::Suboptimal(frame) => frame,
            Frame::Outdated | Frame::Lost => return self.resize(self.config.width, self.config.height),
            _ => return,
        };
        let view = frame.texture.create_view(&Default::default());
        self.renderer.draw(&view, &Camera::of_player(sim, t), |size, view| hud::paint(sim, mode, size, view));
        self.window.pre_present_notify();
        self.renderer.queue().present(frame);
    }

    /// Returns whether the mouse is captured now.
    fn capture_mouse(&self, capture: bool) -> bool {
        let modes: &[CursorGrabMode] =
            if capture { &[CursorGrabMode::Locked, CursorGrabMode::Confined] } else { &[CursorGrabMode::None] };
        let done = modes.iter().any(|&mode| self.window.set_cursor_grab(mode).is_ok());
        let captured = capture && done;
        self.window.set_cursor_visible(!captured);
        self.window.set_title(if captured { "taiga" } else { "taiga (click to play)" });
        captured
    }
}

impl App {
    fn capture_mouse(&mut self, capture: bool) {
        if let Some(screen) = &self.screen {
            self.mouse_captured = screen.capture_mouse(capture);
        }
    }

    fn pause(&mut self) {
        self.mode = hud::Screen::Paused;
        // Their releases may go to another window.
        self.keys.clear();
        self.buttons.clear();
        self.capture_mouse(false);
        self.save();
    }

    fn play(&mut self) {
        self.mode = hud::Screen::Playing;
        self.capture_mouse(true);
    }

    fn save(&mut self) {
        self.last_save = Instant::now();
        if let Err(error) = save(&self.sim) {
            eprintln!("Couldn't save: {error}");
        }
    }

    fn craft(&mut self) {
        if let hud::Screen::Crafting(selected) = self.mode {
            self.sim.inventory.craft(&RECIPES[selected]);
        }
    }

    /// Down the list of recipes, or right along what's carried.
    fn scroll(&mut self, by: i32) {
        match &mut self.mode {
            hud::Screen::Crafting(selected) => {
                *selected = (*selected as i32 + by).rem_euclid(RECIPES.len() as i32) as usize;
            }
            _ => self.sim.inventory.scroll(by),
        }
    }

    fn click(&mut self, button: MouseButton, pressed: bool) {
        if !pressed {
            self.buttons.remove(&button);
            return;
        }
        match self.mode {
            hud::Screen::Paused => self.play(),
            hud::Screen::Crafting(_) => {
                if button == MouseButton::Left {
                    self.craft();
                }
            }
            hud::Screen::Playing => {
                self.buttons.insert(button);
            }
        }
    }

    fn input(&self) -> Input {
        if self.mode != hud::Screen::Playing {
            return Input::default();
        }
        let axis = |negative, positive| {
            f32::from(u8::from(self.keys.contains(&positive))) - f32::from(u8::from(self.keys.contains(&negative)))
        };
        Input {
            walk: Vec2::new(axis(KeyCode::KeyA, KeyCode::KeyD), axis(KeyCode::KeyS, KeyCode::KeyW)),
            jump: self.keys.contains(&KeyCode::Space),
            run: self.keys.contains(&KeyCode::ShiftLeft),
            dig: self.buttons.contains(&MouseButton::Left),
            use_held: self.buttons.contains(&MouseButton::Right),
        }
    }

    fn frame(&mut self) {
        if self.sim.death.is_some() && self.mode != hud::Screen::Paused {
            self.mode = hud::Screen::Playing;
        }
        let now = Instant::now();
        // After a long stall, pick up from where it was instead of catching up.
        self.unsimulated += (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let input = self.input();
        while self.unsimulated >= TICK {
            self.unsimulated -= TICK;
            if self.mode == hud::Screen::Paused {
                self.sim.player.previous_pos = self.sim.player.pos;
                self.sim.world.stream(ChunkPos::containing(self.sim.player.pos));
            } else {
                self.sim.tick(&input);
            }
        }
        if self.mode != hud::Screen::Paused && self.last_save.elapsed() > SAVE_INTERVAL {
            self.save();
        }
        if let Some(screen) = &mut self.screen {
            screen.draw(&self.sim, self.mode, self.unsimulated / TICK);
            screen.window.request_redraw();
        }
    }

    fn key(&mut self, key: KeyCode, pressed: bool, repeat: bool) {
        if !pressed {
            self.keys.remove(&key);
            return;
        }
        if repeat {
            return;
        }
        let digits = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
        ];
        let crafting = matches!(self.mode, hud::Screen::Crafting(_));
        match key {
            KeyCode::Escape | KeyCode::KeyE if crafting => self.mode = hud::Screen::Playing,
            KeyCode::KeyW | KeyCode::ArrowUp if crafting => self.scroll(-1),
            KeyCode::KeyS | KeyCode::ArrowDown if crafting => self.scroll(1),
            KeyCode::Enter if crafting => self.craft(),
            KeyCode::Escape => self.pause(),
            KeyCode::Enter if self.sim.death.is_some() => self.sim.respawn(),
            KeyCode::KeyE if self.mode == hud::Screen::Playing && self.sim.death.is_none() => {
                // Or they'd still be held down afterwards.
                self.keys.clear();
                self.buttons.clear();
                self.mode = hud::Screen::Crafting(0);
            }
            _ if digits.contains(&key) => {
                let i = digits.iter().position(|&d| d == key).expect("it's in there");
                self.sim.inventory.select(i);
            }
            KeyCode::F11 => {
                if let Some(Screen { window, .. }) = &self.screen {
                    let to = window.fullscreen().is_none().then_some(Fullscreen::Borderless(None));
                    window.set_fullscreen(to);
                }
            }
            _ => {
                self.keys.insert(key);
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.screen.is_none() {
            self.screen = Some(Screen::open(event_loop, self.sim.world.seed()));
            self.capture_mouse(false);
            self.last_frame = Instant::now();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(screen) = &mut self.screen {
                    screen.resize(size.width, size.height);
                }
            }
            WindowEvent::Focused(false) => {
                self.pause();
            }
            WindowEvent::MouseInput { state, button, .. } => self.click(button, state.is_pressed()),
            WindowEvent::MouseWheel { delta, .. } => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if up != 0.0 {
                    self.scroll(if up > 0.0 { -1 } else { 1 });
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    self.key(key, event.state.is_pressed(), event.repeat);
                }
            }
            WindowEvent::RedrawRequested => self.frame(),
            _ => {}
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.save();
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.mouse_captured
            && self.mode == hud::Screen::Playing
            && self.sim.death.is_none()
        {
            self.sim.player.look(x as f32 * MOUSE_SENSITIVITY, -y as f32 * MOUSE_SENSITIVITY);
        }
    }
}
