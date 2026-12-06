struct Globals {
    view_proj: mat4x4f,
    // From clip space to the direction looked in.
    unproject: mat4x4f,
    eye: vec3f,
    // Where chunks give way to the far view.
    near_distance: f32,
    underwater: u32,
    // Where the far view ends.
    far_distance: f32,
    // The texture that glows.
    fire_layer: u32,
    fire_count: u32,
    // The color of daylight now, and how hard it's snowing.
    daylight: vec4f,
    // How white the far view is with snow, 0 to 1, in x; how far along ripples are, in seconds, in y.
    snow_and_ripples: vec4f,
    // Where fires burn.
    fires: array<vec4f, 16>,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var textures: texture_2d_array<f32>;
@group(0) @binding(2) var texture_sampler: sampler;
// What's behind the water.
@group(1) @binding(0) var depths: texture_depth_multisampled_2d;

const WATER_FOG = vec3f(0.02, 0.07, 0.11);

fn sky(direction: vec3f) -> vec3f {
    if globals.underwater != 0u {
        return WATER_FOG * globals.daylight.rgb;
    }
    let horizon = vec3f(0.62, 0.73, 0.82);
    let zenith = vec3f(0.17, 0.36, 0.66);
    let clear = mix(horizon, zenith, pow(clamp(direction.y, 0.0, 1.0), 0.6));
    return mix(clear, vec3f(0.6, 0.64, 0.69), globals.daylight.a * 0.95) * globals.daylight.rgb;
}

struct BlockVertex {
    @builtin(position) clip: vec4f,
    @location(0) from_eye: vec3f,
    @location(1) uv: vec2f,
    @location(2) @interpolate(flat) layer: u32,
    @location(3) light: f32,
}

@vertex
fn block_vertex(@location(0) pos: vec3f, @location(1) tex: vec4u) -> BlockVertex {
    var out: BlockVertex;
    out.clip = globals.view_proj * vec4f(pos, 1.0);
    out.from_eye = pos - globals.eye;
    out.uv = vec2f(tex.xy) / 16.0;
    out.layer = tex.z;
    out.light = f32(tex.w) / 255.0;
    return out;
}

// Whether a pixel is where chunks are shown, rather than the far view. The two
// are dithered together where they meet.
fn is_near(clip: vec4f, from_eye: vec3f) -> bool {
    let dither = fract(52.9829189 * fract(dot(floor(clip.xy), vec2f(0.06711056, 0.00583715))));
    return length(from_eye.xz) < globals.near_distance - 24.0 * dither;
}

fn add_fog(color: vec3f, from_eye: vec3f) -> vec3f {
    var fog: f32;
    if globals.underwater != 0u {
        fog = 1.0 - exp(-length(from_eye) * 0.16);
    } else {
        // Haze, which becomes complete before the end of the far view.
        let distance = length(from_eye.xz) / globals.far_distance;
        fog = mix(1.0 - exp(-distance * 1.5), 1.0, smoothstep(0.65, 0.98, distance));
        // Falling snow hides what's far away.
        fog = max(fog, 1.0 - exp(-length(from_eye) * 0.009 * globals.daylight.a));
    }
    return mix(color, sky(normalize(from_eye)), fog);
}

const SUNLIGHT = vec3f(1.12, 1.06, 0.96);

// The light of fires on a surface. Walls don't block it, but their far sides face away from it.
fn firelight(from_eye: vec3f, normal: vec3f) -> vec3f {
    let pos = globals.eye + from_eye;
    var sum = 0.0;
    for (var i = 0u; i < globals.fire_count; i++) {
        let to = globals.fires[i].xyz - pos;
        let distance = length(to);
        let facing = dot(normal, to) / max(distance, 0.01);
        let near = max(1.0 - distance / 13.0, 0.0);
        sum += near * near * smoothstep(0.0, 0.15, facing) * (0.45 + 0.55 * facing);
    }
    return vec3f(1.0, 0.6, 0.28) * sum * 1.3;
}

fn normal_of(from_eye: vec3f) -> vec3f {
    let n = normalize(cross(dpdx(from_eye), dpdy(from_eye)));
    return select(n, -n, dot(n, from_eye) > 0.0);
}

fn shade(in: BlockVertex, color: vec3f, normal: vec3f) -> vec3f {
    if in.layer == globals.fire_layer {
        return color * 1.1;
    }
    // Squared because the light values were chosen by eye, not linear.
    let light = in.light * in.light * SUNLIGHT * globals.daylight.rgb + sqrt(in.light) * firelight(in.from_eye, normal);
    return add_fog(color * light, in.from_eye);
}

// Seen at a glancing angle, water hides what's under it and mirrors the sky.
fn glancing(direction: vec3f, normal: vec3f) -> f32 {
    return pow(1.0 - min(abs(dot(direction, normal)), 1.0), 4.0);
}

fn mirror_sky(color: vec3f, direction: vec3f, normal: vec3f) -> vec3f {
    let mirrored = reflect(direction, normal);
    let seen = sky(normalize(vec3f(mirrored.x, abs(mirrored.y), mirrored.z)));
    return mix(color, seen, glancing(direction, normal) * 0.6);
}

// The slope of one set of waves: `wave` is its direction, as radians per block,
// and it goes by `cycles` times before all ripples repeat, every 64 seconds.
fn wave_slope(pos: vec2f, wave: vec2f, cycles: f32, steepness: f32, pixel: f32) -> vec2f {
    // Waves too small to make out would flicker.
    let visible = 1.0 - smoothstep(0.5, 2.0, pixel * length(wave));
    let phase = dot(pos, wave) - globals.snow_and_ripples.y * cycles * 6.2831853 / 64.0;
    return normalize(wave) * cos(phase) * steepness * visible;
}

// Which way the rippling surface of water faces. `pixel` is how many blocks a pixel covers.
fn ripple_normal(pos: vec2f, pixel: f32) -> vec3f {
    // Like the textures, in squares of a sixteenth of a block, while those can be told apart.
    let at = mix((floor(pos * 16.0) + 0.5) / 16.0, pos, smoothstep(0.05, 0.1, pixel));
    // Bends the crests, so that they aren't straight lines.
    let bent = at + 0.35 * sin(at.yx * vec2f(0.83, 0.71) + vec2f(0.0, 2.0)) + 0.6 * sin(at.yx * vec2f(0.19, -0.23));
    var slope = wave_slope(bent, vec2f(1.1, 0.5), 17.0, 0.02, pixel);
    slope += wave_slope(bent, vec2f(-0.9, 2.1), 25.0, 0.026, pixel);
    slope += wave_slope(bent, vec2f(3.4, 1.9), 37.0, 0.032, pixel);
    slope += wave_slope(bent, vec2f(-4.6, 1.3), 43.0, 0.032, pixel);
    slope += wave_slope(bent, vec2f(2.3, -5.9), 49.0, 0.036, pixel);
    slope += wave_slope(bent, vec2f(6.1, 6.7), 61.0, 0.03, pixel);
    return normalize(vec3f(-slope.x, 1.0, -slope.y));
}

// How far what's behind the water is from its surface, along the line of sight.
fn water_thickness(clip: vec4f, from_eye: vec3f) -> f32 {
    // The farthest sample: where something stands in front of the water, others are of that.
    var depth = 1.0;
    for (var i = 0; i < 4; i++) {
        depth = min(depth, textureLoad(depths, vec2i(clip.xy), i));
    }
    // Depth is inversely proportional to distance.
    return length(from_eye) * max(clip.z / max(depth, 1e-7) - 1.0, 0.0);
}

// Where the light on ripples comes from.
const RIPPLE_LIGHT = vec2f(0.8, 0.6);

@fragment
fn solid_fragment(in: BlockVertex) -> @location(0) vec4f {
    let normal = normal_of(in.from_eye);
    let color = textureSample(textures, texture_sampler, in.uv, in.layer);
    if color.a < 0.5 || !is_near(in.clip, in.from_eye) {
        discard;
    }
    return vec4f(shade(in, color.rgb, normal), 1.0);
}

@fragment
fn water_fragment(in: BlockVertex) -> @location(0) vec4f {
    let color = textureSample(textures, texture_sampler, in.uv, in.layer);
    let face = normal_of(in.from_eye);
    let pos = (globals.eye + in.from_eye).xz;
    let footprint = fwidth(pos);
    if !is_near(in.clip, in.from_eye) {
        discard;
    }
    var normal = face;
    // Not the sides.
    if abs(face.y) > 0.5 {
        normal = ripple_normal(pos, max(footprint.x, footprint.y)) * sign(face.y);
    }
    let direction = normalize(in.from_eye);
    let slope = normal.xz - face.xz;
    let shaded = shade(in, color.rgb * (1.0 + 2.2 * dot(slope, RIPPLE_LIGHT)), face);
    var alpha = color.a;
    if globals.underwater == 0u {
        // Murky: the deeper, the less shows through.
        alpha = 1.0 - (1.0 - alpha) * exp(-water_thickness(in.clip, in.from_eye) * 0.5);
    }
    return vec4f(mirror_sky(shaded, direction, normal), mix(alpha, 1.0, glancing(direction, normal) * 0.85));
}

struct FarVertex {
    @builtin(position) clip: vec4f,
    @location(0) from_eye: vec3f,
    @location(1) @interpolate(flat) color: vec4f,
}

@vertex
fn far_vertex(@location(0) pos: vec3f, @location(1) color: vec4f) -> FarVertex {
    var out: FarVertex;
    out.clip = globals.view_proj * vec4f(pos, 1.0);
    out.from_eye = pos - globals.eye;
    out.color = vec4f(pow(color.rgb, vec3f(2.2)), color.a);
    return out;
}

@fragment
fn far_fragment(in: FarVertex) -> @location(0) vec4f {
    if is_near(in.clip, in.from_eye) {
        discard;
    }
    let snowy = clamp(in.color.a * 2.0 - 1.0, 0.0, 1.0) * globals.snow_and_ripples.x;
    // The sides of things are darker, snowy or not.
    let white = vec3f(0.82, 0.86, 0.92) * mix(0.72, 1.0, in.color.a);
    var color = mix(in.color.rgb, white, snowy) * SUNLIGHT * globals.daylight.rgb;
    if in.color.a < 0.5 {
        color = mirror_sky(color, normalize(in.from_eye), vec3f(0.0, 1.0, 0.0));
    }
    return vec4f(add_fog(color, in.from_eye), 1.0);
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
    return vec4f(sky(normalize(in.direction.xyz / in.direction.w)), 1.0);
}

struct HudVertex {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) layer: u32,
    @location(2) @interpolate(flat) textured: u32,
    @location(3) color: vec4f,
}

@vertex
fn hud_vertex(@location(0) pos: vec2f, @location(1) tex: vec4u, @location(2) color: vec4f) -> HudVertex {
    var out: HudVertex;
    out.clip = vec4f(pos, 0.0, 1.0);
    out.uv = vec2f(tex.xy);
    out.layer = tex.z;
    out.textured = tex.w;
    out.color = vec4f(pow(color.rgb, vec3f(2.2)), color.a);
    return out;
}

@fragment
fn hud_fragment(in: HudVertex) -> @location(0) vec4f {
    if in.textured != 0u {
        return in.color * textureSampleLevel(textures, texture_sampler, in.uv, in.layer, 0.0);
    }
    return in.color;
}
