//! BOB · 声波星云 — 圆角封面缩略图 UI 材质
//! 用 SDF 裁剪圆角，并叠加轻微的玻璃边缘高光。

import bevy_ui_render::ui_vertex_output::UiVertexOutput;

@group(1) @binding(0) var<uniform> params: vec4<f32>;
@group(1) @binding(1) var cover_tex: texture_2d<f32>;
@group(1) @binding(2) var cover_sampler: sampler;

fn sd_rounded_box(point: vec2<f32>, size: vec2<f32>, radii: vec4<f32>) -> f32 {
    let rs = select(radii.xy, radii.wz, 0.0 < point.y);
    let radius = select(rs.x, rs.y, 0.0 < point.x);
    let q = abs(point) - 0.5 * size + radius;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let p = (in.uv - vec2<f32>(0.5)) * in.size;
    let d = sd_rounded_box(p, in.size, in.border_radius_x);
    let coverage = clamp(0.5 - d, 0.0, 1.0);

    var color = textureSample(cover_tex, cover_sampler, in.uv).rgb;
    let luma = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    color = mix(vec3<f32>(luma), color, 1.12);

    // 边缘高光 + 顶部高光
    let rim = smoothstep(-2.4, -0.2, d) * coverage;
    let top = exp(-in.uv.y * 5.0) * coverage;
    color = color + vec3<f32>(0.86, 0.95, 1.0) * (rim * params.x + top * params.y);

    return vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), coverage);
}
