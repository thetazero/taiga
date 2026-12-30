//! The launcher's window, or a picture of it.

use crate::app::App;
#[cfg(target_os = "linux")]
use crate::applications;
use egui::{Context, FullOutput, RawInput, ViewportCommand, ViewportId};
use std::sync::Arc;
use std::time::{Duration, Instant};
use taiga_say::say;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Icon, Window, WindowAttributes, WindowId};

pub const SIZE: [f32; 2] = [1080.0, 700.0];
const LEAST_SIZE: [f32; 2] = [760.0, 480.0];
/// Whether the launcher draws the buttons that close the window and so on, and is moved and resized by what's in it. A Mac
/// puts its own on top of what's drawn.
pub const HAS_OWN_BUTTONS: bool = cfg!(not(target_os = "macos"));

/// What draws: the graphics card, or what the system has in place of one.
struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: egui_wgpu::Renderer,
}

struct Shown {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    painter: Painter,
    input: egui_winit::State,
}

struct Launcher {
    context: Context,
    app: App,
    shown: Option<Shown>,
    /// When it has to be drawn again, if nothing happens before.
    next: Option<Instant>,
}

/// How often to look what there is to do. Nothing says so while the window is hidden.
const LOOKS: Duration = Duration::from_millis(200);

/// And while nothing is going on.
const RARELY_LOOKS: Duration = Duration::from_secs(30);

/// How long a picture waits for what moves.
const SETTLES: Duration = Duration::from_millis(700);

/// Something has to be drawn again.
struct Changed;

pub fn run(context: Context, app: App) -> Result<(), String> {
    let events = EventLoop::<Changed>::with_user_event().build().map_err(|error| error.to_string())?;
    let changed = events.create_proxy();
    context.set_request_repaint_callback(move |repaint| {
        // Later ones are asked for by what a frame returns.
        if repaint.delay.is_zero() {
            let _ = changed.send_event(Changed);
        }
    });
    let mut launcher = Launcher { context, app, shown: None, next: None };
    events.run_app(&mut launcher).map_err(|error| error.to_string())
}

impl Launcher {
    fn open(&mut self, events: &ActiveEventLoop) -> Result<Shown, String> {
        let icon = image::load_from_memory(include_bytes!("../icon.png")).expect("it's a picture").into_rgba8();
        let (width, height) = icon.dimensions();
        let look = Window::default_attributes()
            .with_title("Taiga Launcher")
            .with_window_icon(Icon::from_rgba(icon.into_raw(), width, height).ok())
            .with_inner_size(LogicalSize::new(SIZE[0], SIZE[1]))
            .with_min_inner_size(LogicalSize::new(LEAST_SIZE[0], LEAST_SIZE[1]));
        let look = without_border(look);
        // The desktop finds the application, and its icon, by this name. It counts on Wayland, too.
        #[cfg(target_os = "linux")]
        let look =
            winit::platform::x11::WindowAttributesExtX11::with_name(look, applications::NAME, applications::NAME);
        let window = Arc::new(events.create_window(look).map_err(|error| error.to_string())?);
        let display = Box::new(events.owned_display_handle());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(display));
        let surface = instance.create_surface(window.clone()).map_err(|error| error.to_string())?;
        let adapter = find_adapter(&instance, Some(&surface))?;
        let size = window.inner_size();
        let config = surface.get_default_config(&adapter, size.width.max(1), size.height.max(1));
        let mut config = config.ok_or("the graphics card can't draw to the window")?;
        if is_software(&adapter) {
            self.app.stand_still();
        }
        // egui mixes colors as they are, not as light.
        let formats = surface.get_capabilities(&adapter).formats;
        config.format = formats.into_iter().find(|format| !format.is_srgb()).unwrap_or(config.format);
        config.present_mode = wgpu::PresentMode::AutoVsync;
        let painter = Painter::new(&adapter, config.format)?;
        surface.configure(&painter.device, &config);
        let (scale, most) = (window.scale_factor() as f32, painter.longest());
        let input =
            egui_winit::State::new(self.context.clone(), ViewportId::ROOT, &window, Some(scale), None, Some(most));
        Ok(Shown { window, surface, config, painter, input })
    }

    fn draw(&mut self) {
        self.next = None;
        let Some(Shown { window, surface, config, painter, input }) = &mut self.shown else { return };
        let size = window.inner_size();
        // It has none while it's minimized.
        if size.width == 0 || size.height == 0 {
            return;
        }
        if (config.width, config.height) != (size.width, size.height) {
            (config.width, config.height) = (size.width, size.height);
            surface.configure(&painter.device, config);
        }
        let texture = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&painter.device, config);
                window.request_redraw();
                return;
            }
            // Such as while the window is hidden.
            _ => {
                self.next = Some(Instant::now() + LOOKS);
                return;
            }
        };
        let mut asked = input.take_egui_input(window);
        asked.viewports.entry(ViewportId::ROOT).or_default().maximized = Some(window.is_maximized());
        let view = texture.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let output = painter.frame(&self.context, &mut self.app, asked, &view, [size.width, size.height]);
        window.pre_present_notify();
        painter.queue.present(texture);
        let (mut next, mut told) = (Duration::MAX, egui::ViewportInfo::default());
        if let Some(view) = output.viewport_output.get(&ViewportId::ROOT) {
            next = view.repaint_delay;
            let takes_mouse = |command: &ViewportCommand| {
                matches!(command, ViewportCommand::StartDrag | ViewportCommand::BeginResize(_))
            };
            let at = self.context.input(|input| input.pointer.interact_pos());
            if let Some(at) = at.filter(|_| view.commands.iter().any(takes_mouse)) {
                input.egui_input_mut().events.extend(released(at));
                window.request_redraw();
            }
            let commands = view.commands.iter().cloned();
            egui_winit::process_viewport_commands(&self.context, &mut told, commands, window, &mut Vec::new());
        }
        input.handle_platform_output(window, output.platform_output);
        if next.is_zero() {
            window.request_redraw();
        } else {
            self.next = Instant::now().checked_add(next);
        }
        self.app.was_shown();
        if told.close_requested() {
            self.close();
        }
    }

    /// Close the window. It ends once there's nothing left to do, such as to stop a newer launcher that's starting.
    fn close(&mut self) {
        self.app.close();
        (self.shown, self.next) = (None, None);
    }
}

