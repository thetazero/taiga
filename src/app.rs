//! The window, the input and the game loop.

use crate::audio::Audio;
use crate::book::Book;
use crate::clicks::Button;
use crate::hud;
use crate::map::Map;
use crate::menu::{Action, Menu, Page};
use crate::render::{Camera, Renderer};
use crate::settings::{self, Settings};
use crate::worlds::{self, Saver};
use crate::{LOAD_RADIUS, SEED};
use glam::Vec2;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use taiga_sim::{ChunkPos, HOTBAR, Input, Land, OFF_HAND, ON_CURSOR, Sim, TICK};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{DeviceEvent, DeviceId, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

/// Radians per unit of mouse movement, unless it's set to more or less.
const MOUSE_SENSITIVITY: f32 = 0.0022;

const SAVE_INTERVAL: Duration = Duration::from_secs(60);
/// How much faster time goes by while the player sleeps, and how long that may keep a frame, at most.
const SLEEP_SPEED: usize = 40;
const SLEEP_FRAME: Duration = Duration::from_millis(12);
/// How many pixels a touchpad scrolls for one step.
const SCROLL_STEP: f32 = 40.0;
/// How fast the view behind the main menu turns, in radians per second.
const MENU_TURN: f32 = 0.02;

pub fn run() {
    let event_loop = EventLoop::new().expect("couldn't connect to the display");
    event_loop.set_control_flow(ControlFlow::Poll);
    let settings = Settings::load(Path::new(settings::FILE));
    let mut app = App {
        settings,
        saved_settings: settings,
        sim: Sim::new(SEED, LOAD_RADIUS),
        saver: None,
        audio: Audio::new(),
        screen: None,
        keys: HashSet::new(),
        buttons: HashSet::new(),
        modifiers: ModifiersState::empty(),
        mouse_captured: false,
        scrolled: 0.0,
        mode: hud::Screen::Menu(Menu::new(Page::Main, settings)),
        book: Book::default(),
        cursor: Vec2::ZERO,
        last_save: Instant::now(),
        last_frame: Instant::now(),
        unsimulated: 0.0,
    };
    event_loop.run_app(&mut app).expect("the window failed");
}

fn couldnt_save(error: String) -> String {
    let error = format!("Couldn't save: {error}");
    eprintln!("{error}");
    error
}

/// Scroll by this much, which can be less than a step, on top of what's left over. Returns the whole steps.
fn whole_steps(left_over: &mut f32, by: f32) -> i32 {
    // Turning around starts over.
    if *left_over * by < 0.0 {
        *left_over = 0.0;
    }
    *left_over += by;
    let steps = left_over.trunc();
    *left_over -= steps;
    steps as i32
}

struct Screen {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
}

struct App {
    settings: Settings,
    /// As they are in the file.
    saved_settings: Settings,
    /// What's being played, or just the view behind the main menu.
    sim: Sim,
    /// Saves what's being played.
    saver: Option<Saver>,
    audio: Audio,
    screen: Option<Screen>,
    keys: HashSet<KeyCode>,
    buttons: HashSet<MouseButton>,
    /// Whether shift and so on are down, also if they were pressed before the inventory was opened.
    modifiers: ModifiersState,
    mode: hud::Screen,
    /// As it was left when the inventory was closed.
    book: Book,
    last_save: Instant,
    /// Where the mouse is, in pixels.
    cursor: Vec2,
    mouse_captured: bool,
    /// How far the mouse wheel has turned since the last whole step.
    scrolled: f32,
    last_frame: Instant,
    /// Seconds that have passed but haven't been simulated yet.
    unsimulated: f32,
}

impl Screen {
    fn open(event_loop: &ActiveEventLoop, land: &Arc<Land>) -> Self {
        let (width, height) = hud::SMALLEST;
        let attributes = Window::default_attributes()
            .with_title("taiga")
            .with_inner_size(LogicalSize::new(1280, 720))
            .with_min_inner_size(PhysicalSize::new(width, height));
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
        let renderer = Renderer::new(device, queue, land, config.format, config.width, config.height);
        Self { window, surface, config, renderer }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            (self.config.width, self.config.height) = (width, height);
            self.surface.configure(self.renderer.device(), &self.config);
            self.renderer.resize(width, height);
        }
    }

    fn draw(&mut self, sim: &Sim, mode: &mut hud::Screen, t: f32) {
        use wgpu::CurrentSurfaceTexture as Frame;
        self.renderer.update(sim);
        let frame = match self.surface.get_current_texture() {
            Frame::Success(frame) | Frame::Suboptimal(frame) => frame,
            Frame::Outdated | Frame::Lost => return self.resize(self.config.width, self.config.height),
            _ => return,
        };
        let view = frame.texture.create_view(&Default::default());
        if let hud::Screen::Menu(menu) = mode
            && menu.globe.is_some()
        {
            self.renderer.draw_globe(&view, menu);
            self.window.pre_present_notify();
            self.renderer.queue().present(frame);
            return;
        }
        let camera = Camera::of_player(
            sim,
            self.renderer.lights(),
            self.renderer.settings.field_of_view(),
            t,
            mode.is_in_world(),
        );
        let told = self.renderer.told();
        self.renderer.draw(&view, &camera, |size, view| hud::paint(sim, mode, size, view, told));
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
        captured
    }
}

