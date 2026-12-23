// Full-screen passes: the blur chain (used for bloom and for frosted plates)
// and the final composite.

struct VOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    let c = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    var out: VOut;
    out.pos = vec4f(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

fn tap(uv: vec2f) -> vec3f {
    return textureSampleLevel(src, samp, uv, 0.0).rgb;
}

// 13 bilinear taps: a wide kernel that doesn't shimmer when shapes move.
@fragment
fn fs_down(in: VOut) -> @location(0) vec4f {
    let t = 1.0 / vec2f(textureDimensions(src));
    let uv = in.uv;
    let a = tap(uv + t * vec2f(-2.0, -2.0));
    let b = tap(uv + t * vec2f(0.0, -2.0));
    let c = tap(uv + t * vec2f(2.0, -2.0));
    let d = tap(uv + t * vec2f(-2.0, 0.0));
    let e = tap(uv);
    let f = tap(uv + t * vec2f(2.0, 0.0));
    let g = tap(uv + t * vec2f(-2.0, 2.0));
    let h = tap(uv + t * vec2f(0.0, 2.0));
    let i = tap(uv + t * vec2f(2.0, 2.0));
    let j = tap(uv + t * vec2f(-1.0, -1.0));
    let k = tap(uv + t * vec2f(1.0, -1.0));
    let l = tap(uv + t * vec2f(-1.0, 1.0));
    let m = tap(uv + t * vec2f(1.0, 1.0));
    let rgb = e * 0.125 + (a + c + g + i) * 0.03125 + (b + d + f + h) * 0.0625
        + (j + k + l + m) * 0.125;
    return vec4f(rgb, 1.0);
}

// 3×3 tent, blended onto the next larger level.
@fragment
fn fs_up(in: VOut) -> @location(0) vec4f {
    let t = 1.0 / vec2f(textureDimensions(src));
    let uv = in.uv;
    var rgb = tap(uv) * 4.0;
    rgb += (tap(uv + t * vec2f(-1.0, 0.0)) + tap(uv + t * vec2f(1.0, 0.0))
        + tap(uv + t * vec2f(0.0, -1.0)) + tap(uv + t * vec2f(0.0, 1.0))) * 2.0;
    rgb += tap(uv + t * vec2f(-1.0, -1.0)) + tap(uv + t * vec2f(1.0, -1.0))
        + tap(uv + t * vec2f(-1.0, 1.0)) + tap(uv + t * vec2f(1.0, 1.0));
    return vec4f(rgb / 16.0, 1.0);
}

struct Composite {
    bloom: f32,
    grain: f32,
    pad: vec2f,
};

@group(1) @binding(0) var bloom_tex: texture_2d<f32>;
@group(1) @binding(1) var<uniform> u: Composite;

fn to_linear(c: vec3f) -> vec3f {
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

fn to_srgb(c: vec3f) -> vec3f {
    return select(1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3f(0.0031308));
}

fn hash(p: vec2u) -> f32 {
    var h = p.x * 1664525u + p.y * 214013u + 1013904223u;
    h = (h ^ (h >> 16u)) * 0x45d9f3bu;
    h = (h ^ (h >> 16u)) * 0x45d9f3bu;
    return f32((h ^ (h >> 16u)) & 0xffffu) / 65535.0;
}

@fragment
fn fs_composite(in: VOut) -> @location(0) vec4f {
    let at = vec2u(in.pos.xy);
    var c = textureLoad(src, at, 0).rgb;
    if (u.bloom > 0.0) {
        var light = to_linear(c) + textureSampleLevel(bloom_tex, samp, in.uv, 0.0).rgb * u.bloom;
        // Overexposed film burns out to white instead of clipping its hue.
        let peak = max(light.r, max(light.g, light.b));
        if (peak > 1.0) {
            light = mix(light / peak, vec3f(1.0), 1.0 - 1.0 / (1.0 + 0.5 * (peak - 1.0)));
        }
        c = to_srgb(light);
    }
    // Fixed grain, triangular so that it also dithers dark gradients.
    // Weaker in the lights, like film on a light box.
    let n = hash(at) + hash(at + vec2u(7919u, 104729u)) - 1.0;
    let luma = dot(c, vec3f(0.3, 0.6, 0.1));
    c += n * max(u.grain * (1.0 - 0.8 * luma), 1.0 / 255.0);
    return vec4f(c, 1.0);
}
