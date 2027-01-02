//! Whatever hurts someone, whoever they are: weapons, teeth, falling blocks, fire and so on find who's there, and do it
//! `Harm`. None of them has a rule of its own for whom it can hurt. Only cold and hunger work differently for each kind.

use crate::animals::{Animal, Biter, Kind, catch, feed, is_clear};
use crate::chat::{animal_died, called, with_killer};
use crate::death::{Death, Hazard};
use crate::players::PlayerId;
use crate::senses::Who;
use crate::shields::Blocked;
use crate::sleds::Puller;
use crate::sound::Sound;
use crate::stats::{PLAYER, Stat};
use crate::tally::Why;
use crate::vitals::Dangers;
use crate::{Inventory, Players, Point, Setting, Sim, TICK, TICK_RATE, Turn};
use crate::{hardcore, vitals};
use glam::{IVec2, Vec3};

/// Who or what hurts someone.
pub(crate) enum Actor<'a> {
    /// In its own turn, in which it's apart from all the others.
    Animal(&'a mut Animal),
    Player(PlayerId),
    /// What an animal threw a while ago. It may be anywhere by now, or gone.
    Thrown(Biter),
    Hazard(Hazard),
}

impl<'a> Actor<'a> {
    /// What's to know of them, and the animal itself, if it's that one's turn.
    fn apart(self) -> (By, Option<&'a mut Animal>) {
        match self {
            Self::Animal(animal) => (By::Animal(Biter::of(animal)), Some(animal)),
            Self::Player(id) => (By::Player(id), None),
            Self::Thrown(biter) => (By::Animal(biter), None),
            Self::Hazard(hazard) => (By::Hazard(hazard), None),
        }
    }
}

/// Who is hurt.
pub(crate) enum Victim<'a> {
    Someone(Who),
    /// An animal in its own turn, in which it's apart from all the others.
    Itself(&'a mut Animal),
}

impl From<Who> for Victim<'_> {
    fn from(who: Who) -> Self {
        Self::Someone(who)
    }
}

impl<'a> From<&'a mut Animal> for Victim<'a> {
    fn from(animal: &'a mut Animal) -> Self {
        Self::Itself(animal)
    }
}

/// What's to know of an `Actor`.
#[derive(Clone)]
pub(crate) enum By {
    Hazard(Hazard),
    Player(PlayerId),
    /// It eats what it kills, if it hunts that.
    Animal(Biter),
}

impl By {
    pub(crate) fn who(&self) -> Option<Who> {
        match self {
            Self::Hazard(_) => None,
            Self::Player(id) => Some(Who::Player(*id)),
            Self::Animal(biter) => Some(biter.who),
        }
    }

    /// What this player dies of then, or an animal, if it's none.
    fn death(&self, dies: Option<PlayerId>) -> Death {
        match self {
            Self::Hazard(hazard) => Death::Hazard(*hazard),
            Self::Player(id) if Some(*id) == dies => Death::OwnWeapon,
            Self::Player(_) => Death::Player,
            Self::Animal(biter) => Death::Animal(biter.kind),
        }
    }
}

/// How someone is hurt.
#[derive(Clone)]
pub(crate) struct Harm {
    /// How much health it takes, before armor.
    pub amount: f32,
    /// Where it came from, which animals run from. None if that's nowhere, or where the animal is that did it.
    pub from: Option<Point>,
    /// Which way it flew, if it did: whoever threw it may be elsewhere by the time that it hits.
    pub flew: Option<Vec3>,
    /// How fast it shoves them, in blocks per second, if they aren't too heavy.
    pub push: Vec3,
    /// Whether it staggers them, also while they're about to strike.
    pub staggers: bool,
}

impl Harm {
    /// What shoves nobody.
    pub fn new(amount: f32, from: Option<Point>) -> Self {
        Self { amount, from, flew: None, push: Vec3::ZERO, staggers: false }
    }

