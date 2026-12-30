//! What the launcher shows and does. All that takes a while happens in the background, and comes back as `News`.

use crate::applications;
use crate::look::{
    self, DARK, EMBER, GLASS, GRAY, ICE, LIGHT_PINE, LIGHT_STONE, LIT, PAGE, PINE, POINTED_AT, RAISED, RED, STONE,
    TEXT, WHITE, dots, plain,
};
use crate::notes::{Block, Notes, Span};
use crate::releases::{self, Asset, Game, Listed, SYSTEM};
use crate::slides;
use crate::start::{self, Up};
use crate::store::{Kind, Settings, Store};
use crate::version::Version;
use crate::web;
use crate::window::HAS_OWN_BUTTONS;
use egui::viewport::ResizeDirection;
use egui::{
    Align2, Color32, Context, CursorIcon, FontId, Pos2, Rect, Response, Sense, Ui, Vec2, ViewportCommand, pos2, vec2,
};
use image::RgbaImage;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use taiga_say::say;

/// How far things are from the window's edges.
const EDGE: f32 = 32.0;
/// The buttons at the bottom.
const TALL: f32 = 60.0;
const PLAY_WIDTH: f32 = 180.0;
const NOTES_WIDTH: f32 = 140.0;
/// A version in the list, and its picture.
const ROW: f32 = 70.0;
const THUMB: Vec2 = Vec2::new(96.0, 54.0);
/// Each of the buttons that close the window and so on.
const CONTROL: Vec2 = Vec2::new(46.0, 36.0);
/// How close to the window's edge it's resized.
const GRIP: f32 = 6.0;
/// What's under the versions.
const ABOUT: f32 = 124.0;
/// How wide the patch notes are at most.
const COLUMN: f32 = 760.0;
/// How long it takes to go over to another version's picture, in seconds.
const CHANGES: f32 = 0.4;
/// How often to ask again, while it's open.
const ASKS_GITHUB: Duration = Duration::from_secs(10 * 60);
/// By then it works, also if GitHub hasn't answered yet.
const SURELY_UP: Duration = Duration::from_secs(5);
/// Surely enough for the launcher that started this one to see that it works.
const MARKS_BROKEN: Duration = Duration::from_millis(500);

enum News {
    Releases(Result<Vec<Listed>, String>),
    Picture(String, Result<RgbaImage, String>),
    /// A picture is ready to fill the window.
    Slide(String, Slide),
    /// How many bytes of the download there are.
    Got(u64),
    /// The game has started, or not. With whether there may be another version installed now.
    Played(Result<(), String>),
    /// How many bytes of a newer launcher there are.
    GotLauncher(u64),
    /// A newer launcher is there, or can't be had.
    Launcher(Result<(), String>),
    /// It was started, and works, or doesn't.
    Replaced(bool),
}

/// A version that's on its way.
struct Busy {
    version: Version,
    got: u64,
    size: u64,
}

/// A newer launcher that's on its way, or that's starting once all of it is there.
struct Update {
    version: Version,
    got: u64,
    size: u64,
    is_starting: bool,
    /// A game was already on its way, or has started. So nothing is shown of it, and it's only used the next time.
    is_for_later: bool,
}

struct Picture {
    /// It couldn't be had. It's asked for again once GitHub answers.
    has_failed: bool,
    /// None until it's there, or if it can't be had.
    image: Option<Arc<RgbaImage>>,
    /// As big as it was last drawn, in the list of versions and in patch notes.
    drawn: HashMap<&'static str, egui::TextureHandle>,
}

/// A picture that fills the window.
#[derive(Clone)]
struct Slide {
    /// All of it, also what's outside of the window: then it's right while the window is resized, too.
    texture: egui::TextureHandle,
}

pub struct App {
    context: Context,
    store: Store,
    own: Option<Version>,
    up: Up,
    /// When there was a window, though maybe with nothing in it yet.
    opened: Option<Instant>,
    settings: Settings,
    games: Vec<Game>,
    installed: Vec<Version>,
    /// Whether the launcher is among the computer's applications.
    is_application: bool,
    selected: Option<Version>,
    pictures: HashMap<String, Picture>,
    slides: HashMap<String, Slide>,
    is_making_slide: bool,
    /// For how long this version's pictures have been shown, in seconds. It stands still while nobody looks.
    clock: f32,
    /// Without a graphics card, moving would keep the processor busy.
    stands_still: bool,
    /// The picture that was picked. Then they no longer change by themselves.
    picked: Option<usize>,
    /// The picture that was there before that, or before another version was picked, and since when it isn't.
    before: Option<(String, Instant)>,
    /// The one that was drawn last.
    on_top: String,
    /// Whether the list of versions is open, and whether the patch notes are.
    is_picking: bool,
    is_reading: bool,
    /// Whether the last click was on nothing.
    is_ground_clicked: bool,
    busy: Option<Busy>,
    error: Option<String>,
    /// Why the releases couldn't be asked for.
    offline: Option<String>,
    has_asked: bool,
    /// What GitHub has just told, in which there may be a newer launcher.
    listed: Option<Vec<Listed>>,
    update: Option<Update>,
    /// A newer launcher runs now, so this one is no longer needed.
    is_replaced: bool,
    /// The window was closed. A newer launcher that's just starting has to know.
    is_closed: Arc<AtomicBool>,
    asked_github: Instant,
    /// The game has started, so there's nothing more to show.
    has_played: bool,
    /// Whether GitHub is being asked for the releases.
    is_asking: bool,
    /// Whether the window has been drawn, and whether it has been told that this launcher works.
    is_drawn: bool,
    is_up: bool,
    news: Receiver<News>,
    tell: Sender<News>,
    /// How many things go on in the background.
    waiting: usize,
}

/// The one that's there if no release has a picture.
const FIRST: &str = "";

/// The games to show, newest first, with those that are installed but that GitHub hasn't told of.
/// Release candidates only if asked for, or while there's nothing else.
fn shown(games: &[Game], installed: &[Version], candidates: bool) -> Vec<Game> {
    let mut all = games.to_vec();
    for &version in installed.iter().filter(|version| games.iter().all(|game| game.version != **version)) {
        all.push(Game {
            version,
            day: String::new(),
            name: None,
            blurb: String::new(),
            notes: Notes::default(),
            asset: None,
        });
    }
    let candidates = candidates || all.iter().all(|game| game.version.candidate.is_some());
    all.retain(|game| candidates || game.version.candidate.is_none());
    all.sort_by_key(|game| std::cmp::Reverse(game.version));
    all
}

/// The newest that can be played on this computer.
fn newest(shown: &[Game], installed: &[Version]) -> Option<Version> {
    let can = shown.iter().find(|game| game.asset.is_some() || installed.contains(&game.version));
    can.or(shown.first()).map(|game| game.version)
}

fn system() -> &'static str {
    match SYSTEM {
        "windows" => "Windows",
        "mac" => "Mac",
        _ => "Linux",
    }
}

/// The launcher works once it has shown what GitHub said. After a while also without that: GitHub may take long, and the
/// window may be hidden.
fn is_surely_up(has_shown: bool, open_for: Option<Duration>) -> bool {
    has_shown || open_for.is_some_and(|passed| passed > SURELY_UP)
}

fn megabytes(bytes: u64) -> String {
    format!("{:.0} MB", (bytes as f64 / 1e6).max(1.0))
}