impl App {
    fn capture_mouse(&mut self, capture: bool) {
        if let Some(screen) = &self.screen {
            self.mouse_captured = screen.capture_mouse(capture);
        }
    }

    fn set_mode(&mut self, mode: hud::Screen) {
        self.capture_mouse(matches!(mode, hud::Screen::Playing));
        if let hud::Screen::Inventory(open) = std::mem::replace(&mut self.mode, mode) {
            self.book = open.book;
            self.book.close();
            self.sim.clear_cursor();
            self.sim.open_chest = None;
        }
    }

    fn pause(&mut self) {
        // Their releases may go to another window.
        self.keys.clear();
        self.buttons.clear();
        if let hud::Screen::Menu(menu) = &mut self.mode {
            menu.release();
            return;
        }
        self.save();
        self.show(Page::Paused, None);
    }

    /// Open a page of the menu.
    fn show(&mut self, page: Page, error: Option<String>) {
        let mut menu = Menu::new(page, self.settings);
        menu.error = error;
        self.set_mode(hud::Screen::Menu(menu));
    }

    /// Do what's set in the menu.
    fn apply_settings(&mut self) {
        if let hud::Screen::Menu(menu) = &self.mode {
            self.settings = menu.settings;
        }
        if let Some(screen) = &mut self.screen {
            screen.renderer.settings = self.settings;
        }
    }

    /// Returns what went wrong, if something did.
    fn save_settings(&mut self) -> Option<String> {
        if self.settings == self.saved_settings {
            return None;
        }
        self.saved_settings = self.settings;
        let error = self.settings.save(Path::new(settings::FILE)).err()?;
        let error = format!("Couldn't save the settings: {error}");
        eprintln!("{error}");
        Some(error)
    }

    fn act(&mut self, action: Action, event_loop: &ActiveEventLoop) {
        match action {
            Action::Show(page) => {
                let error = self.save_settings();
                self.show(page, error);
            }
            Action::Slide(_) | Action::Seed => {}
            Action::Reseed => {
                if let hud::Screen::Menu(Menu { globe: Some(globe), .. }) = &mut self.mode {
                    globe.reseed(worlds::new_seed());
                }
            }
            Action::Create(seed) => {
                let file = worlds::unused(Path::new(worlds::FOLDER));
                self.enter(Sim::new(seed, LOAD_RADIUS), Saver::new(file, None));
                // It's a saved world from the start. If it can't be, better to know before playing it.
                if let Err(error) = self.finish_saving() {
                    self.pause();
                    self.show(Page::Paused, Some(error));
                }
            }
            Action::Load(file) => match worlds::open(&file, LOAD_RADIUS) {
                Ok((sim, saver)) => self.enter(sim, saver),
                Err(error) => self.show(Page::Load, Some(format!("Couldn't load {}: {error}", file.display()))),
            },
            Action::Resume => self.play(),
            Action::Leave => match self.finish_saving() {
                Ok(()) => {
                    self.saver = None;
                    if let Some(screen) = &mut self.screen {
                        screen.renderer.see_plainly();
                    }
                    self.show(Page::Main, None);
                }
                Err(error) => self.show(Page::Paused, Some(error)),
            },
            Action::Quit => event_loop.exit(),
        }
    }

    /// Start playing a world.
    fn enter(&mut self, sim: Sim, saver: Saver) {
        self.sim = sim;
        self.saver = Some(saver);
        self.last_save = Instant::now();
        self.unsimulated = 0.0;
        self.last_frame = Instant::now();
        if let Some(screen) = &mut self.screen {
            screen.renderer.change_world(&self.sim.world.land);
        }
        self.play();
    }

