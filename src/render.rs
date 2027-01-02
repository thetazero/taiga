//! Draws the simulation. Only ever reads it.

use crate::bees;
use crate::boats;
use crate::chat::Chat;
use crate::cold::{Cold, Glow};
use crate::cover;
use crate::debug::{self, Debug};
use crate::dragons;
use crate::far::{self, Far};
use crate::feel::{self, Feel};
use crate::flames;
use crate::flow::{self, Flow};
use crate::friends;
use crate::globe;
use crate::gpu_times::GpuTimes;
use crate::graphics::Graphics;
use crate::hud;
use crate::light::{self, Level, Lights};
use crate::map::{self, Cartographer};
use crate::menu::Menu;
use crate::mesh::{FACES, Mesh, Neighborhood, Vertex};
use crate::needs;
use crate::perspective::{Perspective, Viewpoint};
use crate::precipitation::{self, Precipitation};
use crate::rooms;
use crate::roster;
use crate::settings::Settings;
use crate::shader;
use crate::shelter::Shelter;
use crate::sight::Sight;
use crate::signs;
use crate::sky::{self, Sky};
use crate::sleds;
use crate::smoke;
use crate::stress::Stress;
use crate::textures;
use crate::thermal::Thermal;
use crate::turning;
use crate::workers::Workers;
use crate::{animals, crates, drops, falling, fishing, hand};
use glam::{DVec2, IVec2, IVec3, Mat4, Vec2, Vec3, Vec3Swizzles, Vec4};
use half::f16;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;
use taiga_sim::changes::LogReader;
use taiga_sim::chunk::{HEIGHT, SIZE};
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::hitboxes::Hitbox;
use taiga_sim::news::{Answer, Question};
use taiga_sim::noise::smoothstep;
use taiga_sim::places::same;
use taiga_sim::torus::{closest, near, off};
use taiga_sim::wind::{self, Leaf};
use taiga_sim::{Animal, Block, ChunkPos, Client, Flat, Land, Point, Sim, Someone, TICK, World, climate};
use wgpu::util::DeviceExt;

/// How the player's hands are seen, in degrees, whatever the field of view is.
const HANDS_FIELD_OF_VIEW: f32 = 70.0;
/// With low graphics, how many chunks from the player the far view starts, at most, with a margin of 3.
const LOW_RADIUS: i32 = 10;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The shader gets the weather at this many places along x and z, this many blocks apart. They reach
/// as far as clouds are seen, or those farther out would change at once when the places move along with the eye.
const WEATHER_SIZE: usize = 22;
pub const WEATHER_SPACING: f32 = 256.0;
/// How much darker it gets under clouds, and in a storm besides.
const CLOUDS_DARKEN: f32 = 0.2;
const STORM_DARKENS: f32 = 0.2;
/// And in the strongest storms.
const SEVERITY_DARKENS: f32 = 0.2;
/// How much more the snow of a mild storm hides in the strongest.
const SEVERITY_VEIL: f32 = 4.0;
/// How much the snow of a block of air hides, and that of the strongest storm besides.
pub const SNOW_HIDES: f32 = 0.009;
pub const STORM_HIDES: f32 = 0.14;
/// How much of those it takes for nothing to be seen anymore: a bit more than `HIDDEN_VEIL`.
const HIDDEN: f32 = 5.5;
/// How much snow or rain has to hide for the shader not to draw what's behind it, 0 to 1.
pub const HIDDEN_VEIL: f32 = 0.995;
/// How far off clouds are seen, in blocks.
pub const CLOUDS_FAR: f32 = 2400.0;
/// How many places between the eye and another tell how much is hidden on the way there.
const WEATHER_STEPS: usize = 8;
/// How much of what snow would hide, rain does.
const RAIN_VEIL: f32 = 0.4;
/// Seconds until the ripples on water repeat.
pub const RIPPLE_PERIOD: f64 = 64.0;
/// What's behind a whole world.
const SPACE: wgpu::Color = wgpu::Color { r: 0.004, g: 0.006, b: 0.011, a: 1.0 };
/// The most doors that swing at once.
pub const DOORS: usize = 16;
/// The most blocks that are shown partly broken at once.
pub const BREAKING: usize = 8;
const MESH_THREADS: usize = 4;
/// How many chunks may be asked for at once. They're made in that order, so what the player does waits for those before it,
/// but the threads shouldn't run out before the next frame.
const MAX_MESHING: usize = 3 * MESH_THREADS;
/// How many of those may be drawn anew, so that there's always room for land that isn't drawn yet.
const MAX_ANEW: usize = 2 * MESH_THREADS;
/// How long changes in a chunk that isn't near add up before it's drawn anew once more, in seconds.
const ADD_UP: f32 = 0.5;
/// How much farther chunks may be shown each second, in blocks, so that the change is gradual.
const NEAR_GROWTH: f32 = 120.0;

/// How many samples each pixel has, for edges to be smooth.
fn samples(low: bool) -> u32 {
    if low { 1 } else { 4 }
}

pub fn open_gpu(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface>,
) -> (wgpu::Adapter, wgpu::Device, wgpu::Queue) {
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: surface,
        ..Default::default()
    }))
    .expect("no usable GPU");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: adapter.features() & GpuTimes::FEATURES,
        // There are more than the 256 of the defaults, which any GPU for desktops has room for.
        required_limits: wgpu::Limits { max_texture_array_layers: textures::LAYER_COUNT, ..Default::default() },
        ..Default::default()
    }))
    .expect("couldn't use the GPU");
    (adapter, device, queue)
}

/// What the eye is in, as the shader knows it.
#[derive(Clone, Copy, PartialEq)]
pub enum Medium {
    Air,
    Water,
    /// Loose snow, which hides nearly all.
    Snow,
}

impl Medium {
    fn at(world: &World, eye: Vec3) -> Self {
        match () {
            _ if world.is_in_water(eye) => Self::Water,
            _ if world.is_in_loose_snow(eye.into()) => Self::Snow,
            _ => Self::Air,
        }
    }
}

pub struct Camera {
    /// How what happens moves the view.
    felt: feel::View,
    /// It goes on past the seam of the world, or patterns that go by where they are, like clouds, would change there.
    pub eye: Vec3,
    from: Viewpoint,
    pub medium: Medium,
    pub sky: Sky,
    /// The color of daylight, or at night, of what there is instead.
    pub daylight: Vec3,
    /// How much daylight there is where the eye is, 0 to 1.
    pub outdoors: f32,
    /// How thick the snow or rain in the air is, 0 to 1.
    pub veil: f32,
    /// How overcast it is, 0 to 1.
    pub clouds: f32,
    pub shelter: Shelter,
    /// The temperature outdoors.
    pub temperature: f32,
    pub weather: WeatherMap,
    /// How much leaves have turned, 0 to 1.
    pub leaf_turn: f32,
    /// How much of their leaves birches and larches have dropped, 0 to 1.
    pub bareness: f32,
    /// How far along the ripples on water are, in seconds.
    pub ripple_time: f32,
    pub cold: Cold,
    /// Which way and how hard the wind blows, on average, and the waves that gusts are made of.
    pub wind: Vec2,
    pub gusts: [[f32; 4]; 5],
    /// Doors that the wind has swung.
    pub doors: Vec<Leaf>,
    pub precipitation: Precipitation,
    pub flames: Vec<Vertex>,
    pub smoke: Vec<Vertex>,
    /// How thick smoke is where the eye is, 0 to 1, and how much light there is.
    pub in_smoke: f32,
    pub light: Level,
    /// Where torches and pale lanterns in hands are, from the eye, and how bright: see `friends::torches`.
    pub torches: [Vec4; friends::TORCHES],
    /// Other players, animals, and what those throw.
    pub creatures: Vec<Vertex>,
    /// What other players are called, over their heads.
    pub names: Vec<(Vec3, hud::Tag)>,
    /// Where things can be hit, and what of animals bumps into blocks, if that's shown.
    pub hitboxes: Vec<(Hitbox, hud::Color)>,
    /// What's in crates, and lying around, sleds, boats, lines, what turns, sparks, trees that are falling, and bees.
    pub items: Vec<Vertex>,
    /// What keeps water from being seen inside of boats.
    pub lids: Vec<Vertex>,
    /// The player's arms, and what's in their hands, as seen from the eye.
    pub hand: Vec<Vertex>,
}

