//! What's in a save, as it's written. See the top of `save` before changing anything here.

use super::Save;
use crate::dark::Hole;
use crate::death::Death;
use glam::{DVec2, DVec3, IVec2, IVec3, Vec3};
use serde::{Deserialize, Serialize};

pub use taiga_chunks::saved::*;

taiga_chunks::saved! {
    /// What's shown of a world before it's loaded.
    Summary {
        day: u32,
        /// When it was saved, in seconds since 1970.
        saved_at: u64,
        /// What it was saved by, as `worlds::RELEASE`. Empty if that was before this was saved.
        release: String,
    }

    /// The air at the start of a step, as `air::Frame` packs it.
    SavedAir { step: i64, packed: Vec<u8>, }

    /// What goes on in the weather. There's none if the world never ran since that's saved.
    SavedWeather {
        /// What the last two steps carry along, as `air::State` packs it.
        states: Vec<Vec<u8>>,
        conjured: Vec<Conjured>,
    }
    Conjured { name: Name, at: Vec3, since: f64, eased: u32, }

    /// The snow and ice all over the world, as `cover` has it.
    SavedCover { until: Vec<i64>, numbers: Vec<f32>, }

    /// All but the chunks.
    State {
        version: u32,
        seed: u32,
        hardcore: bool,
        cheats: bool,
        /// Older saves don't say, and have none.
        advancements: bool,
        time: f64,
        pos: DVec3,
        yaw: f32,
        pitch: f32,
        falling: f32,
        health: f32,
        warmth: f32,
        food: f32,
        /// If they're dead.
        died_of: Option<Death>,
        /// What the player who killed them is called. Older saves don't say.
        killer: Option<String>,
        /// When that was, in real seconds since 1970.
        died_at: Option<f64>,
        winters: u32,
        won: bool,
        bed: Option<IVec3>,
        /// The one they sit in.
        chair: Option<IVec3>,
        /// The `Life::id` of the animal that they ride.
        rides: Option<u32>,
        inventory: Slots,
        selected: u32,
        /// Where new players start.
        start: Option<IVec2>,
        ecology_time: Option<f64>,
        /// What they're called, for others who see what they marked. Older saves don't say.
        called: String,
        waypoints: Vec<Waypoint>,
        deaths: Vec<IVec2>,
        /// Older saves don't say.
        times_died: Option<u32>,
        stats: Vec<Counted>,
        treks: Vec<DVec3>,
        earned: Vec<String>,
        fires: Vec<Fire>,
        engines: Vec<Engine>,
        torches: Vec<Torch>,
        rarog_eggs: Vec<RarogEgg>,
        crops: Vec<Crop>,
        crates: Vec<Crate>,
        chests: Vec<Chest>,
        tables: Vec<Laid>,
        signs: Vec<Written>,
        sleds: Vec<Sled>,
        boats: Vec<Boat>,
        drops: Vec<Dropped>,
        heat: Vec<Heat>,
        smoke: Vec<Smoke>,
        animals: Vec<SavedAnimal>,
        roamers: Vec<SavedRoamer>,
        /// Whether ice dragons were put into the world.
        all_dragons: bool,
        /// Where they can nest, whether or not one does now. Older saves don't say, so those are picked then.
        lairs: Option<Vec<SavedLair>>,
        burrows: Vec<Burrow>,
        lodges: Vec<Lodge>,
        nests: Vec<Nest>,
        hives: Vec<Hive>,
        /// Animals on land that isn't loaded. There are none until they're set up.
        numbers: Option<SavedNumbers>,
        melting: Vec<Ice>,
        /// The chunks that have the snow they should, and as of when.
        caught_up: Vec<(i32, i32)>,
        caught_up_at: f64,
        /// Who's right here: one of those who were there when it was saved, or who left last.
        player: u128,
        /// Everyone else who has played here.
        guests: Vec<Guest>,
    }

    /// Part of a world, by itself: see `schematic`.
    Schematic {
        size: IVec3,
        names: Vec<Name>,
        /// All of its blocks, by their number in `names`: that, and how many in a row, along x, then z, then up.
        runs: Vec<(u16, u32)>,
        /// Where there's water around a block, and how many sixteenths of the cell it fills.
        soaked: Vec<(IVec3, u8)>,
        /// Only what's there. It's all from the lowest corner.
        things: State,
    }

    /// Another player.
    Guest {
        id: u128,
        pos: DVec3,
        yaw: f32,
        pitch: f32,
        falling: f32,
        health: f32,
        warmth: f32,
        food: f32,
        /// If they're dead.
        died_of: Option<Death>,
        /// What the player who killed them is called. Older saves don't say.
        killer: Option<String>,
        /// When that was, in real seconds since 1970.
        died_at: Option<f64>,
        winters: u32,
        won: bool,
        bed: Option<IVec3>,
        inventory: Slots,
        selected: u32,
        /// What they're called, for others who see what they marked. Older saves don't say.
        called: String,
        waypoints: Vec<Waypoint>,
        deaths: Vec<IVec2>,
        /// Older saves don't say.
        times_died: Option<u32>,
        stats: Vec<Counted>,
        treks: Vec<DVec3>,
        earned: Vec<String>,
    }

    /// How much there is of a stat. `of` is empty if it isn't counted by anything.
    Counted { stat: Name, of: Name, count: f64, }

    /// In older saves, the food that isn't fresh is in `old`, for all slots together.
    Slots { slots: Vec<Slot>, old: Vec<OldFood>, }
    /// In older saves, one of several torches can be `worn`. `old` is what of its food isn't fresh.
    Slot { slot: u32, item: Name, count: u32, worn: u32, bait: Option<OldFood>, old: Vec<Batch>, }
    /// Or bait on a fishing rod, which may be fresh.
    OldFood { item: Name, rot: f32, count: u32, }
    Waypoint { at: IVec2, sign: Name, name: String, public: bool, }
    Fire { at: IVec3, fuel: f32, }
    Engine { at: IVec3, way: IVec3, fuel: f32, }
    Torch { at: IVec3, kind: Name, left: f32, lit: bool, }
    /// `grown` is from 0 to 1. Older saves don't say what `ground` it's on.
    Crop {
        at: IVec3,
        sown: Name,
        chill: f32,
        indoors: bool,
        dark: bool,
        shade: f32,
        grown: f32,
        ground: Option<Name>,
    }
    Crate { at: IVec3, stored: Stored, }
    Stored {
        item: Name,
        batches: Vec<Batch>,
        room: Option<f32>,
        /// Only of older saves: how often those that had been used were.
        worn: Vec<u32>,
        smoked: f32,
        dried: f32,
        ground: f32,
        hung_under_roof: Option<bool>,
        /// What's in a cast with it.
        charcoal: u32,
        /// Of itself, in a cast or a pot.
        temperature: f32,
        /// Whether it hasn't cooled since it was.
        from_ore: bool,
        smelted: u32,
    }
    /// `worn` and `bait` are of each.
    Batch { rot: f32, count: u32, worn: u32, bait: Option<OldFood>, }
    Chest { at: IVec3, items: Slots, room: Option<f32>, }
    /// On which table, and in which slot. If it's a candle, `left` is how long it can still burn, in seconds.
    Laid { at: IVec3, slot: u32, stored: Stored, left: Option<f32>, lit: bool, }
    /// What's on a sign.
    Written { at: IVec3, text: String, }
    /// A crate that's on something, or a chest, and the planks it's made of, unless that's spruce.
    Loaded { stored: Option<Stored>, chest: Option<Slots>, room: Option<f32>, planks: Option<Name>, }
    /// `kind` is what it's carried as. `coupled` is whether
    /// its front and its back are, and `fuel` what's in its engine, if it has one. `pulled` is by who's in
    /// `State::player`, and `team` the `id`s of the animals that do. Older saves have one of those at most, in `puller`, if
    /// it isn't 0. `ridden` is by that player too. `seat` is whether there's one on it.
    Sled {
        pos: DVec3,
        yaw: f32,
        kind: Option<Name>,
        coupled: (bool, bool),
        fuel: Option<f32>,
        rolling: Vec3,
        pulled: bool,
        puller: u32,
        team: Vec<u32>,
        ridden: bool,
        seat: bool,
        crates: Vec<Option<Loaded>>,
    }
    Boat {
        pos: DVec3,
        yaw: f32,
        dragged_by_bow: Option<bool>,
        water: f32,
        sections: Vec<Section>,
        rower: Option<(u32, u32)>,
    }
    Section { width: u32, hull: Option<Name>, room: Vec<Option<Fitting>>, }
    /// A seat or a crate.
    Fitting { seat: bool, loaded: Option<Loaded>, }
    Dropped { item: Name, rot: f32, count: u32, pos: DVec3, age: f32, worn: u32, points: Option<Vec3>,
        bait: Option<OldFood>, }
    Heat {
        section: IVec3,
        temperatures: Vec<u32>,
        /// How much of those is because of rooms and fires. Empty in older saves.
        extra: Vec<i32>,
    }

    /// In a room, with the cells of that, those where the smoke is, and how many blocks of air of it there are.
    Smoke { room: Vec<IVec3>, smoky: Vec<IVec3>, amount: f32, }
    SavedAnimal {
        kind: Name,
        pos: DVec3,
        yaw: f32,
        health: f32,
        food: f32,
        hibernating: bool,
        asleep: bool,
        bed: Option<IVec3>,
        life: Life,
        /// What players call it. Empty if they don't call it anything.
        name: String,
        carries: Option<Name>,
        /// If it's a carcass.
        dead_for: f32,
        cut: f32,
        kill: Option<SavedKill>,
        /// Where a dragon lives.
        lair: Option<DVec3>,
        herd: Option<u32>,
    }
    /// `Regions`, and when they last changed. `foods` and `kinds` are what's counted, in the order that it is in regions.
    SavedNumbers {
        foods: Vec<Name>,
        kinds: Vec<Name>,
        regions: Vec<SavedRegion>,
        herds: Vec<SavedHerd>,
        /// The chunks whose animals are among `State::animals`, instead.
        real: Vec<u32>,
        /// Those that were neither.
        heads: Vec<SavedHead>,
        next_tag: u32,
        steps: u32,
        time: Option<f64>,
        /// Whether these are the regions that are in `Save::squares`. An older version of the game leaves those as they are.
        mapped: bool,
        /// What `Fits::rules` was then: if it's another now, how much there can be is worked out again.
        rules: u64,
        /// The chunks that were yet to be looked at for where animals can go, by `regions::index`.
        looks: Vec<u32>,
        /// Whether the land only feeds half as many as it did in older versions of the game: see `Sim::halve_animals`.
        halved: bool,
        /// The same of the kinds in `populations::NOW_HALF`, which it feeds half as many of again.
        halved_small: bool,
    }
    /// The regions in one of the squares that the world is split into, and where animals can go there. Chunks are by their
    /// place in it: in rows from the north.
    SavedSquare {
        /// For each of them, `Ways::bits`.
        ways: Vec<u8>,
        waters: Vec<SavedWaters>,
        /// Which of `regions` each is part of, counted from 1, for those that walk and those that swim. 0 is none.
        land: Vec<u16>,
        water: Vec<u16>,
        /// The same for the other waters of a chunk: its place, which one that is, and the region.
        more_waters: Vec<(u16, u8, u16)>,
        regions: Vec<SavedPiece>,
        fits: Vec<SavedFits>,
        /// The dark holes in each chunk that has some.
        holes: Vec<(u16, Vec<Hole>)>,
    }
    /// The waters in a chunk. `columns` is which one is in each, or 255 where there's none.
    SavedWaters { place: u16, count: u8, edges: Vec<SavedEdge>, columns: Vec<u8>, }
    /// Which water is in a column at a side of a chunk, and from where to where that is.
    SavedEdge { side: u8, along: u8, water: u8, bottom: u16, top: u16, open: bool, }
    /// A region. `id` is where it is in `SavedNumbers::regions`. `beside` is those beside it, and how long the border is, and
    /// `waters` those that touch it. `room` is by `SavedNumbers::kinds`, as if none of it were loaded.
    SavedPiece {
        id: u32,
        swims: bool,
        size: u32,
        beside: Vec<(u32, u32)>,
        waters: Vec<u32>,
        room: Vec<f32>,
    }
    /// How much of some of `SavedNumbers::foods` there can be in a chunk that was looked at, of the most.
    SavedFits { place: u16, foods: Vec<(u8, f32)>, }
    /// How much there is of each food, of all that there can be, and how many animals, in the region with this chunk. `loaded`
    /// is how much food there is on the loaded part of it, if there's one, and the others are what the rest has. `full` and
    /// `loaded_full` are how much of each there can be in those two, in kcal.
    SavedRegion {
        chunk: u32,
        swims: bool,
        cave: bool,
        food: Vec<f32>,
        animals: Vec<f32>,
        loaded: Vec<f32>,
        full: Vec<f32>,
        loaded_full: Vec<f32>,
        /// How many blocks of branches beavers banked there, also on the piles that were loaded. Older saves don't say.
        bank: Option<f32>,
    }
    /// It goes through the regions with these chunks, and is around `spot`.
    SavedHerd { kind: Name, tag: u32, size: f32, route: Vec<u32>, along: u32, spot: Option<u32>, }
    SavedHead { kind: Name, pos: DVec2, herd: Option<u32>, grown: f32, }
    /// What a dragon killed and hasn't eaten yet: which of `State::animals` that is, and how it has it.
    SavedKill { animal: u32, grip: Name, }
    SavedLair { at: IVec3, age: f32, }
    SavedRoamer { kind: Name, pos: DVec2, food: f32, health: f32, life: Life,
        /// Where a dragon lives, and the kind of animal that it has in its claws.
        lair: Option<DVec3>, prey: Option<Name>, }
    Life { age: f32, id: u32, mother: u32, tame: bool, milk: f32, shorn: f32, saddled: bool, stays: bool, hearts: f32,
        /// The player who owns it. Older saves don't say.
        owner: Option<u128>,
        /// Saves from before animals had to wait until they have young again don't have it.
        rested: Option<f32>, stunted: f32, }
    Burrow { kind: Name, way: Vec<IVec3>,
        /// Older saves don't say. A cave must not cave in, so any den of a bear is taken for one then.
        cave: Option<bool>, tunnel: bool, }
    /// For how many seconds it's been hot.
    RarogEgg { at: IVec3, heated: f32, }
    Lodge { middle: IVec3, out: IVec3,
        /// Only of older saves: how many blocks of its pile were in the world, if it was there at all, and whether it was yet to
        /// be put there.
        shown: Option<(u32, u32)>, outdated: bool,
        /// Whether they're still building it.
        unfinished: bool,
        /// When its land was last loaded, unless it was as this was saved.
        left: Option<f64>, }
    Nest {
        kind: Name,
        mother: u32,
        pos: DVec2,
        y: Option<i32>,
        built: bool,
        clutch: Vec<Egg>,
    }
    Egg { warmed: f64, cold: f64, tame: bool,
        /// Like `Life::owner`.
        owner: Option<u128>, }
    Hive { place: IVec3, side: IVec3, honey: f32, bees: bool, gone: bool, flowers: f32, }
    /// That isn't on water.
    Ice { at: IVec3, heat: f32, until: f64, }
}

