//! How something is made, from left to right: what goes in, where, and what comes out. The recipe book draws it small, next to the
//! cursor, and the recipe viewer bigger. Whatever is in it can be pointed at.

use crate::book::Needed;
use crate::hud::{self, Color, LETTER, POINTED_AT, Painter, SLOT, WHITE, is_in};
use crate::scenes::{self, Frame, LARGE, PAGE, SMALL, Scene};
use crate::viewer::Spot;
use glam::Vec2;
use taiga_sim::methods::Way;
use taiga_sim::sources::Source;
use taiga_sim::{Item, Need};

/// Something that's drawn.
pub enum Part {
    Text(String, Color),
    /// How many of an item, what it is to who points at it, and the room for it.
    Item(Item, u32, Spot, f32),
    /// How many times its size it is.
    Arrow(f32),
    /// Maybe with the tool that helps to get something from it.
    Scene(&'static Scene, Frame, Option<Item>),
    /// How long something burns, compared to a stick.
    Flames(f32),
    Needed(Needed),
}

/// How big the steps are drawn.
#[derive(Clone, Copy)]
pub struct Sizes {
    /// The room for an item.
    slot: f32,
    /// How many times its size an arrow is.
    arrow: f32,
    scene: Frame,
}

pub const NEXT_TO_CURSOR: Sizes = Sizes { slot: SLOT, arrow: 1.0, scene: SMALL };
/// One of many in the viewer.
pub const IN_ROW: Sizes = Sizes { scene: PAGE, ..NEXT_TO_CURSOR };
/// With all there is to say about it.
pub const IN_FULL: Sizes = Sizes { slot: 2.0 * SLOT, arrow: 2.0, scene: LARGE };
/// The same, with other ways to make it.
pub const IN_FULL_OF_SEVERAL: Sizes = Sizes { scene: PAGE, ..IN_FULL };

/// How big an arrow is, with the gaps beside it.
const ARROW: Vec2 = Vec2::new(18.0, 7.0);
/// How many flames are in a row, and how much room each has.
const FLAMES: usize = 8;
const FLAME_CELL: f32 = 16.0;
/// The room for the picture of something that gives an item.
pub const SOURCE_CELL: f32 = 42.0;

impl Sizes {
    pub fn item(self, item: Item, count: u32) -> Part {
        Part::Item(item, count, Spot::Item(item, None), self.slot)
    }

    pub fn arrow(self) -> Part {
        Part::Arrow(self.arrow)
    }

    pub fn scene(self, scene: &'static Scene) -> Part {
        Part::Scene(scene, self.scene, None)
    }

    /// What goes in, where, unless it's by hand, and what comes out. Of all that will do, it shows `like`, if that's one of
    /// them, or else the first.
    pub fn steps(
        self,
        needs: &[(Need, u32)],
        way: Option<Way>,
        gives: &[(Item, u32)],
        like: Option<Item>,
    ) -> Vec<Part> {
        let goes_in = needs.iter().map(|(need, count)| {
            let item = like.filter(|item| need.items().contains(item)).unwrap_or(need.items()[0]);
            Part::Item(item, *count, spot_of(item, need), self.slot)
        });
        let place = way.and_then(Scene::of).map(|scene| [self.arrow(), self.scene(scene)]);
        let comes_out = gives.iter().map(|&(item, count)| self.item(item, count));
        goes_in.chain(place.into_iter().flatten()).chain([self.arrow()]).chain(comes_out).collect()
    }
}

/// One that will do, and the others if there are any.
pub fn spot_of(item: Item, need: &Need) -> Spot {
    Spot::Item(item, matches!(need, Need::Any(_)).then_some(*need))
}

/// How much room they take, side by side.
pub fn size_of(parts: &[Part]) -> Vec2 {
    parts.iter().map(Part::size).fold(Vec2::ZERO, |a, b| Vec2::new(a.x + b.x, a.y.max(b.y)))
}

/// Where each is, side by side, if their top left is there: in the middle of the row.
pub fn beside(parts: Vec<Part>, at: Vec2) -> Vec<(Vec2, Part)> {
    let high = size_of(&parts).y;
    let mut left = at.x;
    let place = |part: Part| {
        let size = part.size();
        let here = Vec2::new(left, at.y + ((high - size.y) / 2.0).round());
        left += size.x;
        (here, part)
    };
    parts.into_iter().map(place).collect()
}

impl Part {
    pub fn size(&self) -> Vec2 {
        match self {
            Part::Text(text, _) => Vec2::new(text.chars().count() as f32 * LETTER, LETTER),
            Part::Item(.., slot) => Vec2::splat(*slot),
            Part::Arrow(times) => ARROW * *times,
            Part::Scene(scene, frame, _) => scene.size(*frame),
            Part::Flames(count) => {
                let count = count.ceil().max(1.0) as usize;
                Vec2::new(count.min(FLAMES) as f32, count.div_ceil(FLAMES) as f32) * FLAME_CELL
            }
            Part::Needed(needed) => needed.size(),
        }
    }

