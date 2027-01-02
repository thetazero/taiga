//! The main menu and its pages, and the one shown while paused.

use crate::audio::LAST;
use crate::globe::Globe;
use crate::hud::{self, GRAY, LETTER, Painter, RED, SHADE, WHITE};
use crate::servers::Server;
use crate::settings::{Setting, Settings};
use glam::Vec2;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use taiga_sim::character::Feature;
use taiga_sim::climate::year_and_day;
use taiga_sim::worlds::{self, Saved};
use taiga_sim::{Character, Inventory, LONGEST_PASSWORD, Nearby, Origin, PlayerId, Rules, Waiting, countdown};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Main,
    /// Tells that the game crashed the last time, when it's started again.
    Crashed,
    /// Where a world is named, and its seed picked, by looking at it.
    New,
    /// Where a world is picked: one that's saved here, a server that they've joined, or one that's open on this network.
    Play,
    /// Asks whether to open a world that was last played on another release.
    Release,
    /// Where the address of a world elsewhere is typed.
    Join,
    /// Where a player without a name says what others are to call them, before they join a world elsewhere.
    Called {
        /// Whether they picked that world from the list, and didn't type its address.
        is_listed: bool,
    },
    /// Where the password of that world is typed, if it has one.
    Password,
    /// Until that world opens, if they're early.
    Opening,
    /// Until they're let back in, if they died in a hardcore one.
    Out,
    /// While a world is told of, which is here or elsewhere, until the player can be in it.
    Loading {
        here: bool,
    },
    /// Opened from the pause menu, or else from the main one.
    Settings {
        paused: bool,
    },
    /// Where the player says who they are and what they look like. The same.
    Character {
        paused: bool,
    },
    /// What the keys do. The same.
    Controls {
        paused: bool,
    },
    Paused,
}

/// What a button does.
#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    Show(Page),
    /// Nothing at once: it's a slider.
    Slide(Setting),
    /// Turn it on or off.
    Switch(Setting),
    /// Nothing at once: it's where the name of a new world is typed.
    Name,
    /// Nothing at once: it's where the seed is typed.
    Seed,
    /// Nothing at once: it's where the name of the player is typed.
    Called,
    /// Nothing at once: `press` and `slide` choose another.
    Choose(Feature),
    /// Look some other way, at random.
    NewLook,
    /// Pick another seed at random.
    Reseed,
    /// Have its land made by another world gen.
    SwitchWorldGen,
    /// Have the new world be hardcore, or not.
    SwitchHardcore,
    /// Allow cheats in it, or not.
    SwitchCheats,
    /// Have advancements in it, or not.
    SwitchAdvancements,
    /// Start a world of this name, with land from this, and with these rules.
    Create(String, Origin, Rules),
    Load(PathBuf),
    /// Ask first, as it was last played on another release.
    Ask(PathBuf),
    /// Load the one that was asked about, and keep a copy of it.
    LoadAnyway,
    /// Nothing at once: it's where the address is typed.
    Address,
    /// Nothing at once: it's where the password is typed.
    Password,
    /// Play in the world at that address, with that password if it has one.
    Join,
    /// Play in the one at this address, which is listed.
    Visit(String),
    /// Take the one at this address out of the list.
    Forget(String),
    /// Copy what the player is known by, to send to whoever has a server.
    CopyId,
    /// Copy what the game wrote down when it crashed, to send to whoever makes it.
    CopyReport,
    /// Let others on the local network join this world.
    Open,
    /// Nothing: it only tells the address.
    Opened,
    Resume,
    /// Save, and go to the main menu.
    Leave,
    Quit,
}

pub struct Menu {
    page: Page,
    pub worlds: Vec<Saved>,
    /// The world that's asked about.
    pub asked: Option<Saved>,
    /// Those that they've joined.
    servers: Vec<Server>,
    /// Those that are open on this network.
    nearby: Vec<Nearby>,
    /// When that last changed where the buttons are.
    pub moved: Option<Instant>,
    /// The world that would be created.
    pub globe: Option<Globe>,
    /// What it's called, as far as it's typed.
    name: String,
    /// What it's called if nothing is.
    unnamed: String,
    pub rules: Rules,
    /// Whether typing goes to its seed, rather than its name.
    types_seed: bool,
    pub settings: Settings,
    /// What the main menu says if a faster graphics card isn't used.
    pub slow_card: Vec<String>,
    pub character: Character,
    /// The slider that's being dragged.
    dragged: Option<Setting>,
    /// Which button.
    selected: usize,
    /// How many rows of the list are scrolled past.
    scrolled: usize,
    /// Of the world to join.
    pub address: String,
    /// Of that world, as far as it's typed.
    pub password: String,
    /// Whether that's being done.
    pub is_joining: bool,
    /// The address of the one that they're on the way to, if it's elsewhere.
    pub joins: Option<String>,
    /// Whether they weren't let in because their ID isn't on a whitelist.
    pub needs_id: bool,
    /// The player's ID, once they've copied it.
    pub copied: Option<PlayerId>,
    /// Of the crash that it tells of, and whether they've copied it.
    pub report: String,
    pub has_copied_report: bool,
    /// How much of the world is there, of 100.
    pub loaded: u8,
    /// How long it is until the world opens that they wait for.
    pub opens_in: Duration,
    /// Who else waits for that.
    pub crowd: Waiting,
    /// When they're let back in, if they're out.
    pub back: Option<Instant>,
    /// What they died of, if that's why they're out of the world that they were in.
    pub died: Option<String>,
    /// Whether it's gone, or not ready, and they're trying to get back to it.
    pub is_returning: bool,
    /// Whether the world that's played is elsewhere.
    pub is_guest: bool,
    /// Whether time stands still there.
    pub is_paused: bool,
    /// The address that others can join this world at, if they can.
    pub opened: Option<String>,
    /// What went wrong, if something did.
    pub error: Option<String>,
}

struct Button {
    label: String,
    /// On its right.
    note: String,
    action: Action,
}

const WIDTH: f32 = 340.0;
/// How many letters fit in a button.
const LETTERS: usize = ((WIDTH - 20.0) / LETTER) as usize;
const ROW: f32 = 26.0;
const BUTTON_HEIGHT: f32 = 22.0;
/// What does what.
const CONTROLS: [(&str, &str); 28] = [
    ("Mouse", "Look around"),
    ("W A S D", "Walk"),
    ("Left Shift", "Run"),
    ("Left Alt", "Sidestep where you walk"),
    ("Ctrl", "Crouch, dive, or get out"),
    ("Space", "Jump, or swim up"),
    ("Left button", "Dig, hit, or pick up"),
    ("Right button", "Use, place, eat, or name"),
    ("Scroll, 1 to 0", "Choose what's in hand"),
    ("E", "Inventory and crafting"),
    ("R", "See how to get an item"),
    ("F", "Swap hands"),
    ("Q", "Throw what's in hand"),
    ("M", "Map"),
    ("P", "What you've done"),
    ("Enter", "Say something"),
    ("Tab", "See who's on the server"),
    ("T", "See heat"),
    ("C", "See currents"),
    ("G", "See what carries weight"),
    ("V", "Fly, with cheats on"),
    ("/", "Commands, with cheats"),
    ("Esc", "Pause"),
    ("F3", "See where you are"),
    ("F3 + B", "See hitboxes"),
    ("F3 + G", "See chunk borders"),
    ("F5", "See yourself"),
    ("F11", "Full screen"),
];
const CONTROLS_WIDTH: f32 = 340.0;
/// How far from the left what a key does is.
const CONTROLS_INDENT: f32 = 140.0;
const CONTROLS_ROW: f32 = 11.0;
/// With the gap below them.
const CONTROLS_HEIGHT: f32 = CONTROLS.len() as f32 * CONTROLS_ROW + 14.0;
/// How many rows of the list are shown at once, with its headings.
const ROWS: usize = 8;
/// Which button creates a new world, and which joins one elsewhere.
const CREATE: usize = 7;
const JOIN: usize = 1;
/// Which button is done with a character, after its name, its features, and the one for another look.
const DONE: usize = Feature::ALL.len() + 2;
/// How far from the right the arrows around what's chosen are, and how much around the left one is for going back.
const ARROWS: (f32, f32) = (108.0, 18.0);
const AROUND_ARROW: f32 = 10.0;
/// How wide what's left of a character's buttons is, where it's seen from both sides, and how big a block is there.
const MIRROR: f32 = 176.0;
const MIRROR_SCALE: f32 = 84.0;
/// Which button goes back from a world of another release.
const GO_BACK: usize = 1;
/// How many letters the name of a world can have. That many are listed.
const NAME: usize = 22;
/// How long an address can be, and how much of its end is shown.
const ADDRESS: usize = 100;
const ADDRESS_SHOWN: usize = 22;
/// How much of the end of a password is shown, as stars.
const PASSWORD_SHOWN: usize = 20;

