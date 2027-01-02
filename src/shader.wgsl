// Before this go the constants that it shares with the rest of the game, and `Depths`, the type of `depths`:
// see `shader.rs`.

struct Globals {
    // From where something is, as seen from the eye, to clip space.
    view_proj: mat4x4f,
    // From clip space to the direction looked in.
    unproject: mat4x4f,
    eye: vec3f,
    // Where chunks give way to the far view.
    near_distance: f32,
    // What the eye is in.
    medium: u32,
    // Where the far view ends.
    far_distance: f32,
    // The first of the two textures of embers, and in the upper half, that of molten metal.
    glowing_layers: u32,
    // How much daylight there is where the eye is, 0 to 1.
    outdoors: f32,
    // The color of daylight now, and how thick the snow or rain in the air is.
    daylight: vec4f,
    // How far along ripples are, in seconds, in x; how much of their leaves birches and larches far away, and saplings, have
    // dropped in y; the texture of the leaves of larches in z; how far up and down hands are seen, as a tangent, in w.
    ripples_and_leaves: vec4f,
    // How many blocks are being broken in x; the texture of cracks in y; in z, the first of the four springs; in w, the
    // first of the two saplings that shed their leaves.
    breaking_layers: vec4u,
    // The blocks that are being broken, and how far along that is, 0 to 1.
    breaking: array<vec4f, BREAKING>,
    // In x, the texture of each that crumbles instead of cracking, or none if it's 65535.
    crumbling: array<vec4u, BREAKING>,
    // How far frost has grown, how strongly the edges of the screen glow, and the screen's size in pixels.
    cold: vec4f,
    // How clearly the player's breath shows, in x, and how far along it is, in y;
    // how thick the smoke is where the eye is, and how much firelight there is, 0 to 1, in z and w.
    breath: vec4f,
    // How much leaves have turned, 0 to 1, in x; the texture of those of birches in y; whether it rains or snows anywhere in
    // `weather` in z; how cloudy it is here in w.
    season: vec4f,
    // Where `weather` starts along x and z, and how far clouds have drifted along them, in blocks.
    weather_corner: vec4f,
    // Where `cover` starts along x and z, and the texture of thin ice in z.
    cover_corner: vec4f,
    // The section that thermal vision or the stress view is around in xyz; in w, how the world is seen: one of `THERMAL`,
    // `STRESS` and `FLOW`, or 0.
    sight: vec4i,
    // How many pixels of `map` the whole world is, seen as a globe, in x and y.
    globe: vec4i,
    // The color of land that isn't known on it; in w, 0 if all of it is, 1 if `map` tells, and 2 if none is.
    globe_unknown: vec4f,
    // The temperature outdoors at the eye, and the height above which it gets colder.
    outdoor_heat: vec4f,
    // Where torches and pale lanterns in hands are, from the eye, and how bright, 0 to 1, or down to -1 if it's pale light. The
    // player's own are at their eyes.
    torches: array<vec4f, TORCHES>,
    // Which way the sun is, and how strong a sunrise or sunset is, 0 to 1.
    sun: vec4f,
    // Which way the moon is, and how well stars are seen, 0 to 1.
    moon: vec4f,
    // The axis that stars turn around, and how far they have, in radians.
    pole: vec4f,
    // The color of a clear sky, low and high. In w, which way the sun is along x, then along z.
    horizon: vec4f,
    zenith: vec4f,
    // The color of a sunrise or sunset, and in w, how much pale light there is where the eye is, 0 to 1.
    glow: vec4f,
    // How bright northern lights are, 0 to 1, in x, and how far along their motion is, in seconds, in y; from where up
    // to where clouds are in z and w.
    aurora: vec4f,
    // How hard the wind blows, on average, in x, how many of `doors` there are, in y, and then how hard it blows along x and z.
    wind: vec4f,
    // The waves that gusts are made of, as in `wind::waves`.
    gusts: array<vec4f, GUSTS>,
    // Doors that the wind has swung, two for each: their lower cell and how many cells high they are; then where their
    // hinges are, along x and z, and how far they're turned.
    doors: array<vec4f, 2 * DOORS>,
    // How far each kind of snow and rain has fallen at each of four paces, as a part of the box it's in, as seen from the eye.
    // In w, how far along splashes are.
    fallen: array<vec4f, FALL_KINDS * FALL_PACES>,
    // Which way each kind falls, in blocks per second, and how wide its box is.
    falls: array<vec4f, FALL_KINDS>,
    // Where `ground` starts along x and z.
    ground_corner: vec4f,
    // Where `sheltered` starts, and from where up to where, from there, there's something in it.
    shelter_corner: vec4f,
    shelter_from: vec4f,
    shelter_to: vec4f,
    // The cells around the eye that are indoors: a bit for each of `SHELTER_SIZE` along x, then z, then y.
    sheltered: array<vec4u, SHELTER_SIZE * SHELTER_SIZE / 4>,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var textures: texture_2d_array<f32>;
@group(0) @binding(2) var texture_sampler: sampler;
// How cloudy it is, how thick snow or rain is, how much a storm hides, and how dark the clouds are, each 0 to 1. The second
// and third are the average from the eye to there.
@group(0) @binding(3) var weather: texture_2d<f32>;
@group(0) @binding(4) var weather_sampler: sampler;
// How much snow lies on open ground, 0 to 1, at four heights; then, in the second half, how thick ice is on water of
// three depths, and how much snow lies on it.
@group(0) @binding(5) var cover: texture_2d<f32>;
// How warm cells are, in two bytes. Alpha is 0 outdoors.
@group(0) @binding(6) var warmth: texture_3d<f32>;
// How close blocks are to falling. 1 is about to.
@group(0) @binding(7) var stresses: texture_3d<f32>;
// The land on the map.
@group(0) @binding(8) var map: texture_2d<f32>;
// How fast water goes along x and z in each column, how white it is, and the y of the topmost block of it, or 0, whose
// highest bit is that of how white it is.
@group(0) @binding(9) var flows: texture_2d<f32>;
// What rain and snow land on around the eye, as in `Precipitation`.
@group(0) @binding(10) var ground: texture_2d<f32>;
// What's behind the water, and where the hand is.
@group(1) @binding(0) var depths: Depths;

const WATER_FOG = vec3f(0.02, 0.07, 0.11);
// What the eye is in, where that isn't air: see `Medium`.
const IN_WATER = 1u;
const IN_SNOW = 2u;

// How wide the squares are that clouds are in, and how much a block of one hides.
const CLOUDS_SQUARE = 24.0;
const CLOUDS_HIDE = 0.19;
// How much cloudier it has to be than where a square starts to have some cloud until it's as thick as any. Less would have
// squares appear and disappear at once.
const CLOUDS_FORM = 0.08;

fn weather_at(pos: vec2f) -> vec4f {
    let uv = ((pos - globals.weather_corner.xy) / WEATHER_SPACING + 0.5) / vec2f(textureDimensions(weather));
    return textureSampleLevel(weather, weather_sampler, uv, 0.0);
}

// Layers of snow on open ground.
fn cover_at(pos: vec3f) -> f32 {
    let uv = ((pos.xz - globals.cover_corner.xy) / COVER_SPACING + 0.5) / vec2f(textureDimensions(cover));
    let heights = textureSampleLevel(cover, weather_sampler, uv, 0.0);
    let up = clamp((pos.y - COVER_LOWEST) / COVER_HEIGHTS, 0.0, 3.0);
    let low = u32(min(up, 2.0));
    return MAX_COVER * mix(heights[low], heights[low + 1u], up - f32(low));
}

// How thick the ice is on water of three depths, in blocks, and the layers of snow on it.
fn ice_at(pos: vec2f) -> vec4f {
    let size = vec2f(textureDimensions(cover));
    let uv = ((pos - globals.cover_corner.xy) / COVER_SPACING + 0.5 + vec2f(0.0, size.y / 2.0)) / size;
    return textureSampleLevel(cover, weather_sampler, uv, 0.0) * vec4f(1.0, 1.0, 1.0, MAX_COVER);
}

// How thick it is on water of a kind, as `far::ice_on`.
fn ice_on(kind: u32, ice: vec4f) -> f32 {
    return select(ice[min(kind, 2u)], min(ice.x, STANDS), kind == SHALLOW);
}

// How many of the blocks between the eye and something are indoors.
fn indoor_length(from_eye: vec3f) -> f32 {
    let low = globals.shelter_from.xyz;
    let high = globals.shelter_to.xyz;
    let distance = length(from_eye);
    if low.x == high.x || distance < 0.001 {
        return 0.0;
    }
    let start = globals.eye - globals.shelter_corner.xyz;
    let direction = from_eye / distance;
    // Never 0, to divide by.
    let way = select(vec3f(-1.0), vec3f(1.0), direction >= vec3f(0.0));
    let inverse = way / max(abs(direction), vec3f(1e-5));
    let a = (low - start) * inverse;
    let b = (high - start) * inverse;
    let enters = min(a, b);
    let leaves = max(a, b);
    var t = max(max(enters.x, max(enters.y, enters.z)), 0.0);
    let end = min(min(leaves.x, min(leaves.y, leaves.z)), distance);
    if t >= end {
        return 0.0;
    }
    var cell = clamp(floor(start + direction * t + way * 1e-4), low, high - 1.0);
    var indoors = 0.0;
    // As many as there can be on the way through.
    for (var i = 0; i < 3 * SHELTER_SIZE && t < end; i++) {
        let exits = (cell + max(way, vec3f(0.0)) - start) * inverse;
        let next = min(exits.x, min(exits.y, exits.z));
        let at = vec3u(cell);
        let word = at.y * SHELTER_SIZE + at.z;
        if ((globals.sheltered[word / 4u][word % 4u] >> at.x) & 1u) != 0u {
            indoors += max(min(next, end) - t, 0.0);
        }
        t = max(next, t);
        cell = clamp(cell + select(vec3f(0.0), way, exits <= vec3f(next)), low, high - 1.0);
    }
    return indoors;
}

// To divide by.
fn not_zero(x: f32) -> f32 {
    return select(min(x, -1e-4), max(x, 1e-4), x >= 0.0);
}

// How much the snow or rain in a block of air hides, on average from the eye to a place.
fn thickness_to(from_eye: vec2f) -> f32 {
    let there = weather_at(globals.eye.xz + from_eye);
    return SNOW_HIDES * there.y + STORM_HIDES * there.z;
}

// How much falling snow or rain hides of what's this far, 0 to 1.
fn snow_veil(from_eye: vec3f) -> f32 {
    if globals.season.z == 0.0 {
        return 0.0;
    }
    // Only under the clouds.
    let crosses = clamp((globals.aurora.z - globals.eye.y) / not_zero(from_eye.y), 0.0, 1.0);
    if globals.eye.y > globals.aurora.z {
        if from_eye.y >= 0.0 {
            return 0.0;
        }
        let over = thickness_to(from_eye.xz * crosses) * crosses;
        return 1.0 - exp(-max(thickness_to(from_eye.xz) - over, 0.0) * length(from_eye));
    }
    let ray = from_eye * select(1.0, crosses, from_eye.y > 0.0);
    return 1.0 - exp(-thickness_to(ray.xz) * (length(ray) - indoor_length(ray)));
}

// Pale all around, but dark from outside of it.
fn snow_color() -> vec3f {
    let inside = smoothstep(0.0, 0.6, globals.daylight.a);
    return mix(vec3f(0.27, 0.32, 0.4), vec3f(0.6, 0.64, 0.69), inside) * globals.daylight.rgb;
}

// How much what the eye is in hides of what's this far, 0 to 1, if that isn't air.
fn murk(from_eye: vec3f) -> f32 {
    return 1.0 - exp(-length(from_eye) * select(0.16, 0.5, globals.medium == IN_SNOW));
}

// Random, but smooth, 0 to 1.
fn billow(p: vec2f) -> f32 {
    let cell = floor(p);
    let f = smoothstep(vec2f(0.0), vec2f(1.0), p - cell);
    let a = mix(hash(cell + 0.5), hash(cell + vec2f(1.5, 0.5)), f.x);
    let b = mix(hash(cell + vec2f(0.5, 1.5)), hash(cell + 1.5), f.x);
    return mix(a, b, f.y);
}

// How much a direction is on the sun's side, 0 to 1, whatever its height.
fn sunward(direction: vec3f) -> f32 {
    let along = dot(direction.xz, vec2f(globals.horizon.w, globals.zenith.w));
    return clamp(0.5 + 0.5 * along / max(length(direction.xz), 0.001), 0.0, 1.0);
}

// The sky with no clouds, in a haze that's as gray as it is cloudy here.
fn haze(direction: vec3f) -> vec3f {
    if globals.medium == IN_SNOW {
        // It's brighter towards the top, so that it's clear which way that is.
        let up = 0.5 + 0.5 * direction.y;
        return vec3f(0.6, 0.64, 0.69) * globals.daylight.rgb * mix(0.25, 1.0, globals.outdoors) * mix(0.55, 1.15, up);
    }
    if globals.medium == IN_WATER {
        // Under ice with deep snow on it, or in a flooded cave, there's nothing to light the water up. Squared like in `shade`.
        return WATER_FOG * globals.daylight.rgb * globals.outdoors * globals.outdoors;
    }
    let up = clamp(direction.y, 0.0, 1.0);
    let strength = globals.sun.w;
    var color = mix(globals.horizon.rgb, globals.zenith.rgb, pow(up, 0.6));
    if strength > 0.0 {
        // Orange low on the sun's side, with rose above it, and a faint band of rose on the other side.
        // Less on land that's looked down at, or it'd be brown.
        let side = sunward(direction) * (1.0 - up * up) * exp(2.5 * min(direction.y, 0.0));
        let rose = vec3f(0.62, 0.27, 0.31) * mix(0.55, 1.0, globals.glow.r);
        let band = (1.0 - side) * 0.3 * smoothstep(0.02, 0.14, up) * (1.0 - smoothstep(0.14, 0.4, up));
        color = mix(color, rose, strength * max(0.75 * side * side * exp(-3.5 * up), band));
        color = mix(color, globals.glow.rgb, strength * pow(side, 3.0) * exp(-5.0 * up));
    }
    let near = max(dot(direction, globals.sun.xyz), 0.0);
    let halo = 0.22 * pow(near, 24.0) + 0.4 * pow(near, 300.0);
    let risen = smoothstep(-0.1, 0.05, globals.sun.y);
    color += halo * risen * mix(vec3f(1.0, 0.92, 0.75), globals.glow.rgb, strength);
    // Some of a sunset gets in under the clouds.
    let gray = globals.season.w * mix(0.8, 0.55, strength * exp(-6.0 * up));
    return mix(color, vec3f(0.56, 0.61, 0.67) * globals.daylight.rgb, gray);
}

// Where a direction is on a disk in the sky, in its radiuses right and up from the middle, in steps like textures.
fn on_disk(direction: vec3f, middle: vec3f, radius: f32) -> vec2f {
    let ahead = dot(direction, middle);
    if ahead < 0.9 {
        return vec2f(9.0);
    }
    let right = normalize(cross(middle, vec3f(0.0, 1.0, 0.0)));
    let at = vec2f(dot(direction, right), dot(direction, cross(right, middle))) / (ahead * radius);
    return (floor(at * 8.0) + 0.5) / 8.0;
}

const SUN_RADIUS = 0.05;
const MOON_RADIUS = 0.05;

// How bright a star there is, 0 to 1.
fn star(direction: vec3f) -> f32 {
    // As it was before the sky turned.
    let axis = globals.pole.xyz;
    let c = cos(globals.pole.w);
    let d = direction * c + cross(axis, direction) * sin(globals.pole.w) + axis * dot(axis, direction) * (1.0 - c);
    // On the sides of a cube.
    let size = abs(d);
    var at = vec3f(d.yz / size.x, select(0.0, 1.0, d.x > 0.0));
    if size.y >= size.x && size.y >= size.z {
        at = vec3f(d.xz / size.y, select(2.0, 3.0, d.y > 0.0));
    } else if size.z >= size.x {
        at = vec3f(d.xy / size.z, select(4.0, 5.0, d.z > 0.0));
    }
    let p = (at.xy + 1.0) * 32.0;
    let cell = vec3i(vec2i(floor(p)), i32(at.z) * 7 + 3).xzy;
    let chance = hash3(cell);
    if chance > 0.13 {
        return 0.0;
    }
    let middle = 0.2 + 0.6 * vec2f(hash3(cell + vec3i(101, 0, 0)), hash3(cell + vec3i(0, 0, 101)));
    let bright = pow(hash3(cell + vec3i(211, 0, 57)), 3.0);
    let off = abs(fract(p) - middle);
    return select(0.0, mix(0.3, 1.0, bright), max(off.x, off.y) < mix(0.045, 0.075, bright));
}

// The sun, the moon and the stars.
fn add_lights(sky: vec3f, direction: vec3f) -> vec3f {
    var color = sky;
    // Haze and clouds dim them.
    let clear = 1.0 - 0.85 * globals.season.w;
    let moon = on_disk(direction, globals.moon.xyz, MOON_RADIUS);
    let off_moon = dot(moon, moon);
    if globals.moon.w > 0.0 && off_moon > 1.0 {
        color += globals.moon.w * star(direction) * smoothstep(0.0, 0.25, direction.y) * vec3f(0.8, 0.88, 1.0);
    }
    if off_moon <= 1.0 {
        let right = normalize(cross(globals.moon.xyz, vec3f(0.0, 1.0, 0.0)));
        let normal = moon.x * right + moon.y * cross(right, globals.moon.xyz) - sqrt(1.0 - off_moon) * globals.moon.xyz;
        let lit = smoothstep(-0.05, 0.15, dot(normal, globals.sun.xyz));
        let seas = billow(moon * 3.1 + 43.0);
        let face = vec3f(0.82, 0.86, 0.92) * select(1.0, 0.68, seas > 0.56) * (0.94 + 0.1 * hash(moon * 8.0 + 20.5));
        // Pale by day.
        let shows = clear * mix(1.0, 0.35, smoothstep(-0.1, 0.1, globals.sun.y));
        color = mix(color, max(face, color), lit * shows * smoothstep(-0.02, 0.1, direction.y));
    }
    let sun = on_disk(direction, globals.sun.xyz, SUN_RADIUS);
    if dot(sun, sun) <= 1.0 {
        let white = mix(vec3f(1.3, 1.2, 0.95), vec3f(1.4, 0.85, 0.4), globals.sun.w);
        color = mix(color, white, clear);
    }
    return color;
}

// Northern lights are curtains around the eye.
const AURORA_CURTAINS = 3;

fn aurora(direction: vec3f) -> vec3f {
    if globals.aurora.x <= 0.0 || direction.y < 0.06 {
        return vec3f(0.0);
    }
    let t = globals.aurora.y;
    // From north.
    let around = atan2(direction.x, -direction.z);
    let rise = direction.y / max(length(direction.xz), 0.0001);
    let north = smoothstep(-0.5, 0.6, cos(around));
    if north <= 0.0 {
        return vec3f(0.0);
    }
    let speck = billow(vec2f(around * 45.0 + 900.0, 7.5));
    // How far away they are, next to how high up they start.
    var away = vec3f(1.15, 2.1, 3.9);
    var color = vec3f(0.0);
    for (var i = 0; i < AURORA_CURTAINS; i++) {
        let n = f32(i);
        // Whole numbers of waves, so that they meet in the south.
        let wave = 0.2 * sin(2.0 * around + t * 0.04 + n * 2.4) + 0.12 * sin(5.0 * around - t * 0.07 + n * 1.7)
            + 0.04 * sin(13.0 * around + t * 0.15 + n * 4.1);
        // How high above its lower edge this is.
        let up = rise * away[i] * (1.0 + wave) - 1.0;
        if up < 0.0 || up > 2.5 {
            continue;
        }
        // They end, and go on elsewhere.
        let along = smoothstep(-0.6, 0.9, sin(3.0 * around + n * 2.1 + t * 0.03)
            + 0.7 * sin(4.0 * around - n * 1.3 - t * 0.047));
        let ray = 0.5 + 0.5 * sin(29.0 * around + t * 0.3 + n * 2.0 + 3.0 * sin(7.0 * around - t * 0.11));
        let tall = 0.25 + 0.4 * ray * ray + 0.2 * speck;
        let part = up / tall;
        let hue = mix(mix(vec3f(0.03, 1.0, 0.36), vec3f(0.02, 0.5, 0.6), smoothstep(0.2, 0.9, part)),
            vec3f(0.42, 0.06, 0.75), smoothstep(0.7, 1.9, part));
        let bright = smoothstep(0.0, 0.08, up) * exp(-1.3 * part) * (0.6 + 0.4 * ray) * (0.85 + 0.3 * speck);
        color += hue * bright * along;
    }
    return 0.6 * globals.aurora.x * north * smoothstep(0.06, 0.2, direction.y) * color;
}

// The color of a cloud in daylight. `up` is how high up its side this is, 0 to 1, `shape` is as in `cloud_shape`, `there`
// is the weather, and `side` is how much it's on the sun's side.
fn cloud_color(up: f32, shape: f32, there: vec4f, side: f32) -> vec3f {
    let sunlit = mix(vec3f(0.5, 0.24, 0.3), vec3f(1.0, 0.4, 0.2), side * side) * mix(0.4, 1.0, globals.glow.r);
    // Dark below, if it rains or snows, but always white on top.
    let below = mix(vec3f(0.7, 0.74, 0.79), vec3f(0.3, 0.34, 0.41), there.w);
    let cloud = mix(below, vec3f(0.82, 0.85, 0.89), up) * (0.92 + 0.16 * shape) * globals.daylight.rgb;
    // A low sun lights them from below: the most on its side, and where they're thin.
    let thin = 1.0 - smoothstep(0.0, 0.35, there.x * 1.05 - shape);
    let lit = globals.sun.w * mix(0.2, 0.9, side) * mix(0.45, 1.0, thin) * (1.0 - 0.7 * there.w);
    return mix(cloud, sunlit, lit);
}

// How cloudy it has to be for there to be a cloud, 0 to 1.
fn cloud_shape(square: vec2f) -> f32 {
    return 0.65 * billow(square / 7.0) + 0.35 * billow(square / 2.0);
}

// How thick the cloud in a square is, 0 to 1, where it's so cloudy.
fn cloud_cover(cloudy: f32, shape: f32) -> f32 {
    // It's closed when it's overcast, whatever the shape.
    return smoothstep(0.0, CLOUDS_FORM, cloudy * (1.0 + CLOUDS_FORM) - shape);
}

// The clouds between the eye and something: their color, times how much they hide, 0 to 1, and that.
fn clouds(from_eye: vec3f) -> vec4f {
    let low = globals.aurora.z;
    let high = globals.aurora.w;
    let rise = not_zero(from_eye.y);
    let a = (low - globals.eye.y) / rise;
    let b = (high - globals.eye.y) / rise;
    var t = max(min(a, b), 0.0);
    let end = min(max(a, b), 1.0);
    if t >= end {
        return vec4f(0.0);
    }
    // They don't get into what's built up there.
    var indoors = 0.0;
    if t == 0.0 {
        indoors = indoor_length(from_eye);
    }
    let distance = length(from_eye);
    let direction = from_eye / distance;
    let side = sunward(direction) * (1.0 - 0.5 * clamp(direction.y, 0.0, 1.0));

    // In big squares, like everything.
    let drift = globals.weather_corner.zw;
    let start = (globals.eye.xz - drift) / CLOUDS_SQUARE;
    let ray = from_eye.xz / CLOUDS_SQUARE;
    let way = select(vec2f(-1.0), vec2f(1.0), ray >= vec2f(0.0));
    let inverse = way / max(abs(ray), vec2f(1e-6));
    var square = floor(start + ray * t + way * 1e-4);
    var color = vec3f(0.0);
    var through = 1.0;
    // How high up its side a cloud is entered, 0 to 1, and how thick it was in the last square.
    var up = 0.0;
    var cover = 0.0;
    // As many as there can be on the way.
    for (var i = 0; i < 150 && t < end && through > 0.01; i++) {
        let exits = (square + max(way, vec2f(0.0)) - start) * inverse;
        let next = clamp(min(exits.x, exits.y), t, end);
        let there = weather_at((square + 0.5) * CLOUDS_SQUARE + drift);
        let shape = cloud_shape(square);
        let blocks = (next - t) * distance;
        // One that goes on from the last square isn't entered here. The thinner it was there, the more it is.
        let height = clamp((globals.eye.y + from_eye.y * t - low) / (high - low), 0.0, 1.0);
        up = mix(height, up, cover);
        // Scattered at first, then closed.
        cover = cloud_cover(there.x, shape);
        if cover > 0.0 {
            let far = 1.0 - smoothstep(0.6, 1.0, t * length(from_eye.xz) / CLOUDS_FAR);
            let hidden = (1.0 - exp(-CLOUDS_HIDE * cover * max(blocks - indoors, 0.0))) * far;
            color += through * hidden * cloud_color(up, shape, there, side);
            through *= 1.0 - hidden;
        }
        indoors = max(indoors - blocks, 0.0);
        t = next;
        square += select(vec2f(0.0), way, exits <= vec2f(next));
    }
    return vec4f(color, 1.0 - through);
}

// The clouds, and the snow or rain under them, between the eye and something. `veil` is how much of it that hides.
fn add_weather(color: vec3f, from_eye: vec3f, veil: f32) -> vec3f {
    if veil > HIDDEN_VEIL && globals.eye.y <= globals.aurora.z {
        return snow_color();
    }
    let clouds = clouds(from_eye);
    if globals.eye.y > globals.aurora.z {
        return mix(color, snow_color(), veil) * (1.0 - clouds.a) + clouds.rgb;
    }
    return mix(color * (1.0 - clouds.a) + clouds.rgb, snow_color(), veil);
}

// The sky behind the clouds.
fn clear_sky(direction: vec3f) -> vec3f {
    let color = add_lights(haze(direction), direction);
    // Also behind clouds that are too far to be seen. There are none over an eye that's above them.
    let up = max(globals.aurora.z - globals.eye.y, 0.0) / max(direction.y, 0.001);
    let hidden = weather_at(globals.eye.xz + direction.xz * min(up, CLOUDS_FAR)).x;
    let is_under = 1.0 - smoothstep(globals.aurora.z, globals.aurora.w, globals.eye.y);
    return color + aurora(direction) * (1.0 - hidden * is_under);
}

fn sky(direction: vec3f) -> vec3f {
    if globals.medium != 0u {
        return haze(direction);
    }
    let seen = direction * CLOUDS_FAR;
    let veil = snow_veil(seen);
    if veil > HIDDEN_VEIL && globals.eye.y <= globals.aurora.z {
        return snow_color();
    }
    return add_weather(clear_sky(direction), seen, veil);
}

// The sky as rippling water mirrors it: clouds have no sharp edges in it, which would look like the water was torn.
fn blurred_sky(direction: vec3f) -> vec3f {
    if globals.medium != 0u {
        return haze(direction);
    }
    var color = clear_sky(direction);
    let middle = (globals.aurora.z + globals.aurora.w) / 2.0 - globals.eye.y;
    let distance = middle / max(direction.y, 0.001);
    if middle > 0.0 && distance < CLOUDS_FAR {
        let at = globals.eye.xz + direction.xz * distance;
        let there = weather_at(at);
        // The middle of a square is as the whole square is in the sky.
        let shape = cloud_shape((at - globals.weather_corner.zw) / CLOUDS_SQUARE - 0.5);
        let side = sunward(direction) * (1.0 - 0.5 * direction.y);
        let cover = smoothstep(-0.2, 0.2, there.x * 1.05 - shape);
        let thick = 1.0 - exp(-CLOUDS_HIDE * (globals.aurora.w - globals.aurora.z) / max(direction.y, 0.001));
        let far = 1.0 - smoothstep(0.6, 1.0, distance / CLOUDS_FAR);
        color = mix(color, cloud_color(0.0, shape, there, side), cover * thick * far);
    }
    return mix(color, snow_color(), snow_veil(direction * CLOUDS_FAR));
}

fn is_thermal() -> bool {
    return globals.sight.w == THERMAL;
}

// Also in the flow view, which looks the same, but for water.
fn is_stress() -> bool {
    return globals.sight.w == STRESS || is_flow();
}

fn is_flow() -> bool {
    return globals.sight.w == FLOW;
}

// The water in a column: how fast it goes along x and z, in blocks per second, how white it is, 0 to 1, and the y of the
// topmost block of it, or 0.
fn flow_in(column: vec2i) -> vec4f {
    let found = textureLoad(flows, column & vec2i(FLOW_SIZE - 1), 0);
    let velocity = (found.xy * 255.0 - 128.0) / FLOW_STEPS * FASTEST;
    // Those farther off are of other water.
    let near = all(abs(vec2f(column) - globals.eye.xz) < vec2f(f32(FLOW_SIZE / 2 - 1)));
    let white = u32(round(found.z * 255.0));
    let y = f32(((white >> 7u) << 8u) + u32(round(found.w * 255.0)));
    return select(vec4f(0.0), vec4f(velocity, f32(white & 127u) / FLOW_STEPS, y), near && y > 0.0);
}

// In between columns.
fn flow_at(pos: vec2f) -> vec3f {
    let corner = floor(pos - 0.5);
    let part = pos - 0.5 - corner;
    let c = vec2i(corner);
    let low = mix(flow_in(c), flow_in(c + vec2i(1, 0)), part.x);
    let high = mix(flow_in(c + vec2i(0, 1)), flow_in(c + vec2i(1, 1)), part.x);
    return mix(low, high, part.y).xyz;
}

// What water looks like in the flow view: blue if it's still, then green, yellow and red. Arrows go along with it.
fn flow_color(pos: vec2f) -> vec3f {
    let cell = floor(pos);
    let velocity = flow_in(vec2i(cell)).xy;
    let speed = length(velocity);
    var color = mix(vec3f(0.12, 0.25, 0.7), vec3f(0.1, 0.62, 0.75), smoothstep(0.03, 0.4, speed));
    color = mix(color, vec3f(0.2, 0.75, 0.25), smoothstep(0.4, 0.9, speed));
    color = mix(color, vec3f(0.98, 0.85, 0.1), smoothstep(0.9, 1.6, speed));
    color = mix(color, vec3f(0.93, 0.1, 0.06), smoothstep(1.6, 2.8, speed));
    if speed > 0.04 {
        let way = velocity / speed;
        let off = pos - cell - 0.5;
        // Along the arrow, and across it.
        let at = vec2f(dot(off, way), abs(off.x * way.y - off.y * way.x));
        let shaft = at.x > -0.36 && at.x < 0.1 && at.y < 0.055;
        let head = at.x >= 0.05 && at.y < (0.38 - at.x) * 0.75;
        color = select(color, vec3f(1.0), shaft || head);
    }
    return pow(color, vec3f(2.2));
}

// Random, but smooth, 0 to 1. It repeats along y, every 256.
fn billow2(p: vec2f, seed: i32) -> f32 {
    let cell = vec2i(floor(p));
    let f = smoothstep(vec2f(0.0), vec2f(1.0), fract(p));
    let low = mix(hash3(vec3i(cell, seed)), hash3(vec3i(cell + vec2i(1, 0), seed)), f.x);
    let high = mix(hash3(vec3i(cell + vec2i(0, 1), seed)), hash3(vec3i(cell + vec2i(1, 1), seed)), f.x);
    return mix(low, high, f.y);
}

// How white a pixel of foam is, 0 to 1, in a few tones. `found` is random, and `cover` is how much of the water is white.
fn foam_tone(found: f32, cover: f32) -> f32 {
    let over = (found - 1.0 + cover) / 0.4;
    return clamp(ceil(over * 3.0) / 3.0, 0.0, 1.0);
}

// Foam that goes along with the water, 0 to 1.
fn foam(pos: vec2f, velocity: vec2f, cover: f32) -> f32 {
    let time = globals.ripples_and_leaves.x;
    var found = 0.0;
    var spread = 0.0;
    // It can't go on forever, or it'd be torn apart: one of two starts over while the other is seen.
    for (var i = 0; i < 2; i++) {
        let age = fract(time / 2.0 + f32(i) * 0.5);
        let seed = i32(time / 2.0 + f32(i) * 0.5) % 32 * 2 + i;
        let start = pos - velocity * (age - 0.5) * 2.0;
        // Like lace: lines around holes.
        let lace = 1.0 - abs(billow2(start * 2.0, seed) * 2.0 - 1.0);
        let weight = 1.0 - abs(age * 2.0 - 1.0);
        found += (0.6 * lace + 0.4 * billow2(start * 5.0, seed + 64) - 0.5) * weight;
        spread += weight * weight;
    }
    // Two at once would be more even than one.
    return foam_tone(0.5 + found / sqrt(spread), cover);
}

// How close a point on water is to the foot of a fall, 0 to 1.
fn foot_of_fall(pos: vec3f) -> f32 {
    let column = vec2i(floor(pos.xz));
    let part = pos.xz - floor(pos.xz);
    var found = 0.0;
    for (var i = 0; i < 4; i++) {
        let side = array(vec2i(1, 0), vec2i(-1, 0), vec2i(0, 1), vec2i(0, -1))[i];
        let flow = flow_in(column + side);
        let away = select(dot(part, vec2f(-side)), 1.0 - dot(part, vec2f(side)), side.x + side.y > 0);
        found = max(found, flow.z * (1.0 - away) * step(pos.y, flow.w));
    }
    return found;
}

// Foam on the side of water that falls, 0 to 1.
fn falling_foam(across: f32, y: f32, cover: f32) -> f32 {
    let at = (floor(vec2f(across, y) * 16.0) + 0.5) / 16.0;
    // It goes by a whole number of times before time repeats.
    let down = at.y + globals.ripples_and_leaves.x * 4.0;
    let found = 0.6 * billow2(vec2f(at.x * 5.0, down), 130) + 0.4 * billow2(vec2f(at.x * 11.0, down * 2.0), 131);
    return foam_tone(found, cover);
}

// What blocks look like in the stress view: gray, green, yellow, then red.
fn stress_color(stress: f32) -> vec3f {
    var color = mix(vec3f(0.6, 0.61, 0.63), vec3f(0.2, 0.75, 0.25), smoothstep(0.06, 0.3, stress));
    color = mix(color, vec3f(0.98, 0.85, 0.1), smoothstep(0.35, 0.65, stress));
    color = mix(color, vec3f(0.93, 0.1, 0.06), smoothstep(0.8, 1.0, stress));
    return pow(color, vec3f(2.2));
}

// The stress of what has a surface there.
fn surface_stress(pos: vec3f, normal: vec3f) -> f32 {
    if is_flow() {
        return 0.0;
    }
    let cell = vec3i(floor(pos - normal * 0.02));
    let chunk = (cell.xz >> vec2u(CHUNK_BITS)) - globals.sight.xz;
    if any(chunk < vec2i(-STRESS_CHUNKS / 2)) || any(chunk >= vec2i(STRESS_CHUNKS / 2)) || cell.y < 0 || cell.y >= HEIGHT {
        return 0.0;
    }
    let last = (STRESS_CHUNKS << CHUNK_BITS) - 1;
    return textureLoad(stresses, vec3i(cell.x & last, cell.y, cell.z & last), 0).r;
}

fn stress_sky(direction: vec3f) -> vec3f {
    return pow(mix(vec3f(0.72, 0.74, 0.77), vec3f(0.45, 0.48, 0.53), pow(clamp(direction.y, 0.0, 1.0), 0.6)), vec3f(2.2));
}

// Like `thermal_look`.
fn stress_look(stress: f32, detail: f32, from_eye: vec3f, veil: f32) -> vec3f {
    let color = stress_color(stress) * mix(0.3, 1.05, detail);
    if globals.medium != 0u {
        return mix(color, stress_color(0.0) * 0.3, murk(from_eye));
    }
    let distance = length(from_eye.xz) / globals.far_distance;
    let fog = mix(1.0 - exp(-distance * 1.5), 1.0, smoothstep(0.65, 0.98, distance));
    return mix(color, stress_sky(normalize(from_eye)), max(fog, veil));
}

// What a temperature looks like in thermal vision.
fn thermal_color(temperature: f32) -> vec3f {
    var at = array<f32, 9>(-40.0, -20.0, -8.0, 2.0, 10.0, 18.0, 26.0, 36.0, 60.0);
    var colors = array<vec3f, 9>(
        vec3f(0.06, 0.07, 0.3),
        vec3f(0.12, 0.24, 0.72),
        vec3f(0.1, 0.58, 0.8),
        vec3f(0.2, 0.7, 0.35),
        vec3f(0.8, 0.82, 0.2),
        vec3f(0.98, 0.58, 0.1),
        vec3f(0.9, 0.2, 0.1),
        vec3f(1.0, 0.62, 0.55),
        vec3f(1.0, 1.0, 0.95),
    );
    var color = colors[0];
    for (var i = 1; i < 9; i++) {
        color = mix(color, colors[i], clamp((temperature - at[i - 1]) / (at[i] - at[i - 1]), 0.0, 1.0));
    }
    return pow(color, vec3f(2.2));
}

fn outdoor_temperature(y: f32) -> f32 {
    let base = globals.outdoor_heat.y;
    return globals.outdoor_heat.x - 0.06 * (max(y - base, 0.0) - max(globals.eye.y - base, 0.0));
}

// The temperature of what's in a cell.
fn temperature_in(pos: vec3f) -> f32 {
    let cell = vec3i(floor(pos));
    let section = (cell >> vec3u(CHUNK_BITS)) - globals.sight.xyz;
    if all(section >= vec3i(-THERMAL_SECTIONS / 2)) && all(section < vec3i(THERMAL_SECTIONS / 2)) {
        let stored = textureLoad(warmth, cell & vec3i((THERMAL_SECTIONS << CHUNK_BITS) - 1), 0);
        if stored.a > 0.5 {
            return dot(stored.rg, vec2f(255.0, 255.0 / 256.0)) - 128.0;
        }
    }
    return outdoor_temperature(pos.y);
}

// The temperature of what has a surface there: its own, however warm the air at it is.
fn surface_temperature(pos: vec3f, normal: vec3f) -> f32 {
    return temperature_in(pos - normal * 0.02);
}

fn thermal_sky(direction: vec3f) -> vec3f {
    let low = outdoor_temperature(globals.eye.y);
    return thermal_color(low - 25.0 * pow(clamp(direction.y, 0.0, 1.0), 0.5));
}

// `detail` is how bright it is otherwise, 0 to 1, for shapes to be seen. Snow in the air still hides what's far.
fn thermal_look(temperature: f32, detail: f32, from_eye: vec3f, veil: f32) -> vec3f {
    let color = thermal_color(temperature) * mix(0.4, 1.05, detail);
    if globals.medium != 0u {
        let around = thermal_color(temperature_in(globals.eye));
        return mix(color, around * 0.5, murk(from_eye));
    }
    let distance = length(from_eye.xz) / globals.far_distance;
    let fog = mix(1.0 - exp(-distance * 1.5), 1.0, smoothstep(0.65, 0.98, distance));
    return mix(color, thermal_sky(normalize(from_eye)), max(fog, veil));
}

fn brightness(rgb: vec3f) -> f32 {
    return sqrt(clamp(dot(rgb, vec3f(0.3, 0.6, 0.1)), 0.0, 1.0));
}

fn glows(layer: u32) -> bool {
    let embers = globals.glowing_layers & 0xffffu;
    let molten = globals.glowing_layers >> 16u;
    return layer == embers || layer == embers + 1u || layer == molten || layer == molten + 1u;
}

// How a block, or something as small, looks in thermal vision.
fn thermal_block(in: BlockVertex, pos: vec3f, normal: vec3f, rgb: vec3f) -> vec3f {
    var temperature = mix(surface_temperature(pos, normal), 34.0, in.heat);
    if glows(in.layer) {
        temperature = FIRE;
    }
    return thermal_look(temperature, in.light * mix(0.45, 1.1, brightness(rgb)), in.from_eye, in.veil);
}

// Of vertices with a `tex`, see `textures::corner`.
struct BlockVertex {
    @builtin(position) clip: vec4f,
    @location(0) from_eye: vec3f,
    @location(1) uv: vec2f,
    @location(2) @interpolate(flat) layer: u32,
    // Centroid, because past the edges of a face seen at a glancing angle, it'd be far too bright.
    @location(3) @interpolate(perspective, centroid) light: f32,
    // How much daylight, firelight and pale light reaches it, 0 to 1.
    @location(4) @interpolate(perspective, centroid) level: vec3f,
    // How much falling snow hides it, 0 to 1. Too slow to find for each pixel.
    @location(5) @interpolate(perspective, centroid) veil: f32,
    // Of smoke. Of animals, how much is red, 0 to 1. Of what's about to be placed, its stress.
    @location(6) @interpolate(flat) alpha: f32,
    // How much warmth of its own it has, up to a body's, 0 to 1.
    @location(7) @interpolate(flat) heat: f32,
}

// How hard the wind blows at a place now, in gusts, as in `wind.rs`.
fn blowing(pos: vec2f) -> f32 {
    var sum = 0.0;
    for (var i = 0; i < GUSTS; i++) {
        let wave = globals.gusts[i];
        sum += wave.w * sin(dot(wave.xy, pos) + wave.z);
    }
    return globals.wind.x * mix(LULL, GUST, smoothstep(GUSTY.x, GUSTY.y, sum));
}

// Where leaves that are so far from what holds them, in blocks, are in the wind. Logs don't move.
fn swayed(pos: vec3f, loose: f32) -> vec3f {
    let wind = blowing(pos.xz);
    // They lean, and sway back and forth, each tree at another time. It goes by a whole number of times before time repeats.
    let phase = globals.ripples_and_leaves.x * 6.2831853 / RIPPLE_PERIOD;
    let sway = sin(phase * 19.0 + pos.x * 0.31 + pos.z * 0.23) + 0.5 * sin(phase * 31.0 + pos.z * 0.37 - pos.x * 0.19);
    let shiver = sin(phase * 150.0 + pos.x * 1.7 + pos.y * 1.1 + pos.z * 1.3);
    // Little enough that they don't look stretched next to logs, even in the worst gusts.
    let bends = 0.033 * loose;
    let along = bends * wind * (0.55 * wind + 0.3 * sway) + 0.012 * wind * shiver * min(loose, 1.0);
    let way = globals.wind.zw / max(globals.wind.x, 1e-4);
    return pos + vec3f(way.x, 0.0, way.y) * along + vec3f(-way.y, 0.0, way.x) * 0.15 * bends * wind * sway;
}

// Where something on the leaf of a door is.
fn swung(pos: vec3f) -> vec3f {
    for (var i = 0; i < i32(globals.wind.y); i++) {
        let cell = globals.doors[2 * i];
        let off = pos - cell.xyz;
        if all(off >= vec3f(0.0)) && all(off <= vec3f(1.0, cell.w, 1.0)) {
            let door = globals.doors[2 * i + 1];
            let arm = pos.xz - door.xy;
            let c = cos(door.z);
            let s = sin(door.z);
            return vec3f(door.x + arm.x * c + arm.y * s, pos.y, door.y - arm.x * s + arm.y * c);
        }
    }
    return pos;
}

// Where something is, with those of its coordinates that are near the eye: anything else is drawn from there. The world
// wraps around, see `torus.rs`.
fn near_eye(pos: vec3f) -> vec3f {
    let laps = round((pos.xz - globals.eye.xz) / AROUND);
    return vec3f(pos.x - laps.x * AROUND, pos.y, pos.z - laps.y * AROUND);
}

// How much firelight and pale light there is, 0 to 1, from how bright the brighter one is, and which of them there is, up to
// `HUES`: see `Level::lamps`.
fn lamps_of(brightest: f32, hue: u32) -> vec2f {
    let which = f32(hue) / f32(HUES);
    return brightest * min(vec2f(2.0 - 2.0 * which, 2.0 * which), vec2f(1.0));
}

// Of the last of a vertex's `level`, the warmth, 0 to 1, and the color of lamps. See `Vertex`.
fn heat_of(last: f32) -> f32 {
    return f32(u32(round(last * 255.0)) >> 4u) / 15.0;
}

fn hue_of(last: f32) -> u32 {
    return u32(round(last * 255.0)) & 15u;
}

@vertex
fn block_vertex(@location(0) at: vec3f, @location(1) tex: vec4u, @location(2) level: vec4f) -> BlockVertex {
    var out: BlockVertex;
    // As in `mesh.rs`.
    let moves = tex.y & ~31u;
    var pos = near_eye(at);
    if moves == SWAYS {
        pos = swayed(pos, level.z * 25.5);
    } else if moves == SWINGS {
        pos = swung(pos);
    }
    out.clip = globals.view_proj * vec4f(pos - globals.eye, 1.0);
    out.from_eye = pos - globals.eye;
    out.uv = vec2f(tex.xy & vec2u(31u)) / 16.0;
    out.layer = tex.z + (tex.x >> 5u) * 256u;
    out.light = f32(tex.w) / 255.0;
    out.level = vec3f(level.x, lamps_of(level.y, hue_of(level.w)));
    out.veil = snow_veil(out.from_eye);
    out.alpha = select(level.z, 0.0, moves == SWAYS);
    out.heat = heat_of(level.w);
    return out;
}

// What's in the player's hand. `pos` is as seen from the eye: right, up and back.
@vertex
fn held_vertex(@location(0) pos: vec3f, @location(1) tex: vec4u, @location(2) level: vec4f) -> BlockVertex {
    var out: BlockVertex;
    let aspect = globals.cold.z / globals.cold.w;
    out.clip = vec4f(pos.x / aspect, pos.y, 0.0, 0.0) / globals.ripples_and_leaves.w;
    // In front of everything, even what's nearer, or it would go into walls.
    out.clip.w = -pos.z;
    out.clip.z = 0.5 * out.clip.w + 0.025;
    out.from_eye = pos;
    out.uv = vec2f(tex.xy & vec2u(31u)) / 16.0;
    out.layer = tex.z + (tex.x >> 5u) * 256u;
    out.light = f32(tex.w) / 255.0;
    out.level = vec3f(level.x, lamps_of(level.y, hue_of(level.w)));
    out.heat = heat_of(level.w);
    return out;
}

// The samples of a pixel where chunks are shown, rather than the far view. The two are
// dithered together where they meet: each sample by itself, or the pixels would show as dots.
// `overlap` moves where that is nearer, in blocks.
fn near_samples(clip: vec4f, from_eye: vec3f, overlap: f32) -> u32 {
    let dither = fract(52.9829189 * fract(dot(floor(clip.xy), vec2f(0.06711056, 0.00583715))));
    // How many of them, with fractions: none to all over the 24 blocks where they meet.
    let share = (globals.near_distance - overlap - length(from_eye.xz)) / 24.0 * f32(SAMPLES);
    let count = u32(clamp(floor(share + dither), 0.0, f32(SAMPLES)));
    return (1u << count) - 1u;
}

struct Sampled {
    @location(0) color: vec4f,
    @builtin(sample_mask) samples: u32,
}

const SMOKE = vec3f(0.42, 0.42, 0.42);
const STEAM = vec3f(0.86, 0.88, 0.9);
const COLD_BREATH = vec3f(0.2, 0.52, 0.86);
// Grayer than on what's solid, to tell them apart.
const SMOKE_FIRELIGHT = vec3f(0.6, 0.48, 0.38);
const SMOKE_PALELIGHT = vec3f(0.38, 0.47, 0.6);

// The smoke between the eye and something, if the eye is in smoke.
fn add_smoke(color: vec3f, distance: f32) -> vec3f {
    // It doesn't go on past the walls.
    let hidden = globals.breath.z * (1.0 - exp(-min(distance, 6.0) * 0.4));
    let day = globals.outdoors * globals.outdoors * globals.daylight.rgb;
    let lamps = lamplight(vec2f(globals.breath.w, globals.glow.w), vec3f(0.0));
    let lit = lamps.x * SMOKE_FIRELIGHT + lamps.y * SMOKE_PALELIGHT;
    return mix(color, SMOKE * (darkness(0.0) + day + lit), hidden);
}

// `sky_level` is how much daylight there is, 0 to 1. Where there's none, nor at the eye, there's nothing for haze to show.
fn add_fog(color: vec3f, from_eye: vec3f, sky_level: f32, veil: f32) -> vec3f {
    var fog: f32;
    if globals.medium != 0u {
        fog = murk(from_eye);
    } else {
        // Haze, which becomes complete before the end of the far view.
        let distance = length(from_eye.xz) / globals.far_distance;
        fog = mix(1.0 - exp(-distance * 1.5), 1.0, smoothstep(0.65, 0.98, distance));
        let lit = max(sky_level, globals.outdoors);
        let hazy = mix(color, haze(normalize(from_eye)), fog * lit);
        // Falling snow hides what's far away, also in the shade of trees.
        return add_smoke(add_weather(hazy, from_eye, veil * min(lit * 2.0, 1.0)), length(from_eye));
    }
    return add_smoke(mix(color, haze(normalize(from_eye)), fog), length(from_eye));
}

const SUNLIGHT = vec3f(1.12, 1.06, 0.96);

const BLOOD = vec3f(0.36, 0.012, 0.01);

const FIRELIGHT = vec3f(1.2, 0.72, 0.34);
// Of pale lanterns. Unlike fire, they don't flicker.
const PALELIGHT = vec3f(0.45, 0.76, 1.2);
// Enough to make out that there's something in the dark.
const DARKNESS = vec3f(0.02, 0.021, 0.025);
// The same near the eye: enough to make out shapes, and climb out of a hole.
const NEAR_DARKNESS = vec3f(0.035, 0.037, 0.043);

// The light there is where none reaches.
fn darkness(distance: f32) -> vec3f {
    let dark = mix(NEAR_DARKNESS, DARKNESS, smoothstep(3.0, 14.0, distance));
    // Seen from outdoors at night, what's in the shade, like a trunk behind leaves, is darker than what's in the open.
    return mix(dark, min(dark, 0.5 * globals.daylight.rgb), globals.outdoors);
}

// How bright firelight is at the moment.
fn flicker() -> f32 {
    let turn = globals.ripples_and_leaves.x * 6.2831853 / RIPPLE_PERIOD;
    return 1.0 + 0.03 * sin(turn * 83.0) + 0.025 * sin(turn * 211.0 + 2.0 * sin(turn * 47.0)) + 0.015 * sin(turn * 397.0);
}

fn normal_of(from_eye: vec3f) -> vec3f {
    let n = normalize(cross(dpdx(from_eye), dpdy(from_eye)));
    return select(n, -n, dot(n, from_eye) > 0.0);
}

// How much firelight and pale light reach something, each 0 to 1, with those of torches and lanterns in hands. They go
// through walls, which shows only where they aren't seen from the eyes of whoever holds them.
fn with_hands(lamps: vec2f, from_eye: vec3f) -> vec2f {
    var most = lamps;
    for (var i = 0; i < TORCHES; i++) {
        let torch = globals.torches[i];
        let level = sqrt(abs(torch.w)) * 0.9 * max(1.0 - distance(from_eye, torch.xyz) / 12.0, 0.0);
        most = max(most, select(vec2f(level, 0.0), vec2f(0.0, level), torch.w < 0.0));
    }
    return most;
}

// How bright firelight and pale light are on something, from how much of each reaches it. It's squared because the light
// values were chosen by eye, not linear.
fn lamplight(lamps: vec2f, from_eye: vec3f) -> vec2f {
    let level = with_hands(lamps, from_eye);
    return level * level;
}

fn shade(in: BlockVertex, color: vec3f) -> vec3f {
    if glows(in.layer) {
        // Each pixel glows brighter and dimmer by itself.
        let pixel = floor(in.uv * 16.0) + 0.5;
        let cycles = 20.0 + floor(hash(pixel) * 40.0);
        let glow = sin(6.2831853 * (hash(pixel.yx + 9.0) + globals.ripples_and_leaves.x * cycles / RIPPLE_PERIOD));
        return add_smoke(add_weather(color * (1.0 + 0.35 * glow), in.from_eye, in.veil), length(in.from_eye));
    }
    let day = in.level.x * in.level.x;
    let lamps = lamplight(in.level.yz, in.from_eye);
    let lamplit = sqrt(in.light) * (lamps.x * FIRELIGHT * flicker() + lamps.y * PALELIGHT);
    let light = in.light * in.light * day * SUNLIGHT * globals.daylight.rgb + lamplit;
    // Not squared in the dark, or corners and ceilings would be black, and dark things like dirt are paler, to be seen.
    if globals.medium == IN_SNOW {
        // The snow around it lights it from all sides.
        let around = haze(normal_of(in.from_eye)) * mix(0.8, 1.4, in.light);
        return add_fog(color * (around + lamplit), in.from_eye, 1.0, 0.0);
    }
    let dark = in.light * (1.0 - max(day, max(lamps.x, lamps.y))) * darkness(length(in.from_eye)) * mix(color, vec3f(0.2), 0.3);
    return add_fog(color * light + dark, in.from_eye, in.level.x, in.veil);
}

// Seen at a glancing angle, water hides what's under it and mirrors the sky.
fn glancing(direction: vec3f) -> f32 {
    return pow(1.0 - abs(direction.y), 4.0);
}

fn mirror_sky(color: vec3f, direction: vec3f, sky_level: f32) -> vec3f {
    let mirrored = blurred_sky(vec3f(direction.x, abs(direction.y), direction.z)) * sky_level * sky_level;
    return mix(color, mirrored, glancing(direction) * 0.6);
}

// How high one set of waves is, -1 to 1: `wave` is its direction, as radians per block,
// and it goes by `cycles` times before all ripples repeat, every 64 seconds.
fn wave_height(pos: vec2f, wave: vec2f, cycles: f32, time: f32) -> f32 {
    return sin(dot(pos, wave) - time * cycles * 6.2831853 / RIPPLE_PERIOD);
}

fn hash(cell: vec2f) -> f32 {
    let p = fract(cell * vec2f(0.1031, 0.1030));
    let q = p + dot(p, p.yx + 33.33);
    return fract((q.x + q.y) * q.x * 7.13);
}

// The shade of the ripples, in steps: flat is 0. They're dashes `width` blocks wide and
// twice as long, like the specks in the textures.
fn ripple_dashes(pos: vec2f, width: f32) -> f32 {
    let row = floor(pos.y / width);
    let dash = vec2f(floor(pos.x / width / 2.0 + hash(vec2f(row, 7.0))), row);
    let at = (dash + 0.5) * vec2f(2.0, 1.0) * width;
    // Moves in steps too, like an animated texture.
    let time = floor(globals.ripples_and_leaves.x * 8.0) / 8.0;
    // Each bobs by itself, and waves go through them.
    let bob = hash(dash + 0.5);
    let cycles = 16.0 + floor(hash(dash.yx + 3.5) * 12.0);
    var height = sin(6.2831853 * (bob + time * cycles / RIPPLE_PERIOD));
    height += 0.5 * wave_height(at, vec2f(0.4, 1.3), 13.0, time) + 0.5 * wave_height(at, vec2f(-0.7, 0.9), 11.0, time);
    return clamp(round(height * 0.9), -1.0, 1.0) + step(1.65, height);
}

// `pixel` is how many blocks a pixel covers. Dashes are as big as they need to be to be seen.
fn ripples(pos: vec2f, pixel: f32) -> f32 {
    let level = clamp(log2(pixel * 12.0), 0.0, 3.0);
    let width = exp2(floor(level)) / 8.0;
    let shade = mix(ripple_dashes(pos, width), ripple_dashes(pos, width * 2.0), smoothstep(0.7, 1.0, fract(level)));
    return shade * (1.0 - smoothstep(0.3, 1.2, pixel));
}

// The same, going along with the water.
fn moving_ripples(pos: vec2f, velocity: vec2f, pixel: f32) -> f32 {
    let still = ripples(pos, pixel);
    // Little by little, or there'd be an edge where it starts to flow.
    let moves = smoothstep(0.02, 0.15, length(velocity));
    if moves == 0.0 {
        return still;
    }
    var found = 0.0;
    for (var i = 0; i < 2; i++) {
        let age = fract(globals.ripples_and_leaves.x / 4.0 + f32(i) * 0.5);
        let start = pos - velocity * (age - 0.5) * 4.0 + f32(i) * 7.3;
        found += ripples(start, pixel) * (1.0 - abs(age * 2.0 - 1.0));
    }
    return mix(still, found * (1.0 + min(length(velocity), 1.5)), moves);
}

// How far what's behind the water is from its surface, along the line of sight.
fn water_thickness(clip: vec4f, from_eye: vec3f) -> f32 {
    // The farthest sample: where something stands in front of the water, others are of that.
    var depth = 1.0;
    for (var i = 0; i < SAMPLES; i++) {
        depth = min(depth, textureLoad(depths, vec2i(clip.xy), i));
    }
    // Depth is inversely proportional to distance.
    return length(from_eye) * max(clip.z / max(depth, 1e-7) - 1.0, 0.0);
}

fn has_cracked(pixel: vec2i, progress: f32) -> bool {
    return textureLoad(textures, pixel, globals.breaking_layers.y, 0).a <= progress;
}

// How bright breaking leaves a pixel of a block: 0 if it's gone.
fn break_apart(in: BlockVertex, normal: vec3f) -> f32 {
    // Just below the surface, so that it's in the block the surface belongs to.
    let under = globals.eye + in.from_eye - normal * 0.02;
    for (var i = 0u; i < globals.breaking_layers.x; i++) {
        let inside = under - globals.breaking[i].xyz;
        if all(inside >= vec3f(0.0)) && all(inside <= vec3f(1.0)) {
            return broken_by(in, globals.breaking[i].w, globals.crumbling[i].x);
        }
    }
    return 1.0;
}

// The same for a block that's so far along, and the texture of it that crumbles.
fn broken_by(in: BlockVertex, progress: f32, crumbling: u32) -> f32 {
    if progress <= 0.0 {
        return 1.0;
    }
    let pixel = clamp(vec2i(floor(in.uv * 16.0)), vec2i(0), vec2i(15));
    if crumbling != 0xffffu {
        // Not the snow around it.
        let gone = in.layer == crumbling && hash(vec2f(pixel) + 0.5) < progress * 0.9;
        return select(1.0, 0.0, gone);
    }
    if has_cracked(pixel, progress) {
        return 0.22;
    }
    // Light catches the lower edge of a crack.
    if pixel.y > 0 && has_cracked(pixel - vec2i(0, 1), progress) {
        return 1.3;
    }
    return 1.0;
}

// A pixel of a spring's water: bubbles come up, more of them the bigger it is, the most in the middle.
fn bubbling(rgb: vec3f, pixel: vec2f, tier: f32) -> vec3f {
    let time = globals.ripples_and_leaves.x;
    let cell = floor(pixel / 2.0);
    let cycles = 32.0 + floor(hash(cell + 11.5) * 40.0);
    let part = time * cycles / RIPPLE_PERIOD + hash(cell.yx + 5.5);
    let born = hash(cell + 0.5 + 3.0 * (floor(part) % 16.0));
    let middle = 1.0 - length(pixel - 7.5) / (4.0 + 3.0 * tier);
    // Each is there for a moment, then bursts.
    let bubble = born < 0.35 + 0.15 * tier + 0.3 * middle && fract(part) < 0.6;
    let ring = fract(part) > 0.4 && hash(pixel + 0.5) < 0.5;
    return select(rgb * (0.85 + 0.3 * hash(pixel + floor(part))), vec3f(0.44, 0.58, 0.64), bubble && !ring);
}

// Leaves turn yellow.
fn turned(rgb: vec3f) -> vec3f {
    return mix(rgb, dot(rgb, vec3f(0.3, 0.6, 0.1)) * vec3f(2.5, 1.45, 0.25), globals.season.x);
}

@fragment
fn solid_fragment(in: BlockVertex) -> Sampled {
    let normal = normal_of(in.from_eye);
    let color = textureSample(textures, texture_sampler, in.uv, in.layer);
    let broken = break_apart(in, normal);
    let samples = near_samples(in.clip, in.from_eye, 0.0);
    if color.a < 0.5 || broken == 0.0 || samples == 0u {
        discard;
    }
    var rgb = color.rgb;
    if in.layer - globals.breaking_layers.w < 2u && rgb.g > rgb.r {
        // All but the twigs.
        if hash(floor(in.uv * 8.0) + 0.5) < globals.ripples_and_leaves.y {
            discard;
        }
        rgb = turned(rgb);
    }
    if in.layer == u32(globals.ripples_and_leaves.z) || in.layer == u32(globals.season.y) {
        rgb = turned(rgb);
    }
    let spring = in.layer - globals.breaking_layers.z;
    if spring < 4u && rgb.b > rgb.r * 1.6 {
        rgb = bubbling(rgb, floor(in.uv * 16.0), f32(spring));
    }
    if hash(floor(in.uv * 16.0) + 3.5) < in.alpha {
        rgb = mix(rgb, BLOOD, 0.8);
    }
    if is_thermal() {
        return Sampled(vec4f(thermal_block(in, globals.eye + in.from_eye, normal, rgb * broken), 1.0), samples);
    }
    if is_flow() && normal.y > 0.5 {
        // Over water that's frozen, also if snow lies on that.
        let pos = globals.eye + in.from_eye;
        let top = flow_in(vec2i(floor(pos.xz))).w;
        if top > 0.0 && pos.y > top + 0.05 && pos.y < top + 2.05 {
            return Sampled(vec4f(flow_color(pos.xz) * mix(0.5, 1.0, in.light), 1.0), samples);
        }
    }
    if is_stress() {
        let stress = surface_stress(globals.eye + in.from_eye, normal);
        let detail = in.light * mix(0.45, 1.1, brightness(rgb * broken));
        return Sampled(vec4f(stress_look(stress, detail, in.from_eye, in.veil), 1.0), samples);
    }
    return Sampled(vec4f(shade(in, rgb * broken), 1.0), samples);
}

@fragment
fn held_fragment(in: BlockVertex) -> @location(0) vec4f {
    let color = textureSample(textures, texture_sampler, in.uv, in.layer);
    if color.a < 0.5 {
        discard;
    }
    if is_thermal() {
        // It's as warm as the air where the eye is.
        return vec4f(thermal_block(in, globals.eye, vec3f(0.0), color.rgb), 1.0);
    }
    if is_stress() {
        return vec4f(stress_look(0.0, in.light * mix(0.45, 1.1, brightness(color.rgb)), in.from_eye, 0.0), 1.0);
    }
    return vec4f(shade(in, color.rgb), 1.0);
}

// A block that's about to be placed, in the stress view.
@fragment
fn ghost_fragment(in: BlockVertex) -> @location(0) vec4f {
    let color = textureSample(textures, texture_sampler, in.uv, in.layer);
    if color.a < 0.5 {
        discard;
    }
    let detail = in.light * mix(0.6, 1.1, brightness(color.rgb));
    return vec4f(stress_look(in.alpha, detail, in.from_eye, 0.0), 0.75);
}

@fragment
fn water_fragment(in: BlockVertex) -> Sampled {
    let color = textureSample(textures, texture_sampler, in.uv, in.layer);
    let normal = normal_of(in.from_eye);
    let pos = (globals.eye + in.from_eye).xz;
    let footprint = fwidth(pos);
    let samples = near_samples(in.clip, in.from_eye, 0.0);
    if samples == 0u {
        discard;
    }
    if is_thermal() {
        // Warmth doesn't show through it.
        let found = surface_temperature(globals.eye + in.from_eye, normal);
        let temperature = select(max(found, 0.0), min(found, 0.0), in.layer == u32(globals.cover_corner.z));
        return Sampled(vec4f(thermal_look(temperature, in.light * 0.8, in.from_eye, in.veil), 1.0), samples);
    }
    if is_flow() {
        let inside = pos - normal.xz * 0.05;
        return Sampled(vec4f(flow_color(inside) * mix(0.4, 1.0, in.light), 0.9), samples);
    }
    if is_stress() {
        return Sampled(vec4f(stress_look(0.0, in.light * 0.4, in.from_eye, in.veil), 0.8), samples);
    }
    let direction = normalize(in.from_eye);
    var alpha = color.a;
    if globals.medium == 0u {
        // Murky: the deeper, the less shows through.
        alpha = 1.0 - (1.0 - alpha) * exp(-water_thickness(in.clip, in.from_eye) * 0.5);
    }
    let white_color = shade(in, vec3f(0.55, 0.67, 0.73));
    if abs(normal.y) <= 0.5 {
        // It falls. Its sides don't mirror the sky.
        let y = globals.eye.y + in.from_eye.y;
        let side = round(normal.xz);
        let white = flow_at(pos - side * 0.3).z;
        let across = dot(pos, vec2f(-side.y, side.x));
        // The most where it lands.
        let below = flow_in(vec2i(floor(pos + side * 0.3))).w;
        let foot = select(0.0, 1.0 - smoothstep(0.0, 0.8, floor(y * 16.0) / 16.0 - below - 0.5), below > 0.0);
        let near = 1.0 - smoothstep(0.1, 0.5, max(max(footprint.x, footprint.y), fwidth(y)));
        let streaks = mix(0.25, falling_foam(across, y, 0.52 + 0.3 * foot), near);
        let body = mix(shade(in, color.rgb), shade(in, vec3f(0.12, 0.24, 0.33)), white * 0.7);
        return Sampled(vec4f(mix(body, white_color, white * streaks * 0.7), mix(alpha, 1.0, white * 0.85)), samples);
    }
    var out = mirror_sky(shade(in, color.rgb), direction, in.level.x);
    // Not on ice.
    if in.layer != u32(globals.cover_corner.z) {
        let flow = flow_at(pos);
        let pixel = max(footprint.x, footprint.y);
        out *= 1.0 + 0.08 * moving_ripples(pos, flow.xy, pixel);
        // The pixels of foam stay where they are, like those of textures. Otherwise currents would tear them apart.
        let at = (floor(pos * 16.0) + 0.5) / 16.0;
        let flow_there = flow_at(at);
        let foot = foot_of_fall(vec3f(at.x, globals.eye.y + in.from_eye.y, at.y));
        let cover = 0.33 * flow_there.z + 0.4 * foot;
        let white = mix(foam(at, flow_there.xy, cover), cover * 0.5, smoothstep(0.1, 0.5, pixel)) * 0.7;
        out = mix(out, white_color, white);
        alpha = mix(alpha, 1.0, white);
    }
    return Sampled(vec4f(out, mix(alpha, 0.98, glancing(direction))), samples);
}

// Flames are in a box of voxels as big as the pixels of textures, from here to here in the fire's block.
const FLAMES_FROM = vec3f(1.0, 1.0, 1.0);
const FLAMES_TO = vec3f(15.0, 24.0, 15.0);

struct FlameVertex {
    @builtin(position) clip: vec4f,
    @location(0) from_eye: vec3f,
    // The corner of the fire's block.
    @location(1) @interpolate(flat) block: vec3f,
    @location(2) @interpolate(flat) veil: f32,
    // How high the flames are, 0 to 1.
    @location(3) @interpolate(flat) high: f32,
    // How big they are, next to a campfire's, and whether they're in the player's hand.
    @location(4) @interpolate(flat) size_and_held: vec2f,
    // How hard bellows blow on them, 0 to 1.
    @location(5) @interpolate(flat) blown: f32,
    // What makes them flicker unlike others.
    @location(6) @interpolate(flat) seed: i32,
}

// `corner` is which corner of the box it is: 0 or 1 along each axis. In w, it's how high the flames are, 0 to 255.
@vertex
fn flame_vertex(@location(0) at: vec3f, @location(1) corner: vec4u, @location(2) look: vec4f) -> FlameVertex {
    var out: FlameVertex;
    let block = near_eye(at);
    let pos = block + mix(FLAMES_FROM, FLAMES_TO, vec3f(corner.xyz)) / 16.0 * look.x;
    out.size_and_held = look.xy;
    out.blown = look.z;
    out.seed = i32(round(look.w * 255.0));
    out.clip = globals.view_proj * vec4f(pos - globals.eye, 1.0);
    out.from_eye = pos - globals.eye;
    out.block = block;
    out.high = f32(corner.w) / 255.0;
    out.veil = 1.0 - (1.0 - snow_veil(block - globals.eye)) * (1.0 - clouds(block - globals.eye).a);
    return out;
}

fn hash3(p: vec3i) -> f32 {
    // It repeats along y, because time does.
    let q = vec3u(vec3i(p.x, p.y & 255, p.z)) * vec3u(1597334677u, 3812015801u, 2798796415u);
    var n = (q.x ^ q.y ^ q.z) * 1597334677u;
    n = (n ^ (n >> 15u)) * 2246822519u;
    return f32((n ^ (n >> 13u)) & 0xffffu) / 65535.0;
}

// Random, but smooth, 0 to 1.
fn billow3(p: vec3f, seed: vec3i) -> f32 {
    let cell = vec3i(floor(p)) + seed;
    let f = smoothstep(vec3f(0.0), vec3f(1.0), fract(p));
    var sides: array<f32, 2>;
    for (var y = 0; y < 2; y++) {
        let a = mix(hash3(cell + vec3i(0, y, 0)), hash3(cell + vec3i(1, y, 0)), f.x);
        let b = mix(hash3(cell + vec3i(0, y, 1)), hash3(cell + vec3i(1, y, 1)), f.x);
        sides[y] = mix(a, b, f.z);
    }
    return mix(sides[0], sides[1], f.y);
}

// How hot a voxel is: 1 in the middle of the fire, and 0 where flames end.
fn flame_heat(voxel: vec3f, seed: vec3i, high: f32, blown: f32) -> f32 {
    let p = (voxel + 0.5) / 16.0 - vec3f(0.5, 0.0, 0.5);
    let time = globals.ripples_and_leaves.x;
    let turn = time * 6.2831853 / RIPPLE_PERIOD;
    // Low flames are small, and the last of them are faint.
    let size = mix(0.4, 1.0, high);
    let up = p.y / (1.25 * size);
    let phase = f32(seed.x % 7);
    let sway = vec2f(sin(turn * 61.0 - p.y * 4.0 + phase), sin(turn * 47.0 - p.y * 5.0 + phase * 2.0)) * 0.1 * up;
    let cone = 1.12 - length(p.xz - sway) / (0.3 * size) - up * 0.8 - up * up * 0.4 - pow(1.0 - high, 4.0) + 0.3 * blown;
    // Too far out for any flame.
    if cone < -0.7 {
        return 0.0;
    }
    // Rising, and stretched upward.
    let big = billow3(vec3f(p.x * 5.5, p.y * 3.6 - time * 4.0, p.z * 5.5), seed);
    let small = billow3(vec3f(p.x * 11.0, p.y * 6.0 - time * 8.0, p.z * 11.0), seed + 31);
    return cone + ((big - 0.5) * 1.5 + (small - 0.5) * 0.7) * (0.35 + 0.65 * min(up * 2.0, 1.0));
}

fn flame_color(heat: f32) -> vec3f {
    // In steps, like everything.
    let h = floor(heat * 8.0) / 8.0;
    var color = mix(vec3f(0.62, 0.05, 0.004), vec3f(1.0, 0.2, 0.012), smoothstep(0.0, 0.25, h));
    color = mix(color, vec3f(1.0, 0.5, 0.06), smoothstep(0.2, 0.5, h));
    return mix(color, vec3f(1.0, 0.86, 0.42), smoothstep(0.5, 0.9, h));
}

// Goes along the line of sight, voxel by voxel.
@fragment
fn flame_fragment(in: FlameVertex) -> @location(0) vec4f {
    // In voxels, all along.
    let voxels = 16.0 / in.size_and_held.x;
    let start = (globals.eye - in.block) * voxels;
    let ray = in.from_eye * voxels;
    let inverse = 1.0 / select(ray, vec3f(1e-5), abs(ray) < vec3f(1e-5));
    let sides = min((FLAMES_FROM - start) * inverse, (FLAMES_TO - start) * inverse);
    var t = max(max(sides.x, max(sides.y, sides.z)), 0.0);
    // Up to what's solid. Depth is inversely proportional to distance.
    var depth = 1.0;
    for (var i = 0; i < SAMPLES; i++) {
        depth = min(depth, textureLoad(depths, vec2i(in.clip.xy), i));
    }
    let end = select(min(in.clip.z / max(depth, 1e-7), 1.0), 1.0, in.size_and_held.y > 0.5);

    let seed = vec3i(in.seed * 37 & 1023, 0, in.seed * 59 & 1023);
    let way = sign(inverse);
    let scale = length(ray);
    var voxel = clamp(floor(start + ray * t + way * 1e-3), FLAMES_FROM, FLAMES_TO - 1.0);
    var color = vec3f(0.0);
    var through = 1.0;
    for (var i = 0; i < 64; i++) {
        if t >= end || through < 0.03 || any(voxel < FLAMES_FROM) || any(voxel >= FLAMES_TO) {
            break;
        }
        let exits = (voxel + max(way, vec3f(0.0)) - start) * inverse;
        let next = min(exits.x, min(exits.y, exits.z));
        let heat = flame_heat(voxel, seed, in.high, in.blown);
        if heat > 0.0 {
            // Even where only a corner is crossed, or voxels would be a blur.
            let length = max((min(next, end) - t) * scale, 0.8);
            let hidden = 1.0 - exp(-length * (0.16 + 0.5 * heat));
            // White-hot inside, if it's blown on.
            let white = in.blown * smoothstep(0.35, 1.0, floor(heat * 8.0) / 8.0);
            color += through * hidden * mix(flame_color(heat), vec3f(1.0, 0.96, 0.8), white);
            through *= 1.0 - hidden;
        }
        t = next;
        voxel += select(vec3f(0.0), way, exits <= vec3f(next));
    }
    let alpha = 1.0 - through;
    if alpha <= 0.0 {
        discard;
    }
    if is_thermal() {
        return vec4f(thermal_color(FIRE), alpha * (1.0 - in.veil));
    }
    if is_stress() {
        return vec4f(stress_color(0.0) * 1.3, alpha * 0.5 * (1.0 - in.veil));
    }
    return vec4f(add_smoke(color / alpha * 1.1, length(in.from_eye)), alpha * (1.0 - in.veil));
}

// A puff of smoke, or of steam if its layer is 1, or of a dragon's cold breath if it's 2: thinner towards its edges, in big pixels like the textures.
@fragment
fn smoke_fragment(in: BlockVertex) -> @location(0) vec4f {
    let pixel = floor(in.uv * 8.0);
    let lump = hash(pixel + 0.5) * 0.35;
    let thick = clamp(1.15 - length((pixel + 0.5) / 4.0 - 1.0) - lump, 0.0, 1.0);
    let lamps = lamplight(in.level.yz, in.from_eye);
    let light = mix(darkness(length(in.from_eye)), SUNLIGHT * globals.daylight.rgb, in.level.x * in.level.x)
        + lamps.x * SMOKE_FIRELIGHT + lamps.y * SMOKE_PALELIGHT;
    // Splinters of ice glint in the cold.
    let cold = mix(COLD_BREATH, vec3f(1.0), step(0.85, hash(pixel + 7.5)));
    let color = select(select(SMOKE, STEAM, in.layer == PUFF_STEAM), cold, in.layer == PUFF_COLD);
    return vec4f(add_fog(color * light, in.from_eye, in.level.x, in.veil), thick * in.alpha);
}

// The snow and rain in the air, see `Precipitation`.
struct FallVertex {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(flat) color: vec4f,
}

// Half the width of a flake, in blocks; half that of a drop's streak, and its length; and how big splashes get.
const FLAKE = 0.028;
const DROP = vec2f(0.006, 0.7);
const SPLASH = 0.025;

// Three random numbers, 0 to 1.
fn random(number: vec2u) -> vec3f {
    var n = vec3u(number, 1u) * 1664525u + 1013904223u;
    n.x += n.y * n.z;
    n.y += n.z * n.x;
    n.z += n.x * n.y;
    n ^= n >> vec3u(16u);
    n.x += n.y * n.z;
    n.y += n.z * n.x;
    n.z += n.x * n.y;
    return vec3f(n >> vec3u(8u)) / 16777216.0;
}

// Of the column of a place, what rain and snow land on.
struct Ground {
    // The y of its top, and the y over which it's open.
    top: f32,
    open: f32,
    splashes: bool,
    // How much firelight and pale light there is.
    lamps: vec2f,
}

fn ground_at(from_eye: vec3f) -> Ground {
    let cell = vec2i(floor(globals.eye.xz + from_eye.xz) - globals.ground_corner.xy);
    let found = vec4u(round(textureLoad(ground, cell, 0) * 255.0));
    let y = f32(found.x + (found.y & 1u) * 256u);
    let lamps = lamps_of(f32(found.w) / 255.0, found.y >> 4u);
    return Ground(y + f32(found.z) / 255.0, y + 1.0, (found.y & 2u) != 0u, lamps);
}

@vertex
fn fall_vertex(@builtin(vertex_index) i: u32) -> FallVertex {
    var out: FallVertex;
    // Nowhere, if it's not seen.
    out.clip = vec4f(0.0, 0.0, -1.0, 1.0);
    let quad = i / 6u;
    let kind = quad / FALL_NUMBERS;
    let number = quad % FALL_NUMBERS;
    let corner = array(vec2f(-1.0), vec2f(1.0, -1.0), vec2f(1.0), vec2f(-1.0), vec2f(1.0), vec2f(-1.0, 1.0))[i % 6u];

    let fall = globals.falls[kind];
    let fallen = globals.fallen[kind * FALL_PACES + number % FALL_PACES];
    var seed = vec2u(quad, 0u);
    var age = 0.0;
    if kind == SPLASHES {
        // Somewhere else each time.
        let turns = fallen.w + random(seed).z;
        age = fract(turns);
        seed.y = 1u + u32(turns);
    }
    // Wherever the eye is, the box around it is full.
    var p = (fract(random(seed) + fallen.xyz) - 0.5) * fall.w;
    if kind < RAINS {
        p.x += 0.3 * sin(globals.ripples_and_leaves.x * 6.2831853 / RIPPLE_PERIOD * 15.0 + f32(number));
    }
    let under = ground_at(p);
    if kind == SPLASHES {
        p.y = under.top - globals.eye.y;
    }
    let is_open = select(globals.eye.y + p.y >= under.open, under.splashes, kind == SPLASHES);
    let middle = globals.view_proj * vec4f(p, 1.0);
    // Those up close would be bars across the screen.
    let nearest = select(select(2.0, 1.0, kind == SPLASHES), 0.4, kind < RAINS);
    if !is_open || middle.w < nearest || globals.eye.y + p.y > globals.aurora.z {
        return out;
    }

    let m = globals.view_proj;
    // How much of the screen a block is, if it's one block away.
    let scale = vec2f(length(vec3f(m[0].x, m[1].x, m[2].x)), length(vec3f(m[0].y, m[1].y, m[2].y)));
    var rgb = vec3f(0.62, 0.68, 0.75);
    var alpha = 1.0;
    if kind < RAINS {
        out.clip = middle + vec4f(corner * scale * FLAKE, 0.0, 0.0);
        rgb = vec3f(0.82, 0.86, 0.92);
    } else if kind == RAINS {
        let along = normalize(fall.xyz);
        let across = normalize(cross(along, p)) * DROP.x;
        out.clip = m * vec4f(p + across * corner.x + along * DROP.y * (0.5 + 0.5 * corner.y), 1.0);
        alpha = 0.4;
    } else {
        let size = SPLASH * (0.4 + 0.6 * age);
        out.clip = middle + vec4f((corner + vec2f(0.0, 1.0)) * vec2f(1.0, 0.6) * scale * size, 0.0, 0.0);
        alpha = 0.5 * (1.0 - age);
    }
    let lamps = lamplight(under.lamps, p);
    let light = SUNLIGHT * globals.daylight.rgb + lamps.x * select(SMOKE_FIRELIGHT, FIRELIGHT, kind < RAINS)
        + lamps.y * select(SMOKE_PALELIGHT, PALELIGHT, kind < RAINS);
    let veil = snow_veil(p);
    out.color = vec4f(add_smoke(mix(rgb * light, snow_color(), veil), length(p)), alpha);
    return out;
}

@fragment
fn fall_fragment(in: FallVertex) -> @location(0) vec4f {
    return in.color;
}

// What thermal vision shows of a room.
struct RoomVertex {
    @builtin(position) clip: vec4f,
    @location(0) color: vec4f,
}

@vertex
fn room_vertex(@location(0) at: vec3f, @location(1) color: vec4f) -> RoomVertex {
    let from_eye = near_eye(at) - globals.eye;
    // What hides the walls hides this too.
    var seen = 1.0 - snow_veil(from_eye);
    if globals.medium != 0u {
        seen *= 1.0 - murk(from_eye);
    }
    return RoomVertex(globals.view_proj * vec4f(from_eye, 1.0), vec4f(pow(color.rgb, vec3f(2.2)), color.a * seen));
}

@fragment
fn room_fragment(in: RoomVertex) -> @location(0) vec4f {
    return in.color;
}

struct FarVertex {
    @builtin(position) clip: vec4f,
    @location(0) from_eye: vec3f,
    @location(1) @interpolate(flat) color: vec4f,
    @location(2) @interpolate(perspective, centroid) veil: f32,
}

@vertex
fn far_vertex(@location(0) at: vec3f, @location(1) color: vec4f) -> FarVertex {
    var out: FarVertex;
    let pos = near_eye(at);
    out.clip = globals.view_proj * vec4f(pos - globals.eye, 1.0);
    // Behind the chunks it overlaps, though it may stick out of them. Depth is inversely proportional to distance.
    out.clip.z *= 0.9;
    out.from_eye = pos - globals.eye;
    out.color = vec4f(pow(color.rgb, vec3f(2.2)), color.a);
    out.veil = snow_veil(out.from_eye);
    return out;
}

@fragment
fn far_fragment(in: FarVertex) -> Sampled {
    // The far view isn't quite where the chunks are, so without an overlap, a sample can be too near for
    // one and too far for the other: a hole. Trees need less, with the ground behind them.
    let is_tree = in.color.a > 0.5 && in.color.a < 0.83;
    let samples = ((1u << u32(SAMPLES)) - 1u) & ~near_samples(in.clip, in.from_eye, select(16.0, 6.0, is_tree));
    if samples == 0u {
        discard;
    }
    return Sampled(far_look(in), samples);
}

// Where it's too far for chunks. Without a mask or `discard`, the GPU can skip what's hidden.
@fragment
fn farther_fragment(in: FarVertex) -> @location(0) vec4f {
    return far_look(in);
}

fn far_look(in: FarVertex) -> vec4f {
    let is_tree = in.color.a > 0.5 && in.color.a < 0.83;
    // Trees that turn in autumn, then shed their leaves.
    let kind = u32(round(in.color.a * 255.0));
    var rgb = in.color.rgb;
    if kind == TURNS || kind == TURNS - TREE_SIDE {
        rgb = mix(turned(rgb), vec3f(0.1, 0.075, 0.055), globals.ripples_and_leaves.y);
    }
    let layers = cover_at(globals.eye + in.from_eye);
    // Less of it stays on branches, and hardly any on those that are bare.
    var snowy = min(layers, 1.0) * clamp(in.color.a * 2.0 - 1.0, 0.0, 1.0);
    if is_tree {
        snowy = min(layers * 0.35, 1.0) * select(0.03, 0.95, in.color.a > 0.7);
    }
    if kind == TURNS || kind == TURNS - TREE_SIDE {
        snowy *= 1.0 - 0.8 * globals.ripples_and_leaves.y;
    }
    if kind == ROCK_SIDE || kind == LAVA {
        snowy = 0.0;
    }
    // The sides of things are darker, snowy or not.
    let white = vec3f(0.82, 0.86, 0.92) * mix(0.72, 1.0, in.color.a);
    var color = mix(rgb, white, snowy) * SUNLIGHT * globals.daylight.rgb;
    if kind == LAVA {
        // It glows, by day or night.
        color = rgb;
    }
    if in.color.a < 0.5 {
        // It freezes over in stages.
        let ice = ice_at((globals.eye + in.from_eye).xz);
        let thickness = ice_on(kind % WATER_SIDE, ice);
        // Where it steps down, it's darker, like the sides of the land.
        let light = select(1.0, 0.7, kind >= WATER_SIDE);
        let thin = smoothstep(ICE_THIN.x, ICE_THIN.y, thickness);
        let carries = smoothstep(ICE_CARRIES.x, ICE_CARRIES.y, thickness);
        rgb = mix(rgb, vec3f(0.12, 0.21, 0.26) * light, thin);
        rgb = mix(rgb, vec3f(0.16, 0.29, 0.38) * light, carries);
        rgb = mix(rgb, vec3f(0.38, 0.52, 0.61) * light, smoothstep(ICE_THICK.x, ICE_THICK.y, thickness));
        let snow = carries * min(ice.w, 1.0);
        rgb = mix(rgb, vec3f(0.82, 0.86, 0.92) * light, snow);
        let frozen = rgb * SUNLIGHT * globals.daylight.rgb;
        color = mix(mirror_sky(frozen, normalize(in.from_eye), 1.0), frozen, carries);
    }
    if is_thermal() {
        var temperature = outdoor_temperature(globals.eye.y + in.from_eye.y);
        if in.color.a < 0.5 && ice_on(kind % WATER_SIDE, ice_at((globals.eye + in.from_eye).xz)) < 0.02 {
            temperature = max(temperature, 0.0);
        }
        if kind == LAVA {
            temperature = FIRE;
        }
        // Like blocks, whose sides are darker too.
        let detail = mix(0.6, 1.0, brightness(mix(rgb, white, snowy)));
        return vec4f(thermal_look(temperature, detail, in.from_eye, in.veil), 1.0);
    }
    if is_stress() {
        let detail = mix(0.45, 1.0, brightness(mix(rgb, white, snowy)));
        return vec4f(stress_look(0.0, detail, in.from_eye, in.veil), 1.0);
    }
    return vec4f(add_fog(color, in.from_eye, 1.0, in.veil), 1.0);
}

struct SkyVertex {
    @builtin(position) clip: vec4f,
    @location(0) direction: vec4f,
}

@vertex
fn sky_vertex(@builtin(vertex_index) i: u32) -> SkyVertex {
    // One triangle that covers the screen, infinitely far.
    let xy = vec2f(f32(i & 1u), f32(i >> 1u)) * 4.0 - 1.0;
    var out: SkyVertex;
    out.clip = vec4f(xy, 0.0, 1.0);
    out.direction = globals.unproject * vec4f(xy, 1.0, 1.0);
    return out;
}

@fragment
fn sky_fragment(in: SkyVertex) -> @location(0) vec4f {
    if is_thermal() {
        let direction = normalize(in.direction.xyz / in.direction.w);
        return vec4f(thermal_sky(direction), 1.0);
    }
    if is_stress() {
        return vec4f(stress_sky(normalize(in.direction.xyz / in.direction.w)), 1.0);
    }
    return vec4f(add_smoke(sky(normalize(in.direction.xyz / in.direction.w)), 1000.0), 1.0);
}

struct HudVertex {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) layer: u32,
    @location(2) @interpolate(flat) textured: u32,
    @location(3) color: vec4f,
    @location(4) depth: f32,
}

