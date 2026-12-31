//! Whatever hurts someone, whoever they are: weapons, teeth, falling blocks, fire and so on find a `Victim`, and do it
//! `Harm`. None of them has a rule of its own for whom it can hurt. Only cold and hunger work differently for each kind.

use crate::animals::{
    Animal, Biter, KILLED_BY_BEAR, KILLED_BY_EAGLE, KILLED_BY_MOOSE, KILLED_BY_OWL, KILLED_BY_WOLVES, Kind, is_clear,
};
use crate::cave_life::KILLED_BY_BEETLE;
use crate::chat::{animal_died, called, with_killer};
use crate::dragons::KILLED_BY_DRAGON;
use crate::players::PlayerId;
use crate::senses::{Creature, Who};
use crate::skeletons::{KILLED_BY_SKELETON, KILLED_BY_SMITH};
use crate::sound::Sound;
use crate::spiders::KILLED_BY_SPIDER;
use crate::stats::{PLAYER, Stat};
use crate::tally::Why;
use crate::vitals::{self, AGED, BURNED, FELL, FROZE, STARVED};
use crate::{Inventory, Point, Sim, TICK, TICK_RATE};
use glam::Vec3;

/// What `KILLED_BY_PLAYER` starts with, in place of what they're called.
pub(crate) const ANOTHER_PLAYER: &str = "Another player";
pub(crate) const KILLED_BY_PLAYER: &str = "Another player killed you.";
pub(crate) const KILLED_BY_OWN: &str = "You died of your own weapon.";

/// Someone who's alive, and can be hurt.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Victim {
    /// Which of `animals.all` it is.
    Animal(usize),
    Player(PlayerId),
}

impl Victim {
    pub(crate) fn of(creature: &Creature) -> Self {
        match creature.who {
            Who::Player(id) => Self::Player(id),
            Who::Animal(_) => Self::Animal(creature.index.expect("it's an animal")),
        }
    }

    pub(crate) fn as_animal(self) -> Option<usize> {
        if let Self::Animal(i) = self { Some(i) } else { None }
    }
}

/// Who or what hurts someone.
#[derive(Clone)]
pub(crate) enum By {
    /// Nobody. It's what a player who dies of it is told.
    Accident(&'static str),
    Player(PlayerId),
    /// It eats what it kills, if it hunts that.
    Animal(Biter),
}

impl By {
    pub(crate) fn who(&self) -> Option<Who> {
        match self {
            Self::Accident(_) => None,
            Self::Player(id) => Some(Who::Player(*id)),
            Self::Animal(biter) => Some(biter.who),
        }
    }

    /// What this player is told if they die of it. An animal would be told the same.
    fn death(&self, dies: Option<PlayerId>) -> &'static str {
        match self {
            Self::Player(id) if Some(*id) == dies => KILLED_BY_OWN,
            Self::Accident(death) => death,
            Self::Player(_) => KILLED_BY_PLAYER,
            Self::Animal(biter) => match biter.kind {
                Kind::Bear => KILLED_BY_BEAR,
                Kind::Beetle => KILLED_BY_BEETLE,
                Kind::Moose => KILLED_BY_MOOSE,
                Kind::Eagle => KILLED_BY_EAGLE,
                Kind::Owl => KILLED_BY_OWL,
                Kind::CaveSpider => KILLED_BY_SPIDER,
                Kind::IceDragon => KILLED_BY_DRAGON,
                Kind::Skeleton => KILLED_BY_SKELETON,
                Kind::Smith => KILLED_BY_SMITH,
                _ => KILLED_BY_WOLVES,
            },
        }
    }
}

/// What someone is hurt by, and how much.
#[derive(Clone)]
pub(crate) struct Harm {
    pub damage: Damage,
    /// How much health it takes, before armor.
    pub amount: f32,
    pub by: By,
    /// Where it came from, which animals run from. None if that's nowhere.
    pub from: Option<Point>,
    /// Which way it flew, if it did: whoever threw it may be elsewhere by the time that it hits.
    pub flew: Option<Vec3>,
    /// How fast it shoves them, in blocks per second, if they aren't too heavy.
    pub push: Vec3,
}