    fn play(&mut self) {
        self.set_mode(hud::Screen::Playing);
    }

    /// Stop what the player is doing, for what's opened over it. Returns where the cursor is now: in the middle.
    fn let_go(&mut self) -> Vec2 {
        self.sim.hands.lower();
        // Or they'd still be held down afterwards.
        self.keys.clear();
        self.buttons.clear();
        let Some(Screen { window, config, .. }) = &self.screen else { return Vec2::ZERO };
        let cursor = Vec2::new(config.width as f32, config.height as f32) / 2.0;
        // Where the system can't do this, the cursor is wherever it was left.
        let _ = window.set_cursor_position(PhysicalPosition::new(cursor.x, cursor.y));
        cursor
    }

    fn open_inventory(&mut self) {
        let cursor = self.let_go();
        let book = std::mem::take(&mut self.book);
        let chest = self.sim.open_chest.is_some();
        self.set_mode(hud::Screen::Inventory(hud::Open { book, cursor, chest, ..Default::default() }));
    }

    fn open_map(&mut self) {
        let cursor = self.let_go();
        self.set_mode(hud::Screen::Map(Map::new(self.sim.player.pos, cursor)));
    }

    fn layout(&self) -> Option<hud::Layout> {
        let layout = self.screen.as_ref().map(|s| hud::Layout::new((s.config.width, s.config.height)))?;
        Some(hud::Layout { chest: self.sim.open_chest.is_some(), ..layout })
    }

    /// Save what's being played, if anything is. That goes on in the background.
    fn save(&mut self) {
        self.last_save = Instant::now();
        if let Some(saver) = &mut self.saver {
            saver.start(&mut self.sim);
        }
    }

    /// The same, but wait for it.
    fn finish_saving(&mut self) -> Result<(), String> {
        let Some(saver) = &mut self.saver else { return Ok(()) };
        saver.finish(&mut self.sim).map_err(couldnt_save)
    }

    /// See how saving in the background is going.
    fn watch_saving(&mut self) {
        let saved = self.saver.as_mut().and_then(|saver| saver.poll(&mut self.sim));
        let Some(Err(error)) = saved else { return };
        let error = couldnt_save(error);
        // Otherwise, pausing or leaving will say so.
        if let hud::Screen::Menu(menu) = &mut self.mode
            && menu.page() == Page::Paused
        {
            menu.error = Some(error);
        }
    }

    /// Down the recipes, right along the hotbar, or out of the map.
    fn scroll(&mut self, by: i32) {
        let layout = self.layout();
        match &mut self.mode {
            hud::Screen::Inventory(open) => {
                if let Some(layout) = layout.filter(|l| !l.chest) {
                    open.book.scroll(&layout, by);
                }
            }
            hud::Screen::Map(map) => {
                if let Some(layout) = layout {
                    map.zoom(&layout, by);
                }
            }
            hud::Screen::Menu(menu) => {
                menu.scroll(by);
                // There's another world under the cursor now.
                self.point();
            }
            hud::Screen::Playing => self.sim.inventory.scroll(by),
        }
    }

    /// Returns whether the key was for the recipe book's search bar, the name of a waypoint, or the seed of a new world.
    fn type_key(&mut self, event: &KeyEvent) -> bool {
        if let hud::Screen::Menu(menu) = &mut self.mode {
            return event.state.is_pressed()
                && match &event.logical_key {
                    Key::Named(NamedKey::Backspace) => menu.erase(),
                    _ => event.text.as_ref().is_some_and(|text| menu.type_in(text)),
                };
        }
        if let hud::Screen::Map(map) = &mut self.mode {
            if !map.is_editing() || !event.state.is_pressed() {
                return false;
            }
            match &event.logical_key {
                Key::Named(NamedKey::Backspace) => map.erase(&mut self.sim),
                Key::Named(NamedKey::Enter | NamedKey::Escape) => map.stop_editing(),
                _ => return event.text.as_ref().is_some_and(|text| map.type_in(&mut self.sim, text)),
            }
            return true;
        }
        let hud::Screen::Inventory(open) = &mut self.mode else { return false };
        if !open.book.is_typing() || !event.state.is_pressed() {
            return false;
        }
        match &event.logical_key {
            Key::Named(NamedKey::Backspace) => open.book.erase(),
            Key::Named(NamedKey::Enter) => open.book.stop_typing(),
            _ => return event.text.as_ref().is_some_and(|text| open.book.type_in(text)),
        }
        true
    }

