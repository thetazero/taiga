//! Houses that players build, to see that they're as warm as they look.

use super::{Block, IVec3, Site, flat};
use crate::heat::truth::Truth;
use std::fmt::Write;

/// How long the fire burns, in seconds.
const BURNS: u32 = 1200;
/// How high rooms are, in blocks.
const HIGH: i32 = 3;
/// How much around it is simulated in `truth`, in blocks, and how much of the ground.
const AROUND: i32 = 6;
const BELOW: i32 = 3;
/// How many houses are simulated at once.
const THREADS: usize = 5;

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
        let Built { mut site, looked, .. } = self.build();
        site.pass(burns, 0.0);
        looked.iter().map(|&p| site.world.room_temperature(p)).collect()
    }

    /// How warm it gets there with all air simulated: on average in each room, over the last minute.
    fn truth(&self) -> Vec<f32> {
        let Built { site, looked, ends: [lowest, highest] } = self.build();
        let outdoors = |p| site.weather.outdoors(p);
        let warmth = |p: IVec3| site.world.chunks.heated.blocks.at(p).unwrap_or_else(|| outdoors(p.as_vec3()));
        let ends = [lowest - IVec3::new(AROUND, BELOW, AROUND), highest + AROUND];
        let mut truth = Truth::new(&site.world, &site.weather, ends, warmth, &site.fires);
        truth.pass((BURNS - 60) as f32);
        let spots: Vec<_> = looked.iter().map(|&p| self.room_at(p, looked[0])).collect();
        truth.average(60, &spots)
    }

    /// All air around there up to the walls and doors, from the floor to the roof. `first` is where `1` is.
    fn room_at(&self, p: IVec3, first: IVec3) -> Vec<IVec3> {
        let at = |c: char| (0..).zip(self.plan).find_map(|(z, row)| row.find(c).map(|x| IVec3::new(x as i32, 0, z)));
        let corner = first - at('1').expect("each plan has one");
        let is_inside = |c: IVec3| {
            let row = usize::try_from(c.z).ok().and_then(|z| self.plan.get(z));
            let block = row.and_then(|row| usize::try_from(c.x).ok().and_then(|x| row.as_bytes().get(x)));
            block.is_some_and(|b| b".12F".contains(b))
        };
        let mut found = vec![p - corner];
        let mut next = 0;
        while let Some(&c) = found.get(next) {
            next += 1;
            for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
                if is_inside(c + side) && !found.contains(&(c + side)) {
                    found.push(c + side);
                }
            }
        }
        found.into_iter().flat_map(|c| (-1..HIGH - 1).map(move |y| corner + c + IVec3::Y * y)).collect()
    }

    fn build(&self) -> Built {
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
        let end = |of: fn(IVec3, IVec3) -> IVec3| built.iter().copied().reduce(of).expect("it's built");
        let ends = [end(IVec3::min), end(IVec3::max)];
        let mut site = Site::built(world, looked[0].1, IVec3::ONE, built);
        site.fires = fires;
        Built { site, looked: looked.into_iter().map(|(_, p)| p).collect(), ends }
    }
}

struct Built {
    site: Site,
    /// `1` and `2`.
    looked: Vec<IVec3>,
    /// The lowest and the highest that anything was built.
    ends: [IVec3; 2],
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

/// How warm houses get, next to how warm they'd be if air were simulated too. That takes minutes.
pub fn compare() -> String {
    let mut out = String::from(
        "| House | Game | All air simulated | Next room, game | All air simulated |\n|---|---|---|---|---|\n",
    );
    let next = std::sync::atomic::AtomicUsize::new(0);
    let rows = std::sync::Mutex::new(vec![String::new(); HOUSES.len()]);
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(house) = HOUSES.get(i) else { break };
                    let mut row = format!("| {} |", house.name);
                    for (game, truth) in house.warmth(BURNS).into_iter().zip(house.truth()) {
                        let game = game.map_or("no room".to_string(), |t| format!("{t:.0}°C"));
                        let _ = write!(row, " {game} | {truth:.0}°C |");
                    }
                    if !house.plan.concat().contains('2') {
                        row += " | |";
                    }
                    rows.lock().expect("nothing panics")[i] = row + "\n";
                }
            });
        }
    });
    out += &rows.into_inner().expect("nothing panics").concat();
    out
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
            shut > 5.0 && open < shut - 5.0 && double < open - 2.0 && double > OUTDOORS + 5.0,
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
