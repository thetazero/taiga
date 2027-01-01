//! Where animals, players, sleds and boats can be hit, for whoever wants to see that.

use crate::Sim;
pub use taiga_entities::Hitbox;

impl Sim {
    /// All that there are but the player's own, where they're drawn `t` (0 to 1) of the way from the last tick to this one.
    pub fn hitboxes(&self, t: f32) -> Vec<Hitbox> {
        let flying = self.animals.flocks.iter().flat_map(|flock| &flock.geese);
        let animals = self.entities.living().chain(flying).flat_map(|animal| {
            let moved = animal.drawn_at(t) - animal.pos;
            animal.bodies().map(move |body| Hitbox::of(body, moved))
        });
        let players = self.others().filter(|p| p.is_up).flat_map(|p| {
            let pos = p.body().pos;
            let moved = p.was_at().lerp(pos, t) - pos;
            p.bodies().map(|body| Hitbox::of(body, moved)).collect::<Vec<_>>()
        });
        let sleds = self.entities.sleds.iter().flat_map(|sled| {
            let (at, turn) = (sled.drawn(t).0, sled.turned(t));
            let boxes = sled.boxes([false; 2]).into_iter().flatten();
            boxes.map(move |(_, min, max)| Hitbox { at, turn, min, max })
        });
        let boats = self.entities.boats.iter().flat_map(|boat| {
            let (at, yaw) = boat.drawn(t);
            let turn = boat.turn(yaw);
            boat.boxes().into_iter().map(move |(_, min, max)| Hitbox { at, turn, min, max })
        });
        animals.chain(players).chain(sleds).chain(boats).collect()
    }
}