impl App {
    pub fn new(context: &Context, store: Store, up: Up) -> Self {
        look::set(context);
        let (tell, news) = channel();
        let own = start::own();
        let mut app = Self {
            context: context.clone(),
            own,
            up,
            opened: None,
            settings: store.settings(),
            games: releases::games(&store.releases(), SYSTEM),
            installed: store.installed(Kind::Game),
            is_application: applications::is_there(&store),
            selected: None,
            pictures: HashMap::new(),
            slides: HashMap::new(),
            is_making_slide: false,
            clock: 0.0,
            stands_still: false,
            picked: None,
            before: None,
            on_top: String::new(),
            is_picking: false,
            is_reading: false,
            is_ground_clicked: false,
            busy: None,
            error: None,
            offline: None,
            has_asked: false,
            listed: None,
            update: None,
            is_replaced: false,
            is_closed: Arc::default(),
            asked_github: Instant::now(),
            has_played: false,
            is_asking: false,
            is_drawn: false,
            is_up: false,
            news,
            tell,
            waiting: 0,
            store,
        };
        let first = image::load_from_memory(include_bytes!("../../site/pictures/rain.webp")).expect("it's a picture");
        app.pictures.insert(
            FIRST.into(),
            Picture { has_failed: false, image: Some(Arc::new(first.into_rgba8())), drawn: HashMap::new() },
        );
        app.ask_github();
        app
    }

    /// Whether the window should close, as the game has started.
    pub fn has_played(&self) -> bool {
        self.has_played
    }

    /// Whether a newer launcher runs in place of this one.
    pub fn is_replaced(&self) -> bool {
        self.is_replaced
    }

    /// The window was closed.
    pub fn close(&self) {
        self.is_closed.store(true, Ordering::Relaxed);
    }

    /// Whether there's nothing left to do. Without a window, it still gets a newer launcher: otherwise whoever always
    /// plays right away would never have one.
    pub fn is_done(&self) -> bool {
        let is_starting = self.update.as_ref().is_some_and(|update| update.is_starting);
        self.is_replaced
            || self.is_closed.load(Ordering::Relaxed) && !is_starting
            || self.has_played && !self.is_asking && self.update.is_none()
    }

    /// Whether something has to be done soon, also if nothing is drawn.
    pub fn is_restless(&self) -> bool {
        self.waiting > 0 || !self.is_up
    }

    /// Do what doesn't take a window that can be seen. Returns whether there may be something new to show.
    pub fn go_on(&mut self) -> bool {
        let has_news = self.hear();
        if self.asked_github.elapsed() > ASKS_GITHUB && !self.is_asking && !self.has_played {
            self.ask_github();
        }
        if !self.is_up && is_surely_up(self.is_drawn && self.has_asked, self.opened.map(|at| at.elapsed())) {
            self.is_up = true;
            self.up.tell();
            // One that isn't a release would never update itself.
            if self.own.is_some() {
                if let Err(error) = applications::add_first_time(&self.store) {
                    say!("{error}");
                }
                self.is_application = applications::is_there(&self.store);
            }
        }
        // Only now is it known which ones are broken.
        if let Some(all) = self.listed.take_if(|_| self.is_up) {
            self.get_update(&all);
        }
        has_news
    }

    /// Show the pictures as they are after so many seconds.
    pub fn skip(&mut self, seconds: f32) {
        self.clock = seconds;
    }

    /// Look as if this part of a newer launcher was there.
    pub fn pretend_to_update(&mut self, part: f32) {
        let (version, size) = ("9.9.9".parse().expect("it's a version"), 10_000_000);
        self.update = Some(Update {
            version,
            got: (part * size as f32) as u64,
            size,
            is_starting: part >= 1.0,
            is_for_later: false,
        });
    }

    /// Let the pictures only change when one is picked.
    pub fn stand_still(&mut self) {
        self.stands_still = true;
    }

    /// Whether something is still going on.
    pub fn is_waiting(&self) -> bool {
        self.waiting > 0
    }

    pub fn was_opened(&mut self) {
        self.opened = Some(Instant::now());
    }

    pub fn was_shown(&mut self) {
        self.is_drawn = true;
    }

    /// Do something in the background.
    fn work(&mut self, work: impl FnOnce(&dyn Fn(News)) -> News + Send + 'static) {
        self.waiting += 1;
        let (tell, context) = (self.tell.clone(), self.context.clone());
        std::thread::spawn(move || {
            let say = |news| {
                let _ = tell.send(news);
                context.request_repaint();
            };
            say(work(&say));
        });
    }

    fn ask_github(&mut self) {
        (self.asked_github, self.is_asking) = (Instant::now(), true);
        self.work(|_| News::Releases(web::releases()));
    }

    /// Returns whether there was any news.
    fn hear(&mut self) -> bool {
        let mut has_news = false;
        while let Ok(news) = self.news.try_recv() {
            has_news = true;
            if !matches!(news, News::Got(_) | News::GotLauncher(_)) {
                self.waiting -= 1;
            }
            match news {
                News::Releases(Ok(all)) => {
                    (self.has_asked, self.is_asking, self.offline) = (true, false, None);
                    self.pictures.retain(|_, picture| !picture.has_failed);
                    if let Err(error) = self.store.keep_releases(&all) {
                        self.error = Some(format!("Couldn't save the list of releases: {error}"));
                    }
                    self.games = releases::games(&all, SYSTEM);
                    self.listed = Some(all);
                }
                News::Releases(Err(error)) => {
                    (self.has_asked, self.is_asking, self.offline) = (true, false, Some(error));
                }
                News::Picture(at, image) => {
                    if let Some(picture) = self.pictures.get_mut(&at) {
                        picture.has_failed = image.is_err();
                        picture.image = image.ok().map(Arc::new);
                    }
                }
                News::Slide(at, slide) => {
                    self.is_making_slide = false;
                    self.slides.insert(at, slide);
                }
                News::Got(bytes) => {
                    if let Some(busy) = &mut self.busy {
                        busy.got = bytes;
                    }
                }
                News::Played(played) => {
                    self.busy = None;
                    self.installed = self.store.installed(Kind::Game);
                    self.has_played = played.is_ok();
                    self.error = played.err();
                }
                News::GotLauncher(bytes) => {
                    if let Some(update) = &mut self.update {
                        update.got = bytes;
                    }
                }
                News::Launcher(Ok(())) => self.start_update(),
                // It's tried again the next time that GitHub is asked.
                News::Launcher(Err(error)) => {
                    let error = format!("Couldn't update the launcher: {error}");
                    if self.update.take().is_some_and(|update| update.is_for_later) {
                        // What there is to say of the game matters more.
                        say!("{error}");
                    } else {
                        self.error = Some(error);
                    }
                }
                News::Replaced(true) => self.is_replaced = true,
                // It was only stopped.
                News::Replaced(false) if self.is_closed.load(Ordering::Relaxed) => self.update = None,
                News::Replaced(false) => {
                    if let Some(Update { version, .. }) = self.update.take() {
                        self.up.is_broken(self.store.folder(Kind::Launcher, version));
                        if self.is_up {
                            self.up.tell();
                        }
                        self.error =
                            Some(format!("Launcher {version} doesn't work here, so this is still the old one"));
                    }
                }
            }
        }
        has_news
    }