impl Camera {
    /// What the player sees, `t` (0 to 1) of the way from the last tick to this one. `playing` is whether they're
    /// in the world, rather than its being only the view behind a menu. `flow` is what's known of the water around, and
    /// `from` is as of `Renderer::here`. The size of the window is in pixels.
    pub fn of_player(
        sim: &Sim,
        lights: &Lights,
        flow: &Flow,
        from: Vec3,
        field_of_view: f32,
        perspective: Perspective,
        t: f32,
        playing: bool,
        window: (u32, u32),
    ) -> Self {
        let wider = (field_of_view / 2.0).to_radians().tan() / (HANDS_FIELD_OF_VIEW / 2.0).to_radians().tan();
        let view = Viewpoint::new(sim, perspective, wider, t);
        let seen_from = view.eye;
        let looked_at = sim.tame_looked_at().filter(|_| playing && view.is_aimed() && sim.is_up());
        let screen = needs::Screen::new(&view, field_of_view, window, looked_at);
        let eye = going_on(from, seen_from);
        let mut cold = Cold::of_player(sim, t);
        if !view.is_first() {
            // It's right in front of their own eyes.
            cold.breath = 0.0;
        }
        let medium = Medium::at(&sim.world, eye);
        let p = eye.floor().as_ivec3();
        let weather = sim.weather();
        let here = weather.at(climate::under_clouds(sim.entities.me.player.pos.raw()));
        // Over the clouds, it's always clear.
        let under = sky::under_clouds(eye.y);
        let clouds = here.clouds * under;
        let sky = Sky::at(sim.world.aurora(), sim.time + f64::from(t * TICK), clouds);
        Self {
            felt: feel::View::default(),
            eye,
            medium,
            daylight: sky.light
                * (1.0
                    - CLOUDS_DARKEN * clouds
                    - (STORM_DARKENS * here.storm + SEVERITY_DARKENS * here.severity) * under),
            sky,
            // In loose snow, it's what comes in from over it.
            outdoors: lights.at(eye + (sim.world.over_loose_snow(p) - p).as_vec3()).sky,
            veil: veil(&here) * under,
            clouds,
            shelter: Shelter::around(sim, p),
            temperature: weather.outdoors(eye),
            weather: WeatherMap::around(&weather, eye, sim.drifted(t).clouds),
            bareness: climate::bareness(sim.time, eye.z),
            leaf_turn: climate::leaf_turn(sim.time, eye.z),
            ripple_time: ((sim.time + f64::from(t * TICK)) % RIPPLE_PERIOD) as f32,
            cold,
            wind: here.way * here.wind,
            gusts: wind::waves(sim.time + f64::from(t * TICK), here.way),
            doors: sim.swung_doors(t),
            precipitation: Precipitation::around(sim, lights, eye, t, medium != Medium::Air),
            flames: flames::paint(sim, &view, t),
            smoke: smoke::paint(sim, lights, &flow.warm, &view, t),
            in_smoke: sim.world.smoke_at(p),
            light: lights.at(eye),
            torches: friends::torches(sim, seen_from, playing, t),
            creatures: [friends::paint(sim, lights, &view, t), dragons::bolts(sim, lights, t)].concat(),
            names: friends::names(sim, seen_from, t)
                .into_iter()
                .map(|(from_eye, name)| (from_eye, hud::Tag::Name(name)))
                .chain(if playing { needs::tags(sim, &screen, t) } else { Vec::new() })
                .map(|(from_eye, tag)| (eye + from_eye, tag))
                .collect(),
            hitboxes: Vec::new(),
            items: [
                crates::paint(sim, lights, seen_from),
                signs::paint(sim, lights, seen_from),
                drops::paint(sim, lights, seen_from, t),
                sleds::paint(sim, lights, seen_from, t),
                if playing && view.is_first() { fishing::paint(sim, lights, &view, t) } else { Vec::new() },
                friends::lines(sim, lights, view.shows_player, t),
                boats::paint(sim, lights, seen_from, t),
                turning::paint(sim, lights, seen_from, t),
                flames::sparks(sim, seen_from, t),
                falling::paint(sim, lights, seen_from, t),
                bees::paint(sim, lights, seen_from, t),
                if playing { needs::paint(sim, lights, &screen, t) } else { Vec::new() },
            ]
            .concat(),
            lids: boats::lids(sim, seen_from, t),
            hand: Vec::new(),
            from: view,
        }
    }

    /// Whether snow or rain hides all of what's in a box.
    fn is_hidden(&self, (min, max): (Vec3, Vec3)) -> bool {
        // Not from the dark, where things show however much it snows outside: see `add_fog` in the shader.
        if self.outdoors < 0.5 || self.medium != Medium::Air || self.eye.y > climate::CLOUDS.start {
            return false;
        }
        // There's none on the way through what's indoors.
        let indoors = (self.shelter.to - self.shelter.from).as_vec3().length();
        let nearest = self.eye.clamp(min, max);
        self.weather.hides(nearest, (nearest - self.eye).with_y(0.0).length() - indoors)
    }

    /// From the world to the screen.
    fn view(&self, field_of_view: f32, aspect: f32) -> View {
        // Depth is 1 up close and 0 infinitely far, which keeps it precise in the distance.
        let field_of_view = self.felt.widened(field_of_view).to_radians();
        let projection = glam::camera::rh::proj::directx::perspective_infinite_reverse(field_of_view, aspect, 0.05);
        let turn = self.felt.turned() * glam::camera::rh::view::look_to_mat4(Vec3::ZERO, self.from.direction, Vec3::Y);
        let from_eye = projection * turn * self.felt.sunk();
        View {
            view_proj: from_eye * Mat4::from_translation(-self.eye),
            from_eye,
            unproject: (projection * turn).inverse(),
        }
    }
}

/// How thick the snow or rain in the air is, 0 to 1.
fn veil(weather: &climate::Local) -> f32 {
    weather.snowfall + RAIN_VEIL * weather.rain
}

/// The weather around the eye.
pub struct WeatherMap {
    corner: Vec3,
    /// How far clouds have drifted, in blocks, along x and z.
    drift: Vec2,
    /// How cloudy it is, how thick snow or rain is, how much a storm hides, and how dark the clouds are, each 0 to 1. The
    /// second and third are the average from the eye to there, so that the shader needs only one place to know how much is
    /// hidden on the way to it.
    places: [[Vec4; WEATHER_SIZE]; WEATHER_SIZE],
}

impl WeatherMap {
    fn around(weather: &taiga_sim::Weather, eye: Vec3, drifted: DVec2) -> Self {
        let corner = (eye / WEATHER_SPACING).floor() * WEATHER_SPACING
            - Vec3::splat((WEATHER_SIZE / 2 - 1) as f32 * WEATHER_SPACING);
        let at = |x: usize, z: usize| {
            let p = corner + Vec3::new(x as f32, 0.0, z as f32) * WEATHER_SPACING;
            let there = weather.at(climate::under_clouds(p.with_y(eye.y)));
            let dark = smoothstep(0.0, 1.0, there.precipitation);
            let storm = (there.storm + (SEVERITY_VEIL - 1.0) * there.severity) / SEVERITY_VEIL;
            Vec4::new(there.clouds, veil(&there), storm, dark)
        };
        let there: [[Vec4; WEATHER_SIZE]; WEATHER_SIZE] = std::array::from_fn(|z| std::array::from_fn(|x| at(x, z)));
        let from = (eye - corner).xz() / WEATHER_SPACING;
        let averaged = |x: usize, z: usize| {
            let way = Vec2::new(x as f32, z as f32) - from;
            let steps = (0..WEATHER_STEPS).map(|i| (i as f32 + 0.5) / WEATHER_STEPS as f32);
            let average = steps.map(|part| between(&there, from + way * part)).sum::<Vec4>() / WEATHER_STEPS as f32;
            Vec4::new(there[z][x].x, average.y, average.z, there[z][x].w)
        };
        let places = std::array::from_fn(|z| std::array::from_fn(|x| averaged(x, z)));
        Self { corner, drift: drifted.as_vec2(), places }
    }

    /// Whether snow or rain hides everything that's this far away or farther, in the direction of a place. The shader works
    /// it out the same way, see `snow_veil`.
    fn hides(&self, place: Vec3, distance: f32) -> bool {
        let there = between(&self.places, (place - self.corner).xz() / WEATHER_SPACING);
        (there.y * SNOW_HIDES + there.z * STORM_HIDES) * distance > HIDDEN
    }
}

/// What it's like between four places, as the shader does it.
fn between(places: &[[Vec4; WEATHER_SIZE]; WEATHER_SIZE], at: Vec2) -> Vec4 {
    let at = at.clamp(Vec2::ZERO, Vec2::splat(WEATHER_SIZE as f32 - 1.001));
    let (x, z, part) = (at.x as usize, at.y as usize, at.fract());
    let row = |z: usize| places[z][x].lerp(places[z][x + 1], part.x);
    row(z).lerp(row(z + 1), part.y)
}