@vertex
fn hud_vertex(@location(0) pos: vec3f, @location(1) tex: vec4u, @location(2) color: vec4f) -> HudVertex {
    var out: HudVertex;
    out.clip = vec4f(pos.xy, 0.0, 1.0);
    out.depth = pos.z;
    out.uv = vec2f(tex.xy & vec2u(31u)) / 16.0;
    out.layer = tex.z + (tex.x >> 5u) * 256u;
    out.textured = tex.w;
    out.color = vec4f(pow(color.rgb, vec3f(2.2)), color.a);
    return out;
}

@fragment
fn hud_fragment(in: HudVertex) -> @location(0) vec4f {
    if in.textured == 1u {
        return in.color * textureSampleLevel(textures, texture_sampler, in.uv, in.layer, 0.0);
    }
    if in.textured == HUD_SHAPE {
        return vec4f(in.color.rgb, in.color.a * textureSampleLevel(textures, texture_sampler, in.uv, in.layer, 0.0).a);
    }
    if in.textured == HUD_MAP {
        let size = vec2f(MAP_SIZE);
        let texel = clamp(in.uv * size, vec2f(0.0), size - 1.0);
        // Where the land isn't known, there's nothing.
        let land = textureLoad(map, vec2u(texel), 0);
        return vec4f(pow(land.rgb, vec3f(2.2)), land.a);
    }
    // An outline, behind something. What it's around is just as near.
    if in.textured == HUD_OUTLINE && textureLoad(depths, vec2i(in.clip.xy), 0) > in.depth * 1.01 {
        discard;
    }
    return in.color;
}