    /// Select what the mouse is on in the menu. Returns whether it's on something.
    fn point(&mut self) -> bool {
        let (hud::Screen::Menu(menu), Some(screen)) = (&mut self.mode, &self.screen) else { return false };
        menu.point(self.cursor, (screen.config.width, screen.config.height))
    }

    fn move_cursor(&mut self, to: Vec2) {
        self.cursor = to;
        self.point();
        self.apply_settings();
        let layout = self.layout();
        match &mut self.mode {
            hud::Screen::Inventory(open) => {
                open.cursor = to;
                if let Some(layout) = layout {
                    self.sim.with_chest(|sim| open.clicks.drag_to(&sim.inventory, layout.slot_at(to)));
                }
            }
            hud::Screen::Map(map) => {
                if let Some(layout) = layout {
                    map.move_cursor(&layout, to);
                }
            }
            _ => {}
        }
    }

    /// See `Clicks`. With an empty cursor, the recipe book can be clicked too.
    fn click_inventory(&mut self, button: Button, pressed: bool) {
        let layout = self.layout();
        let (hud::Screen::Inventory(open), Some(layout)) = (&mut self.mode, layout) else { return };
        let slot = layout.slot_at(open.cursor);
        if !pressed {
            // Clicking outside throws what the cursor holds: all of it, or with the right button, one.
            if open.clicks.is_idle(button) && layout.is_outside(open.cursor) {
                self.sim.throw_from(ON_CURSOR, button == Button::Left);
            }
            return self.sim.with_chest(|sim| open.clicks.release(&mut sim.inventory, button, slot));
        }
        let was_empty = self.sim.inventory.on_cursor().is_none();
        let shift = self.modifiers.shift_key();
        self.sim.with_chest(|sim| open.clicks.press(&mut sim.inventory, button, slot, shift, Instant::now()));
        if was_empty
            && !layout.chest
            && button == Button::Left
            && let Some(recipe) = open.book.click(&layout, open.cursor)
        {
            if shift {
                self.sim.inventory.craft_all(recipe);
            } else {
                self.sim.inventory.craft(recipe);
            }
        }
    }

    fn click_map(&mut self, pressed: bool) {
        let layout = self.layout();
        let (hud::Screen::Map(map), Some(layout)) = (&mut self.mode, layout) else { return };
        if pressed {
            if !map.press_editor(&layout, &mut self.sim) {
                map.press();
            }
        } else if map.release() {
            map.mark(&layout, &mut self.sim);
        }
    }

    /// The slot that's pointed at in the open inventory, if the cursor holds nothing.
    fn pointed_at(&self) -> Option<usize> {
        let hud::Screen::Inventory(open) = &self.mode else { return None };
        self.layout()?.slot_at(open.cursor).filter(|_| self.sim.inventory.on_cursor().is_none())
    }

    /// One of the keys 1 to 0: take that in hand, or exchange what's pointed at in the inventory with it.
    fn digit(&mut self, i: usize) {
        if let Some(from) = self.pointed_at() {
            self.sim.with_chest(|sim| sim.inventory.swap(from, i));
        } else if self.sim.inventory.on_cursor().is_none() {
            self.sim.inventory.select(i);
        }
    }

    /// Exchange what's in the two hands, or with the inventory open, put what's pointed at in the off-hand.
    fn swap_hands(&mut self) {
        if let Some(from) = self.pointed_at() {
            self.sim.with_chest(|sim| sim.inventory.swap(from, OFF_HAND));
        } else if matches!(self.mode, hud::Screen::Playing) {
            self.sim.inventory.swap_hands();
        }
    }

    /// Throw what's in hand, or with the inventory open, what's pointed at: one, or with Ctrl, all of it.
    fn throw(&mut self) {
        let all = self.modifiers.control_key();
        if let Some(slot) = self.pointed_at() {
            self.sim.with_chest(|sim| sim.throw_from(slot, all));
        } else if matches!(self.mode, hud::Screen::Playing) {
            self.sim.throw(all);
        }
    }