struct View {
    view_proj: Mat4,
    /// The same, from where something is as seen from the eye. Far from the middle of the world, that's more precise.
    from_eye: Mat4,
    unproject: Mat4,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: Mat4,
    unproject: Mat4,
    eye: Vec3,
    near_distance: f32,
    medium: u32,
    far_distance: f32,
    /// Embers, and molten metal in the upper half.
    glowing_layers: u32,
    outdoors: f32,
    daylight: Vec4,
    /// Ripple time, how bare trees far away are, the texture of the leaves of larches, and how far up and down hands are seen.
    ripples_and_leaves: Vec4,
    /// How many blocks are being broken, and the textures of cracks, of springs, and of saplings that shed their leaves.
    breaking_layers: [u32; 4],
    /// The blocks that are being broken, and how far along that is.
    breaking: [Vec4; BREAKING],
    /// The texture of each that crumbles.
    crumbling: [[u32; 4]; BREAKING],
    /// Frost, glow, and the screen's size.
    cold: Vec4,
    /// The breath, how far along it is, and how much smoke and firelight there is where the eye is.
    breath: Vec4,
    /// How much leaves have turned, the texture that does, whether it rains or snows anywhere, and clouds.
    season: Vec4,
    /// Where the weather starts along x and z, and how far clouds have drifted.
    weather_corner: Vec4,
    /// Where the far view's snow starts along x and z, and the texture of thin ice.
    cover_corner: Vec4,
    /// The section that thermal vision or the stress view is around, and then the number of the `Sight`.
    sight: [i32; 4],
    /// How many pixels of the picture of the land a whole world is, and what's shown where it isn't known: see `globe::Picture`.
    globe: [IVec2; 2],
    globe_unknown: Vec4,
    /// The temperature outdoors, and the height above which it gets colder.
    outdoor_heat: Vec4,
    torches: [Vec4; friends::TORCHES],
    /// Which way the sun is, and how strong a sunrise or sunset is.
    sun: Vec4,
    /// Which way the moon is, and how well stars are seen.
    moon: Vec4,
    /// The axis that stars turn around, and how far they have.
    pole: Vec4,
    /// The color of a clear sky, low and high, and which way the sun is along x and z.
    horizon: Vec4,
    zenith: Vec4,
    /// The color of a sunrise or sunset, and how much pale light there is where the eye is.
    glow: Vec4,
    /// How bright northern lights are, how far along they are, and from where up to where clouds are.
    aurora: Vec4,
    /// How hard the wind blows, on average, how many of `doors` there are, and how hard it blows along x and z.
    wind: Vec4,
    gusts: [[f32; 4]; 5],
    /// Doors that the wind has swung: their lower cell and how many cells high they are, then where their hinges are,
    /// along x and z, and how far they're turned.
    doors: [[Vec4; 2]; DOORS],
    /// As in `Precipitation`.
    fallen: [[Vec4; 4]; 5],
    falls: [Vec4; 5],
    ground_corner: Vec4,
    /// Where `sheltered` starts, and from where up to where, from there, there's something in it.
    shelter_corner: Vec4,
    shelter_from: Vec4,
    shelter_to: Vec4,
    /// The cells that are indoors, as in `Shelter`.
    sheltered: [[u32; 4]; 256],
}

#[derive(Default)]
struct ChunkBuffers {
    solid: Option<Faces>,
    water: Option<Faces>,
}

struct Faces {
    vertices: wgpu::Buffer,
    count: u32,
}

/// A tile of the far view, and how many of its faces face each way.
struct FarTile {
    faces: Faces,
    counts: [u32; FACES.len()],
}

/// A block that's being broken.
#[derive(Clone, PartialEq, Debug)]
struct Breaking {
    pos: IVec3,
    block: Block,
    /// The texture that crumbles, if it doesn't crack.
    crumbling: Option<u16>,
    /// 0 to 1.
    progress: f32,
}

impl Breaking {
    /// What someone breaks, if they do.
    fn by(someone: &Someone, world: &World) -> Option<Self> {
        let (pos, progress) = someone.hands.digging().filter(|_| someone.is_up)?;
        let block = world.at(pos)?;
        let above = world.at(pos + IVec3::Y).unwrap_or(Block::Air);
        Some(Self { pos, block, crumbling: textures::crumbling(block, above), progress })
    }
}

/// Which blocks are shown partly broken: the closest to the eye. `broken` are those that aren't there anymore, but still drawn.
/// Of those that several dig, it's how far along the first to be through is.
fn shown_breaking(broken: Vec<Breaking>, mut dug: Vec<Breaking>, eye: IVec3) -> Vec<Breaking> {
    dug.sort_by(|a, b| b.progress.total_cmp(&a.progress));
    let mut shown = broken;
    for b in dug {
        if !shown.iter().any(|s| same(s.pos, b.pos)) {
            shown.push(b);
        }
    }
    shown.sort_by_key(|b| off(b.pos, eye).length_squared());
    shown.truncate(BREAKING);
    shown
}

type MeshRequest = (ChunkPos, Box<Neighborhood>);
type Meshing = Workers<MeshRequest, Mesh>;

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    size: (u32, u32),
    /// With low graphics, there's none: it's drawn straight to where it's wanted.
    color: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
    globals: wgpu::Buffer,
    weather: wgpu::Texture,
    ground: wgpu::Texture,
    cover_texture: wgpu::Texture,
    /// Where the player is, counted on from where they were, also past the seam of the world.
    here: Vec3,
    pub sight: Sight,
    pub perspective: Perspective,
    pub debug: Debug,
    pub graphics: Graphics,
    /// Whether to show who's on the server.
    pub lists_players: bool,
    thermal: Thermal,
    stress: Stress,
    /// What thermal vision shows of a room.
    room: Vec<far::Vertex>,
    flow_texture: wgpu::Texture,
    pub flow: Flow,
    map_texture: wgpu::Texture,
    /// Rows that are on their way there, with how many of them are, and what that has a picture of.
    land: Option<(Arc<map::Rows>, usize)>,
    land_of: Option<map::Drawn>,
    cartographer: Cartographer,
    bind_group: wgpu::BindGroup,
    /// For water to know how far behind it things are, and for outlines to know what hides them.
    depth_bind_group: wgpu::BindGroup,
    layout: wgpu::BindGroupLayout,
    pipelines: Pipelines,
    /// The same for every chunk: two triangles per four vertices.
    indices: wgpu::Buffer,
    /// How many faces `indices` is enough for.
    index_faces: u32,
    chunks: HashMap<ChunkPos, ChunkBuffers>,
    lights: Lights,
    pub settings: Settings,
    pub glow: Glow,
    pub feel: Feel,
    far: Far<Option<FarTile>>,
    cover: cover::Around,
    /// Where chunks give way to the far view, in blocks from the eye.
    near_distance: f32,
    near_settled: bool,
    meshing: HashSet<ChunkPos>,
    /// Chunks whose mesh is out of date.
    stale: HashSet<ChunkPos>,
    /// When chunks were last drawn anew, if that's not long ago.
    drawn_anew: HashMap<ChunkPos, Instant>,
    breaking: Vec<Breaking>,
    /// Of the world's changes.
    log: LogReader,
    meshes: Meshing,
    /// Only while someone wants to know.
    pub gpu_times: Option<GpuTimes>,
}

impl Renderer {
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        land: &Arc<Land>,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Self {
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = bind_group_layout(&device);
        // In steps too small to see. With those of a byte, what's at the edge of being a cloud would flicker.
        let weather = texture_of(&device, WEATHER_SIZE, WEATHER_SIZE, wgpu::TextureFormat::Rgba16Float);
        let ground = map_texture(&device, precipitation::GROUND, precipitation::GROUND);
        let cover_texture = map_texture(&device, cover::SIZE, 2 * cover::SIZE);
        let (thermal, stress) = (Thermal::new(&device), Stress::new(&device));
        let flow_texture = map_texture(&device, flow::SIZE, flow::SIZE);
        let map_texture = map_texture(&device, map::WIDTH.max(map::WIDEST), map::HEIGHT.max(map::WIDEST));
        let (warmth, stresses) = (thermal.nearby.texture(), stress.nearby.texture());
        let seen = [&weather, &cover_texture, warmth, stresses, &map_texture, &flow_texture, &ground];
        let bind_group = bind_group(&device, &queue, &layout, &globals, seen);
        let pipelines = Pipelines::new(&device, &layout, format, false);
        let (color, depth) = targets(&device, format, width, height, false);
        let depth_bind_group = depth_bind_group(&device, &pipelines.depth_layout, &depth);
        let index_faces = 4096;
        Self {
            format,
            size: (width, height),
            color,
            depth,
            globals,
            weather,
            ground,
            cover_texture,
            here: Vec3::ZERO,
            sight: Sight::default(),
            perspective: Perspective::default(),
            debug: Debug::default(),
            graphics: Graphics::default(),
            lists_players: false,
            thermal,
            stress,
            room: Vec::new(),
            flow_texture,
            flow: Flow::default(),
            map_texture,
            land: None,
            land_of: None,
            cartographer: Cartographer::new(),
            bind_group,
            depth_bind_group,
            layout,
            pipelines,
            indices: face_indices(&device, index_faces),
            index_faces,
            chunks: HashMap::new(),
            lights: Lights::default(),
            settings: Settings::default(),
            glow: Glow::default(),
            feel: Feel::default(),
            far: Far::new(land.clone()),
            cover: cover::Around::default(),
            near_distance: 0.0,
            near_settled: false,
            meshing: HashSet::new(),
            stale: HashSet::new(),
            drawn_anew: HashMap::new(),
            breaking: Vec::new(),
            log: LogReader::default(),
            meshes: start_meshing(),
            gpu_times: None,
            device,
            queue,
        }
    }

