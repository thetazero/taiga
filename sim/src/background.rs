//! Work that isn't waited for, like making chunks. On a computer with few cores, it would otherwise get in the way of what
//! has to be done every tick and every frame.

use std::thread::{Builder, JoinHandle};
use thread_priority::{ThreadPriority, set_current_thread_priority};

/// Do something in a thread that gets to run when others don't need to. Those that it starts do the same on Linux.
pub fn spawn<T: Send + 'static>(name: &str, work: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    let run = move || {
        // Where that isn't allowed, it's as important as the rest.
        let _ = set_current_thread_priority(ThreadPriority::Min);
        work()
    };
    Builder::new().name(name.into()).spawn(run).expect("couldn't start a thread")
}
