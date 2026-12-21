use taiga_sim::generate::{boulder_at, ground, is_wet, level};
fn main() {
    let a: Vec<i32> = std::env::args().skip(1).map(|a| a.parse().unwrap()).collect();
    let (seed, x, z, far) = (a[0] as u32, a[1], a[2], a[3]);
    for dz in -far..=far {
        let row: String = (-far..=far)
            .map(|dx| {
                let (x, z) = (x + dx, z + dz);
                let l = level(seed, x, z);
                let b = if boulder_at(seed, x, z).is_some() { "#" } else { " " };
                if is_wet(seed, x, z) { format!("{b}{}", l - ground(seed, x, z)) } else { format!("{b}.") }
            })
            .collect();
        println!("{:5}{row}", z + dz);
    }
}