    /// Draw a different world from now on.
    pub fn change_world(&mut self, land: &Arc<Land>) {
        self.chunks.clear();
        self.lights.0.clear();
        self.far = Far::new(land.clone());
        self.cover = cover::Around::default();
        self.cartographer = Cartographer::new();
        self.near_distance = 0.0;
        self.near_settled = false;
        self.meshing.clear();
        self.stale.clear();
        self.drawn_anew.clear();
        self.log = LogReader::default();
        self.breaking.clear();
        self.glow = Glow::default();
        self.feel = Feel::default();
        // Meshes of the old world that are still being made go nowhere.
        self.meshes = start_meshing();
    }

    /// What's told about what's looked at, if anything is.
    fn told(&self, sim: &Sim) -> Option<String> {
        match self.sight {
            Sight::Thermal => self.thermal.told(sim),
            Sight::Flow => self.flow.told(sim),
            Sight::Plain | Sight::Stress => None,
        }
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.size = (width, height);
        (self.color, self.depth) = targets(&self.device, self.format, width, height, self.pipelines.low);
        self.depth_bind_group = depth_bind_group(&self.device, &self.pipelines.depth_layout, &self.depth);
    }

    /// Catch up with whether graphics are low.
    fn update_quality(&mut self) {
        let low = self.settings.low_graphics();
        if self.pipelines.low != low {
            self.pipelines = Pipelines::new(&self.device, &self.layout, self.format, low);
            self.resize(self.size.0, self.size.1);
        }
    }

