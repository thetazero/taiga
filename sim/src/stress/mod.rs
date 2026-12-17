//! What holds blocks up. Each has a weight, which passes to what holds it, down to the ground, and a strength. Reaching
//! sideways multiplies the load, like a lever. It's the same for what was built, dug and generated.
//!
//! Blocks on top of each other are a run, which holds together. One that goes all the way down is grounded, and
//! others hang on to the runs beside them. They share what they carry between all of those, like a net that sags: the
//! stress is how far it does, so it's the most in the middle of a roof and at the tip of a beam.

mod fall;
mod frame;
mod grids;
mod loads;
mod push;
mod strength;

pub use fall::{Creak, FallingBlock};
pub use frame::{Failing, REACH};
pub(crate) use loads::Loads;
pub use push::{Compared, Push, Trial};
pub(crate) use strength::LAYER;
