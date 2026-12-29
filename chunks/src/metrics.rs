//! What's counted of chunks. A server tells it along with the rest: see `metrics` in `taiga-sim`.

use taiga_metrics::{Gauge, Histogram};

pub static CHUNK_MAKING: Histogram = Histogram::new();
pub static CHUNK_WAIT: Histogram = Histogram::new();
pub static CHUNKS_WAITING: Gauge = Gauge::new();
