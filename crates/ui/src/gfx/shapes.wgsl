// All shapes of the interface, drawn as one instanced list of quads whose
// fragments evaluate signed distances. Coordinates are physical pixels of the
// full-size target; the glow pass draws the same list at half size.

struct Globals {
    size: vec2f,
    // Target pixels per coordinate unit: 1, or 1/2 in the glow pass.
    k: f32,
    // 1 in the glow pass.
    glow_pass: f32,
};

struct Inst {
    a: vec4f,
    b: vec4f,
    c: vec4f,
    col0: vec2u,
    col1: vec2u,
    col2: vec2u,
    kind: u32,
    clip: u32,
    glow: f32,
    flags: u32,
    pad: vec2u,
};

struct Clip {
    bounds: vec4f,
    round: vec4f,
    radius: vec4f,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<storage, read> insts: array<Inst>;
@group(0) @binding(2) var<storage, read> clips: array<Clip>;
@group(0) @binding(3) var<storage, read> data: array<f32>;
@group(0) @binding(4) var atlas: texture_2d<f32>;
@group(0) @binding(5) var linear_samp: sampler;
@group(0) @binding(6) var backdrop: texture_2d<f32>;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var image_samp: sampler;

const RECT = 0u;
const GLYPH = 1u;
const SEGMENT = 2u;
const ARC = 3u;
const WAVE = 4u;
const POLYGON = 5u;
const IMAGE = 6u;
const HEAT = 7u;
const BACKDROP = 8u;
const FILM = 9u;

const ADDITIVE = 1u;
const LINEAR = 2u;
const RADIAL = 4u;
const BUTT_START = 8u;
const BUTT_END = 16u;
const JOIN_START = 32u;
const JOIN_END = 64u;
const AREA = 128u;
/// A segment whose width at the far end is in `c.w`.
const TAPER = 256u;

struct VOut {
    @builtin(position) pos: vec4f,
    @location(0) p: vec2f,
    @location(1) @interpolate(flat) i: u32,
};

fn color(c: vec2u) -> vec4f {
    return vec4f(unpack2x16unorm(c.x), unpack2x16unorm(c.y));
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
    let i = insts[ii];
    let corner = vec2f(f32(vi & 1u), f32(vi >> 1u));
    let aa = 1.0 / g.k;
    var out: VOut;
    out.i = ii;

    // In the glow pass, dark things only matter if they cover something.
    if (g.glow_pass > 0.5 && i.glow == 0.0) {
        let thin = i.kind == GLYPH || i.kind == SEGMENT || i.kind == ARC;
        let hollow = i.kind == RECT && (i.flags & (LINEAR | RADIAL)) == 0u
            && color(i.col0).a < 0.05;
        if (thin || hollow) {
            out.pos = vec4f(2.0, 2.0, 0.0, 1.0);
            out.p = vec2f(0.0);
            return out;
        }
    }

    if (i.kind == SEGMENT) {
        let d = i.a.zw - i.a.xy;
        let len = length(d);
        let dir = select(vec2f(1.0, 0.0), d / max(len, 1e-6), len > 1e-5);
        let half = max(i.c.x, aa) * 0.5 + aa;
        let along = mix(-half, len + half, corner.x);
        let across = mix(-half, half, corner.y);
        out.p = i.a.xy + dir * along + vec2f(-dir.y, dir.x) * across;
    } else {
        var lo = i.a.xy;
        var hi = i.a.xy + i.a.zw;
        if (i.kind == ARC) {
            let r = i.a.z + i.a.w * 0.5;
            lo = i.a.xy - r;
            hi = i.a.xy + r;
        }
        let clip = clips[i.clip].bounds;
        out.p = mix(lo - aa, hi + aa, corner);
        // Cutting the quad to the clip saves shading hidden pixels.
        out.p = clamp(out.p, clip.xy - aa, max(clip.zw, clip.xy) + aa);
    }
    let ndc = out.p / g.size * 2.0 - 1.0;
    out.pos = vec4f(ndc.x, -ndc.y, 0.0, 1.0);
    return out;
}

fn sd_box(p: vec2f, bounds: vec4f) -> f32 {
    let d = max(bounds.xy - p, p - bounds.zw);
    return max(d.x, d.y);
}

// Radii: top left, top right, bottom right, bottom left.
fn sd_round(p: vec2f, half: vec2f, radii: vec4f) -> f32 {
    let side = select(radii.xw, radii.yz, p.x > 0.0);
    let r = min(select(side.x, side.y, p.y > 0.0), min(half.x, half.y));
    let q = abs(p) - half + r;
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn coverage(d: f32) -> f32 {
    return clamp(0.5 - d * g.k, 0.0, 1.0);
}

fn clip_coverage(p: vec2f, index: u32) -> f32 {
    let c = clips[index];
    var cov = coverage(sd_box(p, c.bounds));
    if (c.radius.x > 0.0) {
        let half = (c.round.zw - c.round.xy) * 0.5;
        cov *= coverage(sd_round(p - c.round.xy - half, half, vec4f(c.radius.x)));
    }
    return cov;
}

// Width and brightness of a line that may be thinner than a pixel.
fn thin(width: f32) -> vec2f {
    let w = width * g.k;
    return vec2f(max(w, 1.0) * 0.5 / g.k, min(w, 1.0));
}

fn segment(i: Inst, p: vec2f) -> vec4f {
    let p0 = i.a.xy;
    let p1 = i.a.zw;
    let len = max(length(p1 - p0), 1e-6);
    let dir = (p1 - p0) / len;
    // The joint is shared: each side draws up to the bisector.
    if ((i.flags & JOIN_START) != 0u) {
        let n = normalize(p0 - i.b.xy) + dir;
        // A hair over it, or rounding leaves single pixels to nobody.
        if (dot(p - p0, n) < -0.03) { return vec4f(0.0); }
    }
    if ((i.flags & JOIN_END) != 0u) {
        let n = normalize(i.b.zw - p1) + dir;
        if (dot(p - p1, n) >= 0.0) { return vec4f(0.0); }
    }
    let rel = p - p0;
    let along = dot(rel, dir);
    let across = dot(rel, vec2f(-dir.y, dir.x));
    let t = clamp(along / len, 0.0, 1.0);
    let w = thin(select(i.c.x, mix(i.c.x, i.c.w, t), (i.flags & TAPER) != 0u));
    var beyond = along - clamp(along, 0.0, len);
    let period = i.c.y + i.c.z;
    if (i.c.z > 0.0) {
        // Distance to the nearest dash, which has round ends.
        let on = i.c.y;
        let s = i.c.w + clamp(along, 0.0, len) - on * 0.5;
        let e = abs(s - period * round(s / period));
        beyond = max(e - on * 0.5, 0.0);
    }
    var d = length(vec2f(beyond, across)) - w.x;
    if ((i.flags & BUTT_START) != 0u) { d = max(d, -along); }
    if ((i.flags & BUTT_END) != 0u) { d = max(d, along - len); }
    let c = mix(color(i.col0), color(i.col1), t);
    return vec4f(c.rgb, c.a * coverage(d) * w.y);
}

fn arc(i: Inst, p: vec2f) -> vec4f {
    let rel = p - i.a.xy;
    let half = (i.b.y - i.b.x) * 0.5;
    let mid = (i.b.y + i.b.x) * 0.5;
    let q = vec2f(rel.x * cos(mid) + rel.y * sin(mid), rel.y * cos(mid) - rel.x * sin(mid));
    let ang = atan2(q.y, q.x);
    let w = thin(i.a.w);
    var d = abs(length(q) - i.a.z);
    if (half < 3.14159 && abs(ang) > half) {
        let end = vec2f(cos(half), sin(half));
        let m = vec2f(q.x, abs(q.y));
        d = length(m - end * i.a.z);
        if ((i.flags & BUTT_START) != 0u) {
            d = max(abs(length(q) - i.a.z), w.x + dot(m, vec2f(-end.y, end.x)));
        }
    }
    let t = clamp((ang + half) / max(2.0 * half, 1e-4), 0.0, 1.0);
    let c = mix(color(i.col0), color(i.col1), t);
    return vec4f(c.rgb, c.a * coverage(d - w.x) * w.y);
}

fn columns(i: Inst, p: vec2f) -> vec4f {
    let start = u32(i.b.x);
    let n = i.b.y;
    let fx = clamp((p.x - i.a.x) / i.a.z * n - 0.5, 0.0, n - 1.0);
    let at = u32(fx);
    let next = min(at + 1u, u32(n) - 1u);
    let c0 = vec2f(data[start + 2u * at], data[start + 2u * at + 1u]);
    let c1 = vec2f(data[start + 2u * next], data[start + 2u * next + 1u]);
    let half = i.a.w * 0.5;
    let mid = i.a.y + half;
    // y down: the larger value is the upper edge.
    let y = mid - mix(c0, c1, fx - f32(at)) * half;
    let slope = (c1 - c0) * half * n / i.a.z;
    let steep = 1.0 / sqrt(1.0 + slope * slope);
    let col0 = color(i.col0);
    let col1 = color(i.col1);
    let sides = coverage(max(i.a.x - p.x, p.x - i.b.z));
    if ((i.flags & AREA) != 0u) {
        // y.x = base line, y.y = curve
        let above = y.y < y.x;
        let d_curve = select(p.y - y.y, y.y - p.y, above) * steep.y;
        let d_base = select(y.x - p.y, p.y - y.x, above);
        // Fades by height above the base: following the curve instead would
        // make streaks under a jagged one.
        let reach = max(y.x - i.a.y, i.a.y + i.a.w - y.x);
        let t = clamp(abs(p.y - y.x) / max(reach, 1.0), 0.0, 1.0);
        let c = mix(col1, col0, t);
        return vec4f(c.rgb, c.a * sides * coverage(max(d_curve, d_base)));
    }
    let fat = 0.5 / g.k;
    let top = min(y.x, y.y) - fat;
    let bottom = max(y.x, y.y) + fat;
    // Along a steep edge the distance is mostly sideways, but nothing reaches
    // past the ends of the columns: peaks keep their true height.
    let highest = mid - max(c0.y, c1.y) * half - fat;
    let lowest = mid - min(c0.x, c1.x) * half + fat;
    let slanted = max((top - p.y) * steep.y, (p.y - bottom) * steep.x);
    let d = max(slanted, max(highest - p.y, p.y - lowest));
    let u = abs(p.y - (top + bottom) * 0.5) / max((bottom - top) * 0.5, 1.0);
    let c = mix(col1, col0, smoothstep(-0.25, 0.7, u));
    return vec4f(c.rgb, c.a * sides * coverage(d));
}

fn polygon(i: Inst, p: vec2f) -> vec4f {
    let start = u32(i.b.x);
    let n = u32(i.b.y);
    var prev = vec2f(data[start + 2u * n - 2u], data[start + 2u * n - 1u]);
    var best = 1e12;
    var inside = 1.0;
    for (var j = 0u; j < n; j++) {
        let v = vec2f(data[start + 2u * j], data[start + 2u * j + 1u]);
        let e = prev - v;
        let w = p - v;
        let q = w - e * clamp(dot(w, e) / max(dot(e, e), 1e-9), 0.0, 1.0);
        best = min(best, dot(q, q));
        let c = vec3<bool>((p.y >= v.y), (p.y < prev.y), (e.x * w.y > e.y * w.x));
        if (all(c) || all(!c)) { inside = -inside; }
        prev = v;
    }
    let col = color(i.col0);
    return vec4f(col.rgb, col.a * coverage(inside * sqrt(best) - i.b.z));
}

fn rect_fill(i: Inst, p: vec2f) -> vec4f {
    let half = i.a.zw * 0.5;
    let rel = p - i.a.xy - half;
    let d = sd_round(rel, half, i.b);
    var c = color(i.col0);
    if ((i.flags & LINEAR) != 0u) {
        let dir = vec2f(cos(i.c.y), sin(i.c.y));
        let t = dot(rel, dir) / max(dot(abs(dir), half) * 2.0, 1e-4) + 0.5;
        c = mix(c, color(i.col1), clamp(t, 0.0, 1.0));
    } else if ((i.flags & RADIAL) != 0u) {
        let r = distance(p, i.a.xy + i.a.zw * i.c.yz) / max(i.c.w, 1e-4);
        c = mix(c, color(i.col1), smoothstep(0.0, 1.0, r));
    }
    if (i.c.x > 0.0) {
        // Straight-alpha blend so that a fine border keeps its colour.
        let b = color(i.col2);
        let ring = clamp(0.5 + (d + i.c.x) * g.k, 0.0, 1.0) * b.a;
        let a = ring + c.a * (1.0 - ring);
        c = vec4f((b.rgb * ring + c.rgb * c.a * (1.0 - ring)) / max(a, 1e-5), a);
    }
    return vec4f(c.rgb, c.a * coverage(d));
}

fn film(i: Inst, p: vec2f) -> vec4f {
    let q = (p - i.a.xy) / i.a.zw - vec2f(0.5, 0.46);
    let r = length(q * vec2f(1.0, 1.15));
    let c = color(i.col0);
    // A light box is brightest in the middle, with a cold falloff.
    let light = 1.0 - smoothstep(0.0, 0.78, r);
    let rgb = c.rgb * mix(0.72, 1.0, light) + vec3f(0.012, 0.019, 0.028) * light;
    return vec4f(rgb, c.a);
}

fn image_mask(i: Inst, p: vec2f) -> f32 {
    let half = i.a.zw * 0.5;
    return coverage(sd_round(p - i.a.xy - half, half, vec4f(i.c.x)));
}

fn shade(i: Inst, p: vec2f) -> vec4f {
    switch (i.kind) {
        case GLYPH: {
            let uv = mix(i.b.xy, i.b.zw, (p - i.a.xy) / i.a.zw);
            // Light text on dark looks thin when blended as sRGB.
            let cov = pow(textureSampleLevel(atlas, linear_samp, uv, 0.0).r, 0.82);
            let inside = coverage(sd_box(p, vec4f(i.a.xy, i.a.xy + i.a.zw)) - 0.5);
            let c = color(i.col0);
            return vec4f(c.rgb, c.a * cov * inside);
        }
        case SEGMENT: { return segment(i, p); }
        case ARC: { return arc(i, p); }
        case WAVE: { return columns(i, p); }
        case POLYGON: { return polygon(i, p); }
        case IMAGE, HEAT: {
            let uv = mix(i.b.xy, i.b.zw, (p - i.a.xy) / i.a.zw);
            let s = textureSampleLevel(image, image_samp, uv, 0.0);
            let c0 = color(i.col0);
            if (i.kind == IMAGE) {
                return vec4f(s.rgb * c0.rgb, s.a * c0.a * image_mask(i, p));
            }
            let v = s.r * 2.0;
            let c = mix(mix(c0, color(i.col1), min(v, 1.0)), color(i.col2), max(v - 1.0, 0.0));
            return vec4f(c.rgb, c.a * image_mask(i, p));
        }
        case FILM: { return film(i, p); }
        case BACKDROP: {
            let half = i.a.zw * 0.5;
            let d = sd_round(p - i.a.xy - half, half, i.b);
            let tint = color(i.col0);
            let below = textureSampleLevel(backdrop, linear_samp, p / g.size, 0.0).rgb;
            var c = mix(below, tint.rgb, tint.a);
            if (i.c.x > 0.0) {
                let edge = color(i.col2);
                c = mix(c, edge.rgb, clamp(0.5 + (d + i.c.x) * g.k, 0.0, 1.0) * edge.a);
            }
            return vec4f(c, coverage(d) * i.c.y);
        }
        default: { return rect_fill(i, p); }
    }
}

fn to_linear(c: vec3f) -> vec3f {
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

@fragment
fn fs(in: VOut) -> @location(0) vec4f {
    let i = insts[in.i];
    let c = shade(i, in.p);
    let a = c.a * clip_coverage(in.p, i.clip);
    let cover = select(a, 0.0, (i.flags & ADDITIVE) != 0u);
    return vec4f(c.rgb * a, cover);
}

@fragment
fn fs_glow(in: VOut) -> @location(0) vec4f {
    let i = insts[in.i];
    let c = shade(i, in.p);
    let a = c.a * clip_coverage(in.p, i.clip);
    let cover = select(a, 0.0, (i.flags & ADDITIVE) != 0u);
    return vec4f(to_linear(c.rgb) * a * i.glow, cover);
}