    /// A weapon of a player, who's here, that hits this way.
    pub fn weapon(amount: f32, from: Point, direction: Vec3) -> Self {
        let push = direction.with_y(0.0).normalize_or_zero() * 5.0 + Vec3::Y * 3.0;
        Self { push, ..Self::new(amount, Some(from)) }
    }

    /// An animal's teeth, claws or hooves.
    pub fn bite(amount: f32, push: Vec3) -> Self {
        Self { push, ..Self::new(amount, None) }
    }

    /// Whether it strikes, like a weapon, rather than hold on like teeth, or burn.
    pub fn is_blow(&self) -> bool {
        self.from.is_some() && self.push != Vec3::ZERO || self.flew.is_some()
    }

    /// The same, but it flew there, this way.
    pub fn flying(self, way: Vec3) -> Self {
        Self { flew: Some(way), ..self }
    }

    /// How it is if this one does it. Animals hit from where they are. Teeth hold on, so they only shove whom they fight: game
    /// isn't thrown out of their reach, whoever that is.
    fn done_by(self, by: &By) -> Self {
        let By::Animal(biter) = by else { return self };
        let push = if biter.fights { self.push } else { Vec3::ZERO };
        Self { from: Some(biter.at), push, ..self }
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
    /// How it sounds, if it's not an animal that does it.
    fn sound(self) -> Option<Sound> {
        (self == Self::Physical).then_some(Sound::Strike)
    }

    /// How much of it gets through what they wear, which that wears. Also returns whether it broke their armor.
    fn get_through(self, amount: f32, worn: &mut Inventory) -> (f32, bool) {
        match self {
            Self::Physical => worn.take_hit(amount),
            Self::Pure => (amount, false),
        }
    }
}

/// How much of a push an animal gets: heavy ones hardly budge.
fn budges(animal: &Animal) -> f32 {
    let budges = animal.kind.species().budges;
    if animal.kind == Kind::IceDragon { budges / animal.life.size(animal.kind) } else { budges }
}

impl Sim {
    /// The first one alive that was this way from a point so many ticks ago, and how far, but for those that are `spared`.
    pub(crate) fn first_hit(
        &self,
        from: Point,
        direction: Vec3,
        ago: u32,
        spared: impl Fn(Who) -> bool,
    ) -> Option<(Who, f32)> {
        let animals = self.entities.living();
        // Rather than put them back to where they were, it comes from as far off.
        let animals = animals.map(|a| (Who::Animal(a.id), a));
        let animals = animals.filter_map(|(who, a)| {
            let from = from + self.moved_since(a, ago);
            Some((who, a.hit_posed(from, direction, self.pose_then(a, ago))?))
        });
        let players = self.those_up().map(|p| (Who::Player(p.id), p));
        let players =
            players.filter_map(|(who, p)| Some((who, p.hit(from + self.player_moved_since(&p, ago), direction)?)));
        animals.chain(players).filter(|(who, _)| !spared(*who)).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The first one that something hits as it flies from one point to another, by where they were so many ticks ago, and how
    /// far that is.
    pub(crate) fn hit_between(
        &mut self,
        from: Point,
        to: Point,
        ago: u32,
        spared: impl Fn(&Self, Who) -> bool,
    ) -> Option<(Who, f32)> {
        let goose = self.around.animals.single_out(&self.around.world, from, to, ago);
        self.entities.animals.extend(goose);
        let direction = (to - from).normalize_or_zero();
        self.first_hit(from, direction, ago, |who| spared(self, who)).filter(|hit| hit.1 <= from.distance(to))
    }

    /// Whom the player would hit, if they can reach them.
    pub fn victim_in_reach(&self) -> Option<Who> {
        self.victim_seen(0)
    }

    /// The same by where everyone was so many ticks ago.
    pub(crate) fn victim_seen(&self, ago: u32) -> Option<Who> {
        Some(self.victim_at(ago)?.0)
    }

    /// The same, and how far that is.
    fn victim_at(&self, ago: u32) -> Option<(Who, f32)> {
        let (eye, direction) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
        let (who, distance) = self.first_looked_at(ago)?;
        (distance <= self.weapon().reach && is_clear(&self.world, eye, eye + direction * distance))
            .then_some((who, distance))
    }

    /// The first one that the player's look meets, by where everyone was so many ticks ago, and how far off, whatever is in
    /// between.
    pub(crate) fn first_looked_at(&self, ago: u32) -> Option<(Who, f32)> {
        // They'd often look down on what they ride.
        let spared =
            [Some(Who::Player(self.entities.me.id)), self.mount().map(|i| Who::Animal(self.entities.animals[i].id))];
        let (eye, direction) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
        self.first_hit(eye, direction, ago, |who| spared.contains(&Some(who)))
    }

    /// The animal that a click is for, by where it is in `entities.animals`: not one behind a sled or a boat, which can still
    /// be hit.
    pub fn animal_in_reach(&self) -> Option<usize> {
        let (who, distance) = self.victim_at(0)?;
        let is_behind = self.sled_before(None, distance).is_some() || self.boat_before(None, distance).is_some();
        self.entities.animals.position(who.as_animal().filter(|_| !is_behind)?)
    }
}

impl Turn<'_> {
    /// Hurt someone, if they're still alive. What that does to them is up to them. All that hurts anyone goes through here,
    /// but for what dragons do and go through where no player sees it, as they have no `Turn` there.
    pub(crate) fn hurt<'a>(&mut self, actor: Actor, victim: impl Into<Victim<'a>>, harm: Harm) {
        let (by, animal) = actor.apart();
        let victim = match victim.into() {
            Victim::Someone(who) => who,
            Victim::Itself(animal) => {
                if !animal.is_dead() {
                    self.around.wound(self.entities.me, animal, &by, &harm.done_by(&by));
                }
                return;
            }
        };
        let harm = harm.done_by(&by);
        let before = self.noises.len();
        let is_hidden = animal.is_some() && victim.as_animal().is_some();
        self.hit(&by, animal, victim, &harm);
        if is_hidden {
            let made = self.around.noises.split_off(before);
            self.fights.extend(made);
        }
    }