    /// Get a newer launcher, if there's one.
    fn get_update(&mut self, all: &[Listed]) {
        let Some(own) = self.own else { return };
        start::tidy(&self.store, own);
        let Some((version, asset)) = releases::newer_launcher(all, own, SYSTEM) else { return };
        // Not one that has been tried, and is broken.
        if self.update.is_some() || self.store.folder(Kind::Launcher, version).join("broken").exists() {
            return;
        }
        let is_for_later = self.busy.is_some() || self.has_played;
        self.update = Some(Update { version, got: 0, size: asset.size, is_starting: false, is_for_later });
        let store = self.store.clone();
        self.work(move |say| {
            let folder = store.folder(Kind::Launcher, version);
            if folder.exists() {
                // Whoever started this one may have tried it before, and only marks it as broken once this one works.
                std::thread::sleep(MARKS_BROKEN);
                if folder.join("broken").exists() {
                    return News::Launcher(Err(format!("{version} doesn't work here")));
                }
            }
            let tell = in_steps(asset.size, |got| say(News::GotLauncher(got)));
            News::Launcher(store.install(Kind::Launcher, version, &asset, tell))
        });
    }

    /// Go on as the newer launcher, now that it's there.
    fn start_update(&mut self) {
        let Some(update) = self.update.as_mut().filter(|update| !update.is_for_later) else {
            self.update = None;
            return;
        };
        update.is_starting = true;
        let (store, version, is_closed) = (self.store.clone(), update.version, self.is_closed.clone());
        self.work(move |_| News::Replaced(start::replace(&store, version, &is_closed)));
    }

    /// Start this version, and get it first if it isn't there.
    fn play(&mut self, version: Version) {
        if self.busy.is_some() {
            return;
        }
        let is_installed = self.installed.contains(&version);
        let asset = self.games.iter().find(|game| game.version == version).and_then(|game| game.asset.clone());
        let asset = asset.filter(|_| !is_installed);
        if !is_installed && asset.is_none() {
            return;
        }
        self.error = None;
        self.busy = Some(Busy { version, got: 0, size: asset.as_ref().map_or(0, |asset| asset.size) });
        let store = self.store.clone();
        self.work(move |say| {
            let get = |asset: &Asset| {
                store.install(Kind::Game, version, asset, in_steps(asset.size, |got| say(News::Got(got))))
            };
            let got = asset.as_ref().map_or(Ok(()), get);
            News::Played(got.and_then(|()| start::play(&store.program(Kind::Game, version))))
        });
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let window = ui.max_rect();
        move_window(ui, window, &mut self.is_ground_clicked);
        self.show_page(ui, window);
        if HAS_OWN_BUTTONS {
            window_buttons(ui, window);
            resize_window(ui, window);
        }
    }

    fn show_page(&mut self, ui: &mut Ui, window: Rect) {
        let shown = shown(&self.games, &self.installed, self.settings.candidates);
        let is_there = |version: &Version| shown.iter().any(|game| game.version == *version);
        let selected = self.selected.filter(is_there).or_else(|| newest(&shown, &self.installed));
        let game = shown.iter().find(|game| Some(game.version) == selected);
        let pictures = self.usable(game.map_or(&[][..], |game| &game.notes.pictures));
        self.draw_slides(ui, window, &pictures);
        // Nothing else can be done until then.
        if let Some(update) = self.update.as_ref().filter(|update| !update.is_for_later) {
            show_update(ui, window, update);
            return;
        }
        if let Some(game) = game.filter(|_| self.is_reading) {
            self.read(ui, window, game);
            return;
        }
        shade(ui, window);
        shadowed(ui, window.min + vec2(EDGE, EDGE + 8.0), "TAIGA", dots(ui.ctx(), 3.0));
        let play =
            Rect::from_min_size(pos2(window.left() + EDGE, window.bottom() - EDGE - TALL), vec2(PLAY_WIDTH, TALL));
        self.about_game(ui, play.left_top() - vec2(0.0, 22.0), window.width() - 2.0 * EDGE, game);
        self.play_button(ui, play, game);
        let picker = self.picker(ui, play.right_top(), &shown, game);
        if game.is_some_and(|game| !game.notes.rest.is_empty()) {
            let area = Rect::from_min_size(picker.right_top() + vec2(12.0, 0.0), vec2(NOTES_WIDTH, TALL));
            self.is_reading = block_button(ui, area, "notes", true, [STONE, LIGHT_STONE]).clicked();
            ui.painter().text(area.center(), Align2::CENTER_CENTER, "Patch notes", plain(16.0), WHITE);
        }
        self.slide_buttons(ui, pos2(window.right() - EDGE, play.center().y), pictures.len());
    }

    /// What a version is called, and what it's about. It ends at this height.
    fn about_game(&self, ui: &Ui, bottom: Pos2, room: f32, game: Option<&Game>) {
        let is_installed = game.is_some_and(|game| self.installed.contains(&game.version));
        let trouble = self.error.as_ref().or(self.offline.as_ref().filter(|_| !is_installed));
        let blurb = match (trouble, game) {
            (Some(trouble), _) => (trouble.clone(), RED),
            (None, Some(Game { asset: None, .. })) if !is_installed => (format!("Not out for {} yet", system()), TEXT),
            (None, Some(game)) => (game.blurb.clone(), TEXT),
            (None, None) if self.has_asked => ("Nothing has been released yet".into(), TEXT),
            (None, None) => ("Looking for the game...".into(), TEXT),
        };
        let mut top = bottom;
        if !blurb.0.is_empty() {
            let mut job = egui::text::LayoutJob::simple(blurb.0, plain(18.0), blurb.1, room.min(580.0));
            job.wrap.max_rows = 3;
            let laid_out = ui.painter().layout_job(job);
            top.y -= laid_out.size().y;
            ui.painter().galley(top, laid_out, blurb.1);
            top.y -= 14.0;
        }
        let Some(game) = game else { return };
        let (title, about) = titles(game, true);
        // As big as there's room for.
        // A name is worth more room than a number.
        let most = if game.name.is_some() { 7.0 } else { 5.0 };
        let fits = |size: &f32| *size <= most && title.chars().count() as f32 * dots(ui.ctx(), *size).size < room;
        let font = dots(ui.ctx(), [7.0, 6.0, 5.0, 4.0, 3.0].into_iter().find(fits).unwrap_or(2.0));
        top.y -= font.size / 2.0;
        shadowed(ui, top, &title, font.clone());
        top.y -= font.size / 2.0 + 20.0;
        ui.painter().text(top, Align2::LEFT_CENTER, about, plain(15.0), TEXT);
    }

    fn play_button(&mut self, ui: &Ui, area: Rect, game: Option<&Game>) {
        let small = |text: String, color| {
            let at = area.center_bottom() - vec2(0.0, 13.0);
            ui.painter().text(at, Align2::CENTER_CENTER, text, plain(13.0), color);
        };
        let big = |text: &str, dot, up, color| {
            let at = area.center() - vec2(0.0, up);
            ui.painter().text(at, Align2::CENTER_CENTER, text, dots(ui.ctx(), dot), color);
        };
        if let Some(Busy { got, size, .. }) = &self.busy {
            let part = if *size > 0 { *got as f32 / *size as f32 } else { 1.0 };
            ui.painter().rect_filled(area, 0.0, GLASS);
            ui.painter().rect_filled(area.with_max_x(area.left() + area.width() * part), 0.0, PINE);
            if part < 1.0 {
                big(&format!("{:.0}%", part * 100.0), 3.0, 8.0, WHITE);
                small(format!("{} of {}", megabytes(*got), megabytes(*size)), WHITE);
            } else {
                big("Starting", 2.0, 0.0, WHITE);
            }
            return;
        }
        let is_installed = game.is_some_and(|game| self.installed.contains(&game.version));
        let size = game.and_then(|game| game.asset.as_ref()).filter(|_| !is_installed).map(|asset| asset.size);
        let can = is_installed || size.is_some();
        let button = block_button(ui, area, "play", can, [PINE, LIGHT_PINE]);
        big(
            "Play",
            if size.is_some() { 3.0 } else { 4.0 },
            if size.is_some() { 6.0 } else { 0.0 },
            if can { WHITE } else { GRAY },
        );
        if let Some(size) = size {
            small(format!("{} download", megabytes(size)), WHITE);
        }
        if let Some(game) = game.filter(|_| button.clicked()) {
            self.play(game.version);
        }
    }