/// What's said below the buttons while a server that they've joined is selected.
const FORGET: &str = "Press Delete to forget this server";
/// While they're on the way there.
const JOINING: &str = "Joining...";

const WARNING_ROW: f32 = 18.0;
/// How many times the size of others the letters are that say how long it is until a world opens.
const COUNTDOWN: f32 = 4.0;

/// What's said after a crash.
const CRASHED: [&str; 3] = [
    "The game crashed the last time.",
    "There's a report that says what went wrong.",
    "Please send it to whoever gave you the game.",
];

/// What's said about a world before another release than its own opens it.
fn warning(world: &Saved) -> Vec<String> {
    let name: String = world.name.chars().take(NAME).collect();
    vec![
        format!("{name} was last played on {}.", worlds::release_name(world.release.as_deref())),
        format!("This is {}.", worlds::release_name(Some(worlds::RELEASE))),
        "Playing it here may change or break things in it.".into(),
        "If you open it, a copy of it as it is now is kept.".into(),
    ]
}

/// What's said in the last seconds before a world opens, how big, and how much it flashes, as it does with each drumbeat.
fn last_seconds(left: Duration) -> Option<(String, f32, f32)> {
    let seconds = left.as_secs_f32().ceil() as u64;
    (1..=LAST).contains(&seconds).then(|| {
        let since = seconds as f32 - left.as_secs_f32();
        (seconds.to_string(), COUNTDOWN + (LAST + 1 - seconds) as f32, (1.0 - since * 2.5).max(0.0))
    })
}

/// What's shown of the name of a world elsewhere: what there are letters for, and what fits. None if that's nothing.
fn shown_name(name: &str) -> Option<String> {
    let drawn = name.chars().filter(|&c| c < '\u{100}' && !c.is_control());
    let shown: String = drawn.take(NAME).collect();
    (!shown.trim().is_empty()).then_some(shown)
}

/// This many letters of an address, which may have a port at the end.
fn end(address: &str, letters: usize) -> String {
    address.chars().skip(address.chars().count().saturating_sub(letters)).collect()
}

/// What's in a row of the menu.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Heading(&'static str),
    /// The button with this number.
    Button(usize),
}

/// An address in this much room. If it's longer, it shows that its start is missing.
fn cut(address: &str, letters: usize) -> String {
    if address.chars().count() <= letters { address.into() } else { format!("..{}", end(address, letters - 2)) }
}

impl Menu {
    pub fn new(page: Page, settings: Settings) -> Self {
        let worlds = if page == Page::Play { worlds::list(Path::new(worlds::FOLDER)) } else { Vec::new() };
        let globe = (page == Page::New).then(|| Globe::new(worlds::new_seed()));
        let unnamed = match page {
            Page::New => worlds::name(&worlds::unused(Path::new(worlds::FOLDER))),
            _ => String::new(),
        };
        // Creating a world doesn't take naming it or picking a seed.
        let selected = match page {
            Page::New => CREATE,
            Page::Join | Page::Called { .. } | Page::Password => JOIN,
            Page::Release => GO_BACK,
            Page::Character { .. } => DONE,
            _ => 0,
        };
        Self {
            page,
            worlds,
            asked: None,
            servers: Vec::new(),
            nearby: Vec::new(),
            moved: None,
            globe,
            name: String::new(),
            unnamed,
            rules: Rules::default(),
            types_seed: false,
            settings,
            slow_card: Vec::new(),
            character: Character::default(),
            dragged: None,
            selected,
            scrolled: 0,
            address: String::new(),
            password: String::new(),
            is_joining: false,
            joins: None,
            needs_id: false,
            copied: None,
            report: String::new(),
            has_copied_report: false,
            loaded: 0,
            opens_in: Duration::ZERO,
            crowd: Waiting::default(),
            back: None,
            died: None,
            is_returning: false,
            is_guest: false,
            is_paused: true,
            opened: None,
            error: None,
        }
    }

    /// Take a world out of the list, by its file.
    pub fn take_world(&mut self, file: &Path) -> Option<Saved> {
        let at = self.worlds.iter().position(|w| w.path == file)?;
        Some(self.worlds.swap_remove(at))
    }

    pub fn page(&self) -> Page {
        self.page
    }

    fn buttons(&self) -> Vec<Button> {
        let button = |label: &str, action| Button { label: label.into(), note: String::new(), action };
        let switch = |label: &str, on, action| {
            let note = if on { "On" } else { "Off" };
            Button { label: label.into(), note: note.into(), action }
        };
        let join = if self.is_joining { JOINING } else { "Join" };
        match self.page {
            Page::Main => vec![
                button("Play", Action::Show(Page::Play)),
                button("Character", Action::Show(Page::Character { paused: false })),
                button("Settings", Action::Show(Page::Settings { paused: false })),
                button("Quit", Action::Quit),
            ],
            Page::Crashed => {
                let copy = if self.has_copied_report { "Copied: now send it" } else { "Copy the report" };
                vec![button(copy, Action::CopyReport), button("Go on", Action::Show(Page::Main))]
            }
            Page::New => {
                let origin = self.globe.as_ref().map_or(0.into(), Globe::origin);
                let name = match self.name.trim() {
                    "" => &self.unnamed,
                    name => name,
                };
                let shown = if self.name.is_empty() { &self.unnamed } else { &self.name };
                vec![
                    Button { label: "Name".into(), note: shown.clone(), action: Action::Name },
                    Button { label: "Seed".into(), note: origin.seed.to_string(), action: Action::Seed },
                    button("Another seed", Action::Reseed),
                    Button {
                        label: "World gen".into(),
                        note: origin.worldgen.name().into(),
                        action: Action::SwitchWorldGen,
                    },
                    switch("Hardcore", self.rules.hardcore, Action::SwitchHardcore),
                    switch("Cheats", self.rules.cheats, Action::SwitchCheats),
                    switch("Advancements", self.rules.advancements, Action::SwitchAdvancements),
                    button("Create world", Action::Create(name.into(), origin, self.rules)),
                    button("Back", Action::Show(Page::Play)),
                ]
            }
            Page::Play => {
                let mut buttons = self.list();
                if self.needs_id {
                    buttons.push(button(&self.copy_id(), Action::CopyId));
                }
                buttons.extend([
                    button("New world", Action::Show(Page::New)),
                    button("Join a server", Action::Show(Page::Join)),
                    button("Back", Action::Show(Page::Main)),
                ]);
                buttons
            }
            Page::Release => {
                vec![button("Open anyway", Action::LoadAnyway), button("Go back", Action::Show(Page::Play))]
            }
            Page::Join => vec![
                Button { label: "Address".into(), note: self.shown_address(), action: Action::Address },
                button(join, Action::Join),
                button(&self.copy_id(), Action::CopyId),
                button("Back", Action::Show(Page::Play)),
            ],
            Page::Called { is_listed } => vec![
                Button { label: "Name".into(), note: self.character.name.clone(), action: Action::Called },
                button(join, Action::Join),
                button("Back", Action::Show(Self::before_called(is_listed))),
            ],
            Page::Opening | Page::Out => vec![button("Cancel", Action::Show(Page::Play))],
            Page::Loading { here } => vec![button("Cancel", Action::Show(Self::before_loading(here)))],
            Page::Password => {
                let stars = "*".repeat(self.password.chars().count().min(PASSWORD_SHOWN));
                vec![
                    Button { label: "Password".into(), note: stars, action: Action::Password },
                    button(join, Action::Join),
                    button("Back", Action::Show(Page::Play)),
                ]
            }
            Page::Settings { paused } => {
                let row = |s: Setting| Button {
                    label: s.name().into(),
                    note: self.settings.shown(s),
                    action: if s.is_switch() { Action::Switch(s) } else { Action::Slide(s) },
                };
                let back = button("Back", Action::Show(Self::before_settings(paused)));
                // They're in the pause menu itself, too.
                let controls = (!paused).then(|| button("Controls", Action::Show(Page::Controls { paused })));
                Setting::in_menu().map(row).chain(controls).chain([back]).collect()
            }
            Page::Character { paused } => {
                let name = Button { label: "Name".into(), note: self.character.name.clone(), action: Action::Called };
                // What's chosen goes between arrows.
                let choice = |feature: Feature| button(feature.name(), Action::Choose(feature));
                let others = [
                    button("Another look", Action::NewLook),
                    button("Done", Action::Show(Self::before_settings(paused))),
                ];
                [name].into_iter().chain(Feature::ALL.map(choice)).chain(others).collect()
            }
            Page::Controls { paused } => vec![button("Back", Action::Show(Self::before_controls(paused)))],
            Page::Paused => {
                let lan = match &self.opened {
                    Some(address) => {
                        Button { label: "Others join at".into(), note: address.clone(), action: Action::Opened }
                    }
                    None => button("Open to LAN", Action::Open),
                };
                let leave = if self.is_guest { "Go to main menu" } else { "Save and go to main menu" };
                let mut buttons = vec![
                    button("Keep playing", Action::Resume),
                    lan,
                    button("Character", Action::Show(Page::Character { paused: true })),
                    button("Controls", Action::Show(Page::Controls { paused: true })),
                    button("Settings", Action::Show(Page::Settings { paused: true })),
                    button(leave, Action::Leave),
                ];
                // That's up to whose world it is.
                buttons.retain(|b| !self.is_guest || b.action != Action::Open);
                buttons
            }
        }
    }

