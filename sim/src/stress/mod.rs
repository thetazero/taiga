//! What holds blocks up, and what presses on ice and rails. A block with anything under it is fine, and one with nothing
//! under it only reaches so far sideways: see `reach`. It's the same for what was built, dug and generated, and weight has
//! nothing to do with it.

mod fall;
mod loads;
mod reach;

pub use fall::{Creak, FallingBlock};
pub(crate) use loads::Load;
pub use reach::{Failing, REACH};
pub(crate) use taiga_matter::weight::{ICE_WEIGHS, LAYER};