    /// The other part of the play button: which version it plays, and the list to pick another from. Returns where it is.
    fn picker(&mut self, ui: &mut Ui, left_top: Pos2, shown: &[Game], game: Option<&Game>) -> Rect {
        let font = dots(ui.ctx(), 2.0);
        let version = self.busy.as_ref().map(|busy| busy.version).or(game.map(|game| game.version));
        let name = version.map(|version| version.to_string()).unwrap_or_default();
        let width = name.chars().count() as f32 * font.size + 60.0;
        let area = Rect::from_min_size(left_top + vec2(2.0, 0.0), vec2(width, TALL));
        let button = block_button(ui, area, "picker", true, [STONE, LIGHT_STONE]);
        ui.painter().text(area.left_center() + vec2(16.0, 0.0), Align2::LEFT_CENTER, name, font, WHITE);
        // Up, as that's where the list is.
        let tip = area.right_center() - vec2(23.0, 4.0);
        let arrow = [tip + vec2(-7.0, 7.0), tip, tip + vec2(7.0, 7.0)].to_vec();
        ui.painter().add(egui::Shape::line(arrow, egui::Stroke::new(2.5, WHITE)));
        if button.clicked() {
            self.is_picking = !self.is_picking;
        }
        if !self.is_picking {
            return area;
        }
        let most = area.top() - EDGE - ABOUT - 12.0;
        let list = (shown.len() as f32 * ROW).min(most);
        let size = vec2(400.0, list + 8.0 + ABOUT);
        let place = Rect::from_min_size(pos2(area.left(), area.top() - 8.0 - size.y), size);
        let versions = egui::Area::new(egui::Id::unique("versions")).order(egui::Order::Foreground);
        versions.fixed_pos(place.min).show(ui.ctx(), |ui| {
            ui.allocate_rect(place, Sense::click());
            ui.painter().rect_filled(place, 0.0, PAGE.to_opaque());
            let rows = Rect::from_min_size(place.min + vec2(0.0, 8.0), vec2(size.x, list));
            ui.scope_builder(egui::UiBuilder::new().max_rect(rows), |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    shown
                        .iter()
                        .for_each(|each| self.version(ui, each, game.is_some_and(|g| g.version == each.version)));
                });
            });
            self.about(ui, Rect::from_min_max(pos2(place.left(), place.bottom() - ABOUT + 8.0), place.max));
        });
        let is_elsewhere = ui.input(|input| {
            let at = input.pointer.interact_pos().filter(|_| input.pointer.any_pressed());
            input.key_pressed(egui::Key::Escape) || at.is_some_and(|at| !place.contains(at) && !area.contains(at))
        });
        self.is_picking &= !is_elsewhere;
        area
    }

    fn version(&mut self, ui: &mut Ui, game: &Game, is_selected: bool) {
        let (area, row) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
        if !ui.is_rect_visible(area) {
            return;
        }
        let row = row.on_hover_cursor(CursorIcon::PointingHand);
        if is_selected || row.contains_pointer() || row.has_focus() {
            ui.painter().rect_filled(area, 0.0, if is_selected { POINTED_AT } else { RAISED });
        }
        let thumb = Rect::from_min_size(area.min + vec2(12.0, (ROW - THUMB.y) / 2.0), THUMB);
        ui.painter().rect_filled(thumb, 0.0, RAISED);
        self.draw_picture(ui, thumb, &self.usable(&game.notes.pictures)[0].clone(), "thumb");
        let (title, about) = titles(game, false);
        let left = thumb.right() + 14.0;
        let is_installed = self.installed.contains(&game.version) && self.busy.is_none();
        let room = area.right() - if is_installed { 90.0 } else { 12.0 } - left;
        line(ui.painter(), pos2(left, area.center().y - 11.0), room, &title, dots(ui.ctx(), 2.0), WHITE);
        line(ui.painter(), pos2(left, area.center().y + 13.0), room, &about, plain(14.0), TEXT);
        if is_installed {
            let remove = Rect::from_center_size(pos2(area.right() - 46.0, area.center().y), vec2(68.0, 28.0));
            let button = button_at(ui, remove, ("remove", game.version), true, [RAISED, POINTED_AT]);
            ui.painter().text(remove.center(), Align2::CENTER_CENTER, "Remove", plain(13.0), TEXT);
            if button.clicked() {
                self.error = self.store.remove(Kind::Game, game.version).err();
                self.installed = self.store.installed(Kind::Game);
                return;
            }
        }
        if row.clicked() {
            (self.selected, self.error, self.is_picking) = (Some(game.version), None, false);
            (self.clock, self.picked) = (0.0, None);
        }
    }

    /// Under the versions: whether release candidates are shown, whether the launcher is among the applications, and which
    /// launcher this is.
    fn about(&mut self, ui: &Ui, area: Rect) {
        let top = Rect::from_min_size(area.min, vec2(area.width(), 38.0));
        let row = button_at(ui, top, "candidates", true, [Color32::TRANSPARENT, RAISED]);
        let square = Rect::from_center_size(top.left_center() + vec2(22.0, 0.0), Vec2::splat(18.0));
        ui.painter().rect_filled(square, 0.0, POINTED_AT);
        if self.settings.candidates {
            ui.painter().rect_filled(square.shrink(5.0), 0.0, WHITE);
        }
        let at = square.right_center() + vec2(12.0, 0.0);
        ui.painter().text(at, Align2::LEFT_CENTER, "Show release candidates", plain(15.0), TEXT);
        if row.clicked() {
            self.settings.candidates = !self.settings.candidates;
            let kept = self.store.keep_settings(&self.settings);
            self.error = kept.err().map(|error| format!("Couldn't save that: {error}"));
        }
        self.application_button(ui, Rect::from_min_size(top.left_bottom() + vec2(12.0, 4.0), vec2(190.0, 30.0)));
        let own = self.own.map_or("dev".into(), |own| own.to_string());
        let at = pos2(area.left() + 13.0, area.bottom() - 22.0);
        line(ui.painter(), at, area.width() - 26.0, &format!("Launcher {own}"), plain(13.0), GRAY);
    }

    fn application_button(&mut self, ui: &Ui, area: Rect) {
        let button = button_at(ui, area, "applications", true, [RAISED, POINTED_AT]);
        let text = if self.is_application { "Remove from applications" } else { "Add to applications" };
        ui.painter().text(area.center(), Align2::CENTER_CENTER, text, plain(14.0), TEXT);
        if button.clicked() {
            let change = if self.is_application { applications::remove } else { applications::add };
            self.error = change(&self.store).err();
            self.is_application = applications::is_there(&self.store);
        }
    }

    /// The patch notes, on a page of their own.
    fn read(&mut self, ui: &mut Ui, window: Rect, game: &Game) {
        ui.painter().rect_filled(window, 0.0, PAGE);
        let back = Rect::from_min_size(window.min + vec2(EDGE, EDGE), vec2(100.0, 40.0));
        let is_back = button_at(ui, back, "back", true, [RAISED, POINTED_AT]).clicked();
        ui.painter().text(back.center(), Align2::CENTER_CENTER, "Back", plain(16.0), WHITE);
        self.is_reading = !(is_back || ui.input(|input| input.key_pressed(egui::Key::Escape)));
        // The window's edge is for resizing it, not for scrolling.
        let edge = if HAS_OWN_BUTTONS { GRIP } else { 0.0 };
        let page = window.with_min_y(back.bottom() + 24.0).with_max_x(window.right() - edge);
        ui.scope_builder(egui::UiBuilder::new().max_rect(page), |ui| {
            // Each starts at its top.
            let scroll = egui::ScrollArea::vertical().id_salt(game.version.to_string()).auto_shrink(false);
            scroll.show(ui, |ui| {
                let side = ((page.width() - COLUMN) / 2.0).max(EDGE);
                ui.horizontal_top(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(page.width() - 2.0 * side);
                        ui.spacing_mut().item_spacing.y = 12.0;
                        let (title, about) = titles(game, true);
                        ui.label(egui::RichText::new(title).font(dots(ui.ctx(), 4.0)).color(WHITE));
                        ui.label(egui::RichText::new(about).font(plain(15.0)).color(GRAY));
                        text(ui, &game.notes.blurb, &plain(19.0), WHITE);
                        game.notes.rest.iter().for_each(|block| self.block(ui, block));
                        ui.add_space(48.0);
                    });
                });
            });
        });
    }

    fn block(&mut self, ui: &mut Ui, block: &Block) {
        match block {
            Block::Heading(spans) => {
                ui.add_space(8.0);
                text(ui, spans, &dots(ui.ctx(), 2.0), WHITE);
            }
            Block::Text(spans) => text(ui, spans, &plain(17.0), TEXT),
            Block::Item(depth, spans) => {
                ui.horizontal_top(|ui| {
                    ui.add_space(18.0 * *depth as f32);
                    let (dot, _) = ui.allocate_exact_size(vec2(8.0, 21.0), Sense::hover());
                    let dot = Rect::from_center_size(dot.left_center() + vec2(3.0, 0.0), Vec2::splat(5.0));
                    ui.painter().rect_filled(dot, 0.0, GRAY);
                    ui.vertical(|ui| text(ui, spans, &plain(17.0), TEXT));
                });
            }
            Block::Picture(at) => {
                self.fetch(at);
                let size =
                    self.pictures[at].image.as_ref().map(|image| vec2(image.width() as f32, image.height() as f32));
                if let Some(size) = size {
                    let width = ui.available_width();
                    let (area, _) =
                        ui.allocate_exact_size(vec2(width, (width * size.y / size.x).round()), Sense::hover());
                    if ui.is_rect_visible(area) {
                        self.draw_picture(ui, area, at, "notes");
                    }
                }
            }
        }
    }

    /// Those of a version's pictures that can be had, or the one that's always there.
    fn usable(&self, pictures: &[String]) -> Vec<String> {
        let has_failed = |at: &String| self.pictures.get(at).is_some_and(|picture| picture.has_failed);
        let usable: Vec<String> = pictures.iter().filter(|at| !has_failed(at)).cloned().collect();
        if usable.is_empty() { vec![FIRST.into()] } else { usable }
    }

    /// Fill the window with a version's pictures, one after another.
    fn draw_slides(&mut self, ui: &Ui, window: Rect, pictures: &[String]) {
        ui.painter().rect_filled(window, 0.0, DARK);
        let is_moving = pictures.len() > 1 && self.picked.is_none() && !self.is_reading && !self.stands_still;
        if is_moving && ui.input(|input| input.focused) {
            // Not all the time that it was out of sight.
            self.clock += ui.input(|input| input.stable_dt).min(0.1);
            ui.ctx().request_repaint();
        }
        let size = pixels(window.size(), ui.ctx().pixels_per_point());
        for at in pictures {
            self.make_slide(ui, at, size);
        }
        let shown = match self.picked {
            Some(picked) => vec![slides::Shown::still(picked.min(pictures.len() - 1))],
            None => slides::at(self.clock, pictures.len()),
        };
        let top = &pictures[shown[0].index];
        // The next one fades in by itself. Anything else is another version, or was picked.
        let is_next = shown.len() == 1 && is_moving && self.clock > 1.0;
        if *top != self.on_top && self.slides.contains_key(top) {
            let last = std::mem::replace(&mut self.on_top, top.clone());
            self.before = Some((last, Instant::now())).filter(|(last, _)| !is_next && !last.is_empty());
        }
        self.before.take_if(|(_, since)| since.elapsed().as_secs_f32() > CHANGES);
        let mut part = 1.0;
        if let Some((last, since)) = &self.before {
            part = since.elapsed().as_secs_f32() / CHANGES;
            self.draw_slide(ui, window, last, 1.0, 1.0);
            ui.ctx().request_repaint();
        } else if !self.slides.contains_key(top) {
            // Until it's there.
            self.draw_slide(ui, window, &self.on_top, 1.0, 1.0);
        }
        for slides::Shown { index, alpha, zoom } in shown {
            self.draw_slide(ui, window, &pictures[index], alpha * part, zoom);
        }
        let last = self.before.as_ref().map(|(last, _)| last);
        self.slides.retain(|at, _| pictures.contains(at) || *at == self.on_top || Some(at) == last);
    }

    fn draw_slide(&self, ui: &Ui, window: Rect, at: &str, alpha: f32, zoom: f32) {
        if let Some(slide) = self.slides.get(at) {
            let part = Rect::from_center_size(
                pos2(0.5, 0.5),
                part_shown(slide.texture.resolution_vec2(), window.size()) / zoom,
            );
            ui.painter().image(slide.texture.id(), window, part, Color32::WHITE.gamma_multiply(alpha));
        }
    }

    /// Have a picture be as big as the window, in the background. Until it's ready, the last one stays.
    fn make_slide(&mut self, ui: &Ui, at: &str, size: [u32; 2]) {
        self.fetch(at);
        let Some(image) = self.pictures[at].image.clone().filter(|_| !self.is_making_slide) else { return };
        // Sharp, also when it's closest.
        let size = size.map(|side| (side as f32 * slides::ZOOM) as u32);
        let size = at_most(cover(image.dimensions().into(), size), ui.input(|input| input.max_texture_side) as u32);
        if self.slides.get(at).is_some_and(|slide| slide.texture.resolution() == size.map(|side| side as usize)) {
            return;
        }
        self.is_making_slide = true;
        let (at, context) = (at.to_string(), self.context.clone());
        self.work(move |_| {
            let texture = context.load_texture(&at, colors(&fit(&image, size)), egui::TextureOptions::LINEAR);
            News::Slide(at, Slide { texture })
        });
    }

    /// One for each picture, from this place on to the left.
    fn slide_buttons(&mut self, ui: &Ui, right: Pos2, count: usize) {
        if count < 2 {
            return;
        }
        let now = self.picked.unwrap_or_else(|| slides::at(self.clock, count)[0].index);
        for index in 0..count {
            let at = right - vec2(8.0 + 24.0 * (count - 1 - index) as f32, 0.0);
            let area = Rect::from_center_size(at, vec2(24.0, 40.0));
            let button = button_at(ui, area, ("slide", index), true, [Color32::TRANSPARENT; 2]);
            let is_lit = index == now || button.hovered() || button.has_focus();
            let square = Rect::from_center_size(at, Vec2::splat(10.0));
            ui.painter().rect_filled(square.translate(Vec2::splat(1.5)), 0.0, Color32::from_black_alpha(140));
            ui.painter().rect_filled(square, 0.0, WHITE.gamma_multiply(if is_lit { 1.0 } else { 0.4 }));
            if button.clicked() {
                self.picked = Some(index);
            }
        }
    }

    /// Get a picture, the first time that it's needed.
    fn fetch(&mut self, at: &str) {
        if !self.pictures.contains_key(at) {
            self.pictures.insert(at.into(), Picture { has_failed: false, image: None, drawn: HashMap::new() });
            let (store, at) = (self.store.clone(), at.to_string());
            self.work(move |_| {
                let image = store.picture(&at);
                News::Picture(at, image)
            });
        }
    }

    /// Fill this with a picture, as big as it's shown there, so that it's sharp.
    fn draw_picture(&mut self, ui: &Ui, area: Rect, at: &str, place: &'static str) {
        self.fetch(at);
        let most = ui.input(|input| input.max_texture_side);
        let size = at_most(pixels(area.size(), ui.ctx().pixels_per_point()), most as u32);
        let Some(Picture { image: Some(image), drawn, .. }) = self.pictures.get_mut(at) else { return };
        let is_right = |drawn: &egui::TextureHandle| drawn.resolution() == size.map(|side| side as usize);
        if !drawn.get(place).is_some_and(is_right) {
            let texture = ui.ctx().load_texture(at, colors(&fit(image, size)), egui::TextureOptions::LINEAR);
            drawn.insert(place, texture);
        }
        ui.painter().image(drawn[place].id(), area, WHOLE, Color32::WHITE);
    }
}

