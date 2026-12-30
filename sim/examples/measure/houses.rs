//! How warm houses that players build get, next to how warm they'd be if air were simulated too. That's `heat/truth.rs`.

pub fn main() {
    print!("{}", taiga_sim::heat::report::houses::compare());
}