impl Save {
    /// As it'd be after writing and reading it.
    pub fn reread(&self) -> Result<Self, String> {
        let chunks = self.chunks.iter().map(|(pos, chunk)| Ok((*pos, from_bytes(&to_bytes(chunk)?)?)));
        Ok(Self {
            state: from_bytes(&to_bytes(&self.state)?)?,
            chunks: chunks.collect::<Result<_, String>>()?,
            air: self.air.iter().map(|air| from_bytes(&to_bytes(air)?)).collect::<Result<_, String>>()?,
            weather: from_bytes(&to_bytes(&self.weather)?)?,
            cover: from_bytes(&to_bytes(&self.cover)?)?,
            squares: self.squares.clone(),
        })
    }

    /// All of it as text, in no order, to compare it.
    pub fn lines(&self) -> Vec<String> {
        let mut rest = self.state.clone();
        (rest.caught_up, rest.caught_up_at) = Default::default();
        let mut lines = Vec::new();
        macro_rules! list {
            ($($field:ident)*) => {$(
                lines.extend(rest.$field.drain(..).map(|x| format!("{} {x:?}", stringify!($field))));
            )*};
        }
        list! {
            waypoints deaths fires engines torches rarog_eggs crops crates chests tables signs sleds boats drops heat animals roamers burrows
            lodges nests hives melting
        }
        lines.push(format!("state {rest:?}"));
        for (pos, chunk) in &self.chunks {
            // Either way, it's the same when it's loaded.
            let caught_up = self.state.caught_up.contains(pos).then_some(self.state.caught_up_at);
            let chunk = Chunk { snowed: caught_up.or(chunk.snowed), ..chunk.clone() };
            // Grass grows as it's loaded.
            let mut blocks: Vec<(&str, usize)> = Vec::new();
            for (block, count) in chunk.unpacked().iter().flat_map(|c| c.runs()) {
                let name = if block.is_tall_grass() || block.is_grass_top() { "air" } else { block.name() };
                match blocks.last_mut().filter(|last| last.0 == name) {
                    Some(last) => last.1 += count,
                    None => blocks.push((name, count)),
                }
            }
            let rest = Chunk { blocks: Vec::new(), ..chunk.clone() };
            lines.push(format!("chunk {pos:?} {rest:?} {blocks:?}"));
        }
        lines.sort();
        lines
    }
}