/// Tells of a download of this size only so often that it can be seen.
fn in_steps(size: u64, mut tell: impl FnMut(u64)) -> impl FnMut(u64) {
    let mut told = 0;
    move |got| {
        if got - told > size / 200 || got == size {
            told = got;
            tell(got);
        }
    }
}

/// What's there in place of everything else while the launcher updates itself.
fn show_update(ui: &Ui, window: Rect, update: &Update) {
    let Update { version, got, size, is_starting, .. } = update;
    shade(ui, window);
    shadowed(ui, window.min + vec2(EDGE, EDGE + 8.0), "TAIGA", dots(ui.ctx(), 3.0));
    let area = Rect::from_min_max(
        pos2(window.left() + EDGE, window.bottom() - EDGE - 12.0),
        window.right_bottom() - Vec2::splat(EDGE),
    );
    let part = if *is_starting { 1.0 } else { *got as f32 / (*size).max(1) as f32 };
    ui.painter().rect_filled(area, 0.0, GLASS);
    ui.painter().rect_filled(area.with_max_x(area.left() + area.width() * part), 0.0, LIGHT_PINE);
    let about = if *is_starting {
        format!("Starting launcher {version}")
    } else {
        format!("Launcher {version}  ·  {} of {}", megabytes(*got), megabytes(*size))
    };
    let at = area.left_top() - vec2(0.0, 24.0);
    ui.painter().text(at, Align2::LEFT_CENTER, about, plain(18.0), TEXT);
    shadowed(ui, at - vec2(0.0, 40.0), "Updating the launcher", dots(ui.ctx(), 4.0));
}