// How long after the frost starts growing it gets here, where `p` is in units of the screen's
// height, and `inward` is how far it is from the edges. Frost grows as feathers: each has a
// spine, with barbs off both sides.
fn frost_time(p: vec2f, inward: f32) -> f32 {
    let q = p * 8.0;
    // The nearest feather's middle, and which way it points.
    var nearest = 9.0;
    var offset = vec2f(0.0);
    var angle = 0.0;
    for (var i = 0; i < 9; i++) {
        let cell = floor(q) + vec2f(f32(i % 3), f32(i / 3)) - 1.0;
        let middle = cell + vec2f(hash(cell + 11.5), hash(cell.yx + 47.5));
        let distance = length(q - middle);
        if distance < nearest {
            nearest = distance;
            offset = q - middle;
            angle = hash(cell + 83.5) * 6.2831853;
        }
    }
    let along = dot(offset, vec2f(cos(angle), sin(angle)));
    let across = abs(dot(offset, vec2f(-sin(angle), cos(angle))));
    let spine = smoothstep(0.12, 0.0, across);
    let barb = smoothstep(0.5, 0.95, abs(fract((along - across) * 3.5) * 2.0 - 1.0)) * smoothstep(0.75, 0.1, across);
    let feather = max(spine, barb * 0.75);
    let speck = hash(floor(p * 225.0) + 0.5);
    return inward * 3.0 + 0.5 * (1.0 - feather) + 0.1 * speck;
}

