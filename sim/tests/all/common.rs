use taiga_sim::Sim;

/// Fetch everything that lies around.
pub fn fetch(sim: &mut Sim) {
    for drop in std::mem::take(&mut sim.drops) {
        sim.inventory.add(drop.item, drop.batch.count);
    }
}
