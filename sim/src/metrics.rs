//! What a server counts of itself, and tells at `/metrics`: see `taiga-metrics` for how. The game counts it too, as that costs
//! next to nothing, but tells nobody.

use std::hash::{BuildHasher, RandomState};
use std::net::{Ipv4Addr, TcpListener};
use std::sync::LazyLock;
use std::time::Instant;
use taiga_metrics::{Counter, Gauge, Histogram, Page, Seconds};

/// Where it's told, unless another port is given.
pub const PORT: u16 = 24_544;

pub(crate) static TICK: Histogram = Histogram::new();
pub(crate) static LATE: Counter = Counter::new();

// Where the time of a tick goes. What's in none of these is the rest of it.
pub(crate) static WEATHER: Seconds = Seconds::new();
pub(crate) static MOVING: Seconds = Seconds::new();
pub(crate) static STREAMING: Seconds = Seconds::new();
pub(crate) static WATER: Seconds = Seconds::new();
pub(crate) static HANDS: Seconds = Seconds::new();
pub(crate) static ANIMALS: Seconds = Seconds::new();
pub(crate) static THINGS: Seconds = Seconds::new();
pub(crate) static HEAT: Seconds = Seconds::new();
pub(crate) static SAVING: Seconds = Seconds::new();
pub(crate) static TELLING: Seconds = Seconds::new();

pub(crate) static CHUNK_MAKING: Histogram = Histogram::new();
pub(crate) static CHUNK_WAIT: Histogram = Histogram::new();
pub(crate) static CHUNKS_WAITING: Gauge = Gauge::new();

pub(crate) static PLAYERS: Gauge = Gauge::new();
pub(crate) static ANIMALS_NOW: Gauge = Gauge::new();
pub(crate) static CHUNKS_LOADED: Gauge = Gauge::new();

/// Which running server this is: another each time one starts, and the same until it stops.
static POD: LazyLock<String> = LazyLock::new(new_pod);

fn new_pod() -> String {
    // Each `RandomState` is different.
    format!("{:016x}", RandomState::new().hash_one(0))
}

/// Tells how long each part of something took, one after the other.
pub(crate) struct Lap(Instant);

impl Lap {
    pub fn start() -> Self {
        Self(Instant::now())
    }

    /// What was done since the last part was this one.
    pub fn end(&mut self, part: &Seconds) {
        let now = Instant::now();
        part.add(now - self.0);
        self.0 = now;
    }
}

/// Have anyone who can reach this port see all of it.
pub fn serve(port: u16) -> std::io::Result<()> {
    taiga_metrics::serve(TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?, page)
}

fn page() -> String {
    let mut page = Page::default();
    let labels = [("version", env!("TAIGA_VERSION_NAME")), ("pod", POD.as_str())];
    page.info("taiga_server_info", "Which version it runs, and which running server it is.", &labels);
    page.add("taiga_tick_seconds", "How long ticks took. 60 a second are due while anyone is there.", &TICK);
    page.add("taiga_late_ticks_total", "Ticks that took longer than there is for one.", &LATE);
    page.add("taiga_tick_weather_seconds_total", "Time in ticks for weather and snow.", &WEATHER);
    page.add("taiga_tick_moving_seconds_total", "Time in ticks for moving players, sleds and boats.", &MOVING);
    page.add("taiga_tick_streaming_seconds_total", "Time in ticks for loading and evicting chunks.", &STREAMING);
    page.add("taiga_tick_water_seconds_total", "Time in ticks for water.", &WATER);
    page.add("taiga_tick_hands_seconds_total", "Time in ticks for trees and what players do.", &HANDS);
    page.add("taiga_tick_animals_seconds_total", "Time in ticks for animals.", &ANIMALS);
    page.add("taiga_tick_things_seconds_total", "Time in ticks for drops, bees, engines, fires and the like.", &THINGS);
    page.add("taiga_tick_heat_seconds_total", "Time in ticks for heat, crops and food that spoils.", &HEAT);
    page.add("taiga_tick_saving_seconds_total", "Time in ticks for saving.", &SAVING);
    page.add("taiga_tick_telling_seconds_total", "Time in ticks for telling players what's new.", &TELLING);
    page.add("taiga_chunk_making_seconds", "How long new chunks took to make.", &CHUNK_MAKING);
    page.add("taiga_chunk_wait_seconds", "How long new chunks waited until they were being made.", &CHUNK_WAIT);
    page.add("taiga_chunks_waiting", "Chunks that wait to be made or read.", &CHUNKS_WAITING);
    page.add("taiga_chunks_loaded", "Chunks that are loaded.", &CHUNKS_LOADED);
    page.add("taiga_players", "Players who are there.", &PLAYERS);
    page.add("taiga_animals", "Animals on loaded land.", &ANIMALS_NOW);
    // Only Linux has it there.
    if let Some(bytes) = std::fs::read_to_string("/proc/self/status").ok().and_then(|status| resident(&status)) {
        let memory = Gauge::new();
        memory.set(bytes);
        page.add("process_resident_memory_bytes", "How much memory it takes.", &memory);
    }
    page.text()
}

/// How many bytes of memory a process takes, from its `status`.
fn resident(status: &str) -> Option<u64> {
    let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"))?;
    Some(line.split_whitespace().next()?.parse::<u64>().ok()? * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_read_from_what_linux_says() {
        assert_eq!(resident("Name:\ttaiga-server\nVmHWM:\t    9000 kB\nVmRSS:\t    2048 kB\n"), Some(2 << 20));
        assert_eq!(resident("Name:\ttaiga-server\n"), None);
    }

    #[test]
    fn it_says_its_version_and_which_server_it_is_until_it_stops() {
        let info = || page().lines().find(|line| line.starts_with("taiga_server_info{")).unwrap().to_string();
        let told = info();
        assert!(told.contains(concat!("version=\"", env!("TAIGA_VERSION_NAME"), "\"")), "{told}");
        assert_eq!(told, info());
        assert_ne!(new_pod(), new_pod());
    }

    #[test]
    fn everything_is_told_once_and_by_a_name_that_says_what_it_is() {
        let page = page();
        let kinds: Vec<_> = page.lines().filter_map(|line| line.strip_prefix("# TYPE ")?.split_once(' ')).collect();
        for (name, kind) in &kinds {
            assert_eq!(name.ends_with("_total"), *kind == "counter", "{name}");
            assert_eq!(kinds.iter().filter(|other| other.0 == *name).count(), 1, "{name}");
        }
    }
}
