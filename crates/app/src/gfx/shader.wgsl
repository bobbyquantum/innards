// One instanced pipeline for the whole UI: rounded rects, anti-aliased
// line segments (capsules) and text glyphs, all drawn as quads with an SDF
// or atlas lookup in the fragment shader.

struct Globals {
    screen: vec2<f32>, // logical pixels
    scale: f32,        // physical pixels per logical pixel
    _pad: f32,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct Inst {
    @location(0) a: vec4<f32>,      // rect: x y w h  |  line: x0 y0 x1 y1
    @location(1) color: vec4<f32>,
    @location(2) border: vec4<f32>,
    @location(3) p: vec4<f32>,      // radius, border width, kind, line thickness
    @location(4) uv: vec4<f32>,     // glyph: u0 v0 u1 v1
};

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) border: vec4<f32>,
    @location(5) @interpolate(flat) p: vec4<f32>,
};

const KIND_RECT: f32 = 0.0;
const KIND_GLYPH: f32 = 1.0;
const KIND_LINE: f32 = 2.0;

fn corner(i: u32) -> vec2<f32> {
    var c = array<vec2<f32>, 6>(
        vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0),
        vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
    );
    return c[i];
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, inst: Inst) -> VOut {
    let c = corner(vi);
    var out: VOut;
    var world: vec2<f32>;
    let kind = inst.p.z;
    let aa = 1.0 / g.scale;

    if (kind == KIND_LINE) {
        let p0 = inst.a.xy;
        let p1 = inst.a.zw;
        var d = p1 - p0;
        let len = length(d);
        var dir = vec2(1.0, 0.0);
        if (len > 1e-4) { dir = d / len; }
        let nrm = vec2(-dir.y, dir.x);
        let half = inst.p.w * 0.5 + aa * 1.5;
        let along = mix(-half, len + half, c.x);
        let across = mix(-half, half, c.y);
        world = p0 + dir * along + nrm * across;
        out.local = vec2(along, across);
        out.size = vec2(len, inst.p.w * 0.5);
    } else if (kind == KIND_GLYPH) {
        world = inst.a.xy + c * inst.a.zw;
        out.uv = mix(inst.uv.xy, inst.uv.zw, c);
        out.local = vec2(0.0);
        out.size = vec2(0.0);
    } else {
        let grow = aa * 1.5;
        let origin = inst.a.xy - vec2(grow);
        let sz = inst.a.zw + vec2(grow * 2.0);
        world = origin + c * sz;
        out.local = world - (inst.a.xy + inst.a.zw * 0.5);
        out.size = inst.a.zw * 0.5;
    }

    let ndc = world / g.screen * 2.0 - 1.0;
    out.pos = vec4(ndc.x, -ndc.y, 0.0, 1.0);
    out.color = inst.color;
    out.border = inst.border;
    out.p = inst.p;
    return out;
}

fn sd_round_rect(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half + vec2(r);
    return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let kind = in.p.z;
    if (kind == KIND_GLYPH) {
        let a = textureSample(atlas, samp, in.uv).r;
        return vec4(in.color.rgb, in.color.a * a);
    }
    if (kind == KIND_LINE) {
        let t = clamp(in.local.x, 0.0, in.size.x);
        let d = length(vec2(in.local.x - t, in.local.y)) - in.size.y;
        let cov = clamp(0.5 - d * g.scale, 0.0, 1.0);
        return vec4(in.color.rgb, in.color.a * cov);
    }
    let r = min(in.p.x, min(in.size.x, in.size.y));
    let d = sd_round_rect(in.local, in.size, r);
    let cov = clamp(0.5 - d * g.scale, 0.0, 1.0);
    var col = in.color;
    let bw = in.p.y;
    if (bw > 0.0) {
        let inner = clamp(0.5 + (d + bw) * g.scale, 0.0, 1.0);
        col = mix(in.color, in.border, inner);
    }
    return vec4(col.rgb, col.a * cov);
}