    /// The same for an animal in its own turn, by something that wears it down.
    pub(crate) fn drain(&mut self, hazard: Hazard, animal: &mut Animal, amount: f32) {
        if amount > 0.0 {
            self.hurt(Actor::Hazard(hazard), animal, Harm::new(amount, None));
        }
    }

    /// The same for the player whose turn it is, by something that comes from nowhere.
    pub(crate) fn hurt_me(&mut self, hazard: Hazard, amount: f32) {
        let me = Who::Player(self.entities.me.id);
        self.hurt(Actor::Hazard(hazard), me, Harm::new(amount, None));
    }

    /// `biter` is the animal whose turn it is, if it did that.
    fn hit(&mut self, by: &By, biter: Option<&mut Animal>, victim: Who, harm: &Harm) {
        let i = match victim {
            Who::Animal(id) => self.entities.animals.position(id),
            Who::Player(id) => {
                let met = self.as_player(id, |turn| turn.harm_player(by, harm));
                self.throw_back(by, biter, met.flatten());
                return;
            }
        };
        let Some(i) = i else { return };
        let is_later = self.entities.animals.is_later(i);
        let Some(animal) = self.entities.animals.get_mut(i).filter(|a| !a.is_dead()) else { return };
        let before = animal.fear;
        self.around.wound(self.entities.me, animal, by, harm);
        if let By::Animal(by) = by {
            let caught = catch(animal, by.kind);
            if is_later {
                animal.put_off_scare(before, self.around.ticks);
            }
            feed(self.entities.animals.iter_with(biter), by, caught);
        }
    }
}

