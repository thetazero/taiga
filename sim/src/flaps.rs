//! Animal flaps: holes in a wall with strips of hide in them. They keep air, light and water out like a door does. Animals
//! that fit through get in and out by themselves, whoever they are: geese, but also what eats them. Nobody opens one.

use crate::{Animal, Block};

/// The widest and the highest that gets through, in blocks: a goose, and a wolf.
const FITS: (f32, f32) = (0.6, 0.9);

/// Whether what's this wide and high does.
fn fits((width, height): (f32, f32)) -> bool {
    width <= FITS.0 && height <= FITS.1
}

impl Block {
    pub fn is_flap(self) -> bool {
        self.in_spruce() == Block::Flap
    }
}

impl Animal {
    pub(crate) fn fits_flaps(&self) -> bool {
        fits(self.size())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::body::cells_between;
    use crate::made;
    use crate::paths::center;
    use crate::places::PlaceSet;
    use glam::{IVec3, Vec3};

    #[test]
    fn geese_and_wolves_fit_and_larger_ones_do_not() {
        for kind in [Kind::Goose, Kind::Wolf, Kind::Beaver, Kind::Hare, Kind::Rat] {
            assert!(fits(kind.size()), "{kind:?}");
        }
        for kind in
            [Kind::Deer, Kind::Sheep, Kind::Bear, Kind::IceDragon, Kind::CaveSpider, Kind::Beetle, Kind::FrostWalker]
        {
            assert!(!fits(kind.size()), "{kind:?}");
        }
    }

    /// Whether one in a closed room finds its way out to the other side of a wall, and gets there.
    fn gets_out(kind: Kind, way_out: Block) -> (bool, bool) {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let here = IVec3::new(5, made::GROUND + 20, 5);
        for p in cells_between(here - IVec3::new(2, 1, 2), here + IVec3::new(5, 3, 2)) {
            let d = p - here;
            let is_wall = d.y < 0 || (d.x <= 2 && (d.x.abs() == 2 || d.z.abs() == 2 || d.y == 3));
            world.set(p, if is_wall { Block::Planks } else { Block::Air });
        }
        world.set(here + IVec3::X * 2, way_out);
        let mut animal = Animal::at(kind, center(here));
        let finds = animal.could_reach(&world, &PlaceSet::from_iter([here + IVec3::X * 4]));
        for _ in 0..180 {
            animal.step(&world, Vec3::X * 2.0, false);
        }
        (finds, animal.pos.floor().x as i32 >= here.x + 3)
    }

    #[test]
    fn those_that_fit_find_the_way_to_whoever_stands_in_a_flap() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let here = IVec3::new(5, made::GROUND + 20, 5);
        for p in cells_between(here - IVec3::new(2, 1, 2), here + IVec3::new(5, 3, 2)) {
            world.set(p, if p.y < here.y { Block::Planks } else { Block::Air });
        }
        let flap = here + IVec3::X * 3;
        world.set(flap, Block::Flap);
        let finds = |kind| Animal::at(kind, center(here)).could_reach(&world, &PlaceSet::from_iter([flap]));
        assert_eq!([Kind::Hare, Kind::Deer].map(finds), [true, false]);
    }

    #[test]
    fn those_that_fit_get_out_through_a_flap_but_not_a_door() {
        for (kind, way_out, gets) in [
            (Kind::Goose, Block::Flap, true),
            (Kind::Wolf, Block::BirchFlap, true),
            (Kind::Deer, Block::Flap, false),
            (Kind::Goose, Block::Door, false),
        ] {
            assert_eq!(gets_out(kind, way_out), (gets, gets), "{kind:?} {way_out:?}");
        }
    }
}
