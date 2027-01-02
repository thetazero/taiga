//! What's typed after a slash to move, kill, kick or ban players, to make them ops, or to have an animal appear. Whoever has
//! cheats can move, kill and spawn, and only ops the rest. Ops and bans are in files: see `lists`.

use crate::animals::{Animal, Kind};
use crate::death::Hazard;
use crate::players::Person;
use crate::young::Life;
use crate::{Block, Entity, Player, PlayerId, Point, Sim, Whereabouts, heading, spiders};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// How long what's after a command can be, in bytes. Two IDs fit, and all that can be typed.
const LONGEST: usize = 200;
/// How many of those with the same name are told apart at once.
const MOST_ALIKE: usize = 4;
/// How far off an animal can be put, in blocks.
const SPAWNS: f32 = 64.0;
/// How far up it goes at most if it has no room right on the ground, as big ones on a slope, in blocks.
const LIFTS: i32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Order {
    Teleport,
    Kill,
    Spawn,
    Kick,
    Ban,
    Unban,
    Op,
    Deop,
}

impl Order {
    pub const ALL: [Self; 8] =
        [Self::Teleport, Self::Kill, Self::Spawn, Self::Kick, Self::Ban, Self::Unban, Self::Op, Self::Deop];

    /// What's typed for it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Teleport => "tp",
            Self::Kill => "kill",
            Self::Spawn => "spawn",
            Self::Kick => "kick",
            Self::Ban => "ban",
            Self::Unban => "unban",
            Self::Op => "op",
            Self::Deop => "deop",
        }
    }

    /// Whether cheats alone aren't enough for it.
    pub fn is_for_ops(self) -> bool {
        !matches!(self, Self::Teleport | Self::Kill | Self::Spawn)
    }
}

/// An order, and the names or IDs that came after it, or the kind of animal.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Command {
    pub order: Order,
    pub who: String,
}

/// The names that can come after commands, for whoever types one.
#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct Names {
    /// Of everyone who ever played here.
    pub known: Vec<String>,
    /// Of those who are here.
    pub here: Vec<String>,
    /// Only ops are told of these.
    pub ops: Vec<String>,
    pub banned: Vec<String>,
}

/// Someone whom a command may be about.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Known {
    pub id: PlayerId,
    pub name: String,
    pub is_here: bool,
    pub is_dead: bool,
}

impl Known {
    /// Someone of whom only that is known.
    pub fn listed(id: PlayerId, name: String) -> Self {
        Self { id, name, is_here: false, is_dead: false }
    }
}

impl From<Whereabouts> for Known {
    fn from(Whereabouts { id, name, is_here, is_dead, .. }: Whereabouts) -> Self {
        Self { id, name, is_here, is_dead }
    }
}

/// Names are the same however many spaces there are, and in small or big letters.
fn plain(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Whether someone is meant by this name or ID.
pub fn is_called(who: &str, id: PlayerId, name: &str) -> bool {
    who.trim().parse() == Ok(id) || plain(name) == plain(who)
}

/// Those with this name or ID, each once.
fn found<'a>(who: &str, all: &'a [Known]) -> Vec<&'a Known> {
    let mut found: Vec<&Known> = Vec::new();
    for known in all.iter().filter(|known| is_called(who, known.id, &known.name)) {
        if !found.iter().any(|other| other.id == known.id) {
            found.push(known);
        }
    }
    found
}

/// The one with this name or ID. `is_not` is what to say if there's none, after their name, like "isn't here".
pub(crate) fn one<'a>(who: &str, all: &'a [Known], is_not: &str) -> Result<&'a Known, String> {
    if who.len() > LONGEST {
        return Err("That's too long for a name.".into());
    }
    match found(who, all)[..] {
        [] if who.trim().is_empty() => Err("Who? Add their name.".into()),
        [] => Err(format!("{} {is_not}.", who.trim())),
        [known] => Ok(known),
        ref several => {
            let one = |known: &&Known| format!("{}{}", known.id, if known.is_here { " (online)" } else { "" });
            let ids: Vec<_> = several.iter().take(MOST_ALIKE).map(one).collect();
            Err(format!("Several are called {}. Use an ID: {}", who.trim(), ids.join(", ")))
        }
    }
}

/// The kind of animal with this name.
pub(crate) fn kind(name: &str) -> Result<Kind, String> {
    if name.len() > LONGEST {
        return Err("That's too long for a name.".into());
    }
    Kind::named(&plain(name)).ok_or_else(|| format!("There's no animal called {}.", name.trim()))
}

