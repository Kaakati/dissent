// I420 video to RGB. Three R8 planes (Y full size, U and V at half size), BT.601 limited range: the inverse of
// dissent-video's `from_packed_rgb`, with the coefficients of its `to_rgb_preview`, which is what the senders' encoders
// were fed. The vertex stage covers the whole viewport; `draw` sets the viewport to the fitted picture.
//
// `SRGB_TARGET` is prepended by the pipeline: true when the surface is sRGB, so the shader writes linear values.

@group(0) @binding(0) var plane_y: texture_2d<f32>;
@group(0) @binding(1) var plane_u: texture_2d<f32>;
@group(0) @binding(2) var plane_v: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VsOut {
    // A triangle strip over the viewport: (0,0) (1,0) (0,1) (1,1) in texture space.
    let uv = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    var out: VsOut;
    out.position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let y = (textureSample(plane_y, smp, in.uv).r * 255.0 - 16.0) * 1.164;
    let u = textureSample(plane_u, smp, in.uv).r * 255.0 - 128.0;
    let v = textureSample(plane_v, smp, in.uv).r * 255.0 - 128.0;
    let rgb = vec3<f32>(y + 1.596 * v, y - 0.392 * u - 0.813 * v, y + 2.017 * u) / 255.0;
    var c = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    if SRGB_TARGET {
        c = srgb_to_linear(c);
    }
    return vec4<f32>(c, 1.0);
}
