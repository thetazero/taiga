//! The window, the input and the game loop.

use crate::SEED;
use crate::audio::{AFTER, Audio};
use crate::book::{Book, Topic};
use crate::chat::Chat;
use crate::clicks::Button;
use crate::command::{Command, Does};
use crate::controls::{self, Hold, On, Once, Presses, Source};
use crate::feats;
use crate::gpu_times::GpuTimes;
use crate::graphics::Graphics;
use crate::hud;
use crate::keys;
use crate::laps::{self, Laps, Part};
use crate::map::Map;
use crate::menu::{self, Menu, Page};
use crate::pace::Pace;
use crate::perspective::Perspective;
use crate::render::Renderer;
use crate::servers::{self, Server};
use crate::settings::{self, Identity, Settings};
use crate::sight::Sight;
use crate::signs::Writing;
use crate::trial::{self, Trial};
use glam::{IVec3, Vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};
use taiga_say::say;
use taiga_sim::character::type_name;
use taiga_sim::chat::type_message;
use taiga_sim::player::FASTEST_FLIGHT;
use taiga_sim::server::Start;
use taiga_sim::{
    Action, Character, Client, Input, Key as PlayerKey, LOAD_RADIUS, Land, Lookout, Move, NOT_LISTED, OFF_HAND,
    ON_CURSOR, Refusal, Sim, UNNAMED, Wait,
};
use taiga_sim::{Store, crash, kept, worlds};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{DeviceEvent, DeviceId, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, NamedKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

/// Radians per unit of mouse movement, unless it's set to more or less.
const MOUSE_SENSITIVITY: f32 = 0.0022;
/// How fast spectators fly at first and at least, in blocks a second, and how much faster with each step of the wheel.
const FLIGHT: f32 = 25.0;
const SLOWEST_FLIGHT: f32 = 2.0;
const FASTER: f32 = 1.25;

/// How many pixels a touchpad scrolls for one step.
const SCROLL_STEP: f32 = 40.0;
/// How fast the view behind the main menu turns, in radians per second.
const MENU_TURN: f32 = 0.02;

/// Play, from the main menu, or in this world right away.
pub fn run(world: Option<&Path>) {
    // Before it goes to another folder.
    let world = world.map(|file| std::path::absolute(file).expect("it's the name of a file"));
    kept::go_there();
    crash::report_to(crash::FOLDER.into(), "taiga");
    let event_loop = EventLoop::new().expect("couldn't connect to the display");
    event_loop.set_control_flow(ControlFlow::Poll);
    let settings = Settings::load(Path::new(settings::FILE));
    let mut app = App::new(settings, Identity::load(), Audio::new(), Start::Unsaved(SEED), LOAD_RADIUS);
    if let Some(file) = world
        && let Err(error) = app.start(Start::Load(file.clone()))
    {
        say!("couldn't open {}: {error}", file.display());
        std::process::exit(1);
    }
    if app.joining.is_none() {
        if let Some(report) = crash::take_new(Path::new(crash::FOLDER)) {
            app.show(Page::Crashed, None);
            if let hud::Screen::Menu(menu) = &mut app.mode {
                menu.report = report;
            }
        } else if app.identity.character.is_none() {
            app.show(Page::Character { paused: false }, None);
        }
    }
    event_loop.run_app(&mut app).expect("the window failed");
}

/// Join a server in a window, play there by itself for a while, and tell how long frames took. Nothing that's the player's
/// is touched.
pub fn try_out(options: trial::Options, settings: Settings) {
    if let Some(file) = options.key.as_ref().filter(|file| !file.is_file()) {
        say!("there's no {}", file.display());
        std::process::exit(1);
    }
    let key = options.key.as_deref().map_or_else(PlayerKey::new, PlayerKey::load).expect("couldn't read that key");
    // Which isn't there, and nothing is written to it.
    let folder = std::env::temp_dir().join(format!("taiga-trial-{}", std::process::id()));
    let mut character = Character::default();
    character.type_in("Trial");
    let identity = Identity {
        key,
        was: UNNAMED,
        address: String::new(),
        character: Some(character),
        file: folder.join("player.txt"),
    };
    let event_loop = EventLoop::new().expect("couldn't connect to the display");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App::new(settings, identity, Audio::silent(), Start::Unsaved(SEED), LOAD_RADIUS);
    app.servers = folder.join("servers.txt");
    let (address, password) = (options.address.clone(), options.password.clone());
    app.trial = Some(Trial::new(options));
    app.join(address, password);
    event_loop.run_app(&mut app).expect("the window failed");
    let is_done = app.trial.as_ref().is_some_and(Trial::is_done);
    app.trial.iter().for_each(Trial::report);
    if !is_done {
        let why = if app.client.entities.me.death.is_some() {
            "the player died"
        } else {
            "it couldn't join, or didn't stay there"
        };
        say!("it ended early: {why}");
        std::process::exit(1);
    }
}

fn couldnt_save(error: String) -> String {
    let error = format!("Couldn't save: {error}");
    say!("{error}");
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

/// When a server opens, if it was believed to be then, and it now says that it's at `told`. What it says always comes a bit
/// late, so the earliest is right, unless its clock was changed.
fn opens_at(believed: Option<Instant>, told: Instant) -> Instant {
    believed.filter(|&at| at < told && told - at < Duration::from_secs(2)).unwrap_or(told)
}

/// For how long after what's in the menu has changed a click may still be meant for what was there before.
const TOO_SOON: Duration = Duration::from_millis(500);

/// Whether a click this long after a page of the menu was opened, and this far from where the cursor was, is the rest of a
/// double click on the page before. Something else may be there now, like a world, or the button that quits. How far is in
/// the menu's own pixels, as a screen may have many more.
fn is_double_click(after: Duration, moved: f32) -> bool {
    after < TOO_SOON && moved < 8.0
}

struct Screen {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    /// If it isn't the screen that says when a frame begins.
    pace: Option<Pace>,
    /// What the frame that's being made has taken so far.
    laps: Laps,
}

/// On the way to a world.
struct Joining {
    /// If it's elsewhere.
    to: Option<Destination>,
    /// The page to go back to if that fails, and what to say then.
    from: Page,
    failed: String,
    news: Receiver<Joined>,
}

/// A world elsewhere.
struct Destination {
    address: String,
    password: Option<String>,
    /// Whether they typed that just now, or it was saved.
    has_typed: bool,
}

/// How that goes.
enum Joined {
    /// What they wait for now.
    Waiting(Wait),
    Done(Result<Client, Refusal>),
}

/// Load a world in the background. `load` is given what to tell how far it is, which returns whether to go on.
fn load_apart(
    load: impl FnOnce(&mut dyn FnMut(Wait) -> bool) -> Result<Client, Refusal> + Send + 'static,
) -> (Receiver<Joined>, JoinHandle<()>) {
    let (joined, joining) = channel();
    let thread = std::thread::spawn(move || {
        // Once nobody listens, they've given up.
        let client = load(&mut |wait| joined.send(Joined::Waiting(wait)).is_ok());
        let _ = joined.send(Joined::Done(client));
    });
    (joining, thread)
}

struct App {
    settings: Settings,
    /// As they are in the file.
    saved_settings: Settings,
    identity: Identity,
    /// When the page of the menu was opened, and where the cursor was then.
    shown: Option<(Instant, Vec2)>,
    /// The file with the servers that they've joined.
    servers: PathBuf,
    /// Once something was copied. On Linux, that's gone once this is.
    clipboard: Option<arboard::Clipboard>,
    /// Looks for worlds that are open on this network, while they can be picked.
    lookout: Option<Lookout>,
    /// The world that the player is about to be in, once it's there.
    joining: Option<Joining>,
    /// When that opens, while they wait for it.
    opens: Option<Instant>,
    /// When it did, if they waited.
    opened: Option<Instant>,
    /// What last loaded a world here, and from which page. If it was given up on, that world's file is in use until this ends.
    loader: Option<(Page, JoinHandle<()>)>,
    /// What's being played, or just the view behind the main menu.
    client: Client,
    /// Whether it's the former, which is saved.
    is_playing: bool,
    /// What was said in it.
    chat: Chat,
    /// Whether it was told there which graphics card is used, if there's a faster one.
    has_told_card: bool,
    audio: Audio,
    screen: Option<Screen>,
    presses: Presses,
    mode: hud::Screen,
    /// As it was left when the inventory was closed.
    book: Book,
    /// Where the mouse is, in pixels.
    cursor: Vec2,
    mouse_captured: bool,
    /// How far the mouse wheel has turned since the last whole step.
    scrolled: f32,
    /// How fast the player flies when they only look around, in blocks a second.
    flies: f32,
    last_frame: Instant,
    /// If it plays by itself, to be timed.
    trial: Option<Trial>,
}

impl Screen {
    fn open(event_loop: &ActiveEventLoop, land: &Arc<Land>, trial: Option<&trial::Options>) -> Self {
        let (width, height) = hud::SMALLEST;
        let mut attributes = Window::default_attributes()
            .with_title("taiga")
            .with_inner_size(LogicalSize::new(1280, 720))
            .with_min_inner_size(PhysicalSize::new(width, height));
        if let Some(trial) = trial {
            let (width, height) = trial.size;
            attributes = attributes.with_inner_size(PhysicalSize::new(width, height));
        }
        let window = Arc::new(event_loop.create_window(attributes).expect("couldn't open a window"));
        let display = Box::new(event_loop.owned_display_handle());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(display));
        let surface = instance.create_surface(window.clone()).expect("couldn't draw to the window");
        let (adapter, device, queue) = crate::render::open_gpu(&instance, Some(&surface));
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .expect("the GPU can't draw to the window");
        let can = surface.get_capabilities(&adapter);
        config.format = can.formats.iter().copied().find(|f| f.is_srgb()).unwrap_or(config.format);
        let pace = Pace::of(&window, &can.present_modes);
        config.present_mode = if pace.is_some() { wgpu::PresentMode::Mailbox } else { wgpu::PresentMode::AutoVsync };
        surface.configure(&device, &config);
        let mut renderer = Renderer::new(device, queue, land, config.format, config.width, config.height);
        renderer.graphics = Graphics::of(&instance, &adapter);
        if trial.is_some() {
            renderer.gpu_times = GpuTimes::new(renderer.device(), renderer.queue());
            println!("on {}", renderer.graphics.card);
        }
        Self { window, surface, config, renderer, pace, laps: Laps::start() }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            (self.config.width, self.config.height) = (width, height);
            self.surface.configure(self.renderer.device(), &self.config);
            self.renderer.resize(width, height);
        }
    }

    /// Draw a frame, so many seconds after the last.
    fn draw(&mut self, client: &mut Client, mode: &mut hud::Screen, audio: &mut Audio, chat: &Chat, passed: f32) {
        use wgpu::CurrentSurfaceTexture as Frame;
        for answer in self.renderer.follow(client, passed) {
            if let hud::Screen::Map(map) = mode {
                map.learn(&answer);
            }
            if let hud::Screen::Feats(page) = mode {
                page.learn(&answer);
            }
            audio.learn(&answer, client);
        }
        if client.is_answered() {
            let mut questions = self.renderer.ask(client);
            if matches!(mode, hud::Screen::Map(_)) {
                questions.extend(Map::ASKS);
            }
            if let hud::Screen::Feats(page) = mode {
                questions.extend(page.ask());
            }
            questions.extend(audio.ask());
            client.ask(questions);
        }
        self.renderer.debug.ticks = client.ticks_per_second();
        let sim: &Sim = client;
        self.laps.done(Part::Update);
        let frame = match self.surface.get_current_texture() {
            Frame::Success(frame) | Frame::Suboptimal(frame) => frame,
            Frame::Outdated | Frame::Lost => return self.resize(self.config.width, self.config.height),
            // Such as while the window is hidden.
            _ => return self.renderer.finish_uploads(),
        };
        self.laps.done(Part::Acquire);
        let view = frame.texture.create_view(&Default::default());
        if let hud::Screen::Menu(menu) = mode
            && menu.globe.is_some()
        {
            self.renderer.draw_globe(&view, menu);
            self.notify();
            self.renderer.queue().present(frame);
            return;
        }
        let camera = self.renderer.camera(sim, client.between(), mode.is_in_world());
        self.laps.done(Part::Camera);
        self.renderer.show(&view, &camera, sim, Some(mode), chat);
        self.laps.done(Part::Draw);
        self.notify();
        self.renderer.queue().present(frame);
        self.laps.done(Part::Present);
    }

    /// Before a picture goes to the screen. On Wayland, the next frame then only begins once that's shown.
    fn notify(&self) {
        if self.pace.as_ref().is_none_or(|pace| pace.may_be_hidden(Instant::now())) {
            self.window.pre_present_notify();
        }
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
    /// At the main menu, with this world behind it.
    fn new(settings: Settings, identity: Identity, audio: Audio, behind: Start, load_radius: i32) -> Self {
        Self {
            settings,
            saved_settings: settings,
            identity,
            shown: None,
            servers: servers::file(),
            clipboard: None,
            lookout: None,
            joining: None,
            opens: None,
            opened: None,
            loader: None,
            client: Client::start(behind, load_radius, UNNAMED).expect("couldn't start a world"),
            is_playing: false,
            chat: Chat::default(),
            has_told_card: false,
            audio,
            screen: None,
            presses: Presses::default(),
            mouse_captured: false,
            scrolled: 0.0,
            flies: FLIGHT,
            mode: hud::Screen::Menu(Menu::new(Page::Main, settings)),
            book: Book::default(),
            cursor: Vec2::ZERO,
            last_frame: Instant::now(),
            trial: None,
        }
    }

    fn capture_mouse(&mut self, capture: bool) {
        if let Some(screen) = self.screen.as_ref().filter(|_| self.trial.is_none()) {
            self.mouse_captured = screen.capture_mouse(capture);
        }
    }

    fn set_mode(&mut self, mode: hud::Screen) {
        // Those are only typed.
        let types = matches!(
            mode,
            hud::Screen::Naming(_) | hud::Screen::Writing(_) | hud::Screen::Command(_) | hud::Screen::Chat(_)
        );
        self.capture_mouse(types || matches!(mode, hud::Screen::Playing));
        if let hud::Screen::Inventory(open) = std::mem::replace(&mut self.mode, mode) {
            self.book = open.book;
            self.book.close();
            self.client.act(Action::CloseInventory);
        }
    }

    fn pause(&mut self) {
        self.presses.end();
        if let hud::Screen::Menu(menu) = &mut self.mode {
            menu.release();
            return;
        }
        self.write_down();
        self.client.act(Action::LowerHands);
        self.save();
        self.show(Page::Paused, None);
    }

    /// Open a page of the menu.
    fn show(&mut self, page: Page, error: Option<String>) {
        // Going anywhere else gives up on it.
        self.joining = self.joining.take().filter(|_| matches!(page, Page::Loading { .. } | Page::Opening | Page::Out));
        self.opens = self.opens.filter(|_| page == Page::Opening);
        if page == Page::Play
            && let Some((_, loader)) = self.loader.take_if(|(from, _)| *from == Page::Play)
        {
            // Or it couldn't be told when that world was last played, and on which release. It's done within a second or so.
            let _ = loader.join();
        }
        let mut menu = Menu::new(page, self.settings);
        menu.error = error;
        let servers = self.list_servers();
        // What's listed doesn't have to be typed.
        if servers.iter().all(|server| server.address != self.identity.address) {
            menu.address = self.identity.address.clone();
        }
        if page == Page::Play {
            menu.list_servers(servers);
        }
        if let Page::Character { .. } | Page::Called { .. } = page {
            menu.character = self.identity.character.clone().unwrap_or_else(|| {
                let mut new = Character::default();
                settings::new_look(&mut new);
                new
            });
        }
        // On the way to one, it still knows what that's called.
        let is_on_the_way = matches!(
            page,
            Page::Join
                | Page::Called { .. }
                | Page::Password
                | Page::Opening
                | Page::Out
                | Page::Loading { here: false }
        );
        self.lookout = self.lookout.take().filter(|_| page == Page::Play || is_on_the_way);
        if page == Page::Play && self.lookout.is_none() {
            // Without it, they can still type an address.
            self.lookout = Lookout::new().inspect_err(|e| say!("Couldn't look for worlds nearby: {e}")).ok();
        }
        self.tell_menu(&mut menu);
        // They haven't seen it any other way.
        menu.moved = None;
        if page == Page::Play {
            menu.select_last_played();
        }
        self.shown = Some((Instant::now(), self.cursor));
        self.set_mode(hud::Screen::Menu(menu));
    }

    /// The servers that they've joined.
    fn list_servers(&self) -> Vec<Server> {
        let servers = servers::list(&self.servers);
        servers.inspect_err(|e| say!("Couldn't read the servers you've joined: {e}")).unwrap_or_default()
    }

    /// The world at this address, with the password to use there, and whether they've joined it before.
    fn destination(&self, address: String, typed: Option<String>) -> (Destination, bool) {
        let known = self.list_servers().into_iter().find(|server| server.address == address);
        let (is_known, has_typed) = (known.is_some(), typed.is_some());
        let password = typed.or(known.and_then(|server| server.password));
        (Destination { address, password, has_typed }, is_known)
    }

    /// They're let in at this one.
    fn remember(&mut self, to: Destination) {
        let nearby = self.lookout.as_mut().map(Lookout::look).unwrap_or_default();
        let name = nearby.into_iter().find(|world| world.address == to.address).map(|world| world.name);
        let server = Server { address: to.address, name, password: to.password, joined: SystemTime::now() };
        if let Err(error) = servers::remember(&self.servers, server) {
            // They can still play.
            say!("Couldn't save that server: {error}");
        }
    }

    /// Where to go instead of a page. Who has read about a crash may be new, and then says who they are first.
    fn after_crash(&self, page: Page) -> Page {
        let has_read = matches!(&self.mode, hud::Screen::Menu(menu) if menu.page() == Page::Crashed);
        if has_read && self.identity.character.is_none() { Page::Character { paused: false } } else { page }
    }

    /// Who's here may change while it's open.
    fn tell_menu(&mut self, menu: &mut Menu) {
        (menu.is_guest, menu.is_paused) = (self.client.is_guest(), self.client.can_pause());
        menu.is_joining = self.joining.is_some();
        menu.slow_card = self.screen.as_ref().map_or_else(Vec::new, |screen| screen.renderer.graphics.warning());
        menu.opens_in = self.opens.map_or(Duration::ZERO, |at| at.saturating_duration_since(Instant::now()));
        menu.joins = self.joining.as_ref().and_then(|joining| Some(joining.to.as_ref()?.address.clone()));
        if let Some(lookout) = &mut self.lookout {
            menu.list_nearby(lookout.look());
        }
        if let Some(Ok(address)) = self.client.opened() {
            menu.opened = Some(address.clone());
        }
        if menu.page() == Page::Paused && menu.error.is_none() {
            menu.error = self.client.take_open_error().map(|e| format!("Couldn't open to LAN: {e}"));
        }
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
        say!("{error}");
        Some(error)
    }

    /// Be who was made in the menu, if that's open. Returns what went wrong, if something did.
    fn save_character(&mut self) -> Option<String> {
        let hud::Screen::Menu(menu) = &self.mode else { return None };
        if !matches!(menu.page(), Page::Character { .. }) || self.identity.character.as_ref() == Some(&menu.character) {
            return None;
        }
        self.identity.character = Some(menu.character.clone());
        self.show_character();
        let error = format!("Couldn't save your character: {}", self.identity.save().err()?);
        say!("{error}");
        Some(error)
    }

    /// Have others in the world see it.
    fn show_character(&mut self) {
        if let Some(character) = self.identity.character.clone().filter(|_| self.is_playing) {
            self.client.act(Action::Become(character));
        }
    }

    fn act(&mut self, action: menu::Action, event_loop: &ActiveEventLoop) {
        match action {
            menu::Action::Show(page) => {
                let page = self.after_crash(page);
                let error = self.save_character().or(self.save_settings());
                self.show(page, error);
            }
            menu::Action::Switch(setting) => {
                if let hud::Screen::Menu(menu) = &mut self.mode {
                    menu.settings.switch(setting);
                }
                self.apply_settings();
            }
            menu::Action::Slide(_)
            | menu::Action::Name
            | menu::Action::Seed
            | menu::Action::Address
            | menu::Action::Called
            | menu::Action::Choose(_)
            | menu::Action::Password
            | menu::Action::Opened => {}
            menu::Action::Reseed => {
                if let hud::Screen::Menu(Menu { globe: Some(globe), .. }) = &mut self.mode {
                    globe.reseed(worlds::new_seed());
                }
            }
            menu::Action::NewLook => {
                if let hud::Screen::Menu(menu) = &mut self.mode {
                    settings::new_look(&mut menu.character);
                }
            }
            menu::Action::SwitchHardcore => {
                if let hud::Screen::Menu(menu) = &mut self.mode {
                    menu.rules.hardcore = !menu.rules.hardcore;
                }
            }
            menu::Action::SwitchCheats => {
                if let hud::Screen::Menu(menu) = &mut self.mode {
                    menu.rules.cheats = !menu.rules.cheats;
                }
            }
            menu::Action::SwitchAdvancements => {
                if let hud::Screen::Menu(menu) = &mut self.mode {
                    menu.rules.advancements = !menu.rules.advancements;
                }
            }
            menu::Action::Create(name, seed, rules) => {
                let file = worlds::named(Path::new(worlds::FOLDER), &name);
                if let Err(error) = file.and_then(|file| self.start(Start::New(file, seed, rules))) {
                    // With what was typed still there.
                    if let hud::Screen::Menu(menu) = &mut self.mode {
                        menu.error = Some(error);
                    }
                }
            }
            menu::Action::Load(file) => self.load(file),
            menu::Action::Ask(file) => {
                let hud::Screen::Menu(menu) = &mut self.mode else { return };
                let asked = menu.take_world(&file);
                self.show(Page::Release, None);
                if let hud::Screen::Menu(menu) = &mut self.mode {
                    menu.asked = asked;
                }
            }
            menu::Action::LoadAnyway => {
                let hud::Screen::Menu(menu) = &mut self.mode else { return };
                let Some(world) = menu.asked.take() else { return };
                if Store::check(&world.path).is_err() {
                    // It says why. A copy would be of no use.
                    return self.load(world.path);
                }
                match worlds::keep(&world) {
                    Ok(()) => self.load(world.path),
                    Err(error) => {
                        self.show(Page::Play, Some(format!("Couldn't keep a copy of {}: {error}", world.name)));
                    }
                }
            }
            menu::Action::Join => self.join_from_menu(),
            menu::Action::CopyId => {
                let id = self.identity.id_to_share();
                let copied = match &id {
                    Ok(id) => self.copy(id.to_string()).map_err(|error| format!("Couldn't copy it: {error}")),
                    Err(error) => Err(format!("Couldn't save who you are: {error}")),
                };
                if let hud::Screen::Menu(menu) = &mut self.mode {
                    (menu.copied, menu.error) = (id.ok(), copied.err());
                }
            }
            menu::Action::CopyReport => {
                let hud::Screen::Menu(menu) = &self.mode else { return };
                let copied = self.copy(menu.report.clone()).map_err(|error| format!("Couldn't copy it: {error}"));
                if let hud::Screen::Menu(menu) = &mut self.mode {
                    (menu.has_copied_report, menu.error) = (copied.is_ok(), copied.err());
                }
            }
            menu::Action::Visit(address) => self.join(address, None),
            menu::Action::Forget(address) => {
                let forgotten = servers::forget(&self.servers, &address);
                self.show(Page::Play, forgotten.err().map(|error| format!("Couldn't forget it: {error}")));
                // Not another server, or pressing it twice would forget that one as well.
                if let hud::Screen::Menu(menu) = &mut self.mode {
                    menu.select(&menu::Action::Show(Page::New));
                }
            }
            menu::Action::Open => {
                if let hud::Screen::Menu(menu) = &mut self.mode {
                    menu.error = None;
                }
                self.client.open();
            }
            menu::Action::Resume => self.play(),
            menu::Action::Leave => self.leave(),
            menu::Action::Quit => event_loop.exit(),
        }
    }

    /// Have it be what's pasted next.
    fn copy(&mut self, text: String) -> Result<(), arboard::Error> {
        let clipboard = match &mut self.clipboard {
            Some(clipboard) => clipboard,
            none => none.insert(arboard::Clipboard::new()?),
        };
        clipboard.set_text(text)
    }

    /// Play in a saved world.
    fn load(&mut self, file: PathBuf) {
        if let Err(error) = self.start(Start::Load(file)) {
            self.show(Page::Play, Some(error));
        }
    }

    /// Save, and go to the main menu. What was left is still seen behind it.
    fn leave(&mut self) {
        match self.client.leave().map_err(couldnt_save) {
            Ok(()) => self.stop_playing(None),
            Err(error) => self.show(Page::Paused, Some(error)),
        }
    }

    /// Go to the main menu, and say what went wrong, if something did.
    fn stop_playing(&mut self, error: Option<String>) {
        self.is_playing = false;
        if let Some(screen) = &mut self.screen {
            screen.renderer.sight = Sight::Plain;
            screen.renderer.perspective = Perspective::First;
        }
        self.show(Page::Main, error);
    }

    /// Go to the world whose address was typed, or its password, or what others are to call the player there.
    fn join_from_menu(&mut self) {
        let hud::Screen::Menu(menu) = &self.mode else { return };
        if menu.is_joining || menu.address.is_empty() {
            return;
        }
        let address = servers::plain(&menu.address);
        match menu.page() {
            Page::Password if menu.password.is_empty() => {}
            Page::Password => {
                let password = menu.password.clone();
                self.join(address, Some(password));
            }
            Page::Called { .. } if !menu.character.is_named() => {}
            Page::Called { .. } => {
                self.identity.character = Some(menu.character.clone());
                self.join(address, None);
            }
            _ => {
                self.identity.address = address.clone();
                self.join(address, None);
            }
        }
    }

    /// Go to the world at this address, with the password that was typed, or else the one that's saved. That takes a while,
    /// and goes on in the background. Who has no name is asked for one first.
    fn join(&mut self, address: String, typed: Option<String>) {
        let hud::Screen::Menu(menu) = &mut self.mode else { return };
        if menu.is_joining {
            return;
        }
        let is_listed = matches!(menu.page(), Page::Play | Page::Called { is_listed: true });
        // Or nobody there would know who came.
        if !self.identity.character.as_ref().is_some_and(Character::is_named) {
            self.show(Page::Called { is_listed }, None);
            if let hud::Screen::Menu(menu) = &mut self.mode {
                menu.address = address;
            }
            return;
        }
        (menu.is_joining, menu.error) = (true, None);
        // Who only tries it out leaves nothing behind.
        if self.trial.is_none()
            && let Err(error) = self.identity.save()
        {
            // They'd be someone else the next time, so it's better not to go.
            (menu.is_joining, menu.error) = (false, Some(format!("Couldn't save who you are: {error}")));
            return;
        }
        let (to, is_known) = self.destination(address, typed);
        // Back to where it can be tried again.
        let from = if is_known || is_listed { Page::Play } else { Page::Join };
        let (address, password) = (to.address.clone(), to.password.clone());
        let (key, was) = (self.identity.key.clone(), self.identity.was);
        let name = self.identity.character.as_ref().map(|character| character.name.clone()).unwrap_or_default();
        password.iter().for_each(|password| crash::hide(password));
        let (news, _) =
            load_apart(move |tell| Client::join_telling(&address, &key, was, password.as_deref(), &name, tell));
        self.joining = Some(Joining { to: Some(to), from, failed: "Couldn't join".into(), news });
    }

    /// See how that's going, and whether whoever's world it is is still there.
    fn watch_friends(&mut self) {
        let mut news = self.joining.as_ref().map(|joining| joining.news.try_recv());
        while let Some(Ok(Joined::Waiting(wait))) = news {
            let here = self.joining.as_ref().is_some_and(|joining| joining.to.is_none());
            let is_out = matches!(&self.mode, hud::Screen::Menu(menu) if menu.page() == Page::Out);
            let page = match wait {
                Wait::Out(_) => Page::Out,
                Wait::Returns if is_out => Page::Out,
                Wait::Opens(..) | Wait::Returns => Page::Opening,
                Wait::Loads(_) => Page::Loading { here },
            };
            let shown = if let hud::Screen::Menu(menu) = &self.mode { Some(menu.page()) } else { None };
            if shown != Some(page) {
                // Not for those who are still out.
                if shown == Some(Page::Opening) && page != Page::Out {
                    self.audio.open();
                    self.opened = Some(Instant::now());
                }
                self.show(page, None);
            }
            if let hud::Screen::Menu(menu) = &mut self.mode {
                menu.is_returning = wait == Wait::Returns;
                match wait {
                    Wait::Returns => {}
                    Wait::Out(left) => menu.back = Some(Instant::now() + left),
                    Wait::Opens(left, crowd) => {
                        menu.crowd = crowd;
                        self.opens = Some(opens_at(self.opens, Instant::now() + left));
                    }
                    Wait::Loads(part) => menu.loaded = part,
                }
            }
            news = self.joining.as_ref().map(|joining| joining.news.try_recv());
        }
        match news {
            None | Some(Err(TryRecvError::Empty) | Ok(Joined::Waiting(_))) => {}
            Some(Ok(Joined::Done(Ok(client)))) => {
                let is_new = self.joining.as_ref().is_some_and(|joining| joining.from == Page::New);
                if let Some(to) = self.joining.take().and_then(|joining| joining.to)
                    && self.trial.is_none()
                {
                    self.remember(to);
                }
                self.enter(client);
                // It's a saved world from the start. If it can't be, better to know before playing it.
                if is_new && let Err(error) = self.finish_saving() {
                    self.pause();
                    self.show(Page::Paused, Some(error));
                } else if self.screen.as_ref().is_some_and(|screen| !screen.window.has_focus()) && self.trial.is_none()
                {
                    // They went to another window meanwhile.
                    self.pause();
                }
            }
            Some(Ok(Joined::Done(Err(Refusal::Password { is_wrong })))) => {
                let Some(to) = self.joining.take().and_then(|joining| joining.to) else { return };
                let wrong = if to.has_typed { "Wrong password" } else { "The saved password is wrong now" };
                self.show(Page::Password, is_wrong.then(|| wrong.into()));
                if let hud::Screen::Menu(menu) = &mut self.mode {
                    menu.address = to.address;
                }
            }
            Some(Ok(Joined::Done(Err(Refusal::Gone(error) | Refusal::Other(error))))) => self.fail_to_join(Some(error)),
            Some(Err(TryRecvError::Disconnected)) => self.fail_to_join(None),
        }
        if self.is_playing && self.client.is_lost() {
            let died = self.client.died_of().filter(|_| self.client.entities.me.out_for > 0);
            let back = Instant::now() + Duration::from_secs(self.client.entities.me.out_for.into());
            let why = self.client.sent_away().unwrap_or("The connection to that world was lost").to_string();
            let _ = self.client.leave();
            self.stop_playing(died.is_none().then_some(why));
            if let (hud::Screen::Menu(menu), Some(death)) = (&mut self.mode, died) {
                (menu.died, menu.back) = (Some(death), Some(back));
            }
        }
    }

    /// The world that the player was on the way to can't be played.
    fn fail_to_join(&mut self, error: Option<String>) {
        let Some(Joining { to, from, failed, .. }) = self.joining.take() else { return };
        let needs_id = error.as_ref().is_some_and(|error| error == NOT_LISTED);
        let error = error.map_or(failed.clone(), |error| format!("{failed}: {error}"));
        say!("{error}");
        self.show(from, Some(error));
        if let (hud::Screen::Menu(menu), Some(to)) = (&mut self.mode, to) {
            menu.needs_id = needs_id;
            // So that Enter tries it again, or if it's no longer listed, doesn't go to another.
            menu.select(&menu::Action::Show(Page::New));
            menu.select(&menu::Action::Visit(to.address.clone()));
            menu.address = to.address;
        }
    }

    /// Start a world here, and play it once it's there. That goes on in the background.
    fn start(&mut self, world: Start) -> Result<(), String> {
        // They'd be someone else the next time, so it's better not to start.
        let saved = self.identity.save();
        saved.map_err(|error| format!("couldn't save who you are: {error}"))?;
        let (from, failed) = match &world {
            Start::Load(file) => (Page::Play, format!("Couldn't load {}", file.display())),
            _ => (Page::New, "Couldn't create that world".into()),
        };
        self.start_from(from, failed, world, LOAD_RADIUS);
        Ok(())
    }

    fn start_from(&mut self, from: Page, failed: String, world: Start, load_radius: i32) {
        let player = self.identity.me();
        let start = move |tell: &mut dyn FnMut(u8) -> bool| Client::start_telling(world, load_radius, player, tell);
        let last = self.loader.take();
        let (news, loader) = load_apart(move |tell| {
            // It may be the same world.
            last.map(|(_, loader)| loader.join());
            start(&mut |part| tell(Wait::Loads(part))).map_err(Refusal::Other)
        });
        self.loader = Some((from, loader));
        self.joining = Some(Joining { to: None, from, failed, news });
        self.show(Page::Loading { here: true }, None);
    }

    fn enter(&mut self, client: Client) {
        self.client = client;
        self.audio.enter();
        self.chat = Chat::default();
        (self.joining, self.lookout) = (None, None);
        self.is_playing = true;
        self.last_frame = Instant::now();
        if let Some(screen) = &mut self.screen {
            screen.renderer.change_world(&self.client.world.land);
        }
        self.show_character();
        self.play();
    }

    fn play(&mut self) {
        self.set_mode(hud::Screen::Playing);
    }

    /// Stop what the player is doing, for what's opened over it. Returns where the cursor is now: in the middle.
    fn let_go(&mut self) -> Vec2 {
        self.client.act(Action::LowerHands);
        // Or they'd still be held down afterwards.
        self.presses.end();
        let Some(Screen { window, config, .. }) = &self.screen else { return Vec2::ZERO };
        let cursor = Vec2::new(config.width as f32, config.height as f32) / 2.0;
        // Where the system can't do this, the cursor is wherever it was left.
        let _ = window.set_cursor_position(PhysicalPosition::new(cursor.x, cursor.y));
        cursor
    }

    /// Turn one of the ways to see things on or off.
    fn toggle_sight(&mut self, to: Sight) {
        if let Some(Screen { renderer, .. }) = &mut self.screen {
            renderer.sight = renderer.sight.toggled(to);
        }
    }

    fn open_inventory(&mut self) {
        let cursor = self.let_go();
        let book = std::mem::take(&mut self.book);
        let chest = self.client.entities.me.open_chest.is_some();
        self.set_mode(hud::Screen::Inventory(hud::Open { book, cursor, chest, ..Default::default() }));
    }

    fn open_map(&mut self) {
        let cursor = self.let_go();
        self.set_mode(hud::Screen::Map(Map::new(self.client.entities.me.player.pos.raw(), cursor, self.settings)));
    }

    /// See what the player has done.
    fn open_feats(&mut self) {
        let mut page = feats::Page::default();
        page.cursor = self.let_go();
        self.set_mode(hud::Screen::Feats(page));
    }

    /// Name the tame animal that's looked at, if the right button is for that now. Returns whether it is.
    fn open_naming(&mut self) -> bool {
        let Some(naming) = hud::Naming::of(&self.client) else { return false };
        self.let_go();
        self.set_mode(hud::Screen::Naming(naming));
        true
    }

    /// Have the animal be called what was typed.
    fn finish_naming(&mut self) {
        let hud::Screen::Naming(naming) = &mut self.mode else { return };
        let action = Action::NameAnimal(naming.animal, std::mem::take(&mut naming.name));
        self.client.act(action);
        self.play();
    }

    fn open_writing(&mut self, at: IVec3) {
        self.let_go();
        self.set_mode(hud::Screen::Writing(Writing::of(&self.client, at)));
    }

    /// Have the sign say what was typed, if one is being written on.
    fn write_down(&mut self) {
        let hud::Screen::Writing(writing) = &mut self.mode else { return };
        if let Some(text) = writing.changed() {
            self.client.act(Action::Write(writing.at, text));
        }
    }

    fn finish_writing(&mut self) {
        self.write_down();
        self.play();
    }

    /// Type a command, if the key that was pressed is for that. Returns whether it is.
    fn open_command(&mut self, event: &KeyEvent) -> bool {
        let is_up = self.client.entities.me.death.is_none()
            && !self.client.entities.me.won
            && self.client.entities.me.sleep.is_none();
        let opens = event.state.is_pressed()
            && event.text.as_deref() == Some("/")
            && matches!(self.mode, hud::Screen::Playing)
            && self.is_playing
            && self.client.has_cheats()
            && is_up;
        if opens {
            self.let_go();
            // For Tab.
            self.client.ask_names();
            self.set_mode(hud::Screen::Command(Command::new(self.client.entities.me.is_op)));
        }
        opens
    }

    /// Type more of it, or do it.
    fn type_command(&mut self, event: &KeyEvent) {
        let hud::Screen::Command(command) = &mut self.mode else { return };
        match &event.logical_key {
            Key::Named(NamedKey::Backspace) => {
                if !command.erase() {
                    self.play();
                }
            }
            Key::Named(NamedKey::Tab) => command.complete(),
            Key::Named(NamedKey::Escape) => self.play(),
            Key::Named(NamedKey::Enter) => {
                // Or it stays, to be corrected.
                if let Some(does) = command.does() {
                    match does {
                        Does::Act(action) => self.client.act(action),
                        Does::Order(order) => self.client.command(order),
                    }
                    self.play();
                }
            }
            _ => event.text.iter().for_each(|text| command.type_in(text)),
        }
    }

    /// Type something to say, if there may be others to hear it.
    fn open_chat(&mut self) {
        if !self.client.can_pause() {
            self.let_go();
            self.set_mode(hud::Screen::Chat(String::new()));
        }
    }

    /// Type more of it, or say it.
    fn type_chat(&mut self, event: &KeyEvent) {
        let hud::Screen::Chat(typed) = &mut self.mode else { return };
        match &event.logical_key {
            Key::Named(NamedKey::Backspace) => drop(typed.pop()),
            Key::Named(NamedKey::Escape) => self.play(),
            // It may still be held down from opening this.
            Key::Named(NamedKey::Enter) if event.repeat => {}
            Key::Named(NamedKey::Enter) => {
                let text = std::mem::take(typed);
                if !text.trim().is_empty() {
                    self.client.say(text);
                }
                self.play();
            }
            _ => event.text.iter().for_each(|text| type_message(typed, text)),
        }
    }

    fn layout(&self) -> Option<hud::Layout> {
        let layout = self.screen.as_ref().map(|s| hud::Layout::new((s.config.width, s.config.height)))?;
        Some(hud::Layout { chest: self.client.entities.me.open_chest.is_some(), ..layout })
    }

    /// Save what's being played, if anything is. That goes on in the background.
    fn save(&mut self) {
        if self.is_playing {
            self.client.save();
        }
    }

    /// The same, but wait for it.
    fn finish_saving(&mut self) -> Result<(), String> {
        if self.is_playing { self.client.finish_saving().map_err(couldnt_save) } else { Ok(()) }
    }

    /// See how saving in the background is going.
    fn watch_saving(&mut self) {
        let Some(error) = self.client.take_save_error() else { return };
        let error = couldnt_save(error);
        // Otherwise, pausing or leaving will say so.
        if let hud::Screen::Menu(menu) = &mut self.mode
            && menu.page() == Page::Paused
        {
            menu.error = Some(error);
        }
    }

    /// Down the recipes or the menu, right along the hotbar, out of the map, or slower for spectators who fly.
    fn scroll(&mut self, by: i32) {
        let layout = self.layout();
        match &mut self.mode {
            hud::Screen::Inventory(open) => {
                if let Some(layout) = layout.filter(|l| !l.chest && !open.book.has_picture()) {
                    open.book.scroll(&layout, by);
                }
            }
            hud::Screen::Map(map) => {
                if let Some(layout) = layout {
                    map.zoom(&layout, by);
                }
            }
            hud::Screen::Feats(page) => {
                if let Some(layout) = layout {
                    page.scroll(&layout, by);
                }
            }
            hud::Screen::Menu(menu) => {
                menu.scroll(by);
                // There's another world under the cursor now.
                self.point();
            }
            hud::Screen::Playing if self.client.entities.me.player.is_spectating() => {
                self.flies = (self.flies * FASTER.powi(-by)).clamp(SLOWEST_FLIGHT, FASTEST_FLIGHT);
            }
            hud::Screen::Playing => self.client.act(Action::Move(Move::Scroll(by))),
            hud::Screen::Naming(_) | hud::Screen::Writing(_) | hud::Screen::Command(_) | hud::Screen::Chat(_) => {}
        }
    }

    /// Returns whether the key was for the recipe book's search bar, a name, a sign, a command, a message, or what's typed in the menu.
    fn type_key(&mut self, event: &KeyEvent) -> bool {
        if self.open_command(event) {
            return true;
        }
        if matches!(self.mode, hud::Screen::Command(_)) {
            if event.state.is_pressed() {
                self.type_command(event);
            }
            return event.state.is_pressed();
        }
        if matches!(self.mode, hud::Screen::Chat(_)) {
            if event.state.is_pressed() {
                self.type_chat(event);
            }
            return event.state.is_pressed();
        }
        if let hud::Screen::Naming(naming) = &mut self.mode {
            if !event.state.is_pressed() {
                return false;
            }
            match &event.logical_key {
                Key::Named(NamedKey::Backspace) => drop(naming.name.pop()),
                Key::Named(NamedKey::Enter) => self.finish_naming(),
                Key::Named(NamedKey::Escape) => self.play(),
                _ => event.text.iter().for_each(|text| type_name(&mut naming.name, text)),
            }
            return true;
        }
        if let hud::Screen::Writing(writing) = &mut self.mode {
            if !event.state.is_pressed() {
                return false;
            }
            if !writing.takes(event.physical_key, event.repeat) {
                return true;
            }
            match &event.logical_key {
                Key::Named(NamedKey::Backspace) => drop(writing.text.pop()),
                Key::Named(NamedKey::Enter) => writing.type_in("\n"),
                Key::Named(NamedKey::Escape) => self.finish_writing(),
                _ => event.text.iter().for_each(|text| writing.type_in(text)),
            }
            return true;
        }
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
            let action = match &event.logical_key {
                Key::Named(NamedKey::Backspace) => map.erase(&self.client),
                Key::Named(NamedKey::Enter | NamedKey::Escape) => {
                    map.stop_editing();
                    return true;
                }
                _ => event.text.as_ref().and_then(|text| map.type_in(&self.client, text)),
            };
            return action.map(|action| self.client.act(action)).is_some();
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
                    let seen = self.client.inventory_and_chest();
                    open.clicks.drag_to(&seen, layout.slot_at(to));
                    if open.points_at(&seen, &layout).is_some() {
                        open.book.leave_search(Instant::now());
                    }
                }
            }
            hud::Screen::Map(map) => {
                if let Some(layout) = layout {
                    map.move_cursor(&layout, to);
                }
            }
            hud::Screen::Feats(page) => page.cursor = to,
            _ => {}
        }
    }

    /// Close the picture of how something is made. Returns whether there was one.
    fn close_picture(&mut self) -> bool {
        let hud::Screen::Inventory(open) = &mut self.mode else { return false };
        open.book.close_picture()
    }

    /// How to get the item under the cursor.
    fn show_how(&mut self) {
        let layout = self.layout();
        let (hud::Screen::Inventory(open), Some(layout)) = (&mut self.mode, layout) else { return };
        if open.book.has_picture() {
            open.book.follow(&layout, open.cursor, &self.client.entities.me.inventory);
        } else if let Some(item) = open.points_at(&self.client.inventory_and_chest(), &layout) {
            open.book.picture(Topic::Item(item));
        }
    }

    /// See `Clicks`. With an empty cursor, the recipe book can be clicked too.
    fn click_inventory(&mut self, button: Button, pressed: bool) {
        let layout = self.layout();
        let shift = self.presses.with_shift();
        let (hud::Screen::Inventory(open), Some(layout)) = (&mut self.mode, layout) else { return };
        if pressed && open.book.has_picture() {
            if button == Button::Left {
                open.book.click_picture(&layout, open.cursor, &self.client.entities.me.inventory);
            }
            return;
        }
        let slot = layout.slot_at(open.cursor);
        if !pressed {
            // Clicking outside throws what the cursor holds: all of it, or with the right button, one.
            if open.clicks.is_idle(button) && layout.is_outside(open.cursor) {
                self.client.act(Action::ThrowFrom { slot: ON_CURSOR, all: button == Button::Left });
            }
            let step = open.clicks.release(button, slot);
            step.into_iter().for_each(|step| self.client.act(Action::Move(step)));
            return;
        }
        let was_empty = self.client.entities.me.inventory.on_cursor().is_none();
        let step = open.clicks.press(&self.client.inventory_and_chest(), button, slot, shift, Instant::now());
        step.into_iter().for_each(|step| self.client.act(Action::Move(step)));
        if was_empty
            && button == Button::Left
            && !layout.chest
            && let Some(recipe) = open.book.click(&layout, open.cursor)
        {
            self.client.act(Action::Move(Move::Craft { recipe, all: shift }));
        }
    }

    fn click_feats(&mut self) {
        if let (Some(layout), hud::Screen::Feats(page)) = (self.layout(), &mut self.mode) {
            page.press(&layout);
        }
    }

    fn click_map(&mut self, pressed: bool) {
        let layout = self.layout();
        let (hud::Screen::Map(map), Some(layout)) = (&mut self.mode, layout) else { return };
        if pressed && let Some(switch) = map.press_switch(&layout) {
            self.settings = map.settings;
            self.settings.switch(switch);
            map.settings = self.settings;
            self.apply_settings();
            self.save_settings();
            return;
        }
        let action = if pressed {
            map.press_editor(&layout, &self.client).unwrap_or_else(|| {
                map.press();
                None
            })
        } else if map.release() {
            map.mark(&layout, &self.client)
        } else {
            None
        };
        action.into_iter().for_each(|action| self.client.act(action));
    }

    /// The slot that's pointed at in the open inventory, if the cursor holds nothing.
    fn pointed_at(&self) -> Option<usize> {
        let hud::Screen::Inventory(open) = &self.mode else { return None };
        self.layout()?.slot_at(open.cursor).filter(|_| self.client.entities.me.inventory.on_cursor().is_none())
    }

    /// One of the keys 1 to 0: take that in hand, or exchange what's pointed at in the inventory with it.
    fn digit(&mut self, i: usize) {
        if let Some(from) = self.pointed_at() {
            self.client.act(Action::Move(Move::Swap(from, i)));
        } else if self.client.entities.me.inventory.on_cursor().is_none() {
            self.client.act(Action::Move(Move::Select(i)));
        }
    }

    /// Exchange what's in the two hands, or with the inventory open, put what's pointed at in the off-hand.
    fn swap_hands(&mut self) {
        if let Some(from) = self.pointed_at() {
            self.client.act(Action::Move(Move::Swap(from, OFF_HAND)));
        } else if matches!(self.mode, hud::Screen::Playing) {
            self.client.act(Action::Move(Move::SwapHands));
        }
    }

    /// Throw what's in hand, or with the inventory open, what's pointed at: one, or with Ctrl, all of it.
    fn throw(&mut self) {
        let all = self.presses.with_ctrl();
        if let Some(slot) = self.pointed_at() {
            self.client.act(Action::ThrowFrom { slot, all });
        } else if matches!(self.mode, hud::Screen::Playing) {
            self.client.act(Action::Throw { all });
        }
    }

    fn click(&mut self, button: MouseButton, pressed: bool, event_loop: &ActiveEventLoop) {
        if !pressed {
            self.presses.release(Source::Mouse(button));
        }
        let window = self.screen.as_ref().map_or((1, 1), |s| (s.config.width, s.config.height));
        let moved = |from: Vec2| from.distance(self.cursor) / hud::scale(window);
        if pressed
            && matches!(self.mode, hud::Screen::Menu(_))
            && self.shown.is_some_and(|(at, cursor)| is_double_click(at.elapsed(), moved(cursor)))
        {
            return;
        }
        // A world was just found, and what they were about to click on isn't there anymore.
        if pressed && matches!(&self.mode, hud::Screen::Menu(m) if m.moved.is_some_and(|at| at.elapsed() < TOO_SOON)) {
            return;
        }
        let on_button = pressed && button == MouseButton::Left && self.point();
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
        if pressed && matches!(self.mode, hud::Screen::Playing) {
            // Whoever crouches to click means that, and not to get out of what they just got into.
            self.presses.with_ctrl();
        }
        let uses = pressed && button == MouseButton::Right && matches!(self.mode, hud::Screen::Playing);
        if uses && self.open_naming() {
            return;
        }
        if uses && let Some(at) = self.client.sign_to_write() {
            return self.open_writing(at);
        }
        match &self.mode {
            hud::Screen::Menu(menu) if on_button => self.act(menu.selected(), event_loop),
            hud::Screen::Inventory(_) if button == MouseButton::Left => self.click_inventory(Button::Left, pressed),
            hud::Screen::Inventory(_) if button == MouseButton::Right => self.click_inventory(Button::Right, pressed),
            hud::Screen::Map(_) if button == MouseButton::Left => self.click_map(pressed),
            hud::Screen::Feats(_) if pressed && button == MouseButton::Left => self.click_feats(),
            hud::Screen::Naming(_) if pressed => self.finish_naming(),
            hud::Screen::Writing(_) if pressed => self.finish_writing(),
            hud::Screen::Playing if pressed && button == MouseButton::Middle => self.client.act(Action::PickBlock),
            hud::Screen::Playing if pressed => {
                self.presses.press(Source::Mouse(button), controls::Button::Mouse(button), On::Playing);
            }
            _ => {}
        }
    }

    fn input(&self) -> Input {
        // Who sits only taps it, to get out.
        let crouch = self.presses.holds(Hold::Crouch)
            && !self.client.entities.me.player.seated
            && !matches!(self.mode, hud::Screen::Menu(_));
        if !matches!(self.mode, hud::Screen::Playing) {
            return Input { crouch, ..Default::default() };
        }
        if let Some(trial) = &self.trial {
            return laps::input(trial.options.walks);
        }
        let holds = |what| self.presses.holds(what);
        let axis = |negative, positive| f32::from(u8::from(holds(positive))) - f32::from(u8::from(holds(negative)));
        Input {
            walk: Vec2::new(axis(Hold::Left, Hold::Right), axis(Hold::Back, Hold::Forward)),
            jump: holds(Hold::Jump),
            run: holds(Hold::Run),
            crouch,
            hop: holds(Hold::Hop),
            dig: holds(Hold::Dig),
            use_held: holds(Hold::Use),
            flies: if self.client.entities.me.player.is_spectating() { self.flies } else { 0.0 },
        }
    }

    /// Whether who's there shows.
    fn lists_players(&self) -> bool {
        matches!(self.mode, hud::Screen::Playing) && self.presses.holds(Hold::List)
    }

    /// Say that this part of a frame is done, or that a new one begins.
    fn lap(&mut self, done: Option<Part>) {
        if let Some(screen) = &mut self.screen {
            match done {
                Some(part) => screen.laps.done(part),
                None => screen.laps = Laps::start(),
            }
        }
    }

    fn frame(&mut self) {
        let in_menu = matches!(self.mode, hud::Screen::Menu(_));
        let is_open = match self.mode {
            hud::Screen::Inventory(_)
            | hud::Screen::Map(_)
            | hud::Screen::Feats(_)
            | hud::Screen::Naming(_)
            | hud::Screen::Writing(_)
            | hud::Screen::Command(_) => true,
            // Enter is to go on then. Who's out can only wait, and talk meanwhile.
            hud::Screen::Chat(_) => self.client.entities.me.out_for == 0,
            _ => false,
        };
        let is_gone = match &self.mode {
            hud::Screen::Naming(naming) => !self.client.is_nameable(naming.animal),
            hud::Screen::Writing(writing) => !self.client.is_writable(writing.at),
            _ => false,
        };
        if ((self.client.entities.me.death.is_some() || self.client.entities.me.won) && is_open) || is_gone {
            self.play();
        }
        let now = Instant::now();
        // After a long stall, pick up from where it was instead of catching up.
        let passed = (now - self.last_frame).as_secs_f32().min(0.1);
        if !self.is_playing {
            self.client.act(Action::Look { right: passed * MENU_TURN, up: 0.0 });
        }
        if let hud::Screen::Menu(Menu { globe: Some(globe), .. }) = &mut self.mode {
            globe.pass(passed);
        }
        if let hud::Screen::Map(map) = &mut self.mode {
            map.pass(passed);
        }
        self.last_frame = now;
        self.lap(None);
        if let Some(trial) = self.trial.as_ref().filter(|_| self.is_playing) {
            self.client.act(Action::Look { right: laps::turn(trial.options.walks, passed), up: 0.0 });
        }
        let input = self.input();
        let paused = in_menu && self.client.can_pause();
        if let Some(screen) = &mut self.screen {
            screen.renderer.feel.paused = paused;
        }
        let mut feel = self.screen.as_mut().map(|screen| &mut screen.renderer.feel);
        self.client.frame(input, in_menu, passed, |sim| {
            self.audio.play(sim);
            feel.iter_mut().for_each(|feel| feel.hear(sim));
        });
        self.lap(Some(Part::Client));
        // Once it's put up, it's written on.
        if let Some(at) = self.client.take_new_sign().filter(|&at| self.client.is_writable(at)) {
            self.open_writing(at);
        }
        self.chat.hear(self.client.said());
        if let Some(names) = self.client.names()
            && let hud::Screen::Command(command) = &mut self.mode
        {
            command.learn(names);
        }
        // Not behind a menu, or it could fade before it's seen.
        if let Some(screen) = self
            .screen
            .as_ref()
            .filter(|_| self.is_playing && !self.has_told_card && matches!(self.mode, hud::Screen::Playing))
        {
            self.has_told_card = true;
            self.chat.hear(screen.renderer.graphics.told().into_iter().collect());
        }
        self.watch_friends();
        let mut mode = std::mem::replace(&mut self.mode, hud::Screen::Playing);
        if let hud::Screen::Menu(menu) = &mut mode {
            self.tell_menu(menu);
        }
        self.mode = mode;
        // The player opened a chest, or it's gone.
        match &self.mode {
            hud::Screen::Playing if self.client.entities.me.open_chest.is_some() => self.open_inventory(),
            hud::Screen::Inventory(open) if open.chest && self.client.entities.me.open_chest.is_none() => self.play(),
            _ => {}
        }
        // With others, or on a server, the world goes on behind the menu.
        let is_heard = self.is_playing && (!in_menu || !self.client.can_pause());
        let volume = self.settings.volume();
        match self.opens {
            // There's nothing to look forward to until it's back.
            Some(_) if matches!(&self.mode, hud::Screen::Menu(menu) if menu.is_late()) => {
                self.audio.after_opening(volume)
            }
            Some(at) => self.audio.count_down(at.saturating_duration_since(now), volume),
            _ if !self.is_playing && self.opened.is_some_and(|at| at.elapsed() < AFTER) => {
                self.audio.after_opening(volume);
            }
            _ => self.audio.update(&self.client, if is_heard { volume } else { 0.0 }),
        }
        self.watch_saving();
        let layout = self.layout();
        if let (hud::Screen::Inventory(open), Some(layout)) = (&mut self.mode, layout) {
            open.book.update(&self.client.entities.me.inventory, &layout, open.cursor);
        }
        let lists_players = self.lists_players();
        self.lap(Some(Part::Rest));
        if let Some(screen) = &mut self.screen {
            screen.renderer.lists_players = lists_players;
            if let hud::Screen::Map(map) = &mut self.mode {
                screen.renderer.update_map(map, &self.client);
            } else if self.is_playing {
                screen.renderer.prepare_map(&self.client);
            }
            screen.draw(&mut self.client, &mut self.mode, &mut self.audio, &self.chat, passed);
            self.audio.sound(screen.renderer.feel.sounds.drain(..));
            screen.window.request_redraw();
            if let Some(trial) = self.trial.as_mut().filter(|_| self.is_playing) {
                let gpu = screen.renderer.gpu_times.iter().flat_map(GpuTimes::take).collect();
                trial.count(now, &screen.laps, gpu, (screen.config.width, screen.config.height));
                // As if someone played.
                screen.pace.iter_mut().for_each(Pace::touch);
            }
            // Last, so that the next frame goes by what's pressed until then.
            if let Some(pace) = &mut screen.pace {
                if !self.presses.is_empty() {
                    pace.hold();
                }
                pace.wait(&screen.window);
            }
        }
    }

    fn release(&mut self, source: Source, event_loop: &ActiveEventLoop) {
        let (tap, is_f3) = self.presses.release(source);
        if is_f3 && let Some(Screen { renderer, .. }) = &mut self.screen {
            renderer.debug.release();
        }
        if let Some(does) = tap {
            self.do_once(does, event_loop);
        }
    }

    fn key(&mut self, key: KeyCode, is_repeat: bool, event_loop: &ActiveEventLoop) {
        let does = Once::of(On::of(&self.mode), key);
        if is_repeat && !does.is_some_and(Once::repeats) {
            return;
        }
        let with_f3 = self.presses.with_f3();
        if self.is_playing
            && let Some(Screen { renderer, .. }) = &mut self.screen
            && renderer.debug.press(key, with_f3)
        {
            self.presses.debug();
            return;
        }
        if let Some(does) = does {
            self.do_once(does, event_loop);
        }
    }

    fn do_once(&mut self, what: Once, event_loop: &ActiveEventLoop) {
        if let hud::Screen::Menu(menu) = &mut self.mode {
            let action = match what {
                Once::Step(by) => {
                    menu.step(by);
                    None
                }
                Once::Slide(by) => {
                    menu.slide(by);
                    None
                }
                Once::Choose => Some(menu.selected()),
                Once::Back => menu.back(),
                Once::Forget => menu.forget(),
                _ => None,
            };
            self.apply_settings();
            if let Some(action) = action {
                self.act(action, event_loop);
            }
        }
        let is_out = self.client.entities.me.out_for > 0;
        let spectates = self.client.entities.me.player.is_spectating();
        let can_open = self.client.entities.me.death.is_none()
            && !self.client.entities.me.won
            && self.client.entities.me.sleep.is_none();
        match what {
            Once::FullScreen => {
                if let Some(Screen { window, .. }) = &self.screen {
                    let to = window.fullscreen().is_none().then_some(Fullscreen::Borderless(None));
                    window.set_fullscreen(to);
                }
            }
            Once::Step(_) | Once::Slide(_) | Once::Choose | Once::Back | Once::Forget => {}
            // The inventory stays open behind that.
            Once::Close if self.close_picture() => {}
            Once::Close => self.play(),
            Once::Pause => self.pause(),
            Once::OpenMap if can_open => self.open_map(),
            Once::OpenFeats if can_open => self.open_feats(),
            // They're out: there's nothing to do but wait, and talk.
            Once::GoOn if is_out => self.open_chat(),
            _ if is_out => {}
            Once::GoOn if self.client.entities.me.death.is_some() => self.client.act(Action::Respawn),
            Once::GoOn if self.client.entities.me.won => self.client.act(Action::CarryOn),
            Once::GoOn => self.open_chat(),
            Once::See(sight) => self.toggle_sight(sight),
            Once::TurnView => {
                if let Some(Screen { renderer, .. }) = &mut self.screen {
                    renderer.perspective = renderer.perspective.next();
                }
            }
            Once::Spectate if can_open => self.client.act(Action::Spectate),
            // The body is elsewhere.
            Once::OpenInventory | Once::SwapHands | Once::Throw | Once::Digit(_) if spectates => {}
            Once::OpenInventory if can_open => self.open_inventory(),
            Once::ShowHow => self.show_how(),
            Once::SwapHands => self.swap_hands(),
            Once::Throw => self.throw(),
            Once::Digit(i) => self.digit(i),
            Once::GetOut => self.client.act(Action::GetOut),
            Once::OpenMap | Once::OpenFeats | Once::Spectate | Once::OpenInventory => {}
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.screen.is_none() {
            self.screen =
                Some(Screen::open(event_loop, &self.client.world.land, self.trial.as_ref().map(|t| &t.options)));
            self.apply_settings();
            self.capture_mouse(self.is_playing);
            self.last_frame = Instant::now();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if self.trial.is_some()
            && matches!(
                event,
                WindowEvent::KeyboardInput { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::CursorMoved { .. }
            )
        {
            // It plays by itself, whoever types meanwhile.
            return;
        }
        if let Some(pace) = self.screen.as_mut().and_then(|screen| screen.pace.as_mut()) {
            pace.hear(&event);
        }
        match event {
            WindowEvent::CloseRequested => {
                self.write_down();
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if let Some(screen) = &mut self.screen {
                    screen.resize(size.width, size.height);
                }
            }
            WindowEvent::Focused(false) if self.trial.is_none() => {
                self.pause();
                self.presses.forget();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.move_cursor(Vec2::new(position.x as f32, position.y as f32));
            }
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
            WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                let source = Source::Key(event.physical_key);
                if !event.state.is_pressed() {
                    // Otherwise the window is losing focus, and nobody let go. All of it is forgotten right after.
                    if !is_synthetic {
                        self.release(source, event_loop);
                    }
                    return;
                }
                let key = keys::meaning(&event.key_without_modifiers(), event.location, event.physical_key);
                if let Some(key) = key.filter(|_| !event.repeat) {
                    self.presses.press(source, controls::Button::Key(key), On::pressed(&self.mode));
                }
                if !self.type_key(&event)
                    && let Some(key) = key
                {
                    self.key(key, event.repeat, event_loop);
                }
            }
            WindowEvent::RedrawRequested => {
                self.frame();
                let gave_up = !self.is_playing && self.joining.is_none() || self.client.entities.me.death.is_some();
                if self.trial.as_ref().is_some_and(|trial| trial.is_done() || gave_up) {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        // It has printed what went wrong, if anything did.
        let _ = self.finish_saving();
        self.save_settings();
        // One that they haven't gone on with yet isn't theirs.
        if self.identity.character.is_some() {
            self.save_character();
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.mouse_captured
            && matches!(self.mode, hud::Screen::Playing)
            && self.client.entities.me.death.is_none()
            && self.client.entities.me.sleep.is_none()
        {
            let turn = MOUSE_SENSITIVITY * self.settings.mouse();
            self.client.act(Action::Look { right: x as f32 * turn, up: -y as f32 * turn });
            if let Some(pace) = self.screen.as_mut().and_then(|screen| screen.pace.as_mut()) {
                pace.touch();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roster;
    use crate::sounds::Library;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use taiga_sim::server::Host;
    use taiga_sim::{Guard, Key, Waiting};
    use winit::keyboard::PhysicalKey;

    /// Draw frames until something is so, and then some more, in which it has to stay like that. It waits for long, as worlds load
    /// slowly beside many other tests. Whether a test is too slow is up to `tools/time-tests.py`.
    fn pass_until(app: &mut App, is_so: impl Fn(&App) -> bool) {
        let mut frame = || {
            app.frame();
            std::thread::sleep(Duration::from_millis(16));
            is_so(app)
        };
        let began = Instant::now();
        while !frame() {
            assert!(began.elapsed() < Duration::from_secs(60), "it never happened");
        }
        assert!((0..5).all(|_| frame()), "it didn't stay like that");
    }

    fn page(app: &App) -> Option<(Page, bool)> {
        let hud::Screen::Menu(menu) = &app.mode else { return None };
        Some((menu.page(), menu.error.is_some()))
    }

    /// Worlds of the tests are small, as loading them takes long.
    fn start(start: Start) -> Client {
        Client::start(start, 1, UNNAMED).unwrap()
    }

    fn key(n: u8) -> Key {
        Key::from_secret([n; 32])
    }

    fn new_app(player: u8) -> App {
        // Not the player's own.
        let file = std::env::temp_dir().join(format!("taiga-app-{player}-{}/player.txt", std::process::id()));
        let mut app = App::new(
            Settings::default(),
            Identity { key: key(player), was: UNNAMED, address: String::new(), character: None, file },
            Audio::of(Library::silent()),
            Start::Made(1),
            1,
        );
        // Nor these.
        app.servers = std::env::temp_dir().join(format!("taiga-servers-{player}-{}.txt", std::process::id()));
        app
    }

    fn is_played(app: &App) -> bool {
        page(app).is_none() && app.is_playing
    }

    #[test]
    fn who_is_new_makes_a_character_also_after_a_crash() {
        let mut app = new_app(36);
        assert_eq!(app.after_crash(Page::Main), Page::Main);
        app.show(Page::Crashed, None);
        assert_eq!(app.after_crash(Page::Main), Page::Character { paused: false });
        app.identity.character = Some(Character::default());
        assert_eq!(app.after_crash(Page::Main), Page::Main);
    }

    /// They may have given up on that one, and it may be of the same world.
    #[test]
    fn worlds_are_loaded_and_listed_once_the_last_load_is_over() {
        let mut app = new_app(33);
        let is_over = Arc::new(AtomicBool::new(false));
        let slow = || {
            let is_over = is_over.clone();
            let load = move || {
                std::thread::sleep(Duration::from_millis(100));
                is_over.store(true, Relaxed);
            };
            Some((Page::Play, std::thread::spawn(load)))
        };
        app.loader = slow();
        app.show(Page::Play, None);
        assert!(is_over.swap(false, Relaxed));
        app.loader = slow();
        app.start_from(Page::Play, "Couldn't load it".into(), Start::Load("nothing/here.taiga".into()), 1);
        let (_, loader) = app.loader.take().unwrap();
        loader.join().unwrap();
        assert!(is_over.load(Relaxed));
    }

    /// A world elsewhere, and its address.
    fn elsewhere() -> (Host, String) {
        let host = Host::start(
            Start::Made(1),
            1,
            0,
            Guard::default(),
            taiga_sim::MOST_PUBLIC,
            taiga_sim::Advancements::default(),
            None,
        )
        .unwrap();
        host.ready().unwrap();
        let address = format!("127.0.0.1:{}", host.address.rsplit_once(':').unwrap().1);
        (host, address)
    }

    #[test]
    fn the_main_menu_is_there_after_leaving_a_world_elsewhere() {
        let mut app = new_app(31);
        let (host, address) = elsewhere();
        let join = || Client::join(&address, &key(31), UNNAMED, None).unwrap();
        app.enter(join());
        pass_until(&mut app, is_played);
        app.pause();
        app.leave();
        pass_until(&mut app, |app| page(app) == Some((Page::Main, false)));
        // They can come back to it.
        app.enter(join());
        pass_until(&mut app, is_played);
        drop(app);
        host.stopper()();
        host.wait().unwrap();
    }

    fn on_the_way(address: &str, news: Receiver<Joined>) -> Joining {
        going(address, None, true, news)
    }

    /// What's heard from a world once they're let in, or not.
    fn heard(joined: Result<Client, Refusal>) -> Receiver<Joined> {
        let (told, news) = channel();
        told.send(Joined::Done(joined)).unwrap();
        news
    }

    fn going(address: &str, password: Option<&str>, has_typed: bool, news: Receiver<Joined>) -> Joining {
        let to = Destination { address: address.into(), password: password.map(String::from), has_typed };
        Joining { to: Some(to), from: Page::Join, failed: "Couldn't join".into(), news }
    }

    #[test]
    fn a_world_here_shows_that_it_loads_and_then_itself_or_what_went_wrong() {
        let mut app = new_app(36);
        let start = |app: &mut App, world| {
            app.start_from(Page::Play, "Couldn't load it".into(), world, 1);
            assert_eq!(page(app), Some((Page::Loading { here: true }, false)));
            assert!(!app.is_playing);
        };
        start(&mut app, Start::Load("nothing/here.taiga".into()));
        pass_until(&mut app, |app| page(app) == Some((Page::Play, true)));
        // They change their mind, and then go after all.
        start(&mut app, Start::Made(1));
        app.show(Page::Main, None);
        assert!(app.joining.is_none());
        start(&mut app, Start::Made(1));
        pass_until(&mut app, is_played);
    }

    #[test]
    fn joining_shows_that_it_loads_and_then_the_world() {
        let mut app = new_app(35);
        let (host, address) = elsewhere();
        app.show(Page::Join, None);
        let (told, news) = channel();
        app.joining = Some(on_the_way(&address, news));
        app.watch_friends();
        assert_eq!(page(&app), Some((Page::Join, false)));
        // It hasn't opened yet.
        told.send(Joined::Waiting(Wait::Opens(Duration::from_secs(90), Waiting::default()))).unwrap();
        app.watch_friends();
        assert_eq!(page(&app), Some((Page::Opening, false)));
        assert!(app.opens.is_some() && app.joining.is_some());
        // It restarts meanwhile. How long it still is stays there.
        let opens = Wait::Opens(Duration::from_secs(80), Waiting::default());
        for (wait, is_returning) in [(Wait::Returns, true), (opens, false)] {
            told.send(Joined::Waiting(wait)).unwrap();
            app.watch_friends();
            assert_eq!(page(&app), Some((Page::Opening, false)));
            assert!(app.opens.is_some());
            assert!(matches!(&app.mode, hud::Screen::Menu(menu) if menu.is_returning == is_returning));
        }
        for part in [0, 40] {
            told.send(Joined::Waiting(Wait::Loads(part))).unwrap();
            app.watch_friends();
            assert_eq!(page(&app), Some((Page::Loading { here: false }, false)));
            assert!(matches!(&app.mode, hud::Screen::Menu(menu) if menu.loaded == part));
            assert!(app.opens.is_none() && app.opened.is_some());
            assert!(!app.is_playing && app.joining.is_some());
        }
        // They change their mind, which whoever loads it hears of, and then go after all.
        app.show(Page::Join, None);
        assert!(app.joining.is_none() && told.send(Joined::Waiting(Wait::Loads(50))).is_err());
        app.join(address.clone(), None);
        // They have no name yet, so they're asked for one, and don't go without it.
        app.join_from_menu();
        assert_eq!(page(&app), Some((Page::Called { is_listed: false }, false)));
        assert!(app.joining.is_none());
        let hud::Screen::Menu(menu) = &mut app.mode else { panic!("it's gone") };
        assert!(menu.address == address && menu.type_in("Ada"));
        app.join_from_menu();
        pass_until(&mut app, is_played);
        assert_eq!(app.client.entities.me.character.name, "Ada");
        std::fs::remove_dir_all(app.identity.file.parent().unwrap()).unwrap();
        drop(app);
        host.stopper()();
        host.wait().unwrap();
    }

    #[test]
    fn who_died_is_told_how_long_they_are_out() {
        let mut app = new_app(40);
        app.show(Page::Play, None);
        let (told, news) = channel();
        app.joining = Some(on_the_way("127.0.0.1", news));
        for (wait, is_returning) in [(Wait::Out(Duration::from_secs(90)), false), (Wait::Returns, true)] {
            told.send(Joined::Waiting(wait)).unwrap();
            app.watch_friends();
            assert_eq!(page(&app), Some((Page::Out, false)));
            assert!(matches!(&app.mode, hud::Screen::Menu(m) if m.back.is_some() && m.is_returning == is_returning));
        }
    }

    #[test]
    fn holding_tab_lists_everyone_on_a_server() {
        let mut app = new_app(37);
        let (host, address) = elsewhere();
        let mut friends = [(38, "Zoë"), (39, "Ida")].map(|(n, name)| {
            let mut friend = Client::join(&address, &key(n), UNNAMED, None).unwrap();
            friend.act(Action::Become(Character { name: name.into(), ..Character::default() }));
            friend.frame(Input::default(), false, 0.1, |_| ());
            friend
        });
        app.enter(Client::join(&address, &key(37), UNNAMED, None).unwrap());
        let all = ["Ida", "Zoë", "Someone"].map(|name| (name.to_string(), 0));
        pass_until(&mut app, |app| is_played(app) && roster::players(&app.client) == all);
        assert!(!app.lists_players());
        let tab = Source::Key(PhysicalKey::Code(KeyCode::Tab));
        app.presses.press(tab, controls::Button::Key(KeyCode::Tab), On::Playing);
        assert!(app.lists_players());
        app.presses.release(tab);
        assert!(!app.lists_players());
        // Not over something else that's open.
        app.presses.press(tab, controls::Button::Key(KeyCode::Tab), On::Playing);
        app.mode = hud::Screen::Inventory(hud::Open::default());
        assert!(!app.lists_players());
        friends.iter_mut().for_each(|friend| friend.leave().unwrap());
        drop((app, friends));
        host.stopper()();
        host.wait().unwrap();
    }

    #[test]
    fn the_main_menu_is_there_after_losing_a_world_elsewhere() {
        let mut app = new_app(34);
        let (host, address) = elsewhere();
        app.enter(Client::join(&address, &key(34), UNNAMED, None).unwrap());
        pass_until(&mut app, is_played);
        host.stopper()();
        host.wait().unwrap();
        pass_until(&mut app, |app| page(app) == Some((Page::Main, true)));
    }

    #[test]
    fn a_password_is_asked_for() {
        let address = "127.0.0.1:1".to_string();
        let mut app = new_app(32);
        let needs = |is_wrong| Err(Refusal::Password { is_wrong });
        // Without it, with a wrong one, and with the right one.
        for (password, joined, asked) in [
            (None, needs(false), Some((Page::Password, false))),
            (Some("cat"), needs(true), Some((Page::Password, true))),
            (Some("owl"), Ok(start(Start::Made(1))), None),
        ] {
            app.joining = Some(going(&address, password, true, heard(joined)));
            app.watch_friends();
            assert_eq!(page(&app), asked);
            if let hud::Screen::Menu(menu) = &app.mode {
                assert!(menu.address == address && menu.password.is_empty() && !menu.is_joining);
            }
        }
        assert!(app.is_playing);
        // Now it's saved, so it takes one click, also from another start of the game.
        let file = app.servers.clone();
        assert_eq!(app.list_servers()[0].password.as_deref(), Some("owl"));
        drop(app);
        let mut app = new_app(32);
        app.show(Page::Play, None);
        assert!(matches!(&app.mode, hud::Screen::Menu(menu) if menu.has(&menu::Action::Visit(address.clone()))));
        let (to, is_known) = app.destination(address.clone(), None);
        assert!(is_known && to.password.as_deref() == Some("owl"));
        // Until that's no longer right.
        let news = heard(needs(true));
        app.joining = Some(Joining { to: Some(to), from: Page::Play, failed: String::new(), news });
        app.watch_friends();
        assert_eq!(page(&app), Some((Page::Password, true)));
        assert_eq!(app.destination(address, Some("cat".into())).0.password.as_deref(), Some("cat"));
        drop(app);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn a_countdown_does_not_jump_back_when_news_is_late() {
        let (at, ms) = (Instant::now() + Duration::from_secs(60), Duration::from_millis);
        assert_eq!(opens_at(None, at), at);
        assert_eq!([at + ms(300), at - ms(300)].map(|told| opens_at(Some(at), told)), [at, at - ms(300)]);
        // It was put off.
        assert_eq!(opens_at(Some(at), at + ms(60_000)), at + ms(60_000));
    }

    #[test]
    fn a_double_click_does_not_click_on_the_next_page() {
        let ms = Duration::from_millis;
        assert!(is_double_click(ms(0), 0.0) && is_double_click(ms(300), 2.0));
        // Slower, or on something else.
        assert!(!is_double_click(ms(700), 0.0) && !is_double_click(ms(300), 30.0));
    }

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
