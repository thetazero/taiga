//! What's to try out or measure in a world, without the game: `measure WHAT ...`. See `docs/timing.md`. It's all one program, as
//! each more would have the whole simulation linked into it whenever the tests are built.

mod floods;
mod heat;
mod houses;
mod known;
mod land;
mod ticks;
mod trial;
mod walkers;

fn main() -> Result<(), String> {
    match std::env::args().nth(1).as_deref() {
        Some("floods") => floods::main(),
        Some("heat") => heat::main()?,
        Some("houses") => houses::main(),
        Some("known") => known::main(),
        Some("land") => land::main(),
        Some("ticks") => ticks::main()?,
        Some("trial") => trial::main()?,
        Some("walkers") => walkers::main(),
        _ => return Err("measure floods, heat, houses, known, land, ticks or walkers".into()),
    }
    Ok(())
}

/// What comes after that.
fn args() -> impl Iterator<Item = String> {
    std::env::args().skip(2)
}
