//! Counts what a program does, and tells Prometheus at `/metrics`. It knows nothing of the game: what's counted there is in
//! `metrics` of `sim`.
//!
//! All of it is meant to be in a `static`. To count something is to add to a number, so it can be done anywhere, by any
//! thread. Labels are only for what the code has a list of, as with `Page::add_each`, and for `Page::info`, so there are never
//! more numbers than the code knows of.

use std::fmt::Write as _;
use std::io::{self, Read, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// How long whoever asks may take to do so, and how many bytes they may need for it.
const PATIENCE: Duration = Duration::from_secs(2);
const MOST_ASKED: usize = 8 << 10;
/// How many can ask at once. More than that get no answer.
const MOST_AT_ONCE: usize = 32;

/// The first bucket of a histogram is for up to this many microseconds. Each is a fifth longer than the one before it, and the
/// last is this long.
const SHORTEST: u64 = 100;
const LONGEST: u64 = 15_000_000;

const fn next(bound: u64) -> u64 {
    let next = bound * 6 / 5;
    if next < LONGEST { next } else { LONGEST }
}

const COUNT: usize = {
    let (mut count, mut bound) = (1, SHORTEST);
    while bound < LONGEST {
        bound = next(bound);
        count += 1;
    }
    count
};

/// Up to how many microseconds each bucket is for.
const BOUNDS: [u64; COUNT] = {
    let mut bounds = [SHORTEST; COUNT];
    let mut i = 1;
    while i < COUNT {
        bounds[i] = next(bounds[i - 1]);
        i += 1;
    }
    bounds
};

/// Something that's told on a `Page`.
pub trait Metric {
    /// What Prometheus calls this kind.
    const KIND: &'static str;

    fn write(&self, name: &str, page: &mut String);
}

/// How often something happened.
#[derive(Default)]
pub struct Counter(AtomicU64);

impl Counter {
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub fn add(&self, count: u64) {
        self.0.fetch_add(count, Relaxed);
    }
}

impl Metric for Counter {
    const KIND: &'static str = "counter";

    fn write(&self, name: &str, page: &mut String) {
        line(page, name, self.0.load(Relaxed));
    }
}

/// How long something took so far, altogether.
#[derive(Default)]
pub struct Seconds(AtomicU64);

impl Seconds {
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub fn add(&self, time: Duration) {
        self.0.fetch_add(time.as_nanos() as u64, Relaxed);
    }

    pub fn get(&self) -> f64 {
        self.0.load(Relaxed) as f64 / 1e9
    }
}

impl Metric for Seconds {
    const KIND: &'static str = "counter";

    fn write(&self, name: &str, page: &mut String) {
        line(page, name, self.get());
    }
}

/// How much there is of something now.
#[derive(Default)]
pub struct Gauge(AtomicU64);

impl Gauge {
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub fn set(&self, value: u64) {
        self.0.store(value, Relaxed);
    }
}

impl Metric for Gauge {
    const KIND: &'static str = "gauge";

    fn write(&self, name: &str, page: &mut String) {
        line(page, name, self.0.load(Relaxed));
    }
}

/// How often something took how long.
pub struct Histogram {
    /// By bucket. The last is for all that took longer than any of those.
    counts: [AtomicU64; COUNT + 1],
    sum: Seconds,
}

impl Histogram {
    pub const fn new() -> Self {
        Self { counts: [const { AtomicU64::new(0) }; COUNT + 1], sum: Seconds::new() }
    }

    pub fn add(&self, time: Duration) {
        let bucket = BOUNDS.partition_point(|bound| Duration::from_micros(*bound) < time);
        self.counts[bucket].fetch_add(1, Relaxed);
        self.sum.add(time);
    }
}

impl Default for Histogram {
    fn default() -> Self {
        Self::new()
    }
}

impl Metric for Histogram {
    const KIND: &'static str = "histogram";

    fn write(&self, name: &str, page: &mut String) {
        // Each bucket also counts all that's in those before it.
        let mut count = 0;
        for (i, bucket) in self.counts.iter().enumerate() {
            count += bucket.load(Relaxed);
            let bound = BOUNDS.get(i).map_or("+Inf".to_string(), |bound| (*bound as f64 / 1e6).to_string());
            line(page, &format!("{name}_bucket{{le=\"{bound}\"}}"), count);
        }
        line(page, &format!("{name}_sum"), self.sum.get());
        line(page, &format!("{name}_count"), count);
    }
}

fn line(page: &mut String, name: &str, value: impl std::fmt::Display) {
    writeln!(page, "{name} {value}").expect("it's in memory");
}

/// What Prometheus is told, in its text format.
#[derive(Default)]
pub struct Page(String);

impl Page {
    /// `about` is a line that says what it is.
    pub fn add<M: Metric>(&mut self, name: &str, about: &str, metric: &M) {
        line(&mut self.0, &format!("# HELP {name}"), about);
        line(&mut self.0, &format!("# TYPE {name}"), M::KIND);
        metric.write(name, &mut self.0);
    }

    /// How much there is now of several kinds of something, each with its name in this label. Together they're all there is of it.
    pub fn add_each<'a>(
        &mut self,
        name: &str,
        about: &str,
        label: &str,
        kinds: impl IntoIterator<Item = (&'a str, &'a Gauge)>,
    ) {
        line(&mut self.0, &format!("# HELP {name}"), about);
        line(&mut self.0, &format!("# TYPE {name}"), Gauge::KIND);
        for (kind, gauge) in kinds {
            gauge.write(&format!("{name}{{{label}={kind:?}}}"), &mut self.0);
        }
    }

    /// What doesn't change while the program runs, and isn't a number: by custom, that's in the labels of a 1.
    pub fn info(&mut self, name: &str, about: &str, labels: &[(&str, &str)]) {
        // Quotes and backslashes are escaped as in Rust.
        let labels: Vec<_> = labels.iter().map(|(label, value)| format!("{label}={value:?}")).collect();
        line(&mut self.0, &format!("# HELP {name}"), about);
        line(&mut self.0, &format!("# TYPE {name}"), Gauge::KIND);
        line(&mut self.0, &format!("{name}{{{}}}", labels.join(",")), 1);
    }

    pub fn text(self) -> String {
        self.0
    }
}

