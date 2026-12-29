#[cfg(test)]
mod tests {
    use crate::*;
    use glam::{IVec3, Vec3};
    use crate::body::cells_between;

    #[test]
    fn measure() {
        for air in [-30.0f32] {
        for (name, fires) in [("none", vec![]), ("one", vec![IVec3::X]), ("one 2 off", vec![IVec3::X*2]), ("two", vec![IVec3::X, IVec3::Z]), ("four", vec![IVec3::X, IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z])] {
            let mut sim = made::sim(1, 3);
            sim.animals.spawning = false;
            (sim.collapses, sim.flows) = (false, false);
            made::settle(&mut sim);
            let middle = sim.player.pos.floor().as_ivec3().with_y(40);
            for p in cells_between(middle - 8, middle + 8) {
                let off = p - middle;
                let is_open = off.x.abs() <= 4 && off.z.abs() <= 4 && (0..4).contains(&off.y) || off.z == 0 && (0..3).contains(&off.y) && off.x > 0;
                sim.world.set(p, if is_open { Block::Air } else { Block::Stone });
            }
            sim.world.set(middle, Block::PaleHeart);
            for f in &fires { sim.world.set(middle + *f, Block::LitCampfire); sim.fires.insert(middle + *f, 3000.0); }
            sim.player.pos = Point::from(middle.as_vec3() + Vec3::new(3.5, 0.0, 3.5));
            let mut out = vec![];
            for i in 0..(400.0 / TICK) as u32 {
                (sim.vitals.food, sim.vitals.warmth, sim.vitals.health) = (100.0, 100.0, 100.0);
                sim.tick(&Input::default());
                if i % (50.0 / TICK) as u32 == 0 { out.push(format!("{:.0}/{:.0}", sim.temperature(middle), sim.temperature(middle + IVec3::Y))); }
            }
            println!("{air} {name}: {out:?}");
        }}
    }
}