/// The desktop has the mouse while it moves or resizes the window, and may not tell when it's released. Otherwise it would
/// look as if it was still held afterwards.
pub fn released(pos: egui::Pos2) -> [egui::Event; 2] {
    let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
    [egui::Event::PointerButton { pos, button, pressed: false, modifiers }, egui::Event::PointerGone]
}

/// Nothing around the picture, but for what the system does to tell windows apart.
fn without_border(look: WindowAttributes) -> WindowAttributes {
    #[cfg(target_os = "macos")]
    let look = {
        use winit::platform::macos::WindowAttributesExtMacOS;
        look.with_titlebar_transparent(true).with_title_hidden(true).with_fullsize_content_view(true)
    };
    #[cfg(windows)]
    let look = winit::platform::windows::WindowAttributesExtWindows::with_undecorated_shadow(look, true);
    look.with_decorations(!HAS_OWN_BUTTONS)
}

/// Nothing here needs much of a graphics card, so it's the one that takes the least power.
fn find_adapter(instance: &wgpu::Instance, surface: Option<&wgpu::Surface>) -> Result<wgpu::Adapter, String> {
    let options = wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: surface,
        ..Default::default()
    };
    pollster::block_on(instance.request_adapter(&options)).map_err(|error| error.to_string())
}

/// Whether the processor does the work, as there's no graphics card.
fn is_software(adapter: &wgpu::Adapter) -> bool {
    adapter.get_info().device_type == wgpu::DeviceType::Cpu
}

impl Painter {
    fn new(adapter: &wgpu::Adapter, format: wgpu::TextureFormat) -> Result<Self, String> {
        let asked = wgpu::DeviceDescriptor {
            // As it has them, also if that's less than usual, as in place of a graphics card.
            required_limits: adapter.limits(),
            ..Default::default()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&asked)).map_err(|error| error.to_string())?;
        let renderer = egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());
        Ok(Self { device, queue, renderer })
    }

    /// The longest side of a picture that it can draw.
    fn longest(&self) -> usize {
        self.device.limits().max_texture_dimension_2d as usize
    }

    fn frame(
        &mut self,
        context: &Context,
        app: &mut App,
        input: RawInput,
        to: &wgpu::TextureView,
        size: [u32; 2],
    ) -> FullOutput {
        let mut output = context.run_ui(input, |ui| app.show(ui));
        let mut changes = std::mem::take(&mut output.textures_delta);
        for (id, parts) in &changes.set {
            for part in parts {
                self.renderer.update_texture(&self.device, &self.queue, *id, part);
            }
        }
        let scale = output.pixels_per_point;
        let shapes = context.tessellate(std::mem::take(&mut output.shapes), scale);
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: scale };
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut commands = self.renderer.update_buffers(&self.device, &self.queue, &mut encoder, &shapes, &screen);
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: to,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        self.renderer.render(&mut pass.forget_lifetime(), &shapes, &screen);
        commands.push(encoder.finish());
        self.queue.submit(commands);
        for id in &changes.free {
            self.renderer.free_texture(id);
        }
        // It wants to know that nothing was forgotten.
        changes.clear();
        output
    }

    /// What was drawn, line by line.
    fn read(&self, texture: &wgpu::Texture) -> Result<image::RgbImage, String> {
        let (width, height) = (texture.width(), texture.height());
        // Lines have to start at a multiple of this.
        let line = (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(line) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(line), rows_per_image: None },
            },
            texture.size(),
        );
        self.queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |read| read.expect("couldn't read the picture back"));
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|error| error.to_string())?;
        let bytes = buffer.get_mapped_range(..).map_err(|error| error.to_string())?;
        Ok(image::RgbImage::from_fn(width, height, |x, y| {
            let at = (y * line + 4 * x) as usize;
            image::Rgb([bytes[at], bytes[at + 1], bytes[at + 2]])
        }))
    }
}