/// Tell whoever asks for `/metrics` what's on the page then, in a thread of its own, for as long as the program runs.
pub fn serve(listener: TcpListener, page: impl Fn() -> String + Send + Sync + 'static) -> io::Result<()> {
    let page = Arc::new(page);
    let run = move || {
        for stream in listener.incoming() {
            match stream {
                // Each has a thread, so nobody waits for one who says nothing. Those have the page too, which counts them.
                Ok(stream) if Arc::strong_count(&page) <= MOST_AT_ONCE => {
                    let page = page.clone();
                    let answer = move || answer(stream, &*page);
                    // Whether they got it is up to them.
                    drop(std::thread::Builder::new().name("metrics".into()).spawn(answer));
                }
                Ok(_) => {}
                // As when too many files are open. That may last.
                Err(_) => std::thread::sleep(PATIENCE),
            }
        }
    };
    std::thread::Builder::new().name("metrics".into()).spawn(run)?;
    Ok(())
}

fn answer(mut stream: TcpStream, page: &impl Fn() -> String) -> io::Result<()> {
    let until = Instant::now() + PATIENCE;
    let (mut asked, mut some) = (Vec::new(), [0; 1024]);
    while !asked.windows(4).any(|end| end == b"\r\n\r\n") {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || asked.len() > MOST_ASKED {
            return Ok(());
        }
        stream.set_read_timeout(Some(left))?;
        match stream.read(&mut some)? {
            0 => return Ok(()),
            count => asked.extend_from_slice(&some[..count]),
        }
    }
    stream.set_write_timeout(Some(PATIENCE))?;
    stream.write_all(response(&asked, page).as_bytes())
}

