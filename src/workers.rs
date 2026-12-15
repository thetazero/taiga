//! Background threads that make things for frames. These only run when there's time left, and getting and freeing memory
//! takes a lock that's shared with whoever else uses the memory of the same thread. So if a frame freed what they made, it
//! could wait for long. Here, each thread frees what it made itself.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use taiga_sim::background;

/// Makes a `T` for every `Q` asked for.
pub struct Workers<Q, T> {
    asked: Sender<Q>,
    made: Receiver<(Q, Arc<T>)>,
}

impl<Q: Send + 'static, T: Send + Sync + 'static> Workers<Q, T> {
    pub fn new(name: &str, threads: usize, make: impl FnMut(&Q) -> T + Clone + Send + 'static) -> Self {
        let (asked, requests) = channel::<Q>();
        let (done, made) = channel();
        let requests = Arc::new(Mutex::new(requests));
        for _ in 0..threads {
            let (requests, done, make) = (requests.clone(), done.clone(), make.clone());
            background::spawn(name, move || work(&requests, &done, make));
        }
        Self { asked, made }
    }

    /// Only one, which has others do the work, with `background::spawn_in`.
    pub fn leading(name: &str, make: impl FnMut(&Q) -> T + Send + 'static) -> Self {
        let (asked, requests) = channel::<Q>();
        let (done, made) = channel();
        background::lead(name, move || work(&Mutex::new(requests), &done, make));
        Self { asked, made }
    }

    pub fn ask(&self, request: Q) {
        self.asked.send(request).expect("the threads outlive what asks them");
    }

    /// Something that's done, if anything is. What was asked comes back too, to be freed where it was made.
    pub fn made(&self) -> Option<(Q, Arc<T>)> {
        self.made.try_recv().ok()
    }
}

/// Make what's asked for until nobody's there for it.
fn work<Q, T>(requests: &Mutex<Receiver<Q>>, done: &Sender<(Q, Arc<T>)>, mut make: impl FnMut(&Q) -> T) {
    let mut in_use: Vec<Arc<T>> = Vec::new();
    loop {
        let Ok(request) = requests.lock().unwrap().recv() else { break };
        in_use.retain(|thing| Arc::strong_count(thing) > 1);
        let thing = Arc::new(make(&request));
        in_use.push(thing.clone());
        if done.send((request, thing)).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::{ThreadId, current, sleep};
    use std::time::Duration;

    /// Tells which thread freed it.
    struct Thing(Sender<ThreadId>);

    impl Drop for Thing {
        fn drop(&mut self) {
            let _ = self.0.send(current().id());
        }
    }

    #[test]
    fn what_workers_make_is_freed_by_them() {
        let (freed, by) = channel();
        let workers = Workers::new("test", 1, move |_: &u32| Thing(freed.clone()));
        let next = |i| {
            workers.ask(i);
            loop {
                if let Some((request, thing)) = workers.made() {
                    assert_eq!(request, i);
                    return thing;
                }
                sleep(Duration::from_millis(1));
            }
        };
        drop(next(1));
        assert!(by.try_recv().is_err());
        let _second = next(2);
        assert_ne!(by.try_recv().unwrap(), current().id());
        assert!(by.try_recv().is_err());
    }
}