// The breath, as how much it hides: a puff that starts below the middle, then rises, spreads and fades.
fn breath(p: vec2f) -> f32 {
    let age = globals.breath.y / 0.7;
    if age > 1.0 || globals.medium != 0u || globals.sight.w != 0 {
        return 0.0;
    }
    let puff = p - vec2f(0.03 * age, 0.3 - 0.16 * age);
    let size = 0.03 + 0.11 * sqrt(age);
    let lump = hash(floor(puff * 75.0) + 0.5) * 0.45;
    let thick = clamp(1.2 - length(puff * vec2f(0.75, 1.0)) / size - lump, 0.0, 1.0);
    return floor(thick * 5.0 + 0.5) / 5.0 * smoothstep(0.0, 0.12, age) * (1.0 - age) * globals.breath.x * 0.75;
}

@vertex
fn cold_vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(i & 1u), f32(i >> 1u)) * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn cold_fragment(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    let size = globals.cold.zw;
    // In big pixels, like the textures.
    let pixel = max(floor(size.y / 225.0), 1.0);
    let p = ((floor(clip.xy / pixel) + 0.5) * pixel - size * 0.5) / size.y;
    let to_edge = max(size * 0.5 / size.y - abs(p), vec2f(0.0));
    // Corners count as nearer to the edge.
    let inward = min(to_edge.x, to_edge.y) * mix(0.5, 1.0, smoothstep(0.0, 0.4, max(to_edge.x, to_edge.y)));
    let frost = globals.cold.x;
    let glow = globals.cold.y;

    // Seen by what light there is, but never too dark to notice.
    let light = mix(0.3, 0.9, clamp(globals.daylight.g, 0.0, 1.0));
    var color = vec3f(1.0, 0.42, 0.1);
    var alpha = glow * 0.14 * pow(max(1.0 - inward / 0.35, 0.0), 2.0);
    if frost > 0.0 {
        // Even at its strongest, it stays near the edges, and what's behind it shows through.
        let age = frost * 0.55 + min(frost, 0.15) - frost_time(p, inward);
        let ice = clamp(floor(age * 6.0 + 1.0) / 5.0, 0.0, 1.0) * 0.5;
        let white = mix(vec3f(0.5, 0.74, 1.0), vec3f(0.85, 0.94, 1.0), ice) * light;
        // Over the glow, which tints it.
        let tinted = mix(white, vec3f(1.0, 0.55, 0.22) * max(light, 0.45), glow * 0.25);
        color = mix(color, tinted, ice / max(ice + alpha * (1.0 - ice), 0.001));
        alpha = ice + alpha * (1.0 - ice);
    }
    let mist = breath(p);
    let total = mist + alpha * (1.0 - mist);
    color = mix(color, vec3f(0.85, 0.9, 0.95) * light, mist / max(total, 0.001));
    return vec4f(color, total);
}

