//! The source of the shader, `shader.wgsl`, after what it has to know of the rest of the game: constants are only ever
//! written down in Rust.

use crate::light;
use crate::sight::Sight;
use crate::smoke::What;
use crate::{cover, far, flow, friends, globe, hud, map, mesh, precipitation, render, shelter, stress, thermal};
use taiga_sim::{chunk, rivers, snow, torus, water, wind};

/// A value as the shader writes it. Whole numbers fit any type of them there.
trait Value {
    fn written(&self) -> String;
}

macro_rules! written {
    ($as:literal: $($type:ty),+) => {
        $(impl Value for $type {
            fn written(&self) -> String {
                format!($as, self)
            }
        })+
    };
}
written!("{}": u8, i32, u32, usize);
// With a point, also if they're whole.
written!("{:?}": f32, f64);

impl Value for [f32; 2] {
    fn written(&self) -> String {
        format!("vec2f({:?}, {:?})", self[0], self[1])
    }
}

impl Value for (u32, u32) {
    fn written(&self) -> String {
        format!("vec2u({}, {})", self.0, self.1)
    }
}

fn constants(samples: u32) -> String {
    let all: &[(&str, &dyn Value)] = &[
        // How many each pixel has.
        ("SAMPLES", &samples),
        ("AROUND", &(torus::AROUND as f32)),
        ("HEIGHT", &chunk::HEIGHT),
        // A chunk, or section, is so many times 2 wide.
        ("CHUNK_BITS", &chunk::SIZE.trailing_zeros()),
        ("RIPPLE_PERIOD", &render::RIPPLE_PERIOD),
        ("WEATHER_SPACING", &render::WEATHER_SPACING),
        ("SNOW_HIDES", &render::SNOW_HIDES),
        ("STORM_HIDES", &render::STORM_HIDES),
        ("HIDDEN_VEIL", &render::HIDDEN_VEIL),
        ("CLOUDS_FAR", &render::CLOUDS_FAR),
        ("DOORS", &render::DOORS),
        ("TORCHES", &friends::TORCHES),
        ("BREAKING", &render::BREAKING),
        ("SHELTER_SIZE", &shelter::SIZE),
        ("COVER_SPACING", &cover::SPACING),
        ("COVER_LOWEST", &cover::LOWEST),
        ("COVER_HEIGHTS", &cover::HEIGHTS),
        ("MAX_COVER", &snow::MAX_COVER),
        ("HUES", &light::HUES),
        ("GUSTS", &wind::WAVES.len()),
        ("GUSTY", &wind::GUSTY),
        ("LULL", &wind::LULL),
        ("GUST", &wind::GUST),
        ("SWAYS", &mesh::SWAYS),
        ("SWINGS", &mesh::SWINGS),
        // Of the kinds of `precipitation`, those before this are snow.
        ("RAINS", &precipitation::RAIN.start),
        ("SPLASHES", &precipitation::SPLASHES),
        ("FALL_KINDS", &precipitation::ALL_KINDS),
        ("FALL_PACES", &precipitation::PACES),
        ("FALL_NUMBERS", &precipitation::NUMBERS),
        ("FLOW_SIZE", &flow::SIZE),
        ("FLOW_STEPS", &water::STEPS),
        ("FASTEST", &water::FASTEST),
        ("ICE_THIN", &far::ICE_THIN),
        ("ICE_CARRIES", &far::ICE_CARRIES),
        ("ICE_THICK", &far::ICE_THICK),
        ("WATER_SIDE", &far::WATER_SIDE),
        ("SHALLOW", &far::SHALLOW),
        ("STANDS", &rivers::STANDS),
        ("TURNS", &far::TURNS),
        ("ROCK_SIDE", &far::ROCK_SIDE),
        ("LAVA", &far::LAVA),
        ("TREE_SIDE", &far::TREE_SIDE),
        ("THERMAL", &(Sight::Thermal as i32)),
        ("STRESS", &(Sight::Stress as i32)),
        ("FLOW", &(Sight::Flow as i32)),
        ("THERMAL_SECTIONS", &thermal::SECTIONS),
        ("STRESS_CHUNKS", &stress::CHUNKS),
        ("FIRE", &thermal::FIRE),
        ("PUFF_STEAM", &(What::Steam as i32)),
        ("PUFF_COLD", &(What::Cold as i32)),
        ("HUD_OUTLINE", &hud::OUTLINE),
        ("HUD_MAP", &hud::MAP),
        ("MAP_SIZE", &(map::WIDTH as u32, map::HEIGHT as u32)),
        ("HUD_SHAPE", &hud::SHAPE),
        ("GLOBE_GRID", &globe::GRID),
    ];
    all.iter().map(|(name, value)| format!("const {name} = {};\n", value.written())).collect()
}

/// All of it, for a picture with so many samples in each pixel.
pub fn source(samples: u32) -> String {
    let depths = if samples == 1 { "texture_depth_2d" } else { "texture_depth_multisampled_2d" };
    format!("{}alias Depths = {depths};\n{}", constants(samples), include_str!("shader.wgsl"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::naga::front::wgsl;
    use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};

    #[test]
    fn it_compiles() {
        for samples in [1, 4] {
            let source = source(samples);
            let module = wgsl::parse_str(&source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
            let result = Validator::new(ValidationFlags::all(), Capabilities::all()).validate(&module);
            result.unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
        }
    }

    #[test]
    fn it_uses_every_constant() {
        let shader = include_str!("shader.wgsl");
        let words: Vec<_> = shader.split(|c: char| !c.is_alphanumeric() && c != '_').collect();
        for line in constants(1).lines() {
            let name = line.split(' ').nth(1).unwrap();
            assert!(words.contains(&name), "{name} isn't used");
        }
    }
}