impl Turn<'_> {
    /// Returns how fast whoever did it is shoved away, if it met a shield that was raised just in time.
    fn harm_player(&mut self, by: &By, harm: &Harm) -> Option<Vec3> {
        if self.entities.me.player.is_dead() {
            return None;
        }
        let death = by.death(Some(self.entities.me.id));
        match self.block(death.damage(), harm) {
            Some(Blocked::InTime(back)) => return Some(back),
            Some(Blocked::Late) => {
                // It still shoves them.
                self.entities.me.player.velocity += harm.push;
                return None;
            }
            None => {}
        }
        let (hurts, broke) = death.damage().get_through(harm.amount, &mut self.entities.me.inventory);
        if broke {
            self.around.make_noise(Sound::Snap, self.entities.me.player.pos + Vec3::Y);
        }
        self.entities.me.player.health = (self.entities.me.player.health - hurts).max(0.0);
        if death.is_felt() {
            self.entities.me.since_hurt = 0.0;
        }
        if self.entities.me.player.is_dead() {
            self.die(death);
        }
        if let By::Player(id) = *by
            && id != self.entities.me.id
        {
            if self.entities.me.player.is_dead() {
                self.entities.me.killer = self.entities.me.someone(id).map(|p| called(p.character).into());
                if let Some(by) = self.entities.me.get_mut(id) {
                    by.stats.add_of(Stat::Killed, PLAYER, 1.0);
                }
            }
        }
        self.entities.me.player.velocity += harm.push;
        let sound = match by {
            By::Animal(biter) => Some(biter.sound()),
            _ => death.damage().sound(),
        };
        let at = self.entities.me.player.pos + Vec3::Y;
        sound.into_iter().for_each(|sound| self.around.make_noise(sound, at));
        None
    }
}

impl Turn<'_> {
    /// Shove whoever struck this fast, if their blow met a shield that was raised just in time.
    fn throw_back(&mut self, by: &By, biter: Option<&mut Animal>, back: Option<Vec3>) {
        let Some(back) = back else { return };
        if let Some(animal) = biter {
            animal.thrown_back(back * budges(animal));
        } else if let By::Player(id) = *by {
            self.as_player(id, |turn| turn.entities.me.player.velocity += back);
        }
    }
}

impl Setting {
    /// Hurt an animal that's alive. Only `hurt` does this.
    fn wound(&mut self, players: &mut Players, animal: &mut Animal, by: &By, harm: &Harm) {
        animal.health -= animal.caught(harm);
        let was_kept = animal.life.is_kept();
        if let Some(from) = harm.from {
            animal.blame(by.who(), from);
            animal.resent(by, from);
        }
        if animal.is_dead() {
            if let By::Player(id) = *by {
                if let Some(by) = players.get_mut(id) {
                    by.stats.add_of(Stat::Killed, animal.kind.name(), 1.0);
                }
            }
            let killer = match *by {
                By::Player(id) => players.someone(id).map(|p| called(p.character).into()),
                _ => None,
            };
            animal.died_of = Some((by.death(None), killer));
        }
        if was_kept && !animal.life.is_kept() {
            self.animals.ecology.tally.note(animal.kind, Why::Strayed);
        }
        let push = harm.push * budges(animal);
        animal.velocity += push;
        let sound = match by {
            // Spiders don't mind it from each other, or each meal would rouse them.
            By::Animal(biter) if biter.kind == Kind::CaveSpider => Some(Sound::Eat),
            By::Animal(biter) => Some(biter.sound()),
            _ => by.death(None).damage().sound(),
        };
        let at = animal.middle();
        sound.into_iter().for_each(|sound| self.make_noise(sound, at));
        if by.death(None).is_felt() {
            self.cry_out(animal.kind, at);
        }
    }
}