// How far the middle of the tube is from that of the world, and half of how thick it is.
const GLOBE_RING = 1.0;
const GLOBE_TUBE = 0.45;
// How high a block is. It's exaggerated.
const GLOBE_BLOCK = 0.0002;

struct GlobeVertex {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    // Where it is in `map`.
    @location(1) uv: vec2f,
}

// The directions out of the tube, east and south.
fn globe_axes(uv: vec2f) -> mat3x3f {
    let around = (uv.x - 0.5) * 6.2831853;
    let up = (0.5 - uv.y) * 6.2831853;
    let out = vec3f(sin(around), 0.0, cos(around));
    let normal = out * cos(up) + vec3f(0.0, sin(up), 0.0);
    let east = vec3f(cos(around), 0.0, -sin(around));
    let south = out * sin(up) - vec3f(0.0, cos(up), 0.0);
    return mat3x3f(normal, east, south);
}

// One of the pixels of the whole world, from its north west: its color, and how high it is.
fn globe_texel(p: vec2i) -> vec4f {
    let around = globals.globe.xy;
    let land = textureLoad(map, (p + around) % around, 0);
    let unknown = globals.globe_unknown;
    if unknown.w == 0.0 {
        return land;
    }
    // On the player's map, that's how well it's known instead.
    return vec4f(mix(unknown.rgb, land.rgb, land.a * f32(unknown.w == 1.0)), 0.0);
}

