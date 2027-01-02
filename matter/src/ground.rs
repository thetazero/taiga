//! What the ground is made of, and what can be dug and rooted in.

use crate::Block;

impl Block {
    /// Any of the rocks that the ground is made of. What's true of stone is true of all.
    pub fn is_stone(self) -> bool {
        matches!(
            self,
            Block::Stone
                | Block::Granite
                | Block::Slate
                | Block::Limestone
                | Block::Basalt
                | Block::Scoria
                | Block::Obsidian
        )
    }

    /// How much water soil holds, and how much food is in it. Anything else is rock, or nothing.
    pub fn feeds(self) -> Option<(f32, f32)> {
        Some(match self.earth() {
            Some(Block::Sand) => (0.2, 0.2),
            Some(Block::DarkEarth) => (0.6, 1.0),
            Some(_) => (0.5, 0.5),
            None => match self {
                Block::Clay => (0.9, 0.4),
                Block::Mud => (0.8, 0.5),
                Block::Peat | Block::BogMoss => (1.0, 0.1),
                Block::Gravel | Block::BlackSand => (0.2, 0.1),
                _ => return None,
            },
        })
    }

    /// Whether it's ground that burrows are dug in. Fields aren't, nor is black sand, where nothing lives.
    pub fn is_diggable(self) -> bool {
        use Block::*;
        (self.earth().is_some() && !self.is_tilled()) || matches!(self, BogMoss | Peat | Mud | Clay | Gravel)
    }

    /// What it is once it's dug, if burrows are dug in it.
    pub fn loosened(self) -> Option<Self> {
        let loose = match self {
            Block::BogMoss | Block::Peat => Block::Mud,
            _ => self.earth().unwrap_or(self),
        };
        self.is_diggable().then_some(loose)
    }

    /// If it's what animals dug out of a burrow: what it is, and whether it's the heap, not what's strewn around it.
    pub fn dug_out(self) -> Option<(Self, bool)> {
        use Block::*;
        Some(match self {
            Mound => (Dirt, true),
            LooseDirt => (Dirt, false),
            DarkEarthMound => (DarkEarth, true),
            LooseDarkEarth => (DarkEarth, false),
            SandMound => (Sand, true),
            LooseSand => (Sand, false),
            MudMound => (Mud, true),
            LooseMud => (Mud, false),
            ClayMound => (Clay, true),
            LooseClay => (Clay, false),
            GravelMound => (Gravel, true),
            LooseGravel => (Gravel, false),
            _ => return None,
        })
    }

    /// What lies outside a burrow of ground that was dug, as a heap or strewn around it.
    pub fn heaped(self, is_heap: bool) -> Self {
        use Block::*;
        let (heap, strewn) = match self.loosened() {
            Some(DarkEarth) => (DarkEarthMound, LooseDarkEarth),
            Some(Sand) => (SandMound, LooseSand),
            Some(Mud) => (MudMound, LooseMud),
            Some(Clay) => (ClayMound, LooseClay),
            Some(Gravel) => (GravelMound, LooseGravel),
            _ => (Mound, LooseDirt),
        };
        if is_heap { heap } else { strewn }
    }

    /// Whether it's ground from a burrow.
    pub fn is_dug_out(self) -> bool {
        self.dug_out().is_some()
    }

    /// Whether it's a heap of that.
    pub fn is_mound(self) -> bool {
        self.dug_out().is_some_and(|(_, is_heap)| is_heap)
    }

    /// Whether it's only a little of that.
    pub fn is_strewn(self) -> bool {
        self.dug_out().is_some_and(|(_, is_heap)| !is_heap)
    }

    /// Whether it's only snow, and nobody packed it.
    pub fn is_loose_snow(self) -> bool {
        self.is_snow() && self.snow().is_some_and(|(_, packed)| !packed)
    }
}

#[cfg(test)]
mod tests {
    use crate::digging::drops;
    use crate::{Block, Item};
    use glam::IVec3;

    #[test]
    fn heaps_from_burrows_give_what_the_ground_would() {
        for &ground in Block::ALL.iter().filter(|b| b.is_diggable()) {
            for is_heap in [true, false] {
                let heaped = ground.heaped(is_heap);
                assert_eq!(heaped.dug_out(), ground.loosened().map(|loose| (loose, is_heap)), "{ground:?}");
                assert_eq!(drops(heaped, IVec3::ZERO, 0), drops(ground, IVec3::ZERO, 0), "{ground:?}");
            }
        }
        assert_eq!(drops(Block::LushGrass.heaped(true), IVec3::ZERO, 0), [(Item::Block(Block::DarkEarth), 1)]);
    }
}