impl Setting {
    /// Count an animal that just died, and have everyone told, if it was tame. Of one that a player killed, only if it has a
    /// name: many are kept to be eaten.
    pub(crate) fn note_death(&mut self, animal: &Animal, why: Why) {
        self.animals.ecology.tally.note_death(animal, why);
        let Some((death, killer)) = &animal.died_of else { return };
        let (death, killer) = (*death, killer.as_deref());
        let name = self.names.get(&animal.life.id).map(String::as_str);
        let is_told = if death == Death::Player { name.is_some() } else { true };
        if animal.life.tame && is_told {
            self.to_say.push(animal_died(name, animal.kind, death, killer));
        }
    }
}

impl Turn<'_> {
    /// Hurt an animal by where it is: by fire, smoke, water, what its head is in, or the ground that it fell onto. Players
    /// have the same in `live` and `land`.
    pub(crate) fn endanger(&mut self, animal: &mut Animal) {
        let fell = vitals::fall_damage(std::mem::take(&mut animal.fell));
        if animal.is_dead() {
            return;
        }
        if fell > 0.0 {
            self.hurt(Actor::Hazard(Hazard::Fall), &mut *animal, Harm::new(fell, None));
        }
        // Going over what's around each of them takes long, so that's only once a second.
        if !self.ticks.wrapping_add(animal.id).is_multiple_of(TICK_RATE as u32) || !self.is_home_loaded(animal) {
            return;
        }
        let fire = self.world.fire_at(&animal.body());
        let smoke = self.world.chokes(animal.middle().floor().as_ivec3());
        let dangers = Dangers {
            burning: fire.is_some(),
            smothered: animal.is_smothered(&self.world),
            smoke,
            under_water: animal.is_short_of_air(&self.world),
        };
        let seconds = TICK_RATE as f32 * TICK;
        for (rate, hazard) in dangers.harms(&mut animal.without_air, seconds) {
            let from = fire.filter(|_| hazard == Hazard::Fire).map(|p| Point::from(p.as_vec3() + 0.5));
            self.hurt(Actor::Hazard(hazard), &mut *animal, Harm::new(rate * seconds, from));
        }
    }
}

impl Sim {
    /// What the player is told that they died of, if they're dead.
    pub fn died_of(&self) -> Option<String> {
        Some(with_killer(self.entities.me.death?, self.entities.me.killer.as_deref()))
    }
}