// The color of the land, and in w, how high it is. It's the same all the way around, so samplers don't do.
fn globe_at(uv: vec2f) -> vec4f {
    if globals.globe_unknown.w != 0.0 {
        // The player's map has sharp pixels, as when it's flat.
        return globe_texel(vec2i(floor(uv * vec2f(globals.globe.xy))));
    }
    let p = uv * vec2f(globals.globe.xy) - 0.5;
    let corner = vec2i(floor(p));
    let part = fract(p);
    let north = mix(globe_texel(corner), globe_texel(corner + vec2i(1, 0)), part.x);
    let south = mix(globe_texel(corner + vec2i(0, 1)), globe_texel(corner + vec2i(1, 1)), part.x);
    return mix(north, south, part.y);
}

// The same for a pixel of the screen, which goes this far to the right and down. Sharp where the pixels of the map are bigger,
// but where many are in one, it's all of them and not any one, or it would flicker.
fn globe_land(uv: vec2f, right: vec2f, down: vec2f) -> vec4f {
    if globals.globe_unknown.w == 0.0 {
        return globe_at(uv);
    }
    var sum = vec4f(0.0);
    for (var i = 0; i < 16; i++) {
        let part = (vec2f(vec2i(i % 4, i / 4)) + 0.5) / 4.0 - 0.5;
        sum += globe_at(uv + right * part.x + down * part.y);
    }
    return sum / 16.0;
}

