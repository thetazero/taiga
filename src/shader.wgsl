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
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var textures: texture_2d_array<f32>;
@group(0) @binding(2) var texture_sampler: sampler;

const WATER_FOG = vec3f(0.02, 0.07, 0.11);

fn sky(direction: vec3f) -> vec3f {
    if globals.underwater != 0u {
        return WATER_FOG;
    }
    let horizon = vec3f(0.62, 0.73, 0.82);
    let zenith = vec3f(0.17, 0.36, 0.66);
    return mix(horizon, zenith, pow(clamp(direction.y, 0.0, 1.0), 0.6));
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
    out.uv = vec2f(tex.xy);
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
    }
    return mix(color, sky(normalize(from_eye)), fog);
}

const SUNLIGHT = vec3f(1.12, 1.06, 0.96);

fn shade(in: BlockVertex, color: vec3f) -> vec3f {
    // Squared because the light values were chosen by eye, not linear.
    return add_fog(color * in.light * in.light * SUNLIGHT, in.from_eye);
}

// Seen at a glancing angle, water hides what's under it and mirrors the sky.
fn glancing(direction: vec3f) -> f32 {
    return pow(1.0 - abs(direction.y), 4.0);
}

fn mirror_sky(color: vec3f, direction: vec3f) -> vec3f {
    return mix(color, sky(vec3f(direction.x, abs(direction.y), direction.z)), glancing(direction) * 0.6);
}

@fragment
fn solid_fragment(in: BlockVertex) -> @location(0) vec4f {
    let color = textureSample(textures, texture_sampler, in.uv, in.layer);
    if color.a < 0.5 || !is_near(in.clip, in.from_eye) {
        discard;
    }
    return vec4f(shade(in, color.rgb), 1.0);
}

@fragment
fn water_fragment(in: BlockVertex) -> @location(0) vec4f {
    let color = textureSample(textures, texture_sampler, in.uv, in.layer);
    if !is_near(in.clip, in.from_eye) {
        discard;
    }
    let direction = normalize(in.from_eye);
    return vec4f(shade(in, mirror_sky(color.rgb, direction)), mix(color.a, 0.95, glancing(direction)));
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
    var color = in.color.rgb;
    if in.color.a < 0.5 {
        color = mirror_sky(color, normalize(in.from_eye));
    }
    return vec4f(add_fog(color * SUNLIGHT, in.from_eye), 1.0);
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
