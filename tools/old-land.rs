//! Writes the land around everything that was changed in a save, for `Land::parse`. `old-land.sh` builds this
//! against an older version of the game, so it may only use what all of them have.

use std::collections::BTreeSet;
use std::io::Write;
use taiga_sim::generate::generate;
use taiga_sim::{Block, ChunkPos};

/// How far around it, in chunks.
const MARGIN: i32 = 6;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let save = std::fs::read_to_string(&args[1]).expect("couldn't read the save");
    let seed = save.lines().find_map(|l| l.strip_prefix("seed ")).expect("the save has no seed");
    let mut chunks = BTreeSet::new();
    for line in save.lines().filter_map(|l| l.strip_prefix("block ")) {
        let mut parts = line.split(' ').map(|n| n.parse::<i32>());
        let mut number = || parts.next().expect("a block has a place").expect("that's numbers");
        let (x, _, z) = (number(), number(), number());
        chunks.insert((x.div_euclid(16), z.div_euclid(16)));
    }
    let around = |(x, z): &(i32, i32)| {
        let (x, z) = (*x, *z);
        (-MARGIN..=MARGIN).flat_map(move |dx| (-MARGIN..=MARGIN).map(move |dz| (x + dx, z + dz)))
    };
    let chunks: BTreeSet<_> = chunks.iter().flat_map(around).collect();
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[2]).expect("couldn't create the file"));
    writeln!(out, "land {seed}").unwrap();
    let seed = seed.parse().expect("a seed is a number");
    for (x, z) in chunks {
        let chunk = generate(seed, ChunkPos { x, z });
        writeln!(out, "chunk {x} {z}").unwrap();
        for i in 0..256 {
            let column: Vec<Block> = (0..256).map(|y| chunk.get(i / 16, y, i % 16)).collect();
            let runs = column.chunk_by(|a, b| a == b).map(|run| format!("{}*{}", run.len(), run[0].name()));
            writeln!(out, "{}", runs.collect::<Vec<_>>().join(",")).unwrap();
        }
    }
    out.flush().expect("couldn't write the file");
}
