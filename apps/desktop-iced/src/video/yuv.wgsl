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

// The most taps per axis that one screen pixel averages. A 4K picture in a 480 px tile covers 8 source pixels a side.
const MAX_TAPS: i32 = 8;

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // A picture drawn smaller than it is (a shared 1080p screen in a 500 px tile) must average every source pixel a
    // screen pixel covers. One bilinear sample reads only 2x2 of them, so thin strokes of text fall between samples and
    // the picture breaks up. The textures have no mipmaps, so the shader takes a grid of bilinear taps across the
    // pixel's footprint instead: one tap when the picture is drawn at its size or larger.
    let size = vec2<f32>(textureDimensions(plane_y));
    let footprint = max(abs(dpdx(in.uv * size)), abs(dpdy(in.uv * size)));
    let taps = clamp(vec2<i32>(ceil(footprint / 2.0)), vec2<i32>(1), vec2<i32>(MAX_TAPS));
    let step = footprint / vec2<f32>(taps) / size;
    let origin = in.uv - step * (vec2<f32>(taps) - 1.0) * 0.5;
    var yuv = vec3<f32>(0.0);
    for (var j = 0; j < taps.y; j++) {
        for (var i = 0; i < taps.x; i++) {
            let at = origin + step * vec2<f32>(f32(i), f32(j));
            yuv += vec3<f32>(
                textureSampleLevel(plane_y, smp, at, 0.0).r,
                textureSampleLevel(plane_u, smp, at, 0.0).r,
                textureSampleLevel(plane_v, smp, at, 0.0).r,
            );
        }
    }
    yuv /= f32(taps.x * taps.y);
    let y = (yuv.x * 255.0 - 16.0) * 1.164;
    let u = yuv.y * 255.0 - 128.0;
    let v = yuv.z * 255.0 - 128.0;
    let rgb = vec3<f32>(y + 1.596 * v, y - 0.392 * u - 0.813 * v, y + 2.017 * u) / 255.0;
    var c = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    if SRGB_TARGET {
        c = srgb_to_linear(c);
    }
    return vec4<f32>(c, 1.0);
}