    /// Catch up with the world, so many seconds after the last time: which chunks there are to draw. Doesn't block.
    pub fn update(&mut self, sim: &Sim, passed: f32) {
        let (world, player) = (&sim.world, &sim.entities.me.player);
        self.here = going_on(self.here, player.pos);
        self.feel.pass(sim, passed);
        let here = ChunkPos::containing(self.here);
        // Others are loaded for what's in them, not to be seen.
        let low = self.settings.low_graphics();
        let radius = if low { LOW_RADIUS.min(world.load_radius()) } else { world.load_radius() };
        let shown = (radius + 2).pow(2);
        let is_shown = |pos: ChunkPos| pos.distance_squared(here) <= shown && world.chunk(pos).is_some();
        self.chunks.retain(|&pos, _| is_shown(pos));
        self.lights.0.retain(|&pos, _| is_shown(pos));
        while let Some(((pos, _), mesh)) = self.meshes.made() {
            self.meshing.remove(&pos);
            if is_shown(pos) {
                let buffers = ChunkBuffers { solid: self.upload(&mesh.solid), water: self.upload(&mesh.water) };
                self.chunks.insert(pos, buffers);
                self.lights.0.insert(pos, mesh.light.clone());
            }
        }
        if let Some(spots) = self.cover.update(&sim.world.cover, self.here) {
            write_map(&self.queue, &self.cover_texture, bytemuck::cast_slice(&spots));
        }
        let Self { device, indices, index_faces, .. } = self;
        let distance = self.settings.view_distance();
        self.far.update(here, distance, low, passed, |mesh| {
            let faces = upload(device, indices, index_faces, &mesh.vertices())?;
            Some(FarTile { faces, counts: mesh.counts() })
        });

        let nearby = here.within(radius);
        // Chunks are shown up to the first one missing. The outermost never get
        // drawn, because their neighbors aren't loaded; the rest is a margin for
        // them to load in while walking.
        let most = ((radius - 3) * SIZE) as f32;
        let missing = nearby.iter().filter(|pos| !self.chunks.contains_key(pos));
        let reach = missing.map(|&pos| distance_to(pos, self.here)).fold(most, f32::min);
        self.near_distance = grown(self.near_distance, reach, passed);
        self.near_settled = self.near_distance == most;

        // Blocks also decide how those next to them look, which can be in the next chunk, and how far light gets.
        for change in world.changes_for(&mut self.log) {
            let reach = if change.relit { light::REACH } else { 1 };
            for (dx, dz) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (dx * reach, dz * reach))) {
                self.stale.insert(ChunkPos::of_block(change.at.x + dx, change.at.z + dz));
            }
        }
        self.stale.retain(|pos| self.chunks.contains_key(pos) || self.meshing.contains(pos));
        self.drawn_anew.retain(|_, at| at.elapsed().as_secs_f32() < ADD_UP);
        // Nearest first, so that what the player does shows right away.
        let mut stale: Vec<_> = self.stale.iter().copied().collect();
        stale.sort_by_key(|pos| pos.distance_squared(here));
        for pos in stale {
            let is_near = pos.distance_squared(here) <= 2;
            // One at a time, or an older mesh might arrive last.
            if !self.meshing.contains(&pos)
                && may_draw_anew(is_near, self.meshing.len(), self.drawn_anew.contains_key(&pos))
                && let Some(neighborhood) = Neighborhood::of(world, pos)
            {
                self.stale.remove(&pos);
                self.drawn_anew.insert(pos, Instant::now());
                self.meshing.insert(pos);
                self.meshes.ask((pos, Box::new(neighborhood)));
            }
        }

        self.update_breaking(sim);
        self.glow.update(sim);
        self.room = if self.sight == Sight::Thermal { rooms::paint(sim) } else { Vec::new() };

        for pos in nearby {
            if self.meshing.len() >= MAX_MESHING {
                break;
            }
            if self.chunks.contains_key(&pos) || self.meshing.contains(&pos) {
                continue;
            }
            // It would be drawn anew once those around it get their snow.
            let mut around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| ChunkPos::new(pos.x + x, pos.z + z)));
            if !around.all(|pos| world.is_snowed_if_ever(pos)) {
                continue;
            }
            if let Some(neighborhood) = Neighborhood::of(world, pos) {
                self.meshing.insert(pos);
                self.meshes.ask((pos, Box::new(neighborhood)));
            }
        }
    }

    /// Catch up with what a client knows by now: a new frame starts, so many seconds after the last. Returns
    /// the answers there were to what it asked, for whoever else asked any of it.
    pub fn follow(&mut self, client: &mut Client, passed: f32) -> Vec<Answer> {
        self.update(client, passed);
        let answers = client.answers();
        answers.iter().for_each(|answer| self.learn(answer));
        answers
    }

    /// What to ask about the world, for the map and the views of what can't be seen. Only once the answers to the last questions are
    /// there: see `learn`.
    pub fn ask(&mut self, sim: &Sim) -> Vec<Question> {
        let mut questions = self.flow.ask(sim, self.sight == Sight::Flow);
        if self.sight == Sight::Thermal {
            questions.extend(self.thermal.ask(&self.queue, sim));
        } else {
            self.thermal.forget(&self.queue);
        }
        if self.sight == Sight::Stress {
            questions.extend(self.stress.ask(&self.queue, sim));
        } else {
            self.stress.forget(&self.queue);
        }
        questions.extend(self.cartographer.ask());
        questions
    }

    pub fn learn(&mut self, answer: &Answer) {
        // It may have been turned off since that was asked.
        match self.sight {
            Sight::Thermal => self.thermal.learn(&self.queue, answer),
            Sight::Stress => self.stress.learn(&self.queue, answer),
            Sight::Plain | Sight::Flow => {}
        }
        if let Some(columns) = self.flow.learn(answer) {
            write_map(&self.queue, &self.flow_texture, bytemuck::cast_slice(&columns));
        }
        if let Answer::Map(news) = answer {
            self.cartographer.learn(news);
        }
    }

    /// Catch up with what's being broken.
    fn update_breaking(&mut self, sim: &Sim) {
        // What has just been broken is drawn until its chunk's new mesh is there. It shouldn't look whole again.
        let mut broken = std::mem::take(&mut self.breaking);
        broken.retain(|b| {
            let chunk = ChunkPos::of_block(b.pos.x, b.pos.z);
            let outdated = self.meshing.contains(&chunk) || self.stale.contains(&chunk);
            outdated && sim.world.at(b.pos).is_some_and(|block| block != b.block)
        });
        let dug = sim.everyone().filter_map(|someone| Breaking::by(&someone, &sim.world)).collect();
        self.breaking = shown_breaking(broken, dug, sim.entities.me.player.pos.floor().as_ivec3());
    }

    /// Draw the land that the map will show when it's opened here, unless that's done already. Doesn't block.
    pub fn prepare_map(&mut self, sim: &Sim) {
        let map = map::Map::new(sim.entities.me.player.pos.raw(), glam::Vec2::ZERO, self.settings);
        self.draw_land(map.scope(&hud::Layout::new(self.size)), sim, false);
    }

    fn draw_land(&mut self, scope: map::Scope, sim: &Sim, is_open: bool) {
        if let Some(rows) = self.cartographer.update(scope, sim, is_open) {
            let of = self.cartographer.drawn();
            let is_same = of == self.land_of;
            self.finish_land();
            (self.land_of, self.land) = (of, Some((rows, 0)));
            // What's of the same place can come bit by bit, for no frame to take long.
            if !is_same {
                self.finish_land();
            }
        }
        self.write_land(MOST_ROWS);
    }

    fn finish_land(&mut self) {
        self.write_land(usize::MAX);
    }

    /// Give the graphics card up to this many more rows of the land that was drawn.
    fn write_land(&mut self, most: usize) {
        let Some((rows, done)) = self.land.take() else { return };
        let end = (done + most.min(rows.pixels.len())).min(rows.pixels.len() / rows.width);
        let pixels = &rows.pixels[done * rows.width..end * rows.width];
        write_rows(&self.queue, &self.map_texture, rows.width, rows.first + done, pixels);
        self.land = (end * rows.width < rows.pixels.len()).then_some((rows, end));
    }

    /// Draw the land that the open map shows, unless that's done already. Doesn't block. Returns whether it's all there.
    pub fn update_map(&mut self, map: &mut map::Map, sim: &Sim) -> bool {
        let scope = map.scope(&hud::Layout::new(self.size));
        self.draw_land(scope, sim, true);
        map.drawn = self.cartographer.drawn();
        self.cartographer.is_settled() && self.land.is_none()
    }

    /// Let go of the memory that went into updates, when nothing is drawn after them. Otherwise wgpu keeps all that was
    /// written to the GPU, and all buffers that were replaced since, until the next frame.
    pub fn finish_uploads(&self) {
        self.queue.submit([]);
        self.device.poll(wgpu::PollType::Poll).expect("the GPU failed");
    }

    /// Whether there's something to draw of a chunk, though it may be out of date.
    pub fn draws(&self, pos: &ChunkPos) -> bool {
        self.chunks.contains_key(pos)
    }

    /// Whether every chunk that can be drawn, will be.
    pub fn is_settled(&self) -> bool {
        let near = self.meshing.is_empty() && self.stale.is_empty() && self.near_settled;
        near && self.far.is_settled() && self.cover.is_known()
    }

    fn upload<V: bytemuck::NoUninit>(&mut self, vertices: &[V]) -> Option<Faces> {
        upload(&self.device, &mut self.indices, &mut self.index_faces, vertices)
    }

    fn aspect(&self) -> f32 {
        self.size.0 as f32 / self.size.1 as f32
    }

    /// Whether what's drawn is done with once it's resolved, or there's nothing to resolve it to.
    fn store(&self) -> wgpu::StoreOp {
        if self.color.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store }
    }

    /// What the player sees, `t` (0 to 1) of the way from the last tick to this one. `playing` as in `Camera::of_player`.
    pub fn camera(&self, sim: &Sim, t: f32, playing: bool) -> Camera {
        let field_of_view = self.settings.field_of_view();
        let (lights, flow, perspective) = (&self.lights, &self.flow, self.perspective);
        let mut camera =
            Camera::of_player(sim, lights, flow, self.here, field_of_view, perspective, t, playing, self.size);
        camera.cold.glow = self.glow.shown;
        if playing {
            camera.felt = self.feel.view();
            camera.items.extend(self.feel.bits(|at| lights.at(at)));
            if camera.from.is_first() {
                camera.hand = hand::paint(sim, lights, &self.feel, camera.from.wider, t);
            }
        }
        let View { from_eye, .. } = camera.view(field_of_view, self.aspect());
        let eye = camera.from.eye;
        let mut creatures = std::mem::take(&mut camera.creatures);
        let is_seen = |animal: &Animal| {
            let (at, reach) = (animal.pos - eye, Vec3::splat(animals::reach(animal)));
            let (min, max) = (at - reach, at + reach);
            is_visible((min, max), &from_eye) && !camera.is_hidden((camera.eye + min, camera.eye + max))
        };
        let pixel = 2.0 * (field_of_view.to_radians() / 2.0).tan() / self.size.1 as f32;
        animals::paint(&mut creatures, sim, &self.lights, (eye, camera.from.direction), pixel, t, is_seen);
        camera.creatures = creatures;
        // Nor can names be read where snow hides who has them.
        let mut names = std::mem::take(&mut camera.names);
        names.retain(|&(at, _)| !camera.is_hidden((at, at)));
        camera.names = names;
        if self.debug.hitboxes {
            camera.hitboxes = debug::boxes(sim, t);
        }
        camera
    }

    /// Draw that, with what's on the screen on top, if anything is, and what was said.
    pub fn show(
        &mut self,
        target: &wgpu::TextureView,
        camera: &Camera,
        sim: &Sim,
        screen: Option<&hud::Screen>,
        chat: &Chat,
    ) {
        let told = self.told(sim);
        self.debug.frames.count(Instant::now());
        let mut over = hud::Painter::new(self.size);
        if matches!(screen, Some(hud::Screen::Playing)) {
            let tall = (HANDS_FIELD_OF_VIEW / 2.0).to_radians().tan();
            self.feel.paint(&mut over, sim, tall, camera.from.is_first());
        }
        let (debug, lists_players, card) = (self.debug, self.lists_players, self.graphics.card.clone());
        if let Some(hud::Screen::Map(map)) = screen
            && map.is_torus()
        {
            let view = camera.view(self.settings.field_of_view(), self.aspect()).view_proj;
            let hud = hud::paint(sim, screen.expect("it's the map"), self.size, &view, &camera.from, &[], None, chat);
            return self.draw_torus(target, map.orbit.view(self.aspect(), 0.0), Some(map.picture()), &hud);
        }
        self.draw(target, camera, |size, view| {
            let Some(screen) = screen else { return Vec::new() };
            // Under all else.
            let mut out = debug::paint(debug, &card, sim, screen, size, view, camera.from.raw_eye, &camera.hitboxes);
            out.extend(over.out);
            out.extend(hud::paint(sim, screen, size, view, &camera.from, &camera.names, told, chat));
            if lists_players {
                let mut ui = hud::Painter::new(size);
                roster::paint(&mut ui, sim);
                out.extend(ui.out);
            }
            out
        });
    }

    /// `hud` makes what goes on top.
    fn draw(
        &mut self,
        target: &wgpu::TextureView,
        camera: &Camera,
        hud: impl FnOnce((u32, u32), &Mat4) -> Vec<hud::Vertex>,
    ) {
        self.update_quality();
        let View { view_proj, from_eye, unproject } = camera.view(self.settings.field_of_view(), self.aspect());
        let snows = f32::from(u8::from(camera.weather.places.iter().flatten().any(|w| w.y > 0.0)));
        let eye_block = camera.eye.floor().as_ivec3();
        // They may have crossed the seam of the world since it was asked for.
        let section = |center: IVec3| near(center * SIZE, eye_block) / SIZE;
        let (mut breaking, mut crumbling) = ([Vec4::ZERO; BREAKING], [[0; 4]; BREAKING]);
        for (i, b) in self.breaking.iter().enumerate() {
            breaking[i] = near(b.pos, eye_block).as_vec3().extend(b.progress);
            crumbling[i][0] = b.crumbling.unwrap_or(u16::MAX).into();
        }
        let globals = Globals {
            view_proj: from_eye,
            unproject,
            eye: camera.eye,
            near_distance: self.near_distance,
            medium: camera.medium as u32,
            far_distance: self.settings.view_distance(),
            glowing_layers: u32::from(textures::EMBERS) | u32::from(textures::MOLTEN) << 16,
            outdoors: camera.outdoors,
            daylight: camera.daylight.extend(camera.veil),
            ripples_and_leaves: Vec4::new(
                camera.ripple_time,
                camera.bareness,
                f32::from(textures::TURNING[1]),
                (HANDS_FIELD_OF_VIEW / 2.0).to_radians().tan(),
            ),
            breaking_layers: [
                self.breaking.len() as u32,
                textures::CRACKS.into(),
                textures::SPRING.into(),
                textures::SHEDDING.into(),
            ],
            breaking,
            crumbling,
            cold: Vec4::new(camera.cold.frost, camera.cold.glow, self.size.0 as f32, self.size.1 as f32),
            breath: Vec4::new(camera.cold.breath, camera.cold.breath_phase, camera.in_smoke, camera.light.fire),
            season: Vec4::new(camera.leaf_turn, f32::from(textures::TURNING[0]), snows, camera.clouds),
            weather_corner: camera.weather.corner.xz().extend(camera.weather.drift.x).extend(camera.weather.drift.y),
            cover_corner: self.cover.corner().extend(textures::THIN_ICE.into()).extend(0.0),
            sight: match self.sight {
                Sight::Plain | Sight::Flow => IVec3::ZERO,
                Sight::Thermal => section(self.thermal.center),
                Sight::Stress => section(self.stress.center),
            }
            .extend(self.sight as i32)
            .to_array(),
            globe: [IVec2::ZERO; 2],
            globe_unknown: Vec4::ZERO,
            outdoor_heat: Vec4::new(camera.temperature, WATER_LEVEL as f32 + 20.0, 0.0, 0.0),
            torches: camera.torches,
            sun: camera.sky.sun.extend(camera.sky.glow_strength),
            moon: camera.sky.moon.extend(camera.sky.stars),
            pole: taiga_sim::sun::pole().extend(camera.sky.turn),
            horizon: camera.sky.horizon.extend(camera.sky.sun_side().x),
            zenith: camera.sky.zenith.extend(camera.sky.sun_side().y),
            glow: camera.sky.glow.extend(camera.light.pale),
            wind: Vec4::new(camera.wind.length(), camera.doors.len().min(DOORS) as f32, camera.wind.x, camera.wind.y),
            gusts: camera.gusts,
            doors: std::array::from_fn(|i| {
                let Some(door) = camera.doors.get(i) else { return [Vec4::ZERO; 2] };
                let hinge = going_on(camera.eye, Flat::from(door.hinge).with_y(0.0));
                [
                    near(door.at, eye_block).as_vec3().extend(door.high as f32),
                    Vec4::new(hinge.x, hinge.z, door.turn, 0.0),
                ]
            }),
            aurora: Vec4::new(camera.sky.aurora, camera.sky.aurora_time, climate::CLOUDS.start, climate::CLOUDS.end),
            fallen: camera.precipitation.fallen,
            falls: camera.precipitation.falls,
            ground_corner: camera.precipitation.corner.as_vec2().extend(0.0).extend(0.0),
            shelter_corner: camera.shelter.corner.as_vec3().extend(0.0),
            shelter_from: camera.shelter.from.as_vec3().extend(0.0),
            shelter_to: camera.shelter.to.as_vec3().extend(0.0),
            sheltered: camera.shelter.cells,
        };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        let weather =
            camera.weather.places.map(|row| row.map(|there| there.to_array().map(|v| f16::from_f32(v).to_bits())));
        write_map(&self.queue, &self.weather, bytemuck::cast_slice(&weather));
        if !camera.precipitation.ground.is_empty() {
            write_map(&self.queue, &self.ground, bytemuck::cast_slice(&camera.precipitation.ground));
        }
        // What's around the player is told from where they are, not from where the camera has gone on to.
        let hud = hud(self.size, &(from_eye * Mat4::from_translation(-camera.from.raw_eye)));
        let hud = self.upload(&hud);

        let flames = self.upload(&camera.flames);
        let smoke = self.upload(&camera.smoke);
        let creatures = self.upload(&camera.creatures);

        let items = self.upload(&camera.items);
        let lids = self.upload(&camera.lids);
        let ghost = upload(&self.device, &mut self.indices, &mut self.index_faces, &self.stress.ghost);
        let room = upload(&self.device, &mut self.indices, &mut self.index_faces, &self.room);
        let hand = self.upload(&camera.hand);

        // Those past where the far view starts wouldn't show.
        let is_shown = |pos| {
            let is_near = distance_to(pos, camera.eye) < self.near_distance;
            is_near && is_visible(bounds(pos, camera.eye), &view_proj) && !camera.is_hidden(bounds(pos, camera.eye))
        };
        let mut visible: Vec<_> = self.chunks.iter().filter(|(pos, _)| is_shown(**pos)).collect();
        // Nearest first, so that the GPU can skip what they hide.
        let here = ChunkPos::containing(camera.eye);
        visible.sort_by_key(|(pos, _)| pos.distance_squared(here));

        // Weather and smoke would hide what's warm, or under stress.
        let plain = self.sight == Sight::Plain;

        let mut encoder = self.device.create_command_encoder(&Default::default());
        let done = |pass: &mut wgpu::RenderPass, parts: u32| {
            if let Some(times) = &self.gpu_times {
                times.done(pass, parts);
            }
        };
        let start = |pass: &mut wgpu::RenderPass| {
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        };
        let draw = |pass: &mut wgpu::RenderPass, faces: &Option<Faces>| {
            if let Some(faces) = faces {
                pass.set_vertex_buffer(0, faces.vertices.slice(..));
                pass.draw_indexed(0..faces.count * 6, 0, 0..1);
            }
        };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.color.as_ref().unwrap_or(target),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            start(&mut pass);
            done(&mut pass, 0);
            // First, because it hides what's behind it.
            pass.set_pipeline(self.pipelines.of(Kind::Held));
            draw(&mut pass, &hand);
            done(&mut pass, 1);
            pass.set_pipeline(self.pipelines.of(Kind::Solid));
            for (_, chunk) in &visible {
                draw(&mut pass, &chunk.solid);
            }
            done(&mut pass, 2);
            draw(&mut pass, &creatures);
            draw(&mut pass, &items);
            done(&mut pass, 3);
            if plain {
                pass.set_pipeline(self.pipelines.of(Kind::Snow));
                camera.precipitation.vertices(precipitation::SNOW).for_each(|flakes| pass.draw(flakes, 0..1));
            }
            done(&mut pass, 4);
            let is_shown = |bounds| is_visible(bounds, &view_proj) && !camera.is_hidden(bounds);
            for (pos, tile) in self.far.shown().filter(|(pos, _)| is_shown(pos.bounds())) {
                let Some(FarTile { faces, counts }) = tile else { continue };
                let (min, max) = pos.bounds();
                let nearest = (camera.eye.clamp(min, max) - camera.eye).with_y(0.0).length();
                let farthest = (camera.eye - min).abs().max((camera.eye - max).abs()).with_y(0.0).length();
                if farthest < self.near_distance - far::OVERLAP {
                    continue;
                }
                let kind = if nearest > self.near_distance { Kind::Farther } else { Kind::Far };
                pass.set_pipeline(self.pipelines.of(kind));
                pass.set_vertex_buffer(0, faces.vertices.slice(..));
                let mut start = 0;
                for (count, faces_eye) in counts.iter().zip(far::facing((min, max), camera.eye)) {
                    if faces_eye && *count > 0 {
                        pass.draw_indexed(start * 6..(start + count) * 6, 0, 0..1);
                    }
                    start += count;
                }
            }
            done(&mut pass, 5);
            pass.set_pipeline(self.pipelines.of(Kind::Sky));
            pass.draw(0..3, 0..1);
            done(&mut pass, 6);
            pass.set_pipeline(self.pipelines.of(Kind::Lid));
            draw(&mut pass, &lids);
        }
        {
            // Water has a pass of its own, which can read the depth of what's behind it.
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.color.as_ref().unwrap_or(target),
                    depth_slice: None,
                    resolve_target: self.color.is_some().then_some(target),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: self.store() },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    // Read-only.
                    depth_ops: None,
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            start(&mut pass);
            pass.set_bind_group(1, &self.depth_bind_group, &[]);
            pass.set_pipeline(self.pipelines.of(Kind::Water));
            // Farthest first, so that nearer water goes on top.
            for (_, chunk) in visible.iter().rev() {
                draw(&mut pass, &chunk.water);
            }
            if plain {
                pass.set_pipeline(self.pipelines.of(Kind::Rain));
                camera.precipitation.vertices(precipitation::RAIN).for_each(|drops| pass.draw(drops, 0..1));
            }
            pass.set_pipeline(self.pipelines.of(Kind::Flame));
            draw(&mut pass, &flames);
            if plain {
                pass.set_pipeline(self.pipelines.of(Kind::Smoke));
                draw(&mut pass, &smoke);
            }
            pass.set_pipeline(self.pipelines.of(Kind::Ghost));
            draw(&mut pass, &ghost);
            pass.set_pipeline(self.pipelines.of(Kind::Room));
            draw(&mut pass, &room);
            done(&mut pass, 7);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            start(&mut pass);
            done(&mut pass, 8);
            pass.set_pipeline(self.pipelines.of(Kind::Cold));
            pass.draw(0..3, 0..1);
            pass.set_bind_group(1, &self.depth_bind_group, &[]);
            pass.set_pipeline(self.pipelines.of(Kind::Hud));
            draw(&mut pass, &hud);
            done(&mut pass, 9);
        }
        if let Some(times) = &self.gpu_times {
            times.finish(&self.device, &mut encoder);
        }
        self.queue.submit([encoder.finish()]);
    }
}