/// Whom to move, and to whom: both names, one after the other, or only the latter to move whoever says so. Names may have
/// spaces in them, so it's found out where the first one ends.
pub(crate) fn pair<'a>(who: &str, me: PlayerId, all: &'a [Known]) -> Result<(&'a Known, &'a Known), String> {
    let is_not = "hasn't played here";
    if who.len() > LONGEST {
        return one(who, all, is_not).map(|known| (known, known));
    }
    let who = who.trim();
    let gaps = who.char_indices().filter(|(_, c)| c.is_whitespace());
    let splits = gaps.map(|(at, _)| who.split_at(at)).filter(|(_, to)| !to.starts_with("  "));
    let splits: Vec<_> = splits.filter(|(who, to)| !found(who, all).is_empty() && !found(to, all).is_empty()).collect();
    let is_one = !found(who, all).is_empty();
    match splits[..] {
        [(who, to)] if !is_one => Ok((one(who, all, is_not)?, one(to, all, is_not)?)),
        [] => {
            let to = one(who, all, is_not)?;
            let me = all.iter().find(|known| known.id == me).ok_or("Only players can go there.")?;
            Ok((me, to))
        }
        _ => Err("That could be several players. Use their IDs.".into()),
    }
}

impl Sim {
    /// Whether the player can cheat: anyone can if the world allows it, and an op always can.
    pub fn has_cheats(&self) -> bool {
        self.rules.cheats || self.entities.me.is_op
    }

    /// The player is an op from now on, or no longer.
    pub(crate) fn set_op(&mut self, is_op: bool) {
        self.entities.me.is_op = is_op;
        // They couldn't go back to their body any more.
        if !self.has_cheats() && self.entities.me.player.is_spectating() {
            self.entities.me.player.spectate();
            let p = self.entities.me.player.pos.floor().as_ivec3();
            self.world.prepare(p.x, p.z);
        }
    }

    /// Everyone but those here, who are kept for when they come back.
    fn gone(&mut self, id: PlayerId) -> Option<&mut Person> {
        self.away.iter_mut().find(|p| p.id == id)
    }

    /// Where someone's body is, or was when they left.
    fn stands_at(&mut self, id: PlayerId) -> Option<Point> {
        let here = self.as_player(id, |sim| sim.entities.me.player.stands_at());
        here.or_else(|| Some(self.gone(id)?.player.stands_at()))
    }

    /// Put someone where someone else is or was. Nothing is loaded for that: whoever's here arrives there as if they had just
    /// joined, and others do so once they come back.
    pub(crate) fn teleport(&mut self, who: PlayerId, to: PlayerId) {
        let Some(to) = self.stands_at(to) else { return };
        let is_here = !self.is_empty;
        let put = self.as_player(who, |sim| {
            // Of someone who's gone, that's all done.
            if is_here {
                let limits = std::mem::take(&mut sim.entities.me.hands.limits);
                sim.finish_up();
                sim.entities.me.hands.limits = limits;
            }
            (sim.entities.me.player, sim.entities.me.treks) = (sim.entities.me.player.moved(to), Default::default());
            if is_here {
                sim.arrive();
                // Until they've been told of all that's around them.
                sim.entities.me.arriving = true;
            }
        });
        if put.is_none()
            && let Some(person) = self.gone(who)
        {
            (person.player, person.treks) = (person.player.moved(to), Default::default());
        }
    }

    /// Have a grown wild animal appear where the player looks, or say why not.
    pub(crate) fn spawn(&mut self, kind: Kind) -> Result<(), String> {
        let eye = self.entities.me.player.eye(1.0).floor().as_ivec3();
        // From under water, what's in it is looked at.
        let target = self.look(SPAWNS, !self.world.has_water(eye)).ok_or("Look at a place that's closer.")?;
        let cell = if kind.swims() && self.world.has_water(target.pos) { target.pos } else { target.front };
        let animal = self.animal_in(kind, cell)?;
        self.entities.animals.push(animal);
        Ok(())
    }