    /// What there is to play in, last played first under each heading. A heading with nothing under it is left out.
    fn sections(&self) -> [(&'static str, Vec<Button>); 3] {
        let date = |day| {
            let (year, day) = year_and_day(day);
            format!("Year {year}, day {day}")
        };
        let world = |w: &Saved| Button {
            label: w.name.chars().take(NAME).collect(),
            note: w.day.map_or_else(String::new, date),
            action: if w.is_of_this_release() { Action::Load(w.path.clone()) } else { Action::Ask(w.path.clone()) },
        };
        let elsewhere = |name: Option<&String>, address: &str| {
            let is_joining = self.joins.as_deref() == Some(address);
            let (label, note) = match name.and_then(|name| shown_name(name)) {
                // Two may have the same name.
                Some(name) => {
                    let room = LETTERS - name.chars().count() - 1;
                    (name, cut(address, room))
                }
                None => (cut(address, LETTERS - JOINING.len() - 1), String::new()),
            };
            Button {
                label,
                note: if is_joining { JOINING.into() } else { note },
                action: Action::Visit(address.into()),
            }
        };
        let mut worlds: Vec<_> = self.worlds.iter().collect();
        let mut servers: Vec<_> = self.servers.iter().collect();
        // Those of the same time stay in order.
        worlds.sort_by_key(|w| std::cmp::Reverse(w.changed));
        servers.sort_by_key(|s| std::cmp::Reverse(s.joined));
        let nearby = |s: &Server| self.nearby.iter().find(|w| w.address == s.address);
        let is_new = |w: &&Nearby| self.servers.iter().all(|s| s.address != w.address);
        let joined = servers.iter().filter_map(|s| nearby(s));
        let here = joined.chain(self.nearby.iter().filter(is_new)).map(|w| elsewhere(Some(&w.name), &w.address));
        let far = servers.iter().filter(|s| nearby(s).is_none()).map(|s| elsewhere(s.name.as_ref(), &s.address));
        [
            ("Your worlds", worlds.into_iter().map(world).collect()),
            ("Servers", far.collect()),
            ("On your network", here.collect()),
        ]
    }

    fn list(&self) -> Vec<Button> {
        self.sections().into_iter().flat_map(|(_, buttons)| buttons).collect()
    }

    /// The rows of the list, of which only some are shown at once.
    fn rows(&self) -> Vec<Row> {
        if self.page != Page::Play {
            return Vec::new();
        }
        let mut rows = Vec::new();
        let mut next = 0;
        for (heading, buttons) in self.sections().into_iter().filter(|(_, buttons)| !buttons.is_empty()) {
            rows.push(Row::Heading(heading));
            rows.extend((next..next + buttons.len()).map(Row::Button));
            next += buttons.len();
        }
        rows
    }

    /// Select what was played last, wherever it's listed.
    pub fn select_last_played(&mut self) {
        // The first of those of the same time, as in the list.
        let world = self.worlds.iter().min_by_key(|w| std::cmp::Reverse(w.changed));
        let server = self.servers.iter().min_by_key(|s| std::cmp::Reverse(s.joined));
        let action = match (world, server) {
            (world, Some(s)) if world.is_none_or(|w| w.changed < Some(s.joined)) => Action::Visit(s.address.clone()),
            (Some(w), _) if w.is_of_this_release() => Action::Load(w.path.clone()),
            (Some(w), _) => Action::Ask(w.path.clone()),
            (None, _) => return,
        };
        self.select(&action);
    }

    fn copy_id(&self) -> String {
        match self.copied {
            // It's still shown, so that it can be typed off.
            Some(id) if self.error.is_some() => format!("My ID: {id}"),
            Some(id) => format!("Copied {id}"),
            None => "Copy my ID".into(),
        }
    }

    /// What fits of it.
    fn shown_address(&self) -> String {
        end(&self.address, ADDRESS_SHOWN)
    }

    fn before_settings(paused: bool) -> Page {
        if paused { Page::Paused } else { Page::Main }
    }

    fn before_controls(paused: bool) -> Page {
        if paused { Page::Paused } else { Page::Settings { paused } }
    }

    /// Where they were when they were asked for their name.
    fn before_called(is_listed: bool) -> Page {
        if is_listed { Page::Play } else { Page::Join }
    }

    /// Where to go if a world isn't waited for.
    fn before_loading(here: bool) -> Page {
        if here { Page::Main } else { Page::Play }
    }

    /// What Escape does.
    pub fn back(&self) -> Option<Action> {
        match self.page {
            Page::Main => None,
            Page::Crashed | Page::Play => Some(Action::Show(Page::Main)),
            Page::New | Page::Join | Page::Release | Page::Password | Page::Opening | Page::Out => {
                Some(Action::Show(Page::Play))
            }
            Page::Called { is_listed } => Some(Action::Show(Self::before_called(is_listed))),
            Page::Loading { here } => Some(Action::Show(Self::before_loading(here))),
            Page::Controls { paused } => Some(Action::Show(Self::before_controls(paused))),
            Page::Settings { paused } | Page::Character { paused } => Some(Action::Show(Self::before_settings(paused))),
            Page::Paused => Some(Action::Resume),
        }
    }

    pub fn selected(&self) -> Action {
        self.buttons().swap_remove(self.selected).action
    }

    /// Select what does this, if anything does.
    pub fn select(&mut self, action: &Action) {
        if let Some(at) = self.buttons().iter().position(|b| b.action == *action) {
            self.selected = at;
            self.scroll_to_selected();
        }
    }

    #[cfg(test)]
    pub fn has(&self, action: &Action) -> bool {
        self.buttons().iter().any(|b| b.action == *action)
    }

    /// Take the selected one out of the list, if it's a server that they've joined.
    pub fn forget(&self) -> Option<Action> {
        let Action::Visit(address) = self.selected() else { return None };
        self.servers.iter().any(|s| s.address == address).then_some(Action::Forget(address))
    }

    /// Select another button, further down.
    pub fn step(&mut self, by: i32) {
        self.selected = (self.selected as i32 + by).rem_euclid(self.buttons().len() as i32) as usize;
        self.scroll_to_selected();
        self.type_there();
    }

    /// Have typing go to what's selected, if it can.
    fn type_there(&mut self) {
        match self.selected() {
            Action::Name => self.types_seed = false,
            Action::Seed => self.types_seed = true,
            _ => {}
        }
    }

    fn scroll_to_selected(&mut self) {
        let rows = self.rows();
        let Some(row) = rows.iter().position(|row| *row == Row::Button(self.selected)) else { return };
        // With the heading, if it's right above.
        let first = if let Row::Heading(_) = rows[row - 1] { row - 1 } else { row };
        self.scrolled = self.scrolled.clamp((row + 1).saturating_sub(ROWS), first);
    }

    /// How many worlds and servers there are to pick from. They're the first buttons.
    fn listed(&self) -> usize {
        if self.page == Page::Play { self.list().len() } else { 0 }
    }

    /// They've joined these.
    pub fn list_servers(&mut self, servers: Vec<Server>) {
        self.servers = servers;
    }

    /// These worlds are open on this network now.
    pub fn list_nearby(&mut self, worlds: Vec<Nearby>) {
        if self.page != Page::Play || self.nearby == worlds {
            return;
        }
        let selected = self.selected();
        let actions = |menu: &Self| menu.buttons().into_iter().map(|b| b.action).collect::<Vec<_>>();
        // Headings move what's below them, too.
        let before = (actions(self), self.rows(), self.scrolled);
        self.nearby = worlds;
        // The same as before. If it's gone, not whichever is there now.
        let same = self.buttons().iter().position(|b| b.action == selected);
        self.selected = same.unwrap_or(self.listed());
        self.scrolled = self.scrolled.min(self.rows().len().saturating_sub(ROWS));
        self.scroll_to_selected();
        if (actions(self), self.rows(), self.scrolled) != before {
            self.moved = Some(Instant::now());
        }
    }

    /// Move the selected slider or switch, if it is one, or turn the world.
    pub fn slide(&mut self, by: i32) {
        if let Some(globe) = &mut self.globe {
            globe.turn(Vec2::new(by as f32 * -0.1, 0.0));
        }
        if let Action::Slide(setting) | Action::Switch(setting) = self.selected() {
            self.settings.step(setting, by);
        }
        if let Action::Choose(feature) = self.selected() {
            self.character.step(feature, by);
        }
    }

    /// Start dragging the selected slider, if it is one, from a pixel of a window of this size, or typing there.
    pub fn press(&mut self, at: Vec2, window: (u32, u32)) {
        self.type_there();
        if let Action::Slide(setting) = self.selected() {
            self.dragged = Some(setting);
            self.drag(at, window);
        }
        if let Action::Choose(feature) = self.selected() {
            let right = self.places(Painter::new(window).size)[0].1.x + WIDTH;
            let from_arrow = at.x / hud::scale(window) - (right - ARROWS.0 + LETTER / 2.0);
            self.character.step(feature, if from_arrow.abs() < AROUND_ARROW { -1 } else { 1 });
        }
    }

    /// Start dragging the world, if it's shown, from a pixel.
    pub fn grab(&mut self, at: Vec2) {
        if let Some(globe) = &mut self.globe {
            globe.grab(at);
        }
    }

    /// Type in the name, the seed, the address or the password, if there is one. Returns whether the key was for that.
    pub fn type_in(&mut self, text: &str) -> bool {
        if self.page == Page::Join {
            let fits = |c: char| c.is_ascii_alphanumeric() || ".:-[]%_".contains(c);
            if text.is_empty() || !text.chars().all(fits) {
                return false;
            }
            if !self.is_joining && self.address.len() + text.len() <= ADDRESS {
                self.address += text;
                // That's what Enter is for now.
                self.selected = JOIN;
            }
            return true;
        }
        if let Page::Called { .. } = self.page {
            if text.is_empty() || text.contains(char::is_control) {
                return false;
            }
            if !self.is_joining {
                self.character.type_in(text);
                self.error = None;
                self.selected = JOIN;
            }
            return true;
        }
        if self.page == Page::Password {
            if text.is_empty() || text.contains(char::is_control) {
                return false;
            }
            if !self.is_joining {
                let room = LONGEST_PASSWORD.saturating_sub(self.password.chars().count());
                self.password.extend(text.chars().take(room));
                self.error = None;
                self.selected = JOIN;
            }
            return true;
        }
        if let Page::Character { .. } = self.page {
            if text.is_empty() || text.contains(char::is_control) {
                return false;
            }
            self.character.type_in(text);
            self.selected = DONE;
            return true;
        }
        let Some(globe) = &mut self.globe else { return false };
        if text.is_empty() || text.contains(char::is_control) {
            return false;
        }
        if self.types_seed {
            text.chars().filter_map(|c| c.to_digit(10)).for_each(|digit| globe.type_digit(digit));
        } else {
            let room = NAME.saturating_sub(self.name.chars().count());
            // Only what there are letters for.
            self.name.extend(text.chars().filter(|&c| c < '\u{100}' && worlds::fits_name(c)).take(room));
        }
        self.error = None;
        // That's what Enter is for now, wherever the mouse was left.
        self.selected = CREATE;
        true
    }

    /// Returns whether there's something to erase from.
    pub fn erase(&mut self) -> bool {
        if self.page == Page::Join {
            if !self.is_joining {
                self.address.pop();
            }
            return true;
        }
        if let Page::Called { .. } = self.page {
            if !self.is_joining {
                self.character.name.pop();
                self.error = None;
            }
            return true;
        }
        if self.page == Page::Password {
            if !self.is_joining {
                self.password.pop();
                self.error = None;
            }
            return true;
        }
        if let Page::Character { .. } = self.page {
            self.character.name.pop();
            return true;
        }
        let Some(globe) = &mut self.globe else { return false };
        if self.types_seed {
            globe.erase_digit();
        } else {
            self.name.pop();
        }
        self.error = None;
        true
    }

    pub fn release(&mut self) {
        self.dragged = None;
        if let Some(globe) = &mut self.globe {
            globe.release();
        }
    }

    fn drag(&mut self, at: Vec2, window: (u32, u32)) {
        if let Some(setting) = self.dragged {
            let left = self.places(Painter::new(window).size)[0].1.x;
            self.settings.set_part(setting, ((at.x / hud::scale(window) - left) / WIDTH).clamp(0.0, 1.0));
        }
    }

    /// Scroll the worlds, or move away from the one that's shown.
    pub fn scroll(&mut self, by: i32) {
        if let Some(globe) = &mut self.globe {
            return globe.zoom(by);
        }
        let rows = self.rows();
        self.scrolled = self.scrolled.saturating_add_signed(by as isize).min(rows.len().saturating_sub(ROWS));
        if self.selected < self.listed() {
            let button = |row: &Row| if let Row::Button(i) = row { Some(*i) } else { None };
            let mut shown = rows.iter().skip(self.scrolled).take(ROWS).filter_map(button);
            if let Some(first) = shown.next() {
                self.selected = self.selected.clamp(first, shown.last().unwrap_or(first));
            }
        }
    }

    /// Select the button at a pixel of a window of this size, or drag a slider there. Returns whether there is one.
    pub fn point(&mut self, at: Vec2, window: (u32, u32)) -> bool {
        if self.dragged.is_some() {
            self.drag(at, window);
            return true;
        }
        if let Some(globe) = &mut self.globe
            && globe.drag(at, window)
        {
            return true;
        }
        let at = at / hud::scale(window);
        let on = |&(_, p): &(usize, Vec2)| at.cmpge(p).all() && at.cmplt(p + Vec2::new(WIDTH, BUTTON_HEIGHT)).all();
        let found = self.places(Painter::new(window).size).into_iter().find(on);
        if let Some((i, _)) = found {
            self.selected = i;
        }
        found.is_some()
    }

    /// The buttons that are shown, and their top left corners.
    fn places(&self, size: Vec2) -> Vec<(usize, Vec2)> {
        let button = |(row, p)| if let Row::Button(i) = row { Some((i, p)) } else { None };
        self.shown(size).into_iter().filter_map(button).collect()
    }

    /// The same with the headings between them.
    fn shown(&self, size: Vec2) -> Vec<(Row, Vec2)> {
        let rows = self.rows();
        let listed = rows.len().min(ROWS);
        let others = (self.listed()..self.buttons().len()).map(Row::Button);
        let shown: Vec<_> = rows.into_iter().skip(self.scrolled).take(ROWS).chain(others).collect();
        let left = size.y - shown.len() as f32 * ROW;
        // Below the world, if one is shown.
        let top = match self.page {
            Page::New => left - 6.0,
            // As if the list were full. Or what's in it would move while it's clicked on, whenever a world is found.
            Page::Play => (left - (ROWS - listed) as f32 * ROW) / 2.0 + 20.0,
            // Below those.
            Page::Controls { .. } => (left + CONTROLS_HEIGHT) / 2.0 + 20.0,
            _ => left / 2.0 + 20.0,
        };
        // On the right of whom they're about.
        let beside = if let Page::Character { .. } = self.page { MIRROR } else { 0.0 };
        let corner = Vec2::new((size.x - WIDTH + beside) / 2.0, top).round();
        shown.into_iter().enumerate().map(|(i, row)| (row, corner + Vec2::new(0.0, i as f32 * ROW))).collect()
    }

    /// How long they're still out.
    fn back_in(&self) -> Duration {
        self.back.map_or(Duration::ZERO, |at| at.saturating_duration_since(Instant::now()))
    }

    /// Whether they should have been let in by now, but the server isn't back.
    pub fn is_late(&self) -> bool {
        let left = if self.page == Page::Out { self.back_in() } else { self.opens_in };
        self.is_returning && left.is_zero()
    }

    /// What it says over the buttons, if anything.
    fn warned(&self) -> Vec<String> {
        match (self.page, &self.died) {
            (Page::Crashed, _) => CRASHED.map(String::from).to_vec(),
            (_, Some(death)) => vec![death.clone(), come_back(self.back_in())],
            (Page::Main, None) => self.slow_card.clone(),
            (_, None) => self.asked.as_ref().map_or_else(Vec::new, warning),
        }
    }

    pub fn paint(&self, ui: &mut Painter) {
        let size = ui.size;
        if self.globe.is_none() {
            ui.rect(0.0, 0.0, size.x, size.y, [10, 14, 18, 110]);
        }
        let buttons = self.buttons();
        let places = self.places(size);
        let shown = self.shown(size);
        let mut top = shown[0].1.y;
        if let Page::Controls { .. } = self.page {
            top -= CONTROLS_HEIGHT;
            let x = ((size.x - CONTROLS_WIDTH) / 2.0).round();
            ui.rect(x, top, CONTROLS_WIDTH, CONTROLS_HEIGHT - (ROW - BUTTON_HEIGHT), hud::PANEL);
            for (row, (key, does)) in CONTROLS.into_iter().enumerate() {
                let y = top + 6.0 + row as f32 * CONTROLS_ROW;
                ui.text(x + 10.0, y, key, hud::YELLOW);
                ui.text(x + CONTROLS_INDENT, y, does, WHITE);
            }
        }
        let warning = self.warned();
        if !warning.is_empty() {
            top -= warning.len() as f32 * WARNING_ROW + 10.0;
        }
        if matches!(self.page, Page::Opening | Page::Out) {
            let is_out = self.page == Page::Out;
            let left = if is_out { self.back_in() } else { self.opens_in };
            // Being let back in is no event.
            let last = last_seconds(left).filter(|_| !is_out);
            let (shown, letter, flash) = last.unwrap_or_else(|| (countdown(left), COUNTDOWN, 0.0));
            top -= 24.0;
            // It keeps its place while nobody's there, so that nothing jumps once someone comes.
            let who = self.crowd.told().filter(|_| !self.is_returning);
            let gone = self.is_returning.then(|| "The server isn't ready. Trying again until it is...".to_string());
            if let Some(told) = gone.or(who) {
                ui.centered(top, &told, WHITE);
            }
            top -= LETTER * letter + 16.0;
            let x = ((size.x - shown.len() as f32 * LETTER * letter) / 2.0).round();
            let shown = if self.is_late() { String::new() } else { shown };
            ui.big_text(x + letter / 2.0, top + letter / 2.0, letter, &shown, [0, 0, 0, 200]);
            let color = std::array::from_fn(|i| {
                let [from, to] = [if is_out { WHITE } else { hud::YELLOW }, WHITE].map(|color| f32::from(color[i]));
                (from + (to - from) * flash) as u8
            });
            ui.big_text(x, top, letter, &shown, color);
        }
        let (title, letter) = match self.page {
            Page::Main => ("TAIGA", 6.0),
            Page::Crashed => ("Sorry", 2.0),
            Page::New => ("New world", 2.0),
            Page::Play => ("Play", 2.0),
            Page::Release => ("Another version", 2.0),
            Page::Join | Page::Called { .. } | Page::Password => ("Join a server", 2.0),
            Page::Opening | Page::Out if self.is_late() => ("Waiting for the server", 2.0),
            Page::Opening => ("Opens in", 2.0),
            Page::Out => ("You can come back in", 2.0),
            Page::Loading { .. } => ("Loading...", 2.0),
            Page::Settings { .. } => ("Settings", 2.0),
            Page::Controls { .. } => ("Controls", 2.0),
            Page::Character { .. } => ("Character", 2.0),
            Page::Paused if self.is_paused => ("Paused", 2.0),
            Page::Paused => ("Not paused", 2.0),
        };
        let x = ((size.x - title.len() as f32 * LETTER * letter) / 2.0).round();
        let y = if self.page == Page::New { 10.0 } else { top - 24.0 - LETTER * letter };
        ui.big_text(x + letter / 2.0, y + letter / 2.0, letter, title, [0, 0, 0, 200]);
        ui.big_text(x, y, letter, title, WHITE);
        for (row, line) in warning.iter().enumerate() {
            ui.centered(top + row as f32 * WARNING_ROW, line, if row == 0 { hud::YELLOW } else { WHITE });
        }
        if let Page::Character { .. } = self.page {
            let (right, height) = (places[0].1.x, places.len() as f32 * ROW - (ROW - BUTTON_HEIGHT));
            let left = right - MIRROR;
            ui.rect(left, top, MIRROR - 6.0, height, hud::PANEL);
            for (part, around) in [(0.27, -0.4), (0.73, PI - 0.4)] {
                let middle = Vec2::new(left + (MIRROR - 6.0) * part, top + height / 2.0);
                ui.figure(&self.character, &Inventory::default(), middle, around, MIRROR_SCALE);
            }
        }
        if self.page == Page::Play && self.listed() == 0 {
            ui.centered(top - 18.0, "No worlds yet", GRAY);
        }
        if self.page == Page::Join {
            ui.centered(top - 18.0, "Once you've joined it, it's in the list", GRAY);
        }
        if let Page::Called { .. } = self.page {
            ui.centered(top - 18.0, "What should others call you?", GRAY);
        }
        if let Page::Loading { .. } = self.page {
            let x = ((size.x - WIDTH) / 2.0).round();
            ui.rect(x, top - 14.0, WIDTH, 5.0, SHADE);
            ui.rect(x, top - 14.0, (WIDTH * f32::from(self.loaded) / 100.0).round(), 5.0, [150, 175, 120, 255]);
        }
        if self.page == Page::Password {
            ui.centered(top - 18.0, &format!("{} has a password", self.shown_address()), GRAY);
        }
        for &(row, p) in &shown {
            if let Row::Heading(heading) = row {
                ui.text(p.x + 1.0, p.y + 11.0, heading, [0, 0, 0, 200]);
                ui.text(p.x, p.y + 10.0, heading, hud::YELLOW);
            }
        }
        for &(i, p) in &places {
            let color = if i == self.selected { [70, 80, 60, 255] } else { SHADE };
            ui.rect(p.x, p.y, WIDTH, BUTTON_HEIGHT, color);
            let Button { label, note, action } = &buttons[i];
            let is_slider = if let Action::Slide(setting) = action {
                let part = self.settings.part(*setting);
                // Below the text.
                let y = p.y + BUTTON_HEIGHT - 3.0;
                ui.rect(p.x, y, WIDTH, 3.0, [0, 0, 0, 160]);
                ui.rect(p.x, y, (WIDTH * part).round(), 3.0, [150, 175, 120, 255]);
                ui.rect(p.x + ((WIDTH - 3.0) * part).round(), y - 2.0, 3.0, 5.0, WHITE);
                true
            } else {
                false
            };
            let is_typed =
                [Action::Name, Action::Called, Action::Seed, Action::Address, Action::Password].contains(action);
            let is_typed_now = match action {
                Action::Name => !self.types_seed,
                Action::Seed => self.types_seed,
                _ => is_typed,
            };
            let is_unnamed = *action == Action::Name && self.name.is_empty();
            let is_told = matches!(
                action,
                Action::Choose(_)
                    | Action::Opened
                    | Action::Switch(_)
                    | Action::SwitchWorldGen
                    | Action::SwitchHardcore
                    | Action::SwitchCheats
                    | Action::SwitchAdvancements
            );
            if is_typed_now {
                // Where typing goes.
                ui.rect(p.x + WIDTH - 9.0, p.y + 6.0, 1.0, LETTER + 2.0, WHITE);
            }
            if let Action::Choose(feature) = action {
                let [back, on] = [ARROWS.0, ARROWS.1].map(|from_right| p.x + WIDTH - from_right);
                ui.text(back, p.y + 7.0, "<", GRAY);
                ui.text(on, p.y + 7.0, ">", GRAY);
                let chosen = self.character.shown(*feature);
                let middle = (back + on + LETTER) / 2.0;
                ui.text((middle - chosen.len() as f32 * LETTER / 2.0).round(), p.y + 7.0, chosen, WHITE);
            }
            // Worlds, sliders and the like are a list; the rest are in the middle.
            let indent = if i < self.listed() || is_slider || is_typed || is_told {
                10.0
            } else {
                (WIDTH - label.len() as f32 * LETTER) / 2.0
            };
            let y = p.y + if is_slider { 5.0 } else { 7.0 };
            ui.text(p.x + indent, y, label, WHITE);
            ui.text(
                p.x + WIDTH - 10.0 - note.chars().count() as f32 * LETTER,
                y,
                note,
                if (is_slider || is_typed || is_told) && !is_unnamed { WHITE } else { GRAY },
            );
        }
        let rows = self.rows().len();
        if rows > ROWS {
            // Where in the list this is.
            let (per_row, p) = (ROWS as f32 * ROW / rows as f32, shown[0].1);
            let length = ROWS as f32 * per_row - (ROW - BUTTON_HEIGHT);
            ui.rect(p.x + WIDTH + 4.0, p.y + self.scrolled as f32 * per_row, 3.0, length, GRAY);
        }
        if let Some(error) = &self.error {
            // There's no room below the buttons that are under a world.
            let y = if self.page == Page::New { top - 18.0 } else { places.last().map_or(top, |p| p.1.y) + ROW + 8.0 };
            // What fits across.
            let fit = ((size.x / LETTER) as usize).saturating_sub(4);
            ui.centered(y, &error.chars().take(fit).collect::<String>(), RED);
        } else if self.forget().is_some() {
            ui.centered(places.last().map_or(top, |p| p.1.y) + ROW + 8.0, FORGET, GRAY);
        }
    }
}

/// What those who died are told, if they're out for this much longer.
fn come_back(left: Duration) -> String {
    if left.is_zero() { "You can come back now".into() } else { format!("You can come back in {}", countdown(left)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};
    use taiga_sim::WorldGen;

    fn with_worlds(count: usize) -> Menu {
        let world = |i| {
            let name = format!("World {i}");
            let release = Some(worlds::RELEASE.into());
            Saved { path: name.clone().into(), name, day: None, changed: None, release }
        };
        Menu {
            worlds: (0..count).map(world).collect(),
            ..Menu { page: Page::Play, ..Menu::new(Page::Main, Settings::default()) }
        }
    }

    #[test]
    fn a_server_is_late_if_it_is_not_back_when_it_opens() {
        let mut menu = Menu::new(Page::Opening, Settings::default());
        for (left, is_returning, is_late) in [(9, true, false), (0, false, false), (0, true, true)] {
            (menu.opens_in, menu.is_returning) = (Duration::from_secs(left), is_returning);
            assert_eq!(menu.is_late(), is_late);
        }
        // The same for who's out.
        (menu.page, menu.back) = (Page::Out, Some(Instant::now() + Duration::from_secs(60)));
        assert!(!menu.is_late());
        menu.back = None;
        assert!(menu.is_late());
    }

    #[test]
    fn every_world_can_be_reached() {
        let mut menu = with_worlds(20);
        for i in 0..20 {
            assert_eq!(menu.selected(), Action::Load(format!("World {i}").into()));
            assert!(menu.places(Vec2::new(640.0, 400.0)).iter().any(|p| p.0 == i));
            menu.step(1);
        }
        assert_eq!(menu.selected(), Action::Show(Page::New));
        menu.step(3);
        assert_eq!(menu.selected(), Action::Load("World 0".into()));
        assert_eq!(menu.scrolled, 0);
    }

    #[test]
    fn worlds_of_other_releases_are_asked_about() {
        for (release, asks) in [(Some(worlds::RELEASE), false), (Some("0.0.1"), true), (None, true)] {
            let mut menu = with_worlds(1);
            menu.worlds[0].release = release.map(str::to_string);
            let file = PathBuf::from("World 0");
            assert_eq!(menu.selected(), if asks { Action::Ask(file) } else { Action::Load(file) });
        }
        // Neither Enter nor Escape opens it.
        let menu = Menu::new(Page::Release, Settings::default());
        assert_eq!((menu.selected(), menu.back()), (Action::Show(Page::Play), Some(Action::Show(Page::Play))));
    }

    #[test]
    fn the_countdown_fits() {
        let shown = countdown(Duration::from_secs(999 * 86_400 - 1));
        assert!(shown.len() as f32 * LETTER * COUNTDOWN <= 560.0, "{shown}");
        // Also with the longest names, and with the title above the biggest number.
        let crowd = Waiting { names: vec!["W".repeat(16); 2], more: 1000 };
        assert!((crowd.told().unwrap().len() + 2) as f32 * LETTER <= 560.0);
        let (_, letter, _) = last_seconds(Duration::from_secs(1)).unwrap();
        let top = Menu::new(Page::Opening, Settings::default()).places(Vec2::new(560.0, 400.0))[0].1.y;
        assert!(top - 40.0 - LETTER * letter - 24.0 - 2.0 * LETTER > 0.0);
    }

    #[test]
    fn the_last_seconds_grow_and_flash() {
        let at = |ms| last_seconds(Duration::from_millis(ms));
        assert!(at(10_001).is_none() && at(0).is_none());
        let [first, later, last] = [10_000, 9_100, 1_000].map(|ms| at(ms).unwrap());
        assert_eq!((first.0.as_str(), later.0.as_str(), last.0.as_str()), ("10", "10", "1"));
        assert!(first.1 == later.1 && last.1 > 2.0 * first.1);
        assert!(first.2 == 1.0 && later.2 == 0.0);
    }

    #[test]
    fn a_death_is_told_of_before_a_slow_card() {
        let mut menu = Menu::new(Page::Main, Settings::default());
        menu.slow_card = vec!["Slow".into()];
        assert_eq!(menu.warned(), ["Slow"]);
        menu.died = Some("You froze".into());
        assert_eq!(menu.warned()[0], "You froze");
    }

    #[test]
    fn the_warning_fits() {
        let mut world = with_worlds(1).worlds.remove(0);
        (world.name, world.release) = ("W".repeat(NAME * 2), Some("10.10.10+".into()));
        assert!(warning(&world).iter().all(|line| (line.len() + 2) as f32 * LETTER <= 560.0));
        let places = Menu::new(Page::Release, Settings::default()).places(Vec2::new(560.0, 400.0));
        assert!(places[GO_BACK].1.y + BUTTON_HEIGHT <= 400.0);
    }

    #[test]
    fn a_crash_is_told_of_and_its_report_can_be_copied() {
        let mut menu = Menu::new(Page::Crashed, Settings::default());
        assert!(CRASHED.iter().all(|line| (line.len() + 2) as f32 * LETTER <= 560.0));
        assert_eq!((menu.selected(), menu.back()), (Action::CopyReport, Some(Action::Show(Page::Main))));
        let label = menu.buttons().swap_remove(0).label;
        menu.has_copied_report = true;
        assert_ne!(menu.buttons().swap_remove(0).label, label);
        menu.step(1);
        assert_eq!(menu.selected(), Action::Show(Page::Main));
    }

    #[test]
    fn sliders_slide() {
        let mut menu = Menu::new(Page::Settings { paused: true }, Settings::default());
        let window = (1280, 800);
        let pixel = |x: f32, p: Vec2| (p + Vec2::new(x, 5.0)) * hud::scale(window);
        for (setting, (_, p)) in Setting::in_menu().zip(menu.places(Painter::new(window).size)) {
            if setting.is_switch() {
                menu.step(1);
                assert_eq!(menu.selected(), Action::Switch(setting));
                menu.slide(1);
                assert_eq!(menu.settings.part(setting), 1.0);
                continue;
            }
            assert!(menu.point(pixel(1.0, p), window));
            menu.press(pixel(1.0, p), window);
            assert_eq!(menu.settings.part(setting), 0.0);
            // It's still being dragged off it.
            menu.point(pixel(WIDTH + 50.0, p), window);
            assert_eq!(menu.settings.part(setting), 1.0);
            menu.release();
            menu.point(pixel(1.0, p), window);
            assert_eq!(menu.settings.part(setting), 1.0);
            menu.slide(-1);
            assert!(menu.settings.part(setting) < 1.0);
        }
        menu.step(1);
        let before = menu.settings;
        menu.slide(-1);
        assert_eq!(menu.settings, before);
        assert_eq!(menu.back(), Some(Action::Show(Page::Paused)));
        assert_eq!(menu.selected(), Action::Show(Page::Paused));
    }

    #[test]
    fn the_controls_fit() {
        let menu = Menu::new(Page::Controls { paused: true }, Settings::default());
        // The smallest there is.
        let size = Vec2::new(560.0, 400.0);
        let back = menu.places(size)[0].1.y;
        // With the title.
        assert!(back - CONTROLS_HEIGHT - 40.0 >= 0.0 && back + BUTTON_HEIGHT <= size.y);
        for (key, does) in CONTROLS {
            assert!(10.0 + key.len() as f32 * LETTER < CONTROLS_INDENT);
            assert!(CONTROLS_INDENT + does.len() as f32 * LETTER < CONTROLS_WIDTH);
        }
        assert_eq!(menu.back(), Some(Action::Show(Page::Paused)));
        assert_eq!(menu.selected(), Action::Show(Page::Paused));
    }

    /// The name and seed of the world that would be created now.
    fn created(menu: &Menu) -> (String, u32) {
        match menu.selected() {
            Action::Create(name, origin, _) => (name, origin.seed),
            other => panic!("{other:?} is selected"),
        }
    }

    #[test]
    fn a_world_is_named() {
        let mut menu = Menu { unnamed: "World 7".into(), ..Menu::new(Page::New, Settings::default()) };
        let seed = created(&menu).1;
        assert_eq!(created(&menu).0, "World 7");
        // Also letters that move through other pages, and digits, but not what files can't be called.
        assert!("wasd: 42/ ".chars().all(|c| menu.type_in(&c.to_string())) && !menu.type_in("\r"));
        assert_eq!(created(&menu), ("wasd 42".into(), seed));
        (0..5).for_each(|_| assert!(menu.erase()));
        assert_eq!(created(&menu).0, "was");
        menu.type_in(&"é".repeat(100));
        assert_eq!(created(&menu).0.chars().count(), NAME);
        (0..100).for_each(|_| assert!(menu.erase()));
        menu.type_in(" ");
        assert_eq!(created(&menu), ("World 7".into(), seed));
    }

    #[test]
    fn a_seed_is_picked() {
        let mut menu = Menu::new(Page::New, Settings::default());
        let window = (1280, 800);
        let seed = |menu: &Menu| created(menu).1;
        // What's typed replaces the one there was.
        menu.step(-6);
        assert_eq!(menu.selected(), Action::Seed);
        assert!(menu.type_in("4") && menu.type_in("2") && menu.type_in("w"));
        assert_eq!(seed(&menu), 42);
        menu.erase();
        assert_eq!(seed(&menu), 4);
        // No more than there can be.
        (0..20).for_each(|_| assert!(menu.type_in("9")));
        assert_eq!(seed(&menu), 499_999_999);
        // Dragging doesn't select anything.
        menu.grab(Vec2::new(300.0, 300.0));
        let places = menu.places(Painter::new(window).size);
        let pixel = |button: usize| (places[button].1 + 5.0) * hud::scale(window);
        menu.point(pixel(1), window);
        assert_eq!(seed(&menu), 499_999_999);
        menu.release();
        // It takes a click to type elsewhere.
        menu.point(pixel(0), window);
        assert_eq!(menu.selected(), Action::Name);
        menu.erase();
        menu.type_in("5");
        assert_eq!(seed(&menu), 499_999_995);
        menu.point(pixel(0), window);
        menu.press(pixel(0), window);
        menu.type_in("5");
        assert_eq!(created(&menu), ("5".into(), 499_999_995));
        menu.point(pixel(1), window);
        menu.press(pixel(1), window);
        menu.erase();
        // Enter creates what was typed, even if it was clicked on first.
        menu.type_in("6");
        assert_eq!(created(&menu), ("5".into(), 499_999_996));
    }

    #[test]
    fn a_world_gen_is_picked() {
        let mut menu = Menu::new(Page::New, Settings::default());
        let picked = |menu: &Menu| match menu.buttons().swap_remove(CREATE).action {
            Action::Create(_, origin, _) => origin,
            other => panic!("{other:?} is there"),
        };
        let usual = picked(&menu);
        assert_eq!(usual.worldgen, WorldGen::V1);
        menu.globe.as_mut().unwrap().switch_worldgen();
        assert_eq!(picked(&menu), Origin { worldgen: WorldGen::V2, ..usual });
        // It stays with another seed.
        menu.globe.as_mut().unwrap().reseed(7);
        assert_eq!(picked(&menu), Origin { worldgen: WorldGen::V2, seed: 7 });
        menu.globe.as_mut().unwrap().switch_worldgen();
        assert_eq!(picked(&menu), 7.into());
    }

    #[test]
    fn rules_are_picked() {
        let mut menu = Menu::new(Page::New, Settings::default());
        let rules = |cheats, advancements| Rules { cheats, advancements, ..Rules::default() };
        let picks = |menu: &Menu, rules| matches!(menu.selected(), Action::Create(_, _, picked) if picked == rules);
        let note = |menu: &Menu| menu.buttons().swap_remove(menu.selected).note;
        assert!(picks(&menu, rules(false, false)));
        menu.step(-1);
        assert_eq!((menu.selected(), note(&menu).as_str()), (Action::SwitchAdvancements, "Off"));
        menu.rules.advancements = true;
        assert_eq!(note(&menu), "On");
        menu.step(-1);
        assert_eq!((menu.selected(), note(&menu).as_str()), (Action::SwitchCheats, "Off"));
        menu.rules.cheats = true;
        assert_eq!(note(&menu), "On");
        menu.step(-1);
        assert_eq!((menu.selected(), note(&menu).as_str()), (Action::SwitchHardcore, "Off"));
        menu.step(3);
        assert!(picks(&menu, rules(true, true)));
    }

    #[test]
    fn a_character_is_made() {
        let mut menu = Menu::new(Page::Character { paused: true }, Settings::default());
        assert!("Ada w".chars().all(|c| menu.type_in(&c.to_string())) && menu.erase() && menu.erase());
        assert_eq!(menu.character.name, "Ada");
        assert_eq!((menu.selected(), menu.back()), (Action::Show(Page::Paused), Some(Action::Show(Page::Paused))));
        for window in [(560, 400), (1280, 800)] {
            let places = menu.places(Painter::new(window).size);
            assert!(places[0].1.x >= MIRROR && places[0].1.y >= 40.0 && places[DONE].1.y + ROW <= 400.0);
            for (i, feature) in Feature::ALL.into_iter().enumerate() {
                let before = menu.character.clone();
                let mut click = |x: f32| {
                    let at = (places[i + 1].1 + Vec2::new(x, 5.0)) * hud::scale(window);
                    assert!(menu.point(at, window));
                    menu.press(at, window);
                    menu.character.shown(feature)
                };
                // On the left arrow, it goes back.
                assert_ne!(click(WIDTH / 2.0), before.shown(feature));
                assert_eq!(click(WIDTH - ARROWS.0 + 4.0), before.shown(feature));
                assert_ne!(click(WIDTH - ARROWS.1 + 4.0), before.shown(feature));
                assert_eq!(menu.selected(), Action::Choose(feature));
                menu.slide(-1);
                assert_eq!(menu.character, before);
            }
        }
    }

    #[test]
    fn an_address_is_typed() {
        let mut menu = Menu::new(Page::Join, Settings::default());
        // Also letters that move through other pages.
        assert!("wasd.example:24543".chars().all(|c| menu.type_in(&c.to_string())) && !menu.type_in(" "));
        assert!(menu.erase());
        assert_eq!((menu.address.as_str(), menu.selected()), ("wasd.example:2454", Action::Join));
        assert_eq!(menu.back(), Some(Action::Show(Page::Play)));
        // It's not changed while that's where the player is going.
        menu.is_joining = true;
        assert!(menu.type_in("3") && menu.erase());
        assert_eq!(menu.address, "wasd.example:2454");
    }

    #[test]
    fn a_copied_id_fits() {
        let mut menu = Menu::new(Page::Join, Settings::default());
        menu.copied = Some(PlayerId(u128::MAX));
        let button = menu.buttons().into_iter().find(|b| b.action == Action::CopyId).unwrap();
        assert!(button.label.ends_with(&"f".repeat(32)) && button.label.len() <= LETTERS);
    }

    #[test]
    fn loading_can_be_given_up() {
        for (here, before) in [(false, Page::Play), (true, Page::Main)] {
            let menu = Menu::new(Page::Loading { here }, Settings::default());
            assert_eq!((menu.selected(), menu.back()), (Action::Show(before), Some(Action::Show(before))));
            assert_eq!(menu.buttons().len(), 1);
        }
    }

    #[test]
    fn a_name_is_typed_before_joining() {
        for (is_listed, before) in [(true, Page::Play), (false, Page::Join)] {
            let mut menu = Menu::new(Page::Called { is_listed }, Settings::default());
            assert!("Ada w".chars().all(|c| menu.type_in(&c.to_string())) && menu.erase() && menu.erase());
            assert_eq!((menu.character.name.as_str(), menu.selected()), ("Ada", Action::Join));
            assert!(!menu.type_in("\r"), "Enter joins");
            assert_eq!(menu.back(), Some(Action::Show(before)));
            // It's what they're on the way with.
            menu.is_joining = true;
            assert!(menu.type_in("m") && menu.erase());
            assert_eq!(menu.character.name, "Ada");
        }
    }

    #[test]
    fn a_password_is_typed() {
        let mut menu = Menu::new(Page::Password, Settings::default());
        menu.error = Some("Wrong password".into());
        // Anything, also letters that move through other pages, but not Enter or Escape.
        assert!("wasd É!x".chars().all(|c| menu.type_in(&c.to_string())));
        assert!(!menu.type_in("\r") && !menu.type_in("\u{1b}") && menu.erase());
        assert_eq!((menu.password.as_str(), menu.selected()), ("wasd É!", Action::Join));
        assert_eq!((menu.error.take(), menu.back()), (None, Some(Action::Show(Page::Play))));
        // Nobody else can read it.
        assert_eq!(menu.buttons()[0].note, "*******");
        menu.type_in(&"é".repeat(LONGEST_PASSWORD));
        assert_eq!(menu.password.chars().count(), LONGEST_PASSWORD);
        menu.is_joining = true;
        assert!(menu.erase());
        assert_eq!(menu.password.chars().count(), LONGEST_PASSWORD);
    }

    #[test]
    fn the_longest_name_fits_next_to_the_day() {
        let mut menu = with_worlds(1);
        (menu.worlds[0].name, menu.worlds[0].day) = ("W".repeat(NAME), Some(24 * 11));
        let button = &menu.buttons()[0];
        assert_eq!(button.note, "Year 10, day 24");
        assert!(button.label.len() + 1 + button.note.len() <= LETTERS);
    }

    fn server(address: &str, joined: u64) -> Server {
        let joined = SystemTime::UNIX_EPOCH + Duration::from_secs(joined);
        Server { address: address.into(), name: None, password: None, joined }
    }

    #[test]
    fn who_died_is_told_when_they_can_come_back() {
        assert_eq!(come_back(Duration::from_secs(600)), "You can come back in 10:00");
        assert_eq!(come_back(Duration::ZERO), "You can come back now");
    }

    /// The headings, and what's under them.
    fn told(menu: &Menu) -> Vec<String> {
        let buttons = menu.buttons();
        let told = |row| match row {
            Row::Heading(heading) => format!("# {heading}"),
            Row::Button(i) => format!("{} {}", buttons[i].label, buttons[i].note).trim().to_string(),
        };
        menu.rows().into_iter().map(told).collect()
    }

    #[test]
    fn worlds_and_servers_have_headings() {
        let mut menu = with_worlds(2);
        for (world, saved) in menu.worlds.iter_mut().zip([10, 30]) {
            world.changed = Some(server("", saved).joined);
        }
        menu.list_servers(vec![server("192.168.1.5", 20), server("example.org", 40)]);
        // Last played first. The very last is selected.
        let worlds = ["# Your worlds", "World 1", "World 0"];
        assert_eq!(told(&menu), [&worlds[..], &["# Servers", "example.org", "192.168.1.5"]].concat());
        menu.select_last_played();
        assert_eq!(menu.selected(), Action::Visit("example.org".into()));
        let first = menu.places(Vec2::new(640.0, 400.0))[0];
        let nearby = |name: &str, address: &str| Nearby { name: name.into(), address: address.into() };
        menu.list_nearby(vec![nearby("Home", "192.168.1.6"), nearby("Zoë's world", "192.168.1.5")]);
        // Each is there once, and what they've joined before comes first.
        let here = ["# Servers", "example.org", "# On your network", "Zoë's world 192.168.1.5", "Home 192.168.1.6"];
        assert_eq!(told(&menu), [&worlds[..], &here].concat());
        // What's above stays where it is, under the mouse.
        assert_eq!(menu.places(Vec2::new(640.0, 400.0))[0], first);
        assert_eq!(menu.selected(), Action::Visit("example.org".into()));
        // Only servers that they've joined can be forgotten.
        for (action, can) in [
            (Action::Visit("example.org".into()), true),
            (Action::Visit("192.168.1.6".into()), false),
            (Action::Visit("192.168.1.5".into()), true),
            (Action::Load("World 0".into()), false),
        ] {
            menu.select(&action);
            assert_eq!((menu.selected(), menu.forget().is_some()), (action, can));
        }
        // The first of those of the same time.
        menu.worlds.iter_mut().for_each(|world| world.changed = Some(server("", 50).joined));
        menu.select_last_played();
        assert_eq!(menu.selected(), Action::Load("World 0".into()));
    }

    #[test]
    fn a_heading_that_comes_moves_what_is_below() {
        let mut menu = with_worlds(0);
        menu.list_servers(vec![server("a.org", 2), server("192.168.1.5", 1)]);
        let nearby = vec![Nearby { name: "Home".into(), address: "192.168.1.5".into() }];
        let order = |menu: &Menu| menu.buttons().into_iter().map(|b| b.action).collect::<Vec<_>>();
        let before = order(&menu);
        for nearby in [nearby, Vec::new()] {
            menu.list_nearby(nearby);
            // The same are in the same order, but not in the same place.
            assert!(order(&menu) == before && menu.moved.take().is_some());
        }
    }

    #[test]
    fn servers_are_told_apart_by_their_addresses() {
        let long = format!("{}.example.org:25000", "w".repeat(ADDRESS));
        let called = |name: &str, address: &str| Server { name: Some(name.into()), ..server(address, 1) };
        let mut menu = with_worlds(0);
        // One with a name that can't be drawn goes by its address.
        let name = "A world with quite a long name";
        menu.list_servers(vec![
            called(name, "192.168.1.5"),
            called(name, &long),
            server(&long, 1),
            called("Зима", "a.org"),
        ]);
        let shown = menu.list();
        assert_eq!((shown[0].note.as_str(), shown[3].label.as_str()), ("192.168.1.5", "a.org"));
        // Its port may be all that's different.
        assert!(shown[1].note.ends_with(".org:25000") && shown[2].label.ends_with(".example.org:25000"));
        // The one that they're on the way to says so.
        menu.joins = Some(long);
        let joins = menu.list();
        assert_eq!(joins.iter().map(|b| b.note == JOINING).collect::<Vec<_>>(), [false, true, true, false]);
        assert!(shown.iter().chain(&joins).all(|b| b.label.chars().count() + 1 + b.note.chars().count() <= LETTERS));
        // It's whole if there's room.
        menu.list_servers(vec![called("Cabin", "192.168.100.130:25000")]);
        assert_eq!(menu.list()[0].note, "192.168.100.130:25000");
        assert_eq!((cut("a.org", 5), cut("a.org:25000", 9)), ("a.org".into(), "..g:25000".into()));
    }

    #[test]
    fn whoever_is_not_on_a_whitelist_can_copy_their_id() {
        let mut menu = with_worlds(20);
        let has = |menu: &Menu| menu.buttons().iter().any(|b| b.action == Action::CopyId);
        assert!(!has(&menu));
        menu.needs_id = true;
        assert!(has(&menu));
        // With the title above, and what went wrong below, in the smallest window there is.
        let places = menu.places(Vec2::new(560.0, 400.0));
        assert!(places[0].1.y >= 40.0 && places.last().unwrap().1.y + ROW + 8.0 + LETTER <= 400.0);
    }

    #[test]
    fn worlds_nearby_come_and_go() {
        let mut menu = with_worlds(0);
        let world =
            |i: usize| Nearby { name: "A world with quite a long name".into(), address: format!("192.168.100.{i}") };
        let visit = |i: usize| Action::Visit(world(i).address);
        menu.list_nearby((100..120).map(world).collect());
        // What was selected still is, but it's elsewhere.
        assert_eq!(menu.selected(), Action::Show(Page::New));
        assert!(menu.moved.take().is_some());
        // Only another name moves nothing.
        menu.list_nearby((100..120).map(|i| Nearby { name: "Home".into(), ..world(i) }).collect());
        assert_eq!(menu.moved, None);
        menu.list_nearby((100..120).map(world).collect());
        for button in menu.buttons() {
            assert!((button.label.len() + button.note.len()) as f32 * LETTER <= WIDTH - 20.0);
        }
        // Past the other buttons.
        (0..13).for_each(|_| menu.step(1));
        assert_eq!((menu.selected(), menu.scrolled), (visit(110), 4));
        menu.list_nearby((108..120).map(world).collect());
        assert_eq!(menu.selected(), visit(110));
        assert!(menu.places(Vec2::new(560.0, 400.0)).iter().any(|p| p.0 == menu.selected));
        // It's gone, and nobody should end up in another by accident.
        menu.list_nearby((111..113).map(world).collect());
        assert_eq!((menu.selected(), menu.scrolled), (Action::Show(Page::New), 0));
        menu.step(-1);
        assert_eq!(menu.selected(), visit(112));
        menu.list_nearby(Vec::new());
        assert_eq!(menu.selected(), Action::Show(Page::New));
    }

    #[test]
    fn only_worlds_here_can_be_opened() {
        let mut menu = Menu::new(Page::Paused, Settings::default());
        let has = |menu: &Menu, action| menu.buttons().iter().any(|b| b.action == action);
        assert!(has(&menu, Action::Open));
        menu.opened = Some("192.168.1.5".into());
        assert!(has(&menu, Action::Opened) && !has(&menu, Action::Open));
        (menu.opened, menu.is_guest) = (None, true);
        assert!(!has(&menu, Action::Open) && has(&menu, Action::Leave));
    }

    #[test]
    fn pointing_selects_what_is_there() {
        let mut menu = with_worlds(20);
        let window = (1280, 800);
        menu.scroll(100);
        for (i, p) in menu.places(Painter::new(window).size) {
            assert!(menu.point((p + 5.0) * hud::scale(window), window));
            assert_eq!(menu.selected, i);
        }
        assert!(!menu.point(Vec2::ZERO, window));
    }
}