@vertex
fn globe_vertex(@builtin(vertex_index) i: u32) -> GlobeVertex {
    let square = vec2u(i / 6u % GLOBE_GRID.x, i / 6u / GLOBE_GRID.x);
    // Two triangles, seen from outside.
    let bits = array(0u, 1u, 3u, 0u, 3u, 2u);
    let bit = bits[i % 6u];
    let corner = square + vec2u(bit >> 1u, bit & 1u);
    var out: GlobeVertex;
    out.uv = vec2f(corner) / vec2f(GLOBE_GRID);
    let normal = globe_axes(out.uv)[0];
    let around = (out.uv.x - 0.5) * 6.2831853;
    let height = globe_at(out.uv).w * 255.0;
    out.pos = vec3f(sin(around), 0.0, cos(around)) * GLOBE_RING + normal * (GLOBE_TUBE + height * GLOBE_BLOCK);
    out.clip = globals.view_proj * vec4f(out.pos, 1.0);
    return out;
}

@fragment
fn globe_fragment(in: GlobeVertex) -> @location(0) vec4f {
    let axes = globe_axes(in.uv);
    let land = globe_land(in.uv, dpdx(in.uv), dpdy(in.uv));
    let texel = 1.0 / vec2f(globals.globe.xy);
    let rise = 255.0 * vec2f(
        globe_at(in.uv + vec2f(texel.x, 0.0)).w - globe_at(in.uv - vec2f(texel.x, 0.0)).w,
        globe_at(in.uv + vec2f(0.0, texel.y)).w - globe_at(in.uv - vec2f(0.0, texel.y)).w,
    );
    // How far those are apart.
    let out = GLOBE_RING + GLOBE_TUBE * cos((0.5 - in.uv.y) * 6.2831853);
    let apart = 2.0 * texel * 6.2831853 * vec2f(out, GLOBE_TUBE);
    let slope = rise * GLOBE_BLOCK / apart;
    let normal = normalize(axes[0] - axes[1] * slope.x - axes[2] * slope.y);
    let light = 0.3 + 0.9 * max(dot(normal, globals.sun.xyz), 0.0);
    // A thin haze, where it's looked through sideways.
    let edge = pow(1.0 - max(dot(axes[0], normalize(globals.eye - in.pos)), 0.0), 3.0);
    let color = mix(pow(land.rgb, vec3f(2.2)) * light, vec3f(0.25, 0.4, 0.6) * light, 0.35 * edge);
    return vec4f(color, 1.0);
}
