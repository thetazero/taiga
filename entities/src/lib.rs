//! What everything that moves has in common, whether it's an animal, a player or a thing: where it is, how it bumps into
//! blocks, and how it falls. It does for those what `taiga-chunks` does for places.

mod apart;
pub mod body;
mod entity;
pub mod falling;
mod hitbox;
mod list;

pub use apart::Apart;
pub use entity::Entity;
pub use hitbox::Hitbox;
pub use list::List;
