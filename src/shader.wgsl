struct Globals {
    view_proj: mat4x4f,
    // From clip space to the direction looked in.
    unproject: mat4x4f,
    eye: vec3f,
    // Where the fog becomes complete.
    view_distance: f32,
    underwater: u32,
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

fn shade(in: BlockVertex, color: vec3f) -> vec3f {
    // Squared because the light values were chosen by eye, not linear.
    let lit = color * in.light * in.light * vec3f(1.12, 1.06, 0.96);
    var fog: f32;
    if globals.underwater != 0u {
        fog = 1.0 - exp(-length(in.from_eye) * 0.16);
    } else {
        let distance = length(in.from_eye.xz) / globals.view_distance;
        fog = smoothstep(0.45, 1.0, distance);
    }
    return mix(lit, sky(normalize(in.from_eye)), fog);
}

@fragment
fn solid_fragment(in: BlockVertex) -> @location(0) vec4f {
    let color = textureSample(textures, texture_sampler, in.uv, in.layer);
    if color.a < 0.5 {
        discard;
    }
    return vec4f(shade(in, color.rgb), 1.0);
}

@fragment
fn water_fragment(in: BlockVertex) -> @location(0) vec4f {
    let color = textureSample(textures, texture_sampler, in.uv, in.layer);
    // Seen at a glancing angle, water hides what's under it and mirrors the sky.
    let direction = normalize(in.from_eye);
    let glancing = pow(1.0 - abs(direction.y), 4.0);
    let mirrored = sky(vec3f(direction.x, abs(direction.y), direction.z));
    let rgb = mix(color.rgb, mirrored, glancing * 0.6);
    return vec4f(shade(in, rgb), mix(color.a, 0.95, glancing));
}

struct SkyVertex {
    @builtin(position) clip: vec4f,
    @location(0) direction: vec4f,
}

@vertex
fn sky_vertex(@builtin(vertex_index) i: u32) -> SkyVertex {
    // One triangle that covers the screen, at the far plane.
    let xy = vec2f(f32(i & 1u), f32(i >> 1u)) * 4.0 - 1.0;
    var out: SkyVertex;
    out.clip = vec4f(xy, 1.0, 1.0);
    out.direction = globals.unproject * vec4f(xy, 1.0, 1.0);
    return out;
}

@fragment
fn sky_fragment(in: SkyVertex) -> @location(0) vec4f {
    return vec4f(sky(normalize(in.direction.xyz / in.direction.w)), 1.0);
}
