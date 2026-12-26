// Where shapes.wgsl reads its lists from in WebGL2, which has no buffers for
// that: textures with the same bytes, 16 to a texel. The widths are those of
// `Renderer::fed_by` in renderer.rs.

@group(0) @binding(1) var insts: texture_2d<u32>;
@group(0) @binding(2) var clips: texture_2d<u32>;
@group(0) @binding(3) var data: texture_2d<u32>;

fn inst(i: u32) -> Inst {
    let at = vec2u((i & 255u) * 6u, i >> 8u);
    let d = textureLoad(insts, at + vec2u(3u, 0u), 0);
    let e = textureLoad(insts, at + vec2u(4u, 0u), 0);
    var out: Inst;
    out.a = bitcast<vec4f>(textureLoad(insts, at, 0));
    out.b = bitcast<vec4f>(textureLoad(insts, at + vec2u(1u, 0u), 0));
    out.c = bitcast<vec4f>(textureLoad(insts, at + vec2u(2u, 0u), 0));
    out.col0 = d.xy;
    out.col1 = d.zw;
    out.col2 = e.xy;
    out.kind = e.z;
    out.clip = e.w;
    let f = textureLoad(insts, at + vec2u(5u, 0u), 0);
    out.glow = bitcast<f32>(f.x);
    out.flags = f.y;
    return out;
}

fn clip_at(i: u32) -> Clip {
    let at = vec2u((i & 255u) * 3u, i >> 8u);
    var out: Clip;
    out.bounds = bitcast<vec4f>(textureLoad(clips, at, 0));
    out.round = bitcast<vec4f>(textureLoad(clips, at + vec2u(1u, 0u), 0));
    out.radius = bitcast<vec4f>(textureLoad(clips, at + vec2u(2u, 0u), 0));
    return out;
}

fn value(i: u32) -> f32 {
    let four = textureLoad(data, vec2u((i >> 2u) & 1023u, i >> 12u), 0);
    return bitcast<f32>(four[i & 3u]);
}
