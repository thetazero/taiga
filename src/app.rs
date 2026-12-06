//! The window, the input and the game loop.

use crate::render::{Camera, Renderer};
use crate::{LOAD_RADIUS, SEED};
use glam::Vec2;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;
use taiga_sim::{Input, Sim, TICK};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

/// Radians per unit of mouse movement.
const MOUSE_SENSITIVITY: f32 = 0.0022;

pub fn run() {
    let event_loop = EventLoop::new().expect("couldn't connect to the display");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        sim: Sim::new(SEED, LOAD_RADIUS),
        screen: None,
        keys: HashSet::new(),
        mouse_captured: false,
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
    mouse_captured: bool,
    last_frame: Instant,
    /// Seconds that have passed but haven't been simulated yet.
    unsimulated: f32,
}

impl Screen {
    fn open(event_loop: &ActiveEventLoop) -> Self {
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
        let renderer = Renderer::new(device, queue, SEED, config.format, config.width, config.height);
        Self { window, surface, config, renderer }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            (self.config.width, self.config.height) = (width, height);
            self.surface.configure(self.renderer.device(), &self.config);
            self.renderer.resize(width, height);
        }
    }

    fn draw(&mut self, sim: &Sim, t: f32) {
        use wgpu::CurrentSurfaceTexture as Frame;
        self.renderer.update(&sim.world, &sim.player);
        let frame = match self.surface.get_current_texture() {
            Frame::Success(frame) | Frame::Suboptimal(frame) => frame,
            Frame::Outdated | Frame::Lost => return self.resize(self.config.width, self.config.height),
            _ => return,
        };
        let view = frame.texture.create_view(&Default::default());
        self.renderer.draw(&view, &Camera::of_player(sim, t));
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

    fn input(&self) -> Input {
        let axis = |negative, positive| {
            f32::from(u8::from(self.keys.contains(&positive))) - f32::from(u8::from(self.keys.contains(&negative)))
        };
        Input {
            walk: Vec2::new(axis(KeyCode::KeyA, KeyCode::KeyD), axis(KeyCode::KeyS, KeyCode::KeyW)),
            jump: self.keys.contains(&KeyCode::Space),
            run: self.keys.contains(&KeyCode::ShiftLeft),
        }
    }

    fn frame(&mut self) {
        let now = Instant::now();
        // After a long stall, pick up from where it was instead of catching up.
        self.unsimulated += (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let input = self.input();
        while self.unsimulated >= TICK {
            self.unsimulated -= TICK;
            self.sim.tick(&input);
        }
        if let Some(screen) = &mut self.screen {
            screen.draw(&self.sim, self.unsimulated / TICK);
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
        match key {
            KeyCode::Escape => self.capture_mouse(false),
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
            self.screen = Some(Screen::open(event_loop));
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
                // Their releases would go to another window.
                self.keys.clear();
                self.capture_mouse(false);
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, .. } => self.capture_mouse(true),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    self.key(key, event.state.is_pressed(), event.repeat);
                }
            }
            WindowEvent::RedrawRequested => self.frame(),
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.mouse_captured
        {
            self.sim.player.look(x as f32 * MOUSE_SENSITIVITY, -y as f32 * MOUSE_SENSITIVITY);
        }
    }
}