impl Renderer {
    /// Draw a page of the menu that shows a whole world, instead of what's in one. Until `change_world`, the map isn't
    /// to be drawn anymore.
    pub fn draw_globe(&mut self, target: &wgpu::TextureView, menu: &mut Menu) {
        let mut hud = hud::Painter::new(self.size);
        if !menu.globe.as_ref().is_some_and(globe::Globe::is_alone) {
            menu.paint(&mut hud);
        }
        let Some(globe) = &mut menu.globe else { return };
        if let Some(pixels) = globe.drawn_anew() {
            (self.land, self.land_of) = (None, None);
            write_rows(&self.queue, &self.map_texture, map::WIDTH, 0, &pixels);
        }
        let picture = globe.is_drawn().then(globe::Picture::whole);
        self.draw_torus(target, globe.view(self.aspect()), picture, &hud.out);
    }

    /// Draw a world as a torus, with the land in this picture, if there's any yet, and `hud` on top. `view` is from
    /// `Orbit::view`.
    fn draw_torus(
        &mut self,
        target: &wgpu::TextureView,
        (view_proj, eye, sun): (Mat4, Vec3, Vec3),
        picture: Option<globe::Picture>,
        hud: &[hud::Vertex],
    ) {
        self.update_quality();
        let hud = self.upload(hud);
        let globe::Picture { around, unknown } = picture.unwrap_or_else(globe::Picture::whole);
        let globals = Globals {
            view_proj,
            eye,
            sun: sun.extend(0.0),
            globe: [around, IVec2::ZERO],
            globe_unknown: unknown,
            ..bytemuck::Zeroable::zeroed()
        };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));

        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.color.as_ref().unwrap_or(target),
                    depth_slice: None,
                    resolve_target: self.color.is_some().then_some(target),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(SPACE), store: self.store() },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            if picture.is_some() {
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_pipeline(self.pipelines.of(Kind::Globe));
                pass.draw(0..6 * globe::GRID.0 * globe::GRID.1, 0..1);
            }
        }
        if let Some(faces) = hud {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_bind_group(1, &self.depth_bind_group, &[]);
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.set_pipeline(self.pipelines.of(Kind::Hud));
            pass.set_vertex_buffer(0, faces.vertices.slice(..));
            pass.draw_indexed(0..faces.count * 6, 0, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }
}