    /// A grown one in a cell, or a bit over it if there's only room there.
    fn animal_in(&mut self, kind: Kind, cell: IVec3) -> Result<Animal, String> {
        // Some never age.
        let ages = kind.species().lives.is_finite();
        let life = if ages { Life::grown(kind, &mut self.animals.random) } else { Life::default() };
        let is_solid = |p: IVec3| self.world.at(p).is_none_or(Block::is_solid);
        if kind.swims() && (!self.world.has_water(cell) || is_solid(cell)) {
            return Err(format!("There's no water for the {} there.", kind.name()));
        }
        let mut animal = if kind == Kind::CaveSpider {
            spiders::put_at(&self.world, cell, Vec3::Y, life)
        } else {
            Animal::at(kind, cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
        };
        (animal.life, animal.health) = (life, life.health(kind));
        // It looks at whoever had it appear.
        let yaw = heading::yaw(self.entities.me.player.pos - animal.pos);
        (animal.yaw, animal.heading) = (yaw, yaw);
        if kind == Kind::Bat {
            animal.hang_up(&self.world);
        }
        let up = if kind.swims() || kind == Kind::CaveSpider { 0 } else { LIFTS };
        for _ in (0..=up).take_while(|up| !is_solid(cell + IVec3::Y * *up)) {
            if animal.body().touched(&self.world.chunks).is_empty() {
                return Ok(animal);
            }
            animal.entity.pos += Vec3::Y;
            animal.hold_still();
        }
        Err(format!("There's no room for the {} there.", kind.name()))
    }

    /// The player dies, whatever they wear. Returns whether they did: not while what's around them isn't loaded, where they'd
    /// drop all that they have.
    pub fn strike_down(&mut self) -> bool {
        if self.entities.me.arriving {
            return false;
        }
        if self.entities.me.player.is_spectating() {
            self.entities.me.player.spectate();
        }
        // Nothing happens to whoever still looks at the end of the winter.
        self.carry_on();
        self.turn().hurt_me(Hazard::Command, f32::MAX);
        true
    }
}

impl Player {
    /// The same one, who stands still somewhere else.
    fn moved(&self, to: Point) -> Self {
        Self {
            entity: Entity { yaw: self.yaw, health: self.health, ..Entity::at(to) },
            pitch: self.pitch,
            ..Self::at(to)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, made};
    use glam::Vec3;

    const ME: PlayerId = PlayerId(1);
    const ZOE: PlayerId = PlayerId(2);
    const BO: PlayerId = PlayerId(3);
    const OTHER_BO: PlayerId = PlayerId(4);

    fn known(all: &[(PlayerId, &str)]) -> Vec<Known> {
        all.iter().map(|(id, name)| Known::listed(*id, (*name).into())).collect()
    }

    #[test]
    fn players_are_found_by_name_or_id() {
        let mut all = known(&[(ZOE, "Zoë"), (BO, "Bo"), (OTHER_BO, "bo")]);
        let one = |who: &str, all: &[Known]| one(who, all, "isn't here").map(|known| known.id);
        assert_eq!(one(" ZOË ", &all), Ok(ZOE));
        assert_eq!(one(&BO.to_string(), &all), Ok(BO));
        assert_eq!(one("Max", &all), Err("Max isn't here.".into()));
        all[1].is_here = true;
        assert_eq!(one("Bo", &all), Err(format!("Several are called Bo. Use an ID: {BO} (online), {OTHER_BO}")));
        // The same one twice isn't several.
        assert_eq!(one("Zoë", &known(&[(ZOE, "Zoë"), (ZOE, "zoë")])), Ok(ZOE));
        assert!(one("", &all).is_err() && one(&"a".repeat(1000), &all).is_err());
    }

    #[test]
    fn names_with_spaces_are_told_apart() {
        let all = known(&[(ME, "Me"), (ZOE, "Zoë K"), (BO, "Bo the 2nd")]);
        let pair = |who: &str, all: &[Known]| pair(who, ME, all).map(|(who, to)| (who.id, to.id));
        assert_eq!(pair("zoë k  bo the 2nd", &all), Ok((ZOE, BO)));
        assert_eq!(pair("Bo the 2nd Zoë K", &all), Ok((BO, ZOE)));
        assert_eq!(pair("Bo the 2nd", &all), Ok((ME, BO)));
        assert_eq!(pair(&format!("{ZOE} {BO}"), &all), Ok((ZOE, BO)));
        assert!(pair("Zoë K Max", &all).is_err() && pair("", &all).is_err());
        // Is that one, or two of them?
        assert!(pair("Zoë K", &known(&[(ME, "Zoë"), (ZOE, "Zoë K"), (BO, "K")])).is_err());
    }

    /// Two who are here, some way from each other.
    fn two() -> Sim {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        sim.entities.me.id = ME;
        sim.join(ZOE);
        sim.as_player(ZOE, |sim| {
            sim.entities.me.player = sim.entities.me.player.moved(sim.entities.me.player.pos + Vec3::X * 500.0)
        });
        sim
    }

    #[test]
    fn anyone_can_be_moved_to_anyone_also_if_they_left() {
        for (who_left, to_left) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut sim = two();
            let to = sim.stands_at(ZOE).unwrap();
            for (id, left) in [(ZOE, to_left), (ME, who_left)] {
                if left {
                    sim.part(id);
                }
            }
            let chunks = sim.world.chunks.count();
            sim.teleport(ME, ZOE);
            assert_eq!(sim.world.chunks.count(), chunks, "that would take too long");
            let far = sim.stands_at(ME).unwrap().distance(to);
            assert!(far < 0.1, "{far} away, who left: {who_left}, to left: {to_left}");
            assert!(who_left || !sim.as_player(ME, |sim| sim.is_up()).unwrap(), "it isn't loaded there yet");
        }
    }