impl Harm {
    /// A weapon of a player, who's here, that hits this way.
    pub fn weapon(amount: f32, by: PlayerId, from: Point, direction: Vec3) -> Self {
        let push = direction.with_y(0.0).normalize_or_zero() * 5.0 + Vec3::Y * 3.0;
        Self { damage: Damage::Physical, amount, by: By::Player(by), from: Some(from), flew: None, push }
    }

    /// Teeth hold on, so only other blows `push`, and only whom it fights: game isn't thrown out of its reach, whoever that is.
    pub fn bite(biter: Biter, push: Vec3) -> Self {
        let push = if biter.fights { push } else { Vec3::ZERO };
        let (amount, from) = (biter.hurts, Some(biter.at));
        Self { damage: Damage::Physical, amount, by: By::Animal(biter), from, flew: None, push }
    }

    /// What nobody did.
    pub fn accident(damage: Damage, amount: f32, death: &'static str, from: Option<Point>) -> Self {
        Self { damage, amount, by: By::Accident(death), from, flew: None, push: Vec3::ZERO }
    }

    /// The same, but it flew there, this way.
    pub fn flying(self, way: Vec3) -> Self {
        Self { flew: Some(way), ..self }
    }

    /// Which way it comes from, for someone whose feet are there, as whoever hits them is known by their feet too. None if that's
    /// nowhere.
    pub fn comes_from(&self, feet: Point) -> Option<Vec3> {
        self.flew.map(|way| -way).or_else(|| Some(self.from? - feet))
    }
}

/// What kind of damage something does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Damage {
    /// Something hits, bites or stings them: armor helps players against it, and wears from it.
    Physical,
    /// Armor does nothing against it, as with falls, fire, smoke, cold and hunger.
    Pure,
}

impl Damage {
    /// How much of it gets through what they wear, which that wears. Also returns whether it broke their armor.
    fn get_through(self, amount: f32, worn: &mut Inventory) -> (f32, bool) {
        match self {
            Self::Physical => worn.take_hit(amount),
            Self::Pure => (amount, false),
        }
    }
}

/// Whether they notice at once that this hurts them. Cold and hunger creep up on them.
fn is_felt(by: &str) -> bool {
    ![FROZE, STARVED].contains(&by)
}

/// How much of a push an animal gets: heavy ones hardly budge.
fn budges(animal: &Animal) -> f32 {
    match animal.kind {
        Kind::Bear | Kind::Moose => 0.4,
        // It means to get to whoever hits it.
        Kind::Skeleton | Kind::Smith => 0.3,
        Kind::IceDragon => 0.4 / animal.life.size(animal.kind),
        _ => 1.0,
    }
}