/// Put faces on the GPU, with enough `indices` to draw them.
fn upload<V: bytemuck::NoUninit>(
    device: &wgpu::Device,
    indices: &mut wgpu::Buffer,
    index_faces: &mut u32,
    vertices: &[V],
) -> Option<Faces> {
    if vertices.is_empty() {
        return None;
    }
    let count = vertices.len() as u32 / 4;
    if count > *index_faces {
        *index_faces = count.next_power_of_two();
        *indices = face_indices(device, *index_faces);
    }
    let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    Some(Faces { vertices, count })
}

/// The coordinates of a point that are the closest to some others, which may have gone on past the seam of the world.
fn going_on(from: Vec3, at: Point) -> Vec3 {
    let at = at.raw();
    Vec3::new(closest(at.x, from.x), at.y, closest(at.z, from.z))
}

/// How far a chunk is, horizontally, at its nearest.
fn distance_to(chunk: ChunkPos, from: Vec3) -> f32 {
    let (min, max) = bounds(chunk, from);
    let nearest = from.clamp(min, max);
    (nearest - from).with_y(0.0).length()
}

/// The box a chunk is inside, as seen from somewhere: it may have been loaded from another way around the world.
fn bounds(chunk: ChunkPos, from: Vec3) -> (Vec3, Vec3) {
    let min = near(IVec3::new(chunk.x * SIZE, 0, chunk.z * SIZE), from.as_ivec3());
    (min.as_vec3(), (min + IVec3::new(SIZE, HEIGHT, SIZE)).as_vec3())
}

/// How far chunks are shown, if that was `shown` so many seconds ago, and there are chunks to show as far as `reach`.
fn grown(shown: f32, reach: f32, passed: f32) -> f32 {
    reach.min(shown + NEAR_GROWTH * passed)
}

/// Whether a chunk that changed may be drawn anew yet, while so many are being drawn, and if it was drawn anew just before.
/// Animals change more than there's time for, but where the player is never waits for that.
fn may_draw_anew(is_near: bool, meshing: usize, just_was: bool) -> bool {
    is_near || (meshing < MAX_ANEW && !just_was)
}

/// Start the threads that turn chunks into meshes.
fn start_meshing() -> Meshing {
    Workers::new("meshes", MESH_THREADS, |(_, neighborhood): &MeshRequest| neighborhood.mesh())
}

/// Whether any of a box could be on the screen.
fn is_visible((min, max): (Vec3, Vec3), view_proj: &Mat4) -> bool {
    let corners: [Vec4; 8] = std::array::from_fn(|i| {
        let pick = |bit: usize, axis: usize| if i >> bit & 1 == 0 { min[axis] } else { max[axis] };
        *view_proj * Vec4::new(pick(0, 0), pick(1, 1), pick(2, 2), 1.0)
    });
    // It's off screen if it's entirely past one of the screen's edges.
    let past: [fn(&Vec4) -> bool; 5] = [|c| c.x < -c.w, |c| c.x > c.w, |c| c.y < -c.w, |c| c.y > c.w, |c| c.z > c.w];
    !past.iter().any(|past| corners.iter().all(past))
}

fn face_indices(device: &wgpu::Device, faces: u32) -> wgpu::Buffer {
    let indices: Vec<u32> = (0..faces).flat_map(|f| [0, 1, 2, 0, 2, 3].map(|i| f * 4 + i)).collect();
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&indices),
        usage: wgpu::BufferUsages::INDEX,
    })
}

/// What's drawn into: the multisampled color, unless graphics are low, and the depth.
fn targets(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    low: bool,
) -> (Option<wgpu::TextureView>, wgpu::TextureView) {
    let make = |format, usage| {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: samples(low),
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
            view_formats: &[],
        });
        texture.create_view(&Default::default())
    };
    let color = (!low).then(|| make(format, wgpu::TextureUsages::empty()));
    (color, make(DEPTH_FORMAT, wgpu::TextureUsages::TEXTURE_BINDING))
}

fn depth_layout(device: &wgpu::Device, low: bool) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: !low,
            },
            count: None,
        }],
    })
}

fn depth_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    depth: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(depth) }],
    })
}

fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty,
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            entry(
                0,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
            entry(
                1,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
            ),
            entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            entry(
                3,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            entry(4, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            entry(
                5,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            entry(
                6,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D3,
                    multisampled: false,
                },
            ),
            entry(
                7,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D3,
                    multisampled: false,
                },
            ),
            entry(
                9,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            entry(
                10,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            entry(
                8,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
        ],
    })
}

/// How many rows of the land on the map go to the graphics card in a frame at most.
const MOST_ROWS: usize = 256;

/// Some rows of a picture that's this wide, from its first on, which goes at the top left.
fn write_rows(queue: &wgpu::Queue, texture: &wgpu::Texture, width: usize, first: usize, pixels: &[[u8; 4]]) {
    let size = wgpu::Extent3d { width: width as u32, height: (pixels.len() / width) as u32, depth_or_array_layers: 1 };
    if size.height == 0 {
        return;
    }
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * size.width), rows_per_image: None };
    let to = wgpu::TexelCopyTextureInfo {
        origin: wgpu::Origin3d { x: 0, y: first as u32, z: 0 },
        ..texture.as_image_copy()
    };
    queue.write_texture(to, bytemuck::cast_slice(pixels), layout, size);
}

fn write_map(queue: &wgpu::Queue, texture: &wgpu::Texture, places: &[u8]) {
    let each = texture.format().block_copy_size(None).expect("it's one of colors");
    let bytes_per_row = Some(each * texture.width());
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row, rows_per_image: None };
    queue.write_texture(texture.as_image_copy(), places, layout, texture.size());
}

/// Four values for each place around the player.
fn map_texture(device: &wgpu::Device, width: usize, height: usize) -> wgpu::Texture {
    texture_of(device, width, height, wgpu::TextureFormat::Rgba8Unorm)
}

fn texture_of(device: &wgpu::Device, width: usize, height: usize, format: wgpu::TextureFormat) -> wgpu::Texture {
    let (width, height) = (width as u32, height as u32);
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn bind_group(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    globals: &wgpu::Buffer,
    [weather, cover, thermal, stress, map, flow, ground]: [&wgpu::Texture; 7],
) -> wgpu::BindGroup {
    let layers = textures::paint();
    let mip_count = layers[0].len() as u32;
    let data: Vec<u8> = layers.into_iter().flatten().flatten().flatten().collect();
    let texture = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: textures::SIZE as u32,
                height: textures::SIZE as u32,
                depth_or_array_layers: textures::LAYER_COUNT,
            },
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &data,
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        // Crisp up close, smooth far away.
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    });
    let weather_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&weather.create_view(&Default::default())),
            },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&weather_sampler) },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&cover.create_view(&Default::default())),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(&thermal.create_view(&Default::default())),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::TextureView(&stress.create_view(&Default::default())),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: wgpu::BindingResource::TextureView(&map.create_view(&Default::default())),
            },
            wgpu::BindGroupEntry {
                binding: 9,
                resource: wgpu::BindingResource::TextureView(&flow.create_view(&Default::default())),
            },
            wgpu::BindGroupEntry {
                binding: 10,
                resource: wgpu::BindingResource::TextureView(&ground.create_view(&Default::default())),
            },
        ],
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Solid,
    Held,
    Water,
    /// Not seen, but hides the water behind it.
    Lid,
    Flame,
    Snow,
    Rain,
    Smoke,
    Ghost,
    /// What thermal vision shows of a room.
    Room,
    Sky,
    Far,
    /// The far view where there are no chunks for it to give way to, which is faster.
    Farther,
    Cold,
    Hud,
    /// A whole world.
    Globe,
}