const WHOLE: Rect = Rect { min: Pos2::ZERO, max: Pos2::new(1.0, 1.0) };

fn pixels(size: Vec2, scale: f32) -> [u32; 2] {
    [size.x, size.y].map(|side| (side * scale).round().max(1.0) as u32)
}

/// How big a picture has to be to fill this size with its middle. Not bigger than it is, as that wouldn't be sharper.
fn cover(picture: [u32; 2], [width, height]: [u32; 2]) -> [u32; 2] {
    let scale = (width as f32 / picture[0] as f32).max(height as f32 / picture[1] as f32).min(1.0);
    picture.map(|side| ((side as f32 * scale).round() as u32).max(1))
}

/// How much of a picture is seen when its middle fills a window, from 0 to 1 each way.
fn part_shown(picture: Vec2, window: Vec2) -> Vec2 {
    let scale = window / picture;
    scale / scale.max_elem()
}

/// The same shape, but with no side longer than this.
fn at_most([width, height]: [u32; 2], most: u32) -> [u32; 2] {
    let shrink = (most as f32 / width.max(height) as f32).min(1.0);
    [width, height].map(|side| ((side as f32 * shrink) as u32).clamp(1, most))
}

fn colors(image: &RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image)
}

/// What a version goes by, and the rest of what's to know of it.
fn titles(game: &Game, with_year: bool) -> (String, String) {
    let (version, day) = (game.version.to_string(), day(&game.day, with_year));
    match &game.name {
        Some(name) if day.is_empty() => (name.clone(), version),
        Some(name) => (name.clone(), format!("{version}  ·  {day}")),
        None => (version, day),
    }
}

/// Darker where there's text on a picture, which is at the bottom left, and at the top.
fn shade(ui: &Ui, window: Rect) {
    const STEPS: u32 = 12;
    let mut mesh = egui::Mesh::default();
    for y in 0..=STEPS {
        for x in 0..=STEPS {
            let (across, down) = (x as f32 / STEPS as f32, y as f32 / STEPS as f32);
            let depth = ((down - 0.3) / 0.45).clamp(0.0, 1.0);
            let bottom = 0.85 * depth * depth * (3.0 - 2.0 * depth) * (1.0 - 0.7 * across);
            let top = 0.4 * (1.0 - down / 0.25).max(0.0);
            let dark = bottom.max(top);
            mesh.colored_vertex(window.min + window.size() * vec2(across, down), DARK.gamma_multiply(dark));
            if x < STEPS && y < STEPS {
                let corner = y * (STEPS + 1) + x;
                mesh.add_triangle(corner, corner + 1, corner + STEPS + 1);
                mesh.add_triangle(corner + STEPS + 1, corner + 1, corner + STEPS + 2);
            }
        }
    }
    ui.painter().add(mesh);
}

/// The middle of a picture that has the shape of this size, and is that big.
fn fit(image: &RgbaImage, [width, height]: [u32; 2]) -> RgbaImage {
    let (own_width, own_height) = image.dimensions();
    let scale = (own_width as f32 / width as f32).min(own_height as f32 / height as f32);
    let part = |side: u32, most: u32| ((side as f32 * scale).round() as u32).clamp(1, most);
    let (w, h) = (part(width, own_width), part(height, own_height));
    let middle = image::imageops::crop_imm(image, (own_width - w) / 2, (own_height - h) / 2, w, h);
    image::imageops::resize(&*middle, width, height, image::imageops::FilterType::Triangle)
}

/// Like "26 Dec", or with the year.
fn day(day: &str, with_year: bool) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut parts = day.split('-');
    let mut next = || parts.next()?.parse::<usize>().ok();
    let (Some(year), Some(month), Some(day)) = (next(), next(), next()) else { return String::new() };
    let Some(month) = month.checked_sub(1).and_then(|month| MONTHS.get(month)) else { return String::new() };
    if with_year { format!("{day} {month} {year}") } else { format!("{day} {month}") }
}

/// One line with its middle at this height, cut off if there's no room.
fn line(painter: &egui::Painter, left: Pos2, room: f32, text: &str, font: FontId, color: Color32) {
    let mut job = egui::text::LayoutJob::simple(text.into(), font, color, room);
    (job.wrap.max_rows, job.wrap.break_anywhere) = (1, true);
    let laid_out = painter.layout_job(job);
    painter.galley(left - vec2(0.0, laid_out.size().y / 2.0), laid_out, color);
}

