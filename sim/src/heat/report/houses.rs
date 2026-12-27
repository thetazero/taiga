//! Houses that players build, to see that they're as warm as they look.

use super::{Block, IVec3, Site, flat};
use std::fmt::Write;

/// How long the fire burns, in seconds.
const BURNS: u32 = 1200;
/// How high rooms are, in blocks.
const HIGH: i32 = 3;

/// A floor plan. `#` is a wall and `W` one with a window, `D` a shut door and `O` an open one, `G` a doorway without one, `F` a
/// fire with a hole in the roof over it, and `.` other air under a roof. `1` is where it's looked at how warm it is, and `2` too.
struct House {
    name: &'static str,
    plan: &'static [&'static str],
    wall: Block,
    roof: Block,
    /// Whether there's a little roof on a post over the hole, against snow.
    is_capped: bool,
    is_dug: bool,
}

const fn house(name: &'static str, plan: &'static [&'static str]) -> House {
    House { name, plan, wall: Block::Planks, roof: Block::Planks, is_capped: false, is_dug: false }
}

const CABIN: &[&str] = &["#######", "#F....#", "#..1..#", "#.....#", "###D###"];
const OPEN: &[&str] = &["#######", "#F....#", "#..1..#", "#.....#", "###O###"];

const HOUSES: &[House] = &[
    house("cabin", CABIN),
    house("cabin without a fire", &["#######", "#.....#", "#..1..#", "#.....#", "###D###"]),
    House { wall: Block::SpruceLog, ..house("cabin of logs", CABIN) },
    House { roof: Block::Thatch, ..house("cabin with a thatched roof", CABIN) },
    House { is_capped: true, ..house("cabin with a little roof over the chimney", CABIN) },
    house("cabin with 4 windows", &["##W#W##", "#F....#", "W..1..W", "#.....#", "###D###"]),
    house("cabin, open door", OPEN),
    house("cabin, open double doors", &["#######", "#F....#", "#..1..#", "#.....#", "##OO###"]),
    house(
        "cabin with a porch, shut door",
        &["#######", "#F....#", "#..1..#", "#.....#", "###D###", ".......", "......."],
    ),
    house(
        "cabin with a porch, open door",
        &["#######", "#F....#", "#..1..#", "#.....#", "###O###", ".......", "......."],
    ),
    house("airlock, both shut", &["#######", "#F....#", "#..1..#", "#.....#", "###D###", "  #2#  ", "  #D#  "]),
    house("airlock, inner open", &["#######", "#F....#", "#..1..#", "#.....#", "###O###", "  #2#  ", "  #D#  "]),
    house("airlock, outer open", &["#######", "#F....#", "#..1..#", "#.....#", "###D###", "  #2#  ", "  #O#  "]),
    house("airlock, both open", &["#######", "#F....#", "#..1..#", "#.....#", "###O###", "  #2#  ", "  #O#  "]),
    house("two rooms, shut door", &["###########", "#F...#....#", "#..1.D..2.#", "#....#....#", "###D#######"]),
    house("two rooms, open door", &["###########", "#F...#....#", "#..1.O..2.#", "#....#....#", "###D#######"]),
    house("two rooms, no door", &["###########", "#F...#....#", "#..1.G..2.#", "#....#....#", "###D#######"]),
    house(
        "small fire room by a porch, all shut",
        &["..##########", "..#F.#.....#", "..D1.D..2..#", "..#..#.....#", "..##########"],
    ),
    house(
        "small fire room by a porch, open to it",
        &["..##########", "..#F.#.....#", "..O1.D..2..#", "..#..#.....#", "..##########"],
    ),
    house(
        "small fire room by a porch, open to the house",
        &["..##########", "..#F.#.....#", "..D1.O..2..#", "..#..#.....#", "..##########"],
    ),
    house("three sides", &["#######", "#F....#", "#..1..#", "#.....#"]),
    House { is_dug: true, ..house("burrow", &["#####", "#F1.#", "#...#", "##D##"]) },
    House { is_dug: true, ..house("burrow, open", &["#####", "#F1.#", "#...#", "##O##"]) },
];

impl House {
    /// How warm it gets at `1` and `2`, or none where there's no room.
    fn warmth(&self, burns: u32) -> Vec<Option<f32>> {
        let (mut world, ground) = flat();
        let first = ground - IVec3::new(self.plan[0].len() as i32 / 2, 0, self.plan.len() as i32 / 2);
        let (mut built, mut fires, mut looked) = (Vec::new(), Vec::new(), Vec::new());
        let mut set = |p: IVec3, block: Block| {
            world.set(p, block);
            built.push(p);
        };
        let (wall, roof) = if self.is_dug { (Block::Dirt, Block::Dirt) } else { (self.wall, self.roof) };
        for (z, row) in (0..).zip(self.plan) {
            for (x, c) in (0..).zip(row.chars()).filter(|&(_, c)| c != ' ') {
                let bottom = first + IVec3::new(x, 0, z);
                set(bottom - IVec3::Y, Block::Dirt);
                for y in 0..HIGH {
                    let block = match (c, y) {
                        ('#', _) | ('W' | 'D' | 'O' | 'G', 2) | ('W', 0) => wall,
                        ('W', _) => Block::Glass,
                        ('D', 0) => Block::Door,
                        ('D', _) => Block::DoorTop,
                        ('O', 0) => Block::OpenDoor,
                        ('O', _) => Block::OpenDoorTop,
                        ('F', 0) => Block::LitCampfire,
                        _ => Block::Air,
                    };
                    set(bottom + IVec3::Y * y, block);
                }
                let top = bottom + IVec3::Y * HIGH;
                set(top, if c == 'F' { Block::Air } else { roof });
                match c {
                    'F' => fires.push(bottom),
                    '1' | '2' => looked.push((c, bottom + IVec3::Y)),
                    _ => {}
                }
                if c == 'F' && self.is_capped {
                    for x in -1..2 {
                        (-1..2).for_each(|z| set(top + IVec3::new(x, 2, z), roof));
                    }
                    set(top + IVec3::new(1, 1, 0), Block::Fence);
                }
            }
        }
        looked.sort_by_key(|&(c, _)| c);
        let mut site = Site::built(world, looked[0].1, IVec3::ONE, built);
        site.fires = fires;
        site.pass(burns, 0.0);
        looked.iter().map(|&(_, p)| site.heat.room_temperature(p)).collect()
    }
}

pub(super) fn report(out: &mut String) {
    *out += &format!(
        "\n## Houses, after {} min of fire\n\n| House | By the fire | Next room |\n|---|---|---|\n",
        BURNS / 60
    );
    let all = std::thread::scope(|s| {
        let all: Vec<_> = HOUSES.iter().map(|house| s.spawn(|| house.warmth(BURNS))).collect();
        all.into_iter().map(|one| one.join().expect("it's built")).collect::<Vec<_>>()
    });
    for (house, warmth) in HOUSES.iter().zip(all) {
        let _ = write!(out, "| {} |", house.name);
        for i in 0..2 {
            let _ = match warmth.get(i) {
                Some(Some(t)) => write!(out, " {t:.0}°C |"),
                Some(None) => write!(out, " not a room |"),
                None => write!(out, " |"),
            };
        }
        *out += "\n";
    }
}

#[cfg(test)]
mod tests {
    use super::super::OUTDOORS;
    use super::*;

    /// How warm it is by the fire in one of them, after a while.
    fn warmth(name: &str) -> f32 {
        let house = HOUSES.iter().find(|house| house.name == name).expect("it's one of them");
        house.warmth(300)[0].expect("it's a room")
    }

    #[test]
    fn open_doors_make_houses_colder_but_not_as_cold_as_outdoors() {
        let names = ["cabin", "cabin, open door", "cabin, open double doors", "cabin with a porch, open door"];
        let [shut, open, double, porch] = std::thread::scope(|s| {
            names.map(|name| s.spawn(move || warmth(name))).map(|one| one.join().expect("it's built"))
        });
        assert!(
            shut > 10.0 && open < shut - 5.0 && double < open - 2.0 && double > OUTDOORS + 5.0,
            "{shut} {open} {double}"
        );
        assert!((porch - open).abs() < 1.0, "{porch} {open}");
    }

    #[test]
    #[ignore = "it's to look at"]
    fn report_houses() {
        let mut out = String::new();
        report(&mut out);
        println!("{out}");
    }
}