/// What to say to a request.
fn response(asked: &[u8], page: &impl Fn() -> String) -> String {
    let (status, text) = match asked.starts_with(b"GET /metrics ") {
        true => ("200 OK", page()),
        false => ("404 Not Found", "It's at /metrics.\n".to_string()),
    };
    let kind = "text/plain; version=0.0.4; charset=utf-8";
    let length = text.len();
    format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{text}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_go_up_by_a_fifth_to_15_seconds() {
        assert_eq!((BOUNDS[..4].to_vec(), BOUNDS[COUNT - 1]), (vec![100, 120, 144, 172], LONGEST));
        let grows = |pair: &[u64]| pair[0] < pair[1] && pair[1] * 5 <= pair[0] * 6;
        assert!(BOUNDS.windows(2).all(grows));
    }

    #[test]
    fn each_kind_is_told_as_prometheus_wants_it() {
        let (counter, seconds, gauge) = (Counter::new(), Seconds::new(), Gauge::new());
        counter.add(2);
        counter.add(1);
        [250, 500].into_iter().for_each(|ms| seconds.add(Duration::from_millis(ms)));
        gauge.set(9);
        gauge.set(5);
        let mut page = Page::default();
        page.add("bears_total", "How many bears came.", &counter);
        page.add("naps_seconds_total", "How long they slept.", &seconds);
        page.add("bears", "How many are here.", &gauge);
        let told = "# HELP bears_total How many bears came.\n# TYPE bears_total counter\nbears_total 3\n\
            # HELP naps_seconds_total How long they slept.\n# TYPE naps_seconds_total counter\nnaps_seconds_total 0.75\n\
            # HELP bears How many are here.\n# TYPE bears gauge\nbears 5\n";
        assert_eq!(page.text(), told);
    }

    #[test]
    fn several_kinds_are_told_as_one_thing() {
        let (brown, black) = (Gauge::new(), Gauge::new());
        brown.set(5);
        let mut page = Page::default();
        page.add_each("bears", "How many are here.", "kind", [("brown", &brown), ("black", &black)]);
        let told =
            "# HELP bears How many are here.\n# TYPE bears gauge\nbears{kind=\"brown\"} 5\nbears{kind=\"black\"} 0\n";
        assert_eq!(page.text(), told);
    }

    #[test]
    fn info_is_in_the_labels_of_a_1() {
        let mut page = Page::default();
        page.info("den_info", "Whose den it is.", &[("bear", "Old \"Tom\""), ("den", "7")]);
        let told =
            "# HELP den_info Whose den it is.\n# TYPE den_info gauge\nden_info{bear=\"Old \\\"Tom\\\"\",den=\"7\"} 1\n";
        assert_eq!(page.text(), told);
    }

    #[test]
    fn a_histogram_counts_all_that_took_at_most_so_long() {
        let histogram = Histogram::new();
        // Right at the end of a bucket, right after that, and longer than any.
        [100_000, 100_001, 20_000_000_000].into_iter().for_each(|ns| histogram.add(Duration::from_nanos(ns)));
        let mut text = String::new();
        histogram.write("nap", &mut text);
        let has = |line: &str| text.lines().any(|l| l == line);
        assert!(has("nap_bucket{le=\"0.0001\"} 1"), "{text}");
        assert!(has("nap_bucket{le=\"0.00012\"} 2"), "{text}");
        assert!(has("nap_bucket{le=\"15\"} 2"), "{text}");
        assert!(has("nap_bucket{le=\"+Inf\"} 3") && has("nap_count 3"), "{text}");
        assert!(has("nap_sum 20.000200001"), "{text}");
    }

    #[test]
    fn it_answers_whoever_asks_for_metrics() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        serve(listener, || "bears 5\n".into()).unwrap();
        let ask = |path: &str| {
            let mut stream = TcpStream::connect(address).unwrap();
            write!(stream, "GET {path} HTTP/1.1\r\nHost: here\r\n\r\n").unwrap();
            let mut told = String::new();
            stream.read_to_string(&mut told).unwrap();
            told
        };
        // Neither someone who leaves without a word matters, nor someone who stays and says nothing.
        drop(TcpStream::connect(address).unwrap());
        let _silent = TcpStream::connect(address).unwrap();
        let start = Instant::now();
        let told = ask("/metrics");
        assert!(start.elapsed() < PATIENCE);
        assert!(told.starts_with("HTTP/1.1 200 OK\r\n") && told.ends_with("\r\n\r\nbears 5\n"), "{told}");
        assert!(ask("/").starts_with("HTTP/1.1 404 "));
    }
}