    /// What's at a point, from its top left.
    pub fn at(&self, point: Vec2) -> Option<Spot> {
        if !is_in(point, Vec2::ZERO, self.size()) {
            return None;
        }
        match self {
            Part::Item(_, _, spot, _) => Some(*spot),
            Part::Scene(scene, frame, tool) => scene.at(point, *frame).map(|source| Spot::Thing(source, *tool)),
            Part::Needed(needed) => Some(needed.spot),
            Part::Text(..) | Part::Arrow(_) | Part::Flames(_) => None,
        }
    }

    /// With its top left there. What the cursor is on stands out, if it can point at things.
    pub fn paint(&self, ui: &mut Painter, at: Vec2, cursor: Option<Vec2>) {
        let pointed_at = cursor.and_then(|cursor| self.at(cursor - at));
        match self {
            Part::Text(text, color) => ui.text(at.x, at.y, text, *color),
            Part::Item(item, count, _, slot) => {
                if pointed_at.is_some() {
                    ui.boxed(at, Vec2::splat(slot - 2.0), None, POINTED_AT);
                }
                ui.item(at + 2.0, slot - 6.0, *item, [255; 3]);
                if *count > 1 {
                    // In the corner.
                    hud::amount(ui, at + *slot - SLOT + Vec2::new(0.0, 16.0), *count, WHITE);
                }
            }
            Part::Arrow(times) => arrow(ui, at, *times),
            Part::Scene(scene, frame, tool) => {
                let source: Option<Source> = match pointed_at {
                    Some(Spot::Thing(source, _)) => Some(source),
                    _ => None,
                };
                scene.paint(ui, at, *frame, source);
                if let Some(tool) = tool {
                    // In the corner of its cell.
                    let corner = at + self.size() / 2.0 + SOURCE_CELL / 2.0 - 14.0;
                    ui.item(corner, 13.0, *tool, [255; 3]);
                }
            }
            Part::Flames(count) => {
                for i in 0..count.ceil() as usize {
                    let cell = Vec2::new((i % FLAMES) as f32, (i / FLAMES) as f32) * FLAME_CELL;
                    scenes::paint_flame(ui, at + cell + 1.0, 2.0, count - i as f32);
                }
            }
            Part::Needed(needed) => needed.paint(ui, at),
        }
    }
}

/// To the right, this many times its size.
fn arrow(ui: &mut Painter, at: Vec2, times: f32) {
    let mut rect = |x: f32, y: f32, wide: f32, high: f32| {
        ui.rect(at.x + x * times, at.y + y * times, wide * times, high * times, WHITE);
    };
    rect(4.0, 3.0, 10.0, 1.0);
    for i in 1..4 {
        let i = i as f32;
        rect(13.0 - i, 3.0 - i, 1.0, 2.0 * i + 1.0);
    }
}