/// Without a window or somewhere to draw there's nothing to do.
fn or_quit<T>(done: Result<T, String>) -> T {
    done.unwrap_or_else(|error| {
        say!("The window failed: {error}");
        std::process::exit(1)
    })
}

impl ApplicationHandler<Changed> for Launcher {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.shown.is_none() && !self.app.has_played() {
            let shown = or_quit(self.open(events));
            shown.window.request_redraw();
            self.shown = Some(shown);
            self.app.was_opened();
        }
    }

    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        let is_time = matches!(cause, StartCause::ResumeTimeReached { .. });
        if is_time && self.next.is_some_and(|next| next <= Instant::now()) {
            self.next = None;
            if let Some(shown) = &self.shown {
                shown.window.request_redraw();
            }
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let has_news = self.app.go_on();
        if self.app.is_done() {
            return events.exit();
        }
        if self.app.has_played() {
            // It's closed, but something is still on its way.
            (self.shown, self.next) = (None, None);
        }
        if let Some(shown) = self.shown.as_ref().filter(|_| has_news) {
            shown.window.request_redraw();
        }
        let looks = Instant::now() + if self.app.is_restless() { LOOKS } else { RARELY_LOOKS };
        events.set_control_flow(ControlFlow::WaitUntil(self.next.map_or(looks, |next| next.min(looks))));
    }

    fn user_event(&mut self, _: &ActiveEventLoop, _: Changed) {
        if let Some(shown) = &self.shown {
            shown.window.request_redraw();
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(Shown { window, input, .. }) = &mut self.shown else { return };
        match event {
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::CloseRequested => self.close(),
            event => {
                if input.on_window_event(window, &event).repaint || matches!(event, WindowEvent::Resized(_)) {
                    window.request_redraw();
                }
            }
        }
    }
}

/// Draw it without a window, once there's nothing left to wait for, after clicking at each of these places.
pub fn picture(
    context: &Context,
    app: &mut App,
    size: [f32; 2],
    scale: f32,
    clicks: &[egui::Pos2],
) -> Result<image::RgbImage, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut painter = Painter::new(&find_adapter(&instance, None)?, format)?;
    let [width, height] = size.map(|side| (side * scale) as u32);
    let texture = painter.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let started = Instant::now();
    app.was_opened();
    let mut clicks = clicks.iter();
    let (mut quiet_since, mut quiet) = (started, 0);
    let mut events = Vec::new();
    while !app.is_done() {
        let mut input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into())),
            time: Some(started.elapsed().as_secs_f64()),
            events: std::mem::take(&mut events),
            max_texture_side: Some(painter.longest()),
            // So that the pictures don't move on.
            focused: false,
            ..RawInput::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        let asked = Instant::now();
        painter.frame(context, app, input, &view, [width, height]);
        // Otherwise they pile up where they take long.
        painter.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|error| error.to_string())?;
        app.was_shown();
        app.go_on();
        quiet += 1;
        if app.is_waiting() {
            (quiet_since, quiet) = (Instant::now(), 0);
        }
        // What a click does is only drawn in the frames after it.
        if quiet > 3 && asked > quiet_since + SETTLES {
            let Some(&pos) = clicks.next() else { break };
            (quiet_since, quiet) = (Instant::now(), 0);
            let press = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            events = vec![egui::Event::PointerMoved(pos), press(true), press(false)];
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    painter.read(&texture)
}
