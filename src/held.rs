//! What's in a hand, whoever's it is: the player's own is seen by `hand`, and those of others by `friends`.

use crate::mesh::{Lit, Vertex, torch_boxes};
use crate::models::Model;
use crate::{bow, fishing, shield, spear};
use glam::{Mat3, Vec3};
use taiga_sim::Item;
use taiga_sim::torches::TorchKind;

/// How far behind its tip a spear is held.
const SPEAR_GRIP: f32 = 1.15;
/// How much smaller torches and candles in hands are.
pub const TORCH_SCALE: f32 = 0.7;

/// How far up its stick a torch is held, or a candle.
fn grip_of(kind: TorchKind) -> f32 {
    match kind {
        TorchKind::Torch => 0.14,
        TorchKind::Candle | TorchKind::Tallow => 0.04,
    }
}

/// How far over the hand its tip is.
pub fn torch_tip(kind: TorchKind) -> f32 {
    (kind.tip() - grip_of(kind)) * TORCH_SCALE
}

/// Whether it's held by the end of its handle.
fn is_long(item: Item) -> bool {
    (item.durability().is_some() && taiga_sim::worn_in(item).is_none()) || item == Item::Stick
}

/// Something in a hand, by how it's held.
#[derive(Clone, Copy)]
pub enum Held {
    /// And whether it burns.
    Torch(TorchKind, bool),
    Spear(Item),
    Bow,
    Shield(Item),
    Rod,
    /// By the end of its handle, which is at the bottom left of the picture.
    Long(&'static Model),
    Flat(&'static Model),
    /// On top of the hand.
    Thick(&'static Model),
}

/// How it's turned, where its middle is from the hand, and how big it is.
pub struct Pose {
    pub turn: Mat3,
    pub at: Vec3,
    pub scale: f32,
}

impl Pose {
    /// Held right where it's to be held.
    pub fn turned(turn: Mat3) -> Self {
        Self { turn, at: Vec3::ZERO, scale: 1.0 }
    }
}

impl Held {
    pub fn of(item: Item) -> Self {
        if let Some((kind, burns)) = item.torch() {
            return Self::Torch(kind, burns);
        }
        match item {
            _ if item.is_spear() => Self::Spear(item),
            _ if item.is_shield() => Self::Shield(item),
            Item::Bow => Self::Bow,
            Item::FishingRod => Self::Rod,
            _ => match Model::of(item) {
                model if !model.is_flat => Self::Thick(model),
                model if is_long(item) => Self::Long(model),
                model => Self::Flat(model),
            },
        }
    }

    /// `drawn` is how far a bow is, 0 to 1.
    pub fn paint(self, out: &mut Vec<Vertex>, lit: Lit, drawn: f32, hand: Vec3, pose: &Pose) {
        let place = |p: Vec3| hand + pose.at + pose.turn * p * pose.scale;
        match self {
            Self::Torch(kind, burns) => {
                torch_boxes(out, kind, burns, lit, |p| place((p - Vec3::Y * grip_of(kind)) * TORCH_SCALE));
            }
            Self::Spear(item) => spear::paint(out, lit, item, |p| place(p + Vec3::Y * SPEAR_GRIP)),
            Self::Bow => bow::paint(out, lit, drawn, place),
            Self::Shield(item) => shield::paint(out, lit, item, place),
            Self::Rod => fishing::paint_rod(out, lit, place),
            Self::Long(model) | Self::Flat(model) | Self::Thick(model) => model.paint(out, lit, place),
        }
    }
}