impl Sim {
    /// The first one alive that was this way from a point so many ticks ago, and how far, but for those that are `spared`.
    pub(crate) fn first_hit(
        &self,
        from: Point,
        direction: Vec3,
        ago: u32,
        spared: impl Fn(Victim) -> bool,
    ) -> Option<(Victim, f32)> {
        let animals = self.animals.all.iter().enumerate().filter(|(_, a)| !a.is_dead());
        // Rather than put them back to where they were, it comes from as far off.
        let from = |who: Victim| from + self.moved_since(who, ago);
        let animals = animals.map(|(i, a)| (Victim::Animal(i), a));
        let animals = animals.filter_map(|(who, a)| Some((who, a.hit(from(who), direction)?)));
        let players = self.those_up().map(|p| (Victim::Player(p.id), p));
        let players = players.filter_map(|(who, p)| Some((who, p.hit(from(who), direction)?)));
        animals.chain(players).filter(|(who, _)| !spared(*who)).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The first one that something hits as it flies from one point to another, by where they were so many ticks ago, and how
    /// far that is.
    pub(crate) fn hit_between(
        &mut self,
        from: Point,
        to: Point,
        ago: u32,
        spared: impl Fn(&Self, Victim) -> bool,
    ) -> Option<(Victim, f32)> {
        self.animals.single_out(from, to, ago);
        let direction = (to - from).normalize_or_zero();
        self.first_hit(from, direction, ago, |who| spared(self, who)).filter(|hit| hit.1 <= from.distance(to))
    }

    /// Whom the player would hit, if they can reach them.
    pub fn victim_in_reach(&self) -> Option<Victim> {
        self.victim_seen(0)
    }

    /// The same by where everyone was so many ticks ago.
    pub(crate) fn victim_seen(&self, ago: u32) -> Option<Victim> {
        let (eye, direction) = (self.player.eye(1.0), self.player.look_direction());
        // They'd often look down on what they ride.
        let spared = [Some(Victim::Player(self.id)), self.mount().map(Victim::Animal)];
        let (who, distance) = self.first_hit(eye, direction, ago, |who| spared.contains(&Some(who)))?;
        (distance <= self.weapon_reach() && is_clear(&self.world, eye, eye + direction * distance)).then_some(who)
    }

    /// The same if it's an animal: where it is in `animals.all`.
    pub fn animal_in_reach(&self) -> Option<usize> {
        self.victim_in_reach()?.as_animal()
    }

    /// Hurt someone, if they're still alive. While animals are ticked, that only works for players.
    pub(crate) fn harm(&mut self, victim: Victim, harm: Harm) {
        match victim {
            Victim::Animal(i) => {
                let mut all = std::mem::take(&mut self.animals.all);
                if !all[i].is_dead() {
                    self.wound(&mut all[i], &harm);
                    if let By::Animal(biter) = harm.by {
                        self.feed_on(&mut all, i, biter);
                    }
                }
                self.animals.all = all;
            }
            Victim::Player(id) => {
                self.as_player(id, |sim| sim.harm_player(&harm));
            }
        }
    }

    fn harm_player(&mut self, harm: &Harm) {
        if self.vitals.health <= 0.0 {
            return;
        }
        // It still shoves them.
        if self.block(harm) {
            self.player.velocity += harm.push;
            return;
        }
        self.damage_player(harm.damage, harm.amount, harm.by.death(Some(self.id)));
        if let By::Player(id) = harm.by
            && id != self.id
        {
            self.killer = self.someone(id).map(|p| called(p.character).into());
            if self.vitals.health <= 0.0 {
                self.as_player(id, |sim| sim.stats.add_of(Stat::Killed, PLAYER, 1.0));
            }
        }
        self.player.velocity += harm.push;
        let sound = match &harm.by {
            By::Animal(biter) => biter.sound(),
            _ => Sound::Strike,
        };
        self.make_noise(sound, self.player.pos + Vec3::Y);
    }

    /// Hurt an animal that's alive.
    pub(crate) fn wound(&mut self, animal: &mut Animal, harm: &Harm) {
        animal.health -= harm.amount;
        let was_kept = animal.life.is_kept();
        if let Some(from) = harm.from {
            animal.blame(harm.by.who(), from);
            animal.resent(harm);
        }
        if animal.is_dead() {
            if let By::Player(id) = harm.by {
                self.as_player(id, |sim| sim.stats.add_of(Stat::Killed, animal.kind.name(), 1.0));
            }
            let killer = match harm.by {
                By::Player(id) => self.someone(id).map(|p| called(p.character).into()),
                _ => None,
            };
            animal.died_of = Some((harm.by.death(None), killer));
        }
        if was_kept && !animal.life.is_kept() {
            self.animals.ecology.tally.note(animal.kind, Why::Strayed);
        }
        animal.velocity += harm.push * budges(animal);
        let sound = match &harm.by {
            // Spiders don't mind it from each other, or each meal would rouse them.
            By::Animal(biter) if biter.kind == Kind::CaveSpider => Some(Sound::Eat),
            By::Animal(biter) => Some(biter.sound()),
            _ => (harm.damage == Damage::Physical).then_some(Sound::Strike),
        };
        let at = animal.middle();
        sound.into_iter().for_each(|sound| self.make_noise(sound, at));
        self.cry_out(animal.kind, at);
    }

    /// Count an animal that just died, and have everyone told, if it was tame. Of one that a player killed, only if it has a
    /// name: many are kept to be eaten.
    pub(crate) fn note_death(&mut self, animal: &Animal, why: Why) {
        self.animals.ecology.tally.note_death(animal, why);
        let (death, killer) = match (why, &animal.died_of) {
            (Why::Froze, _) => (FROZE, None),
            (Why::Aged, _) => (AGED, None),
            (Why::Starved, _) => (STARVED, None),
            (_, Some((death, killer))) => (*death, killer.as_deref()),
            _ => return,
        };
        let name = self.names.get(&animal.life.id).map(String::as_str);
        let is_told = if death == KILLED_BY_PLAYER { name.is_some() } else { true };
        if animal.life.tame && is_told {
            self.to_say.push(animal_died(name, animal.kind, death, killer));
        }
    }

    /// Hurt an animal by where it is: by fire, smoke, what its head is in, or the ground that it fell onto. Players have the
    /// same in `live` and `land`.
    pub(crate) fn endanger(&mut self, animal: &mut Animal) {
        let fell = vitals::fall_damage(std::mem::take(&mut animal.fell));
        if animal.is_dead() {
            return;
        }
        if fell > 0.0 {
            self.wound(animal, &Harm::accident(Damage::Pure, fell, FELL, None));
        }
        // Going over what's around each of them takes long, so that's only once a second.
        if !self.ticks.wrapping_add(animal.tag()).is_multiple_of(TICK_RATE as u32) || !self.is_home_loaded(animal) {
            return;
        }
        let fire = self.world.fire_at(&animal.body());
        let smoke = self.heat.chokes(animal.middle().floor().as_ivec3());
        for (rate, death) in
            vitals::dangers(self.world.burning_at(&animal.body()), animal.is_smothered(&self.world), smoke)
        {
            if !animal.is_dead() && !(death == BURNED && animal.kind.is_fireproof()) {
                let from = fire.filter(|_| death == BURNED).map(|p| Point::from(p.as_vec3() + 0.5));
                self.wound(animal, &Harm::accident(Damage::Pure, rate * TICK_RATE as f32 * TICK, death, from));
            }
        }
    }

    /// What the player is told that they died of, if they're dead.
    pub fn died_of(&self) -> Option<String> {
        Some(with_killer(self.death?, self.killer.as_deref()))
    }

    /// Take some of the player's health, before armor. If that's too much for them, `by` is what they died of. Nothing
    /// else may take any.
    pub(crate) fn damage_player(&mut self, damage: Damage, amount: f32, by: &'static str) {
        // They died of something else already.
        if self.vitals.health <= 0.0 {
            return;
        }
        let (hurts, broke) = damage.get_through(amount, &mut self.inventory);
        if broke {
            self.make_noise(Sound::Snap, self.player.pos + glam::Vec3::Y);
        }
        self.vitals.health = (self.vitals.health - hurts).max(0.0);
        (self.hurt_by, self.killer) = (by, None);
        if is_felt(by) {
            self.since_hurt = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bees::Hive;
    use crate::heat::SIDES;
    use crate::metal::Metal;
    use crate::{ARMOR, Item};
    use crate::{Block, Input, made};
    use glam::IVec3;

    #[test]
    fn lava_does_nothing_to_smiths_but_burns_miners() {
        let mut sim = made::sim(1, 3);
        sim.animals.spawning = false;
        made::settle(&mut sim);
        let at = sim.player.pos.floor().as_ivec3();
        sim.world.set(at, Block::Lava);
        let is_hurt = |kind: Kind| {
            let mut animal = Animal::at(kind, Point::from(at.as_vec3() + glam::Vec3::new(0.5, 0.0, 0.5)));
            let was = animal.health;
            for _ in 0..TICK_RATE as u32 {
                sim.ticks += 1;
                sim.endanger(&mut animal);
            }
            animal.health < was
        };
        assert_eq!([Kind::Smith, Kind::Skeleton].map(is_hurt), [false, true]);
    }

    #[test]
    fn armor_helps_against_physical_damage_only_and_wears_only_from_that() {
        for (damage, helps) in [(Damage::Physical, true), (Damage::Pure, false)] {
            let mut worn = Inventory::default();
            worn.add(Item::Armor(Metal::Copper), 1);
            worn.send_across(0);
            let (hurts, broke) = damage.get_through(10.0, &mut worn);
            let wore = worn.condition_in(ARMOR).unwrap() < 1.0;
            assert_eq!((hurts < 10.0, wore, broke), (helps, helps, false), "{damage:?}");
            assert_eq!(damage.get_through(10.0, &mut Inventory::default()), (10.0, false), "{damage:?} without armor");
        }
    }

    #[test]
    fn cold_and_hunger_are_not_felt_at_once() {
        assert_eq!([FROZE, STARVED, BURNED, FELL].map(is_felt), [false, false, true, true]);
    }

    /// What's told once an animal dies of something, and a tick passes.
    fn told(tame: bool, name: &str, dies: impl Fn(&mut Sim, &mut Animal)) -> Vec<String> {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        let at = sim.world.prepare(0, 0);
        let mut deer = Animal::at(Kind::Deer, at);
        (deer.life.tame, deer.asleep) = (tame, true);
        sim.animals.all = vec![deer];
        if !name.is_empty() {
            sim.give_name(0, name);
        }
        let mut all = std::mem::take(&mut sim.animals.all);
        dies(&mut sim, &mut all[0]);
        assert!(all[0].is_dead());
        sim.animals.all = all;
        (0..3).for_each(|_| sim.tick(&Input::default()));
        std::mem::take(&mut sim.to_say)
    }

    #[test]
    fn everyone_is_told_once_what_a_tame_animal_died_of() {
        let bear = |sim: &mut Sim, deer: &mut Animal| {
            let bear = Biter::of(&Animal::at(Kind::Bear, deer.pos), 1000.0);
            sim.wound(deer, &Harm::bite(bear, Vec3::ZERO));
        };
        let falls = |sim: &mut Sim, deer: &mut Animal| {
            sim.wound(deer, &Harm::accident(Damage::Pure, 1000.0, FELL, None));
        };
        // As in `ecology`.
        let starves = |_: &mut Sim, deer: &mut Animal| (deer.food, deer.health) = (0.0, 0.0);
        let player = |sim: &mut Sim, deer: &mut Animal| {
            sim.wound(deer, &Harm::weapon(1000.0, sim.id, deer.pos, Vec3::X));
        };
        assert_eq!(told(true, "", bear), ["A bear killed a tame deer."]);
        assert_eq!(told(true, "Bella", falls), ["Bella fell to their death."]);
        assert_eq!(told(true, "Bella", starves), ["Bella starved."]);
        assert_eq!(told(true, "Bella", player), ["Someone killed Bella."]);
        assert!(told(true, "", player).is_empty(), "it was kept to be eaten");
        assert!(told(false, "", bear).is_empty(), "it's wild");
    }

    /// How much health a deer and the player each lose where `prepare` puts them, in some seconds.
    fn lose(seconds: f32, prepare: impl Fn(&mut Sim, IVec3) -> Point) -> [f32; 2] {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        let foot = sim.world.prepare(0, 0).floor().as_ivec3();
        let at = prepare(&mut sim, foot);
        let mut deer = Animal::at(Kind::Deer, at);
        // It stays there.
        (deer.asleep, deer.life.tame) = (true, true);
        let whole = deer.health;
        sim.animals.all = vec![deer];
        (sim.player.pos, sim.player.previous_pos, sim.player.velocity) = (at, at, Vec3::ZERO);
        let mut least = whole;
        for _ in 0..(seconds / TICK) as u32 {
            sim.tick(&Input::default());
            least = sim.animals.all.first().map_or(0.0, |a| least.min(a.health));
        }
        [whole - least, 100.0 - sim.vitals.health]
    }

    #[test]
    fn animals_burn_and_fall_like_players() {
        let on = |p: IVec3, up: f32| Point::from(p.as_vec3() + Vec3::new(0.5, up, 0.5));
        let burned = lose(1.5, |sim, foot| {
            sim.world.set(foot, Block::LitCampfire);
            on(foot, 0.0)
        });
        assert!(burned.iter().all(|lost| *lost > 5.0), "{burned:?}");
        let [deer, player] = lose(2.0, |_, foot| on(foot, 8.0));
        assert!(player > 10.0 && (deer - player).abs() < 0.3 * player, "{deer} {player}");
        let safe = lose(2.0, |_, foot| on(foot, 2.0));
        assert_eq!(safe, [0.0; 2]);
    }

    #[test]
    fn stone_smothers_animals_too_but_leaves_smother_nobody() {
        let inside = |block: Block| {
            lose(1.5, |sim, foot| {
                let cells = (-2..=2).flat_map(|x| (-2..=2).flat_map(move |z| (0..8).map(move |y| IVec3::new(x, y, z))));
                cells.for_each(|p| sim.world.set(foot + p, block));
                Point::from(foot.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
            })
        };
        let (stone, leaves) = (inside(Block::Stone), inside(Block::SpruceLeaves));
        assert!(stone.iter().all(|lost| *lost > 5.0) && leaves == [0.0; 2], "{stone:?} {leaves:?}");
    }

    #[test]
    fn dragons_come_down_softly_unless_they_are_dead() {
        let falls = |kind: Kind| {
            let mut world = made::world(1, 1);
            let ground = world.prepare(0, 0);
            let mut animal = Animal::at(kind, ground + Vec3::Y * 12.0);
            let mut fell: f32 = 0.0;
            for _ in 0..360 {
                animal.step(&world, Vec3::ZERO, false);
                fell = fell.max(animal.fell);
            }
            assert!(animal.on_ground, "{kind:?}");
            fell
        };
        assert!([Kind::IceDragon, Kind::Eagle].map(falls) == [0.0; 2] && falls(Kind::Deer) > 10.0);
    }

    #[test]
    fn blows_shove_in_a_fight_but_not_in_a_hunt_whoever_it_is() {
        let shoves = |fights: bool| {
            let mut sim = made::sim(1, 1);
            let mut dragon = Animal::at(Kind::IceDragon, sim.player.pos + Vec3::NEG_X);
            let deer = Animal::at(Kind::Deer, sim.player.pos);
            if fights {
                dragon.anger_at(Who::Player(sim.id), sim.player.pos, 5.0);
            }
            sim.animals.all = vec![deer];
            (sim.player.velocity, sim.animals.all[0].velocity) = (Vec3::ZERO, Vec3::ZERO);
            for victim in [Victim::Animal(0), Victim::Player(sim.id)] {
                sim.harm(victim, Harm::bite(Biter::of(&dragon, 1.0), Vec3::X * 4.0));
            }
            [sim.animals.all[0].velocity.x, sim.player.velocity.x]
        };
        assert_eq!([shoves(true), shoves(false)], [[4.0; 2], [0.0; 2]]);
    }

    #[test]
    fn bees_sting_the_closest_that_nothing_is_in_the_way_to() {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        let mut hive = Hive::built(sim.player.pos.floor().as_ivec3() + IVec3::new(5, 2, 3));
        hive.angry = 5.0;
        sim.hives = vec![hive];
        let mut hare = Animal::at(Kind::Hare, sim.player.pos + Vec3::X);
        (hare.asleep, hare.home) = (true, Some(hare.pos.floor().as_ivec3()));
        let deer = Animal::at(Kind::Deer, sim.player.pos + Vec3::X * 3.0);
        let cell = deer.middle().floor().as_ivec3();
        sim.animals.all = vec![deer, hare];
        // Who lost health in a while: the player, the deer, and the hare, which is in its burrow.
        let stings = |sim: &mut Sim| {
            sim.vitals.health = 100.0;
            sim.animals.all[0].health = Kind::Deer.health();
            sim.hives[0].angry = 5.0;
            (0..90).for_each(|_| sim.tick_bees());
            let [deer, hare] = [0, 1].map(|i| &sim.animals.all[i]).map(|a| a.health < a.kind.health());
            [sim.vitals.health < 100.0, deer, hare]
        };
        assert_eq!(stings(&mut sim), [false, true, false], "the deer is closer");
        // With leaves all around it, and then walls.
        for (block, stung) in [(Block::SpruceLeaves, [false, true, false]), (Block::Stone, [true, false, false])] {
            for side in SIDES {
                sim.world.set(cell + side, block);
            }
            assert_eq!(stings(&mut sim), stung, "{block:?}");
        }
    }
}