    fn click(&mut self, button: MouseButton, pressed: bool, event_loop: &ActiveEventLoop) {
        if !pressed {
            self.buttons.remove(&button);
        }
        let on_button = pressed && button == MouseButton::Left && self.point();
        let window = self.screen.as_ref().map_or((1, 1), |s| (s.config.width, s.config.height));
        if let hud::Screen::Menu(menu) = &mut self.mode
            && button == MouseButton::Left
        {
            if on_button {
                menu.press(self.cursor, window);
            } else if pressed {
                menu.grab(self.cursor);
            } else {
                menu.release();
            }
            self.apply_settings();
        }
        match &self.mode {
            hud::Screen::Menu(menu) if on_button => self.act(menu.selected(), event_loop),
            hud::Screen::Inventory(_) if button == MouseButton::Left => self.click_inventory(Button::Left, pressed),
            hud::Screen::Inventory(_) if button == MouseButton::Right => self.click_inventory(Button::Right, pressed),
            hud::Screen::Map(_) if button == MouseButton::Left => self.click_map(pressed),
            hud::Screen::Playing if pressed && button == MouseButton::Middle => self.sim.pick_block(),
            hud::Screen::Playing if pressed => {
                self.buttons.insert(button);
            }
            _ => {}
        }
    }

    fn input(&self) -> Input {
        if !matches!(self.mode, hud::Screen::Playing) {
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
        let in_menu = matches!(self.mode, hud::Screen::Menu(_));
        let is_open = matches!(self.mode, hud::Screen::Inventory(_) | hud::Screen::Map(_));
        if (self.sim.death.is_some() || self.sim.won) && is_open {
            self.play();
        }
        let now = Instant::now();
        // After a long stall, pick up from where it was instead of catching up.
        let passed = (now - self.last_frame).as_secs_f32().min(0.1);
        self.unsimulated += passed;
        if self.saver.is_none() {
            self.sim.player.look(passed * MENU_TURN, 0.0);
        }
        if let hud::Screen::Menu(Menu { globe: Some(globe), .. }) = &mut self.mode {
            globe.pass(passed);
        }
        self.last_frame = now;
        let input = self.input();
        while self.unsimulated >= TICK {
            self.unsimulated -= TICK;
            if in_menu {
                self.sim.hold_still();
                self.sim.world.stream(ChunkPos::containing(self.sim.player.pos));
            } else {
                self.sim.tick(&input);
                self.audio.play(&self.sim);
                for _ in 1..SLEEP_SPEED {
                    if self.sim.sleep.is_none() || now.elapsed() > SLEEP_FRAME {
                        break;
                    }
                    self.sim.tick(&input);
                    // Asleep, it would all be heard at once.
                    if self.sim.sleep.is_none() {
                        self.audio.play(&self.sim);
                    }
                }
            }
        }
        // The player opened a chest, or it's gone.
        match &self.mode {
            hud::Screen::Playing if self.sim.open_chest.is_some() => self.open_inventory(),
            hud::Screen::Inventory(open) if open.chest && self.sim.open_chest.is_none() => self.play(),
            _ => {}
        }
        self.audio.update(&self.sim, if in_menu { 0.0 } else { self.settings.volume() });
        self.watch_saving();
        if !in_menu && self.last_save.elapsed() > SAVE_INTERVAL {
            self.save();
        }
        let layout = self.layout();
        if let (hud::Screen::Inventory(open), Some(layout)) = (&mut self.mode, layout) {
            open.book.update(&self.sim.inventory, &layout, open.cursor);
        }
        if let Some(screen) = &mut self.screen {
            if let hud::Screen::Map(map) = &mut self.mode {
                screen.renderer.update_map(map, self.sim.time);
            } else if self.saver.is_some() {
                screen.renderer.prepare_map(self.sim.player.pos, self.sim.time);
            }
            screen.draw(&self.sim, &mut self.mode, self.unsimulated / TICK);
            screen.window.request_redraw();
        }
    }

    fn key(&mut self, key: KeyCode, pressed: bool, repeat: bool, event_loop: &ActiveEventLoop) {
        if !pressed {
            self.keys.remove(&key);
            return;
        }
        use KeyCode::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, KeyA, KeyD, KeyS, KeyW};
        let moves = [KeyW, KeyA, KeyS, KeyD, ArrowUp, ArrowLeft, ArrowDown, ArrowRight].contains(&key)
            && matches!(self.mode, hud::Screen::Menu(_));
        // But to keep throwing, or moving through a menu.
        if repeat && key != KeyCode::KeyQ && !moves {
            return;
        }
        if key == KeyCode::F11 {
            if let Some(Screen { window, .. }) = &self.screen {
                let to = window.fullscreen().is_none().then_some(Fullscreen::Borderless(None));
                window.set_fullscreen(to);
            }
            return;
        }
        if let hud::Screen::Menu(menu) = &mut self.mode {
            let action = match key {
                KeyCode::KeyW | KeyCode::ArrowUp => {
                    menu.step(-1);
                    None
                }
                KeyCode::KeyS | KeyCode::ArrowDown => {
                    menu.step(1);
                    None
                }
                KeyCode::KeyA | KeyCode::ArrowLeft => {
                    menu.slide(-1);
                    None
                }
                KeyCode::KeyD | KeyCode::ArrowRight => {
                    menu.slide(1);
                    None
                }
                KeyCode::Enter | KeyCode::NumpadEnter => Some(menu.selected()),
                KeyCode::Escape => menu.back(),
                _ => None,
            };
            self.apply_settings();
            if let Some(action) = action {
                self.act(action, event_loop);
            }
            return;
        }
        let digits: [_; HOTBAR] = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
            KeyCode::Digit0,
        ];
        let open = matches!(self.mode, hud::Screen::Inventory(_));
        let on_map = matches!(self.mode, hud::Screen::Map(_));
        let can_open = self.sim.death.is_none() && !self.sim.won && self.sim.sleep.is_none();
        match key {
            KeyCode::Escape | KeyCode::KeyM if on_map => self.play(),
            // The rest would be unseen.
            _ if on_map => {}
            KeyCode::KeyM if !open && can_open => self.open_map(),
            KeyCode::Escape | KeyCode::KeyE if open => self.play(),
            KeyCode::Escape => self.pause(),
            KeyCode::Enter | KeyCode::NumpadEnter if self.sim.death.is_some() => self.sim.respawn(),
            KeyCode::Enter | KeyCode::NumpadEnter if self.sim.won => self.sim.carry_on(),
            KeyCode::KeyT => {
                if let Some(Screen { renderer, .. }) = &mut self.screen {
                    let on = !renderer.thermal.on;
                    renderer.see_plainly();
                    renderer.thermal.on = on;
                }
            }
            KeyCode::KeyG => {
                if let Some(Screen { renderer, .. }) = &mut self.screen {
                    let on = !renderer.stress.on;
                    renderer.see_plainly();
                    renderer.stress.on = on;
                }
            }
            KeyCode::KeyR => {
                if let Some(Screen { renderer, .. }) = &mut self.screen {
                    let on = !renderer.flow.on;
                    renderer.see_plainly();
                    renderer.flow.on = on;
                }
            }
            KeyCode::KeyE if can_open => self.open_inventory(),
            KeyCode::KeyF => self.swap_hands(),
            KeyCode::KeyQ => self.throw(),
            _ if digits.contains(&key) => {
                let i = digits.iter().position(|&d| d == key).expect("it's in there");
                self.digit(i);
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
            self.screen = Some(Screen::open(event_loop, &self.sim.world.land));
            self.apply_settings();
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
            WindowEvent::CursorMoved { position, .. } => {
                self.move_cursor(Vec2::new(position.x as f32, position.y as f32));
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::MouseInput { state, button, .. } => self.click(button, state.is_pressed(), event_loop),
            WindowEvent::MouseWheel { delta, .. } => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / SCROLL_STEP,
                };
                let steps = whole_steps(&mut self.scrolled, up);
                if steps != 0 {
                    self.scroll(-steps);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if !self.type_key(&event)
                    && let PhysicalKey::Code(key) = event.physical_key
                {
                    self.key(key, event.state.is_pressed(), event.repeat, event_loop);
                }
            }
            WindowEvent::RedrawRequested => self.frame(),
            _ => {}
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        // It has printed what went wrong, if anything did.
        let _ = self.finish_saving();
        self.save_settings();
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.mouse_captured
            && matches!(self.mode, hud::Screen::Playing)
            && self.sim.death.is_none()
            && self.sim.sleep.is_none()
        {
            let turn = MOUSE_SENSITIVITY * self.settings.mouse();
            self.sim.player.look(x as f32 * turn, -y as f32 * turn);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_scrolls_add_up() {
        let mut left_over = 0.0;
        let steps: i32 = (0..8).map(|_| whole_steps(&mut left_over, 0.125)).sum();
        assert_eq!((steps, left_over), (1, 0.0));
        assert_eq!(whole_steps(&mut left_over, -2.5), -2);
        assert_eq!(whole_steps(&mut left_over, 0.75), 0);
        assert_eq!(whole_steps(&mut left_over, 0.25), 1);
    }
}
