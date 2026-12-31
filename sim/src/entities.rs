//! All that moves in a world, apart from the rest of it.

use crate::Players;

/// All that moves.
pub struct Entities {
    /// The players, read as the one whose turn it is.
    pub me: Players,
}
