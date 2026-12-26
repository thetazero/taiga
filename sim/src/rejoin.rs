//! Whoever waits for a server to open, or to be let back in, goes on doing so if it's gone for a while, as when it's restarted, or isn't ready by then.

use crate::client::Wait;
use crate::net::Refusal;
use crate::server::GIVEN_UP;
use std::time::{Duration, Instant};

/// How long after one try the next is.
const BETWEEN: Duration = Duration::from_secs(1);
/// For how long to go on after it should have opened.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
/// It shows after "Couldn't join: ", and has to fit in the smallest window.
const NOT_BACK: &str = "the server still isn't ready. Try again later";

/// `join`, and again for as long as the server is gone, if they waited there before. `tell` is told what's
/// waited for, and returns whether to go on.
pub(crate) fn keep_joining<T>(
    tell: &mut impl FnMut(Wait) -> bool,
    mut join: impl FnMut(&mut dyn FnMut(Wait) -> bool) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let mut until = None;
    loop {
        let joined = join(&mut |wait| {
            if let Wait::Opens(left, _) | Wait::Out(left) = wait {
                until = Some(Instant::now() + left + PATIENCE);
            }
            tell(wait)
        });
        let Err(Refusal::Gone(why)) = joined else { return joined };
        // Those who never got there may have the wrong address.
        let Some(until) = until else { return Err(Refusal::Gone(why)) };
        if Instant::now() >= until {
            return Err(Refusal::Gone(NOT_BACK.into()));
        }
        // Again after the pause: who gave up meanwhile may be in there already, from another try, which this one would end.
        for pause in [BETWEEN, Duration::ZERO] {
            if !tell(Wait::Returns) {
                return Err(Refusal::Other(GIVEN_UP.into()));
            }
            std::thread::sleep(pause);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opening::Crowd;

    fn gone() -> Result<(), Refusal> {
        Err(Refusal::Gone("nobody's there".into()))
    }

    #[test]
    fn who_waits_is_told_that_it_is_gone_and_gets_in_once_it_is_back() {
        let (mut heard, mut tries) = (Vec::new(), 0);
        let mut tell = |wait| {
            heard.push(wait);
            true
        };
        let opens = Wait::Opens(Duration::from_secs(60), Crowd::default());
        let joined = keep_joining(&mut tell, |tell| {
            tries += 1;
            if tries == 1 {
                tell(opens.clone());
                gone()
            } else {
                Ok(())
            }
        });
        assert_eq!((joined, tries), (Ok(()), 2));
        assert_eq!(heard, [opens, Wait::Returns, Wait::Returns]);
    }

    #[test]
    fn others_do_not_try_again() {
        // It was never there.
        assert_eq!(keep_joining(&mut |_| panic!("there's nothing to wait for"), |_| gone()), gone());
        // They don't want to any more.
        let mut tell = |wait| wait != Wait::Returns;
        let left = keep_joining(&mut tell, |tell| {
            tell(Wait::Opens(Duration::from_secs(60), Crowd::default()));
            gone()
        });
        assert_eq!(left, Err(Refusal::Other(GIVEN_UP.into())));
        // Or while it waits before the next try.
        let (mut returns, mut tries) = (0, 0);
        let mut tell = |wait| {
            returns += u32::from(wait == Wait::Returns);
            returns < 2
        };
        let left = keep_joining(&mut tell, |tell| {
            tries += 1;
            tell(Wait::Opens(Duration::from_secs(60), Crowd::default()));
            gone()
        });
        assert_eq!((left, tries), (Err(Refusal::Other(GIVEN_UP.into())), 1));
        // It's back, and doesn't let them in, as when it's another version now.
        let refused = || Err::<(), _>(Refusal::Other("it needs version 12".into()));
        let joined = keep_joining(&mut |_| true, |tell| {
            tell(Wait::Opens(Duration::from_secs(60), Crowd::default()));
            refused()
        });
        assert_eq!(joined, refused());
    }
}
