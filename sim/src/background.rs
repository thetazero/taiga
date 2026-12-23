//! Work that isn't waited for, like making chunks. On a computer with few cores, it would otherwise get in the way of what
//! has to be done every tick and every frame.
//!
//! Threads may only give way once they've started. While one starts, it has a lock that all others need to start or to end,
//! and it may wait for memory meanwhile. If it doesn't get to run then, no thread can start, for seconds when the computer
//! is busy, and nobody can join a world. On Linux, threads are as important from the start as the one that starts them. So
//! those that give way don't start others: that's up to one that doesn't.

use std::thread::{Builder, JoinHandle, Scope, ScopedJoinHandle};
use thread_priority::{ThreadPriority, set_current_thread_priority};

/// Do something in a thread that gets to run when others don't need to. It may not start others.
pub fn spawn<T: Send + 'static>(name: &str, work: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    lead(name, move || give_way(work))
}

/// Have a thread start others with `spawn_in`, and wait for them. It's as important as any, so it shouldn't do much itself.
pub fn lead<T: Send + 'static>(name: &str, work: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    Builder::new().name(name.into()).spawn(work).expect("couldn't start a thread")
}

/// Like `spawn`, but it's done before the scope ends.
pub fn spawn_in<'scope, T: Send + 'scope>(
    scope: &'scope Scope<'scope, '_>,
    work: impl FnOnce() -> T + Send + 'scope,
) -> ScopedJoinHandle<'scope, T> {
    scope.spawn(move || give_way(work))
}

fn give_way<T>(work: impl FnOnce() -> T) -> T {
    // Where that isn't allowed, it's as important as the rest.
    let _ = set_current_thread_priority(ThreadPriority::Min);
    work()
}

/// Give memory that's free again back to the system. After a world was read, that can be most of what this takes, and it
/// would be kept forever.
pub(crate) fn give_back_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            safe fn malloc_trim(left: usize) -> std::ffi::c_int;
        }
        malloc_trim(0);
    }
}