fn shadowed(ui: &Ui, left: Pos2, text: &str, font: FontId) {
    let dot = font.size / 8.0;
    let shadow = Color32::from_black_alpha(200);
    ui.painter().text(left + Vec2::splat(dot / 2.0), Align2::LEFT_CENTER, text, font.clone(), shadow);
    ui.painter().text(left, Align2::LEFT_CENTER, text, font, WHITE);
}

/// The ground of a button, in the second color while it's pointed at.
fn button_at(
    ui: &Ui,
    area: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    can: bool,
    colors: [Color32; 2],
) -> Response {
    let button = ui.interact(area, ui.scope_id().with(id), if can { Sense::click() } else { Sense::hover() });
    let is_pointed_at = button.hovered() || button.has_focus();
    ui.painter().rect_filled(area, 0.0, if !can { RAISED } else { colors[usize::from(is_pointed_at)] });
    if can { button.on_hover_cursor(CursorIcon::PointingHand) } else { button }
}

/// A button like a block: lit from above, and pressed in while it's held.
fn block_button(ui: &Ui, area: Rect, id: &str, can: bool, colors: [Color32; 2]) -> Response {
    const RIM: f32 = 4.0;
    ui.painter().rect_filled(area, 0.0, GLASS);
    let button = button_at(ui, area, id, can, colors);
    let is_down = button.is_pointer_button_down_on();
    let (light, dark) = (Color32::from_white_alpha(if can { 50 } else { 15 }), Color32::from_black_alpha(90));
    let (above, below) = if is_down { (dark, Color32::TRANSPARENT) } else { (light, dark) };
    ui.painter().rect_filled(area.with_max_y(area.top() + RIM), 0.0, above);
    ui.painter().rect_filled(area.with_min_y(area.bottom() - RIM), 0.0, below);
    button
}

/// The window is moved by whatever isn't something else. As with other windows, twice makes it as big as the screen.
fn move_window(ui: &Ui, window: Rect, is_ground_clicked: &mut bool) {
    let ground = ui.interact(window.shrink(GRIP), ui.scope_id().with("ground"), Sense::click_and_drag());
    // The first of the two may have been on a button that's gone since.
    let was_ground_clicked = *is_ground_clicked;
    if ui.input(|input| input.pointer.primary_clicked()) {
        *is_ground_clicked = ground.clicked();
    }
    if ground.double_clicked() && was_ground_clicked {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!is_maximized(ui)));
    } else if ground.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

fn is_maximized(ui: &Ui) -> bool {
    ui.input(|input| input.viewport().maximized.unwrap_or(false))
}

/// At the top right: hide the window, make it as big as the screen, and close it.
fn window_buttons(ui: &Ui, window: Rect) {
    const HALF: f32 = 5.0;
    let line = egui::Stroke::new(1.5, WHITE);
    let place = |from_right: f32| Rect::from_min_size(window.right_top() - vec2(CONTROL.x * from_right, 0.0), CONTROL);
    let clear = [Color32::TRANSPARENT, LIT];
    let hide = button_at(ui, place(3.0), "hide", true, clear);
    let middle = hide.rect.center();
    ui.painter().line_segment([middle - vec2(HALF, 0.0), middle + vec2(HALF, 0.0)], line);
    if hide.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    let grow = button_at(ui, place(2.0), "grow", true, clear);
    let square = Rect::from_center_size(grow.rect.center(), Vec2::splat(2.0 * HALF));
    if is_maximized(ui) {
        let front = square.shrink2(vec2(1.0, 1.0)).translate(vec2(-1.0, 1.0));
        ui.painter().rect_stroke(front, 0.0, line, egui::StrokeKind::Middle);
        let back = [front.left_top() + vec2(3.0, -3.0), front.right_top() + vec2(3.0, -3.0)];
        ui.painter().line_segment(back, line);
        ui.painter().line_segment([back[1], front.right_bottom() + vec2(3.0, -3.0)], line);
    } else {
        ui.painter().rect_stroke(square, 0.0, line, egui::StrokeKind::Middle);
    }
    if grow.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!is_maximized(ui)));
    }
    let close = button_at(ui, place(1.0), "close", true, [Color32::TRANSPARENT, EMBER]);
    let middle = close.rect.center();
    for side in [vec2(HALF, HALF), vec2(HALF, -HALF)] {
        ui.painter().line_segment([middle - side, middle + side], line);
    }
    if close.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }
}

/// Which edge or corner of the window this is at.
fn edge_at(window: Rect, at: Pos2) -> Option<ResizeDirection> {
    let (west, east) = (at.x < window.left() + GRIP, at.x >= window.right() - GRIP);
    let (north, south) = (at.y < window.top() + GRIP, at.y >= window.bottom() - GRIP);
    Some(match (north, south, west, east) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (true, _, _, true) => ResizeDirection::NorthEast,
        (_, true, true, _) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::North,
        (_, true, ..) => ResizeDirection::South,
        (_, _, true, _) => ResizeDirection::West,
        (_, _, _, true) => ResizeDirection::East,
        _ => return None,
    })
}

/// Resize the window by its edges, which nothing else does without a border. There's a thin line, to tell it from others.
fn resize_window(ui: &Ui, window: Rect) {
    if is_maximized(ui) {
        return;
    }
    ui.painter().rect_stroke(window, 0.0, egui::Stroke::new(1.0, POINTED_AT), egui::StrokeKind::Inside);
    // On top of everything else, so that a button there isn't pressed as well.
    let sides = [
        window.with_max_x(window.left() + GRIP),
        window.with_min_x(window.right() - GRIP),
        window.with_max_y(window.top() + GRIP),
        window.with_min_y(window.bottom() - GRIP),
    ];
    let mut is_held = false;
    for (index, side) in sides.into_iter().enumerate() {
        let side = ui.interact(side, ui.scope_id().with(("side", index)), Sense::click_and_drag());
        is_held |= side.is_pointer_button_down_on();
    }
    let Some(edge) = ui.input(|input| input.pointer.hover_pos()).and_then(|at| edge_at(window, at)) else { return };
    ui.ctx().set_cursor_icon(match edge {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
    });
    if is_held && ui.input(|input| input.pointer.primary_pressed()) {
        ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(edge));
    }
}

