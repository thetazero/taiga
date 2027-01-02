//! What there is to die of, and what players are told of it.

use crate::animals::Kind;
use crate::damage::Damage;
use serde::{Deserialize, Serialize};

macro_rules! hazards {
    ($($(#[$doc:meta])* $hazard:ident = $damage:ident, $told:literal;)*) => {
        /// What can hurt someone that's neither a player nor an animal that they'd know.
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
        pub enum Hazard {
            $($(#[$doc])* $hazard,)*
        }

        impl Hazard {
            fn told(self) -> &'static str {
                match self { $(Self::$hazard => $told,)* }
            }

            pub(crate) fn damage(self) -> Damage {
                match self { $(Self::$hazard => Damage::$damage,)* }
            }
        }
    };
}

hazards! {
    // Whether armor helps, and what those who die of it are told.
    Cold = Pure, "You froze to death.";
    Hunger = Pure, "You starved.";
    Fire = Pure, "You burned to death.";
    Smoke = Pure, "You choked on smoke.";
    /// Their head is in a block.
    Buried = Pure, "You suffocated.";
    Water = Pure, "You drowned.";
    Fall = Pure, "You fell to your death.";
    /// On skis.
    Crash = Physical, "You skied into something.";
    FallingBlock = Physical, "You were crushed.";
    Bees = Physical, "Bees stung you to death.";
    // Only animals die of these.
    Age = Pure, "You died of old age.";
    /// What's made of ice or snow.
    Melting = Pure, "You melted.";
    /// Those that live in caves can't stand it.
    Sun = Pure, "You died in the sun.";
    /// Fish out of water.
    Air = Pure, "You died out of the water.";
    /// Pulled out by a rod.
    Hook = Pure, "You were caught.";
    /// An op had them die.
    Command = Pure, "You were struck down.";
}

/// What someone died of. Worlds are saved with it, by its name.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Death {
    Hazard(Hazard),
    Animal(Kind),
    /// Another one.
    Player,
    OwnWeapon,
    /// Nobody knows.
    Unknown,
}

impl From<Hazard> for Death {
    fn from(hazard: Hazard) -> Self {
        Self::Hazard(hazard)
    }
}

impl Death {
    /// What those who die of it are told, if it isn't known what the player is called who killed them.
    pub fn told(self) -> String {
        match self {
            Self::Hazard(hazard) => hazard.told().into(),
            // They hunt in packs.
            Self::Animal(Kind::Wolf) => "Wolves killed you.".into(),
            Self::Animal(kind) => {
                let name = kind.name();
                let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) { "An" } else { "A" };
                format!("{article} {name} killed you.")
            }
            Self::Player => "Another player killed you.".into(),
            Self::OwnWeapon => "You died of your own weapon.".into(),
            Self::Unknown => "You died.".into(),
        }
    }

    pub(crate) fn damage(self) -> Damage {
        if let Self::Hazard(hazard) = self { hazard.damage() } else { Damage::Physical }
    }

    /// Whether they notice at once that this hurts them. The others creep up on them.
    pub(crate) fn is_felt(self) -> bool {
        !matches!(
            self,
            Self::Hazard(Hazard::Cold | Hazard::Hunger | Hazard::Age | Hazard::Melting | Hazard::Sun | Hazard::Air)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_animal_is_called_what_it_is() {
        let told = [Kind::Wolf, Kind::IceDragon, Kind::Beetle].map(|kind| Death::Animal(kind).told());
        assert_eq!(told, ["Wolves killed you.", "An ice dragon killed you.", "A giant beetle killed you."]);
    }

    #[test]
    fn cold_and_hunger_are_not_felt_at_once() {
        let felt =
            [Hazard::Cold, Hazard::Hunger, Hazard::Fire, Hazard::Fall].map(|hazard| Death::from(hazard).is_felt());
        assert_eq!(felt, [false, false, true, true]);
    }
}
