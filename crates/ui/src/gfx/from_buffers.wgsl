// Where shapes.wgsl reads its lists from: buffers, as WebGPU has them.

@group(0) @binding(1) var<storage, read> insts: array<Inst>;
@group(0) @binding(2) var<storage, read> clips: array<Clip>;
@group(0) @binding(3) var<storage, read> data: array<f32>;

fn inst(i: u32) -> Inst {
    return insts[i];
}

fn clip_at(i: u32) -> Clip {
    return clips[i];
}

fn value(i: u32) -> f32 {
    return data[i];
}