impl Turn<'_> {
    /// The player has no health left. Who has none is always dead, so this happens right as they lose the last of it.
    fn die(&mut self, of: Death) {
        let p = self.entities.me.player.pos.floor().as_ivec3();
        self.entities.me.deaths.push(IVec2::new(p.x, p.z));
        self.entities.me.times_died += 1;
        (self.entities.me.death, self.entities.me.killer) = (Some(of), None);
        self.entities.me.died_at = Some(hardcore::now());
        // Others go on without them, and may want their bed, their seat, or what they pulled.
        self.entities.me.sleep = None;
        self.take_in_line();
        self.let_go();
        self.give_up_seat();
        self.entities.me.player.aboard = false;
        self.drop_inventory();
    }

    /// Let go of what the player pulls.
    pub(crate) fn let_go(&mut self) {
        let id = self.entities.me.id;
        self.entities.sleds.iter_mut().for_each(|sled| sled.lose_rope(Puller::Player(id)));
        self.entities.boats.iter_mut().for_each(|boat| boat.dragged = boat.dragged.filter(|d| d.0 != id));
    }

    /// Sit in nothing anymore, wherever that leaves the player.
    pub(crate) fn give_up_seat(&mut self) {
        let id = self.entities.me.id;
        self.entities.boats.iter_mut().for_each(|boat| boat.rowers.retain(|r| r.0 != id));
        for sled in self.entities.sleds.iter_mut().filter(|sled| sled.rider == Some(id)) {
            (sled.rider, sled.bears) = (None, 0.0);
        }
        (self.entities.me.player.seated, self.entities.me.player.chair, self.entities.me.player.rides) =
            (false, None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bees::Hive;
    use crate::boats::{Boat, Hull, Section};
    use crate::heat::SIDES;
    use crate::metal::Metal;
    use crate::{ARMOR, Item};
    use crate::{Block, Input, made};
    use glam::IVec3;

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
    fn a_click_is_not_for_an_animal_behind_a_sled_or_a_boat_but_it_can_be_hit() {
        let mut sim = made::sim(1, 1);
        // High over the ground, where nothing else is.
        sim.entities.me.player.pos += Vec3::Y * 30.0;
        let (eye, ahead) = (sim.entities.me.player.eye(1.0), Vec3::NEG_Z);
        sim.entities.me.player.look_at(eye + ahead);
        let mut deer = Animal::at(Kind::Deer, eye + ahead * 2.5 + Vec3::NEG_Y);
        deer.id = 7;
        sim.entities.animals = vec![deer].into();
        let found = |sim: &Sim| (sim.animal_in_reach(), sim.victim_in_reach());
        let hit = Some(Who::Animal(sim.entities.animals[0].id));
        assert_eq!(found(&sim), (Some(0), hit));
        for (away, clicked) in [(1.0, None), (6.0, Some(0))] {
            let at = eye + ahead * away + Vec3::NEG_Y * 0.1;
            sim.entities.sleds = vec![crate::Sled::at(at, std::f32::consts::FRAC_PI_2)].into();
            assert_eq!(found(&sim), (clicked, hit), "a sled {away} away");
            sim.entities.sleds.clear();
            let hull = Section { width: 1, hull: Some(Hull::Wood), ..Section::default() };
            sim.entities.boats =
                vec![Boat { sections: vec![hull; 3], ..Boat::at(at, std::f32::consts::FRAC_PI_2) }].into();
            assert_eq!(found(&sim), (clicked, hit), "a boat {away} away");
            sim.entities.boats.clear();
        }
    }

    /// What's told once an animal dies of something, and a tick passes.
    fn told(tame: bool, name: &str, dies: impl Fn(&mut Sim, &mut Animal)) -> Vec<String> {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        let at = sim.world.prepare(0, 0);
        let mut deer = Animal::at(Kind::Deer, at);
        (deer.life.tame, deer.asleep) = (tame, true);
        sim.entities.animals = vec![deer].into();
        if !name.is_empty() {
            sim.give_name(0, name);
        }
        let mut all = std::mem::take(&mut sim.entities.animals);
        dies(&mut sim, &mut all[0]);
        assert!(all[0].is_dead());
        sim.entities.animals = all;
        (0..3).for_each(|_| sim.tick(&Input::default()));
        std::mem::take(&mut sim.to_say)
    }

    #[test]
    fn everyone_is_told_once_what_a_tame_animal_died_of() {
        let bear = |sim: &mut Sim, deer: &mut Animal| {
            let bear = Actor::Thrown(Biter::of(&Animal::at(Kind::Bear, deer.pos)));
            sim.turn().hurt(bear, deer, Harm::bite(1000.0, Vec3::ZERO));
        };
        let falls = |sim: &mut Sim, deer: &mut Animal| {
            sim.turn().hurt(Actor::Hazard(Hazard::Fall), deer, Harm::new(1000.0, None));
        };
        let starves = |sim: &mut Sim, deer: &mut Animal| sim.turn().drain(Hazard::Hunger, deer, 1000.0);
        let player = |sim: &mut Sim, deer: &mut Animal| {
            let by = Actor::Player(sim.entities.me.id);
            let harm = Harm::weapon(1000.0, deer.pos, Vec3::X);
            sim.turn().hurt(by, deer, harm);
        };
        assert_eq!(told(true, "", bear), ["A bear killed a tame deer."]);
        assert_eq!(told(true, "Bella", falls), ["Bella fell to their death."]);
        assert_eq!(told(true, "Bella", starves), ["Bella starved."]);
        assert_eq!(told(true, "Bella", player), ["Someone killed Bella."]);
        assert!(told(true, "", player).is_empty(), "it was kept to be eaten");
        assert!(told(false, "", bear).is_empty(), "it's wild");
    }

    #[test]
    fn what_wears_an_animal_down_kills_it_without_a_sound() {
        let mut sim = made::sim(1, 1);
        let mut heard = |hazard: Hazard| {
            let mut wolf = Animal::at(Kind::Wolf, Vec3::ZERO);
            sim.noises.clear();
            sim.turn().drain(hazard, &mut wolf, 1000.0);
            assert!(wolf.is_dead() && wolf.died_of == Some((hazard.into(), None)));
            !sim.noises.is_empty()
        };
        assert_eq!(
            [Hazard::Cold, Hazard::Hunger, Hazard::Age, Hazard::Fire].map(&mut heard),
            [false, false, false, true]
        );
    }

    #[test]
    fn those_that_starved_die_of_it() {
        let mut sim = made::sim(1, 1);
        sim.entities.animals = vec![Animal::at(Kind::Deer, Vec3::ZERO), Animal::at(Kind::Deer, Vec3::ZERO)].into();
        (sim.entities.animals[0].food, sim.entities.animals[1].food) = (0.0, 0.5);
        sim.waste_away();
        let died_of: Vec<_> = sim.entities.animals.iter().map(|a| a.died_of.as_ref().map(|d| d.0)).collect();
        assert_eq!(died_of, [Some(Hazard::Hunger.into()), None]);
    }

    #[test]
    fn everyone_is_told_once_that_a_tame_animal_is_starving_while_it_can_be_fed() {
        let mut sim = made::sim(1, 1);
        sim.entities.animals = vec![Animal::at(Kind::Deer, Vec3::ZERO), Animal::at(Kind::Deer, Vec3::ZERO)].into();
        sim.entities.animals[0].life.tame = true;
        sim.give_name(0, "Bella");
        let mut told = |food: f32| {
            sim.entities.animals.iter_mut().for_each(|deer| deer.food = food);
            sim.tell_who_starves();
            std::mem::take(&mut sim.to_say)
        };
        let all = [0.3, 0.19, 0.21, 0.19, 0.3, 0.19].map(&mut told);
        let starving = vec!["Bella is starving.".to_string()];
        let none = Vec::new;
        // Not after each bite, and not of the wild one.
        assert_eq!(all, [none(), starving.clone(), none(), none(), none(), starving.clone()]);
        sim.tell_again_who_starves();
        sim.tell_who_starves();
        assert_eq!(sim.to_say, starving, "someone joined");
    }

    /// How much health a deer and the player each lose where `prepare` puts them, in some seconds.
    fn lose(seconds: f32, prepare: impl Fn(&mut Sim, IVec3) -> Point) -> [f32; 2] {
        lose_as(Kind::Deer, seconds, prepare)
    }

    /// The same for another kind of animal.
    fn lose_as(kind: Kind, seconds: f32, prepare: impl Fn(&mut Sim, IVec3) -> Point) -> [f32; 2] {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        let foot = sim.world.prepare(0, 0).floor().as_ivec3();
        let at = prepare(&mut sim, foot);
        let mut animal = Animal::at(kind, at);
        // It stays there.
        (animal.asleep, animal.life.tame) = (true, true);
        let whole = animal.health;
        sim.entities.animals = vec![animal].into();
        (sim.entities.me.player.pos, sim.entities.me.player.previous_pos, sim.entities.me.player.velocity) =
            (at, at, Vec3::ZERO);
        let mut least = whole;
        for _ in 0..(seconds / TICK) as u32 {
            sim.tick(&Input::default());
            least = sim.entities.animals.first().map_or(0.0, |a| least.min(a.health));
        }
        [whole - least, 100.0 - sim.entities.me.player.health]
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

    /// How much health one of a kind and the player each lose in some seconds from the bottom of deep water, which may have a
    /// lid on it.
    fn lose_under_water(kind: Kind, seconds: f32, lid: bool) -> [f32; 2] {
        lose_as(kind, seconds, |sim, foot| {
            for (x, y, z) in (-2_i32..=2).flat_map(|x| (-1..=4).flat_map(move |y| (-2_i32..=2).map(move |z| (x, y, z))))
            {
                if y == 4 && !lid {
                    continue;
                }
                let is_inside = x.abs() < 2 && z.abs() < 2 && (0..4).contains(&y);
                sim.world.set(foot + IVec3::new(x, y, z), if is_inside { Block::Water } else { Block::Stone });
            }
            Point::from(foot.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
        })
    }

    #[test]
    fn players_and_land_animals_drown_alike_but_not_those_that_live_in_water() {
        let breath = vitals::BREATH;
        // In summer, water only chills.
        assert_eq!(lose_under_water(Kind::Deer, breath - 2.0, true), [0.0; 2]);
        let drowned = lose_under_water(Kind::Deer, breath + 3.0, true);
        assert!(drowned.iter().all(|lost| (10.0..45.0).contains(lost)), "{drowned:?}");
        for kind in [Kind::Beaver, Kind::Perch] {
            assert_eq!(lose_under_water(kind, breath + 3.0, true)[0], 0.0, "{kind:?}");
        }
        for kind in [Kind::Hare, Kind::Moose] {
            assert_eq!(lose_under_water(kind, breath + 3.0, false)[0], 0.0, "{kind:?} swims up");
        }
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
            let mut dragon = Animal::at(Kind::IceDragon, sim.entities.me.player.pos + Vec3::NEG_X);
            let deer = Animal::at(Kind::Deer, sim.entities.me.player.pos);
            if fights {
                dragon.anger_at(Who::Player(sim.entities.me.id), sim.entities.me.player.pos, 5.0);
            }
            sim.entities.animals = vec![deer].into();
            (sim.entities.me.player.velocity, sim.entities.animals[0].velocity) = (Vec3::ZERO, Vec3::ZERO);
            for victim in [Who::Animal(sim.entities.animals[0].id), Who::Player(sim.entities.me.id)] {
                sim.turn().hurt(Actor::Animal(&mut dragon), victim, Harm::bite(1.0, Vec3::X * 4.0));
            }
            [sim.entities.animals[0].velocity.x, sim.entities.me.player.velocity.x]
        };
        assert_eq!([shoves(true), shoves(false)], [[4.0; 2], [0.0; 2]]);
    }

    #[test]
    fn bees_sting_the_closest_that_nothing_is_in_the_way_to() {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        let mut hive = Hive::built(sim.entities.me.player.pos.floor().as_ivec3() + IVec3::new(5, 2, 3));
        hive.angry = 5.0;
        sim.hives = vec![hive];
        let mut hare = Animal::at(Kind::Hare, sim.entities.me.player.pos + Vec3::X);
        (hare.asleep, hare.home) = (true, Some(hare.pos.floor().as_ivec3()));
        let deer = Animal::at(Kind::Deer, sim.entities.me.player.pos + Vec3::X * 3.0);
        let cell = deer.middle().floor().as_ivec3();
        sim.entities.animals = vec![deer, hare].into();
        // Who lost health in a while: the player, the deer, and the hare, which is in its burrow.
        let stings = |sim: &mut Sim| {
            sim.entities.me.player.health = 100.0;
            sim.entities.animals[0].health = Kind::Deer.health();
            sim.hives[0].angry = 5.0;
            (0..90).for_each(|_| sim.tick_bees());
            let [deer, hare] = [0, 1].map(|i| &sim.entities.animals[i]).map(|a| a.health < a.kind.health());
            [sim.entities.me.player.health < 100.0, deer, hare]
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