    #[test]
    fn whoever_flies_around_is_where_their_body_is() {
        let mut sim = two();
        sim.set_op(true);
        let body = sim.entities.me.player.pos;
        sim.act(&Action::Spectate);
        sim.entities.me.player.pos += Vec3::Y * 90.0;
        sim.teleport(ZOE, ME);
        assert!(sim.stands_at(ZOE).unwrap().distance(body) < 0.1);
        // They fall back into it once they're no longer an op.
        sim.set_op(false);
        assert!(!sim.entities.me.player.is_spectating() && sim.entities.me.player.pos == body);
        sim.act(&Action::Spectate);
        assert!(!sim.entities.me.player.is_spectating());
    }

    #[test]
    fn whoever_is_struck_down_is_dead_at_once_but_not_before_they_arrived() {
        let mut sim = made::sim(1, 1);
        (sim.entities.me.won, sim.entities.me.arriving) = (true, true);
        assert!(!sim.strike_down() && sim.entities.me.death.is_none() && !sim.entities.me.player.is_dead());
        sim.entities.me.arriving = false;
        assert!(sim.strike_down());
        assert_eq!(sim.entities.me.death, Some(Hazard::Command.into()));
    }

    /// The player on a wide floor of stone, looking down at it, with a pool where they look if there's to be one. Returns
    /// the cell over what they look at.
    fn on_stone(pool: bool) -> (Sim, IVec3) {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        sim.entities.animals.clear();
        let feet = sim.entities.me.player.pos.floor().as_ivec3();
        for (x, z) in (-8..=8).flat_map(|x| (-8..=8).map(move |z| (x, z))) {
            (-3..0).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Stone));
            (0..9).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Air));
        }
        sim.entities.me.player.pitch = -0.4;
        let cell = sim.look(SPAWNS, true).unwrap().front;
        if pool {
            sim.world.set(cell - IVec3::Y, Block::Water);
        }
        (sim, cell)
    }

    #[test]
    fn every_kind_appears_where_the_player_looks() {
        for kind in Kind::ALL {
            let (mut sim, cell) = on_stone(kind.swims());
            assert_eq!(sim.spawn(kind), Ok(()), "{kind:?}");
            let [animal] = &sim.entities.animals[..] else { panic!("there's one {kind:?}") };
            let whole = animal.life.health(kind);
            assert!(animal.kind == kind && !animal.is_young() && !animal.life.tame && animal.formed() == 1.0);
            assert!(whole.is_finite() && animal.health == whole && animal.life.age.is_finite(), "{kind:?}");
            let far = animal.middle().distance(cell.as_vec3() + 0.5);
            assert!(far < 2.0 + animal.body().height, "{kind:?} is {far} away");
        }
    }

    #[test]
    fn none_appear_without_room_or_water_or_out_of_reach() {
        let (mut sim, cell) = on_stone(false);
        assert!(sim.spawn(Kind::Perch).is_err());
        // Under a low ceiling, which it doesn't get on top of.
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            sim.world.set(cell + IVec3::new(x, 1, z), Block::Stone);
        }
        assert!(sim.spawn(Kind::Moose).is_err());
        sim.entities.me.player.pitch = 1.5;
        assert!(sim.spawn(Kind::Hare).is_err() && sim.entities.animals.is_empty());
    }

    #[test]
    fn animals_are_found_by_name() {
        assert!(Kind::ALL.into_iter().all(|named| kind(named.name()) == Ok(named)));
        assert_eq!(kind(" Great  TIT "), Ok(Kind::GreatTit));
        assert!(kind("frog").is_err() && kind("").is_err() && kind(&"a".repeat(1000)).is_err());
    }
}