/// Text with links in it.
fn text(ui: &mut Ui, spans: &[Span], font: &FontId, color: Color32) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for span in spans {
            let text = egui::RichText::new(&span.text).font(font.clone());
            match &span.link {
                Some(to) => drop(ui.hyperlink_to(text.color(ICE).underline(), to)),
                None => drop(ui.label(text.color(if span.is_strong { WHITE } else { color }))),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(version: &str, has_asset: bool) -> Game {
        let asset = Asset { name: String::new(), size: 1, digest: None, browser_download_url: String::new() };
        let asset = has_asset.then_some(asset);
        Game {
            version: v(version),
            day: String::new(),
            name: None,
            blurb: String::new(),
            notes: Notes::default(),
            asset,
        }
    }

    fn v(version: &str) -> Version {
        version.parse().unwrap()
    }

    #[test]
    fn it_works_also_if_github_is_slow_or_nobody_looks() {
        assert!(is_surely_up(true, Some(Duration::ZERO)));
        assert!(!is_surely_up(false, Some(Duration::from_secs(1))));
        // However long it takes to open the window: drawing in it may still fail.
        assert!(!is_surely_up(false, None));
        // Long before whoever started it gives up.
        assert!(is_surely_up(false, Some(start::TOO_LONG / 4)));
    }

    #[test]
    fn downloads_are_told_of_in_steps_and_at_the_end() {
        let mut told = Vec::new();
        let mut tell = in_steps(1000, |got| told.push(got));
        (1..=1000).for_each(&mut tell);
        drop(tell);
        assert!((100..=200).contains(&told.len()));
        assert_eq!(told.last(), Some(&1000));
    }

    #[test]
    fn the_window_is_only_resized_at_its_edges() {
        let window = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        assert_eq!(edge_at(window, pos2(1.0, 1.0)), Some(ResizeDirection::NorthWest));
        assert_eq!(edge_at(window, pos2(799.0, 599.0)), Some(ResizeDirection::SouthEast));
        assert_eq!(edge_at(window, pos2(400.0, 598.0)), Some(ResizeDirection::South));
        assert_eq!(edge_at(window, pos2(1.0, 300.0)), Some(ResizeDirection::West));
        assert_eq!(edge_at(window, pos2(400.0, 300.0)), None);
    }

    /// What the window is told to do, frame by frame, with a button in its middle for as long as `has_button`.
    fn told(frames: &[(Vec<egui::Event>, bool)]) -> Vec<ViewportCommand> {
        let context = Context::default();
        let window = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let (mut is_ground_clicked, mut told) = (false, Vec::new());
        // It has to have been drawn before anything in it can be clicked.
        let frames = [(Vec::new(), frames[0].1)].iter().chain(frames).cloned().collect::<Vec<_>>();
        for (index, (events, has_button)) in frames.into_iter().enumerate() {
            let time = Some(index as f64 * 0.02);
            let input = egui::RawInput { screen_rect: Some(window), time, events, ..Default::default() };
            let mut output = context.run_ui(input, |ui| {
                move_window(ui, window, &mut is_ground_clicked);
                if has_button {
                    button_at(ui, Rect::from_center_size(MIDDLE, Vec2::splat(50.0)), "it", true, [WHITE; 2]);
                }
                window_buttons(ui, window);
                resize_window(ui, window);
            });
            output.textures_delta.clear();
            told.extend(output.viewport_output.into_values().flat_map(|view| view.commands));
        }
        // egui's own.
        told.retain(|command| !matches!(command, ViewportCommand::SetTheme(_)));
        told
    }

    const MIDDLE: Pos2 = Pos2::new(400.0, 300.0);

    fn mouse(pos: Pos2, pressed: bool) -> Vec<egui::Event> {
        let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
        vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button, pressed, modifiers }]
    }

    #[test]
    fn only_clicking_twice_on_nothing_maximizes() {
        let twice = |has_button| {
            let again = [(mouse(MIDDLE, true), false), (mouse(MIDDLE, false), false)];
            told(&[&[(mouse(MIDDLE, true), has_button), (mouse(MIDDLE, false), has_button)], &again[..]].concat())
        };
        assert_eq!(twice(false), [ViewportCommand::Maximized(true)]);
        // The button is gone after the first click.
        assert_eq!(twice(true), []);
    }

    #[test]
    fn the_edge_of_a_button_only_resizes() {
        let click = |at| told(&[(mouse(at, true), true), (mouse(at, false), true)]);
        assert_eq!(click(pos2(780.0, 20.0)), [ViewportCommand::Close]);
        assert_eq!(click(pos2(798.0, 2.0)), [ViewportCommand::BeginResize(ResizeDirection::NorthEast)]);
        assert_eq!(click(pos2(780.0, 2.0)), [ViewportCommand::BeginResize(ResizeDirection::North)]);
    }

    #[test]
    fn it_can_be_moved_again_though_the_desktop_keeps_the_release() {
        let (from, to) = (pos2(200.0, 200.0), pos2(260.0, 200.0));
        let once = [(mouse(from, true), true), (vec![egui::Event::PointerMoved(to)], true)];
        let released = [(crate::window::released(to).to_vec(), true)];
        let moves = told(&[&once[..], &released, &once].concat());
        assert_eq!(moves, [ViewportCommand::StartDrag, ViewportCommand::StartDrag]);
    }

    #[test]
    fn pictures_fill_the_window_without_being_stretched() {
        for window in [[800, 600], [1600, 500], [500, 900]] {
            let shape = |[width, height]: [u32; 2]| vec2(width as f32, height as f32);
            let covering = cover([1920, 1080], window);
            assert!(covering[0] >= window[0] && covering[1] >= window[1]);
            // One that was made for another size looks the same until there's a better one.
            let [now, before] = [covering, cover([1920, 1080], [760, 480])].map(|size| {
                let part = part_shown(shape(size), shape(window));
                assert!(part.max_elem() == 1.0 && part.min_elem() > 0.0);
                part
            });
            assert!((now - before).length() < 0.01);
        }
        // It's never made bigger than it is.
        assert_eq!(cover([100, 50], [800, 600]), [100, 50]);
    }

    #[test]
    fn long_pictures_are_made_to_fit_the_graphics_card() {
        assert_eq!(at_most([1500, 900], 8192), [1500, 900]);
        assert_eq!(at_most([1000, 16384], 8192), [500, 8192]);
        assert_eq!(at_most([1, 90000], 8192), [1, 8192]);
    }

    #[test]
    fn candidates_are_hidden_unless_asked_for() {
        let games = [game("0.9.0-rc.1", true), game("0.8.0", true)];
        let versions = |candidates| {
            let shown = shown(&games, &[v("0.7.9"), v("0.8.0"), v("0.8.0-rc.3")], candidates);
            shown.iter().map(|game| game.version.to_string()).collect::<Vec<_>>()
        };
        // What's installed is there also if GitHub doesn't tell of it.
        assert_eq!(versions(false), ["0.8.0", "0.7.9"]);
        assert_eq!(versions(true), ["0.9.0-rc.1", "0.8.0", "0.8.0-rc.3", "0.7.9"]);
    }

    #[test]
    fn candidates_are_shown_while_there_is_nothing_else() {
        let versions = shown(&[game("0.9.0-rc.2", true), game("0.9.0-rc.1", true)], &[], false);
        assert_eq!(versions.len(), 2);
        assert_eq!(newest(&versions, &[]), Some(v("0.9.0-rc.2")));
    }

    #[test]
    fn the_newest_that_can_be_played_is_picked() {
        // A Mac gets its download later.
        let games = [game("0.9.0", false), game("0.8.0", true), game("0.7.0", true)];
        assert_eq!(newest(&games, &[]), Some(v("0.8.0")));
        assert_eq!(newest(&games, &[v("0.9.0")]), Some(v("0.9.0")));
        assert_eq!(newest(&games[..1], &[]), Some(v("0.9.0")));
        assert_eq!(newest(&[], &[]), None);
    }

    #[test]
    fn days_are_written_out() {
        assert_eq!((day("2026-12-06", false).as_str(), day("2026-12-06", true).as_str()), ("6 Dec", "6 Dec 2026"));
        assert_eq!(day("2026-13-06", true) + &day("", true), "");
    }

    #[test]
    fn pictures_are_cut_to_fit() {
        // Wider than it's shown: the sides are cut off.
        let wide =
            RgbaImage::from_fn(40, 10, |x, _| image::Rgba([if (15..25).contains(&x) { 200 } else { 0 }, 0, 0, 255]));
        let fitted = fit(&wide, [20, 20]);
        assert_eq!(fitted.dimensions(), (20, 20));
        assert!(fitted.pixels().all(|pixel| pixel.0 == [200, 0, 0, 255]));
    }
}