impl Kind {
    /// As they're listed above.
    const ALL: [Self; 16] = [
        Self::Solid,
        Self::Held,
        Self::Water,
        Self::Lid,
        Self::Flame,
        Self::Snow,
        Self::Rain,
        Self::Smoke,
        Self::Ghost,
        Self::Room,
        Self::Sky,
        Self::Far,
        Self::Farther,
        Self::Cold,
        Self::Hud,
        Self::Globe,
    ];
}

/// One of each kind.
struct Pipelines {
    /// Whether they're for low graphics.
    low: bool,
    depth_layout: wgpu::BindGroupLayout,
    all: [wgpu::RenderPipeline; Kind::ALL.len()],
}

impl Pipelines {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, format: wgpu::TextureFormat, low: bool) -> Self {
        let depth_layout = depth_layout(device, low);
        let maker = PipelineMaker::new(device, layout, &depth_layout, format, low);
        let all = Kind::ALL.map(|kind| maker.make(kind));
        Self { low, depth_layout, all }
    }

    fn of(&self, kind: Kind) -> &wgpu::RenderPipeline {
        &self.all[kind as usize]
    }
}

struct PipelineMaker<'a> {
    device: &'a wgpu::Device,
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    /// For those that get to see the depth too.
    depth_layout: wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    samples: u32,
}

impl<'a> PipelineMaker<'a> {
    fn new(
        device: &'a wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        depth_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        low: bool,
    ) -> Self {
        let make = |groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                bind_group_layouts: groups,
                ..Default::default()
            })
        };
        let samples = samples(low);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shader.wgsl"),
            source: wgpu::ShaderSource::Wgsl(shader::source(samples).into()),
        });
        let (layout, depth_layout) = (make(&[Some(layout)]), make(&[Some(layout), Some(depth_layout)]));
        Self { device, shader, layout, depth_layout, format, samples }
    }

    fn make(&self, kind: Kind) -> wgpu::RenderPipeline {
        let (vertex, fragment) = match kind {
            Kind::Solid | Kind::Lid => ("block_vertex", "solid_fragment"),
            Kind::Held => ("held_vertex", "held_fragment"),
            Kind::Water => ("block_vertex", "water_fragment"),
            Kind::Flame => ("flame_vertex", "flame_fragment"),
            Kind::Snow | Kind::Rain => ("fall_vertex", "fall_fragment"),
            Kind::Smoke => ("block_vertex", "smoke_fragment"),
            Kind::Ghost => ("block_vertex", "ghost_fragment"),
            Kind::Room => ("room_vertex", "room_fragment"),
            Kind::Far => ("far_vertex", "far_fragment"),
            Kind::Farther => ("far_vertex", "farther_fragment"),
            Kind::Sky => ("sky_vertex", "sky_fragment"),
            Kind::Cold => ("cold_vertex", "cold_fragment"),
            Kind::Hud => ("hud_vertex", "hud_fragment"),
            Kind::Globe => ("globe_vertex", "globe_fragment"),
        };
        let (array_stride, attributes): (_, &[wgpu::VertexAttribute]) = match kind {
            Kind::Far | Kind::Farther | Kind::Room => {
                (size_of::<far::Vertex>(), &wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4])
            }
            Kind::Hud => {
                (size_of::<hud::Vertex>(), &wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint8x4, 2 => Unorm8x4])
            }
            _ => (size_of::<Vertex>(), &wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint8x4, 2 => Unorm8x4]),
        };
        let vertices = Some(wgpu::VertexBufferLayout {
            array_stride: array_stride as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes,
        });
        // Straight onto the finished picture.
        let on_top = matches!(kind, Kind::Cold | Kind::Hud);
        let opaque = matches!(kind, Kind::Solid | Kind::Held | Kind::Snow | Kind::Far | Kind::Farther | Kind::Globe);
        self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(if matches!(kind, Kind::Water | Kind::Flame | Kind::Hud) {
                &self.depth_layout
            } else {
                &self.layout
            }),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some(vertex),
                compilation_options: Default::default(),
                buffers: if matches!(kind, Kind::Snow | Kind::Rain | Kind::Sky | Kind::Cold | Kind::Globe) {
                    &[]
                } else {
                    std::slice::from_ref(&vertices)
                },
            },
            primitive: wgpu::PrimitiveState {
                // The water's surface is seen from below too.
                cull_mode: match kind {
                    // Only the far sides of what they're in, which are seen from within too.
                    Kind::Flame => Some(wgpu::Face::Front),
                    Kind::Ghost => Some(wgpu::Face::Back),
                    _ => opaque.then_some(wgpu::Face::Back),
                },
                ..Default::default()
            },
            depth_stencil: (!on_top).then(|| wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(opaque || kind == Kind::Lid),
                depth_compare: Some(match kind {
                    // What's in front of the far sides may still be behind some of the flames.
                    Kind::Flame => wgpu::CompareFunction::Always,
                    _ => wgpu::CompareFunction::GreaterEqual,
                }),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: if on_top { 1 } else { self.samples }, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.format,
                    blend: (on_top
                        || matches!(
                            kind,
                            Kind::Water | Kind::Flame | Kind::Rain | Kind::Smoke | Kind::Ghost | Kind::Room
                        ))
                    .then_some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: if kind == Kind::Lid { wgpu::ColorWrites::empty() } else { wgpu::ColorWrites::ALL },
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_changes_far_away_waits_but_not_where_the_player_is() {
        assert!(may_draw_anew(true, 10 * MAX_MESHING, true));
        assert!(may_draw_anew(false, 0, false));
        assert!(!may_draw_anew(false, 0, true), "changes add up first");
        assert!(!may_draw_anew(false, MAX_ANEW, false));
        const { assert!(MAX_ANEW < MAX_MESHING, "there's room for new land") };
    }

    #[test]
    fn the_closest_blocks_that_anyone_digs_are_shown_partly_broken() {
        let at = |x: i32, progress: f32| Breaking {
            pos: IVec3::new(x, 60, 0),
            block: Block::Stone,
            crumbling: None,
            progress,
        };
        let eye = IVec3::new(0, 60, 0);
        let shown = |broken: &[Breaking], dug: &[Breaking]| shown_breaking(broken.to_vec(), dug.to_vec(), eye);
        assert_eq!(shown(&[], &[at(3, 0.2), at(-1, 0.5)]), [at(-1, 0.5), at(3, 0.2)]);
        assert_eq!(shown(&[], &[at(3, 0.2), at(3, 0.7)]), [at(3, 0.7)], "two dig the same one");
        assert_eq!(shown(&[at(3, 0.9)], &[at(3, 1.0), at(4, 0.1)]), [at(3, 0.9), at(4, 0.1)], "it's still drawn");
        let many: Vec<_> = (0..2 * BREAKING as i32).rev().map(|x| at(x, 0.5)).collect();
        assert_eq!(shown(&[], &many), (0..BREAKING as i32).map(|x| at(x, 0.5)).collect::<Vec<_>>());
    }

    #[test]
    fn land_appears_as_fast_at_any_frame_rate() {
        for rate in [30, 60, 144] {
            let shown = (0..rate).fold(0.0, |shown, _| grown(shown, 1000.0, 1.0 / rate as f32));
            assert!((shown - NEAR_GROWTH).abs() < 0.1, "{shown} at {rate}");
        }
        assert_eq!(grown(100.0, 50.0, 0.01), 50.0, "a missing chunk is never shown");
    }

    #[test]
    fn the_camera_goes_on_past_the_seam() {
        let end = taiga_sim::torus::AROUND as f32 / 2.0;
        let mut here = Vec3::new(end - 1.0, 60.0, 5.0);
        for _ in 0..8 {
            let there = going_on(here, Point::from(here) + Vec3::X * 0.5);
            assert_eq!(there - here, Vec3::X * 0.5);
            here = there;
        }
        assert_eq!((here.x, Point::from(here) - Point::from(Vec3::new(-end, 60.0, 5.0))), (end + 3.0, Vec3::X * 3.0));
    }

    #[test]
    fn what_is_left_out_would_be_hidden() {
        assert!(1.0 - (-HIDDEN).exp() > HIDDEN_VEIL);
    }

    #[test]
    fn far_weather_stays_when_the_eye_passes_where_its_places_move() {
        let weather = taiga_sim::Weather::new(1, 13.5 * taiga_sim::DAY);
        let line = Vec3::new(WEATHER_SPACING, 100.0, WEATHER_SPACING);
        let [before, after] = [-0.01, 0.01].map(|by| WeatherMap::around(&weather, line + by, DVec2::ZERO));
        assert_ne!(before.corner, after.corner);
        for i in 0..64 {
            let way = Vec2::from_angle(i as f32 / 64.0 * std::f32::consts::TAU);
            let [a, b] = [&before, &after].map(|map| {
                between(&map.places, (line - map.corner).xz() / WEATHER_SPACING + way * CLOUDS_FAR / WEATHER_SPACING)
            });
            assert!((a.x - b.x).abs() < 1e-3, "{way}: {a} {b}");
        }
    }
}
