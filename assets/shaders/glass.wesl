//! BOB · 声波星云 — 玻璃 UI 材质
//! 采样预 UI 模糊链输出的 light / heavy 纹理，叠加边缘折射、轻微色散、
//! 镜面高光与鼠标驱动的扫光。

import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct GlassParams {
    // rgb = 染色，a = 染色强度
    tint: vec4<f32>,
    // xy = 屏幕物理像素尺寸，z = 时间，w = 模糊混合（0=light，1=heavy）
    viewport: vec4<f32>,
    // x = 折射像素，y = 色散像素，z = 边缘高光强度，w = 按压强度
    optics: vec4<f32>,
    // xy = 指针 uv，z = 扫光强度，w = 保留
    pointer: vec4<f32>,
}

@group(1) @binding(0) var<uniform> params: GlassParams;
@group(1) @binding(1) var light_tex: texture_2d<f32>;
@group(1) @binding(2) var light_sampler: sampler;
@group(1) @binding(3) var heavy_tex: texture_2d<f32>;
@group(1) @binding(4) var heavy_sampler: sampler;

fn sd_rounded_box(point: vec2<f32>, size: vec2<f32>, radii: vec4<f32>) -> f32 {
    let rs = select(radii.xy, radii.wz, 0.0 < point.y);
    let radius = select(rs.x, rs.y, 0.0 < point.x);
    let q = abs(point) - 0.5 * size + radius;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

fn sample_backdrop(uv: vec2<f32>, blur_mix: f32) -> vec3<f32> {
    let t = clamp(uv, vec2<f32>(0.002), vec2<f32>(0.998));
    let lt = 1.0 / vec2<f32>(textureDimensions(light_tex));
    let ht = 1.0 / vec2<f32>(textureDimensions(heavy_tex));
    let sl = lt * 1.10;
    let sh = ht * 0.85;

    var l = textureSample(light_tex, light_sampler, t).rgb * 0.36;
    l = l + textureSample(light_tex, light_sampler, t + vec2<f32>(sl.x, 0.0)).rgb * 0.16;
    l = l + textureSample(light_tex, light_sampler, t - vec2<f32>(sl.x, 0.0)).rgb * 0.16;
    l = l + textureSample(light_tex, light_sampler, t + vec2<f32>(0.0, sl.y)).rgb * 0.16;
    l = l + textureSample(light_tex, light_sampler, t - vec2<f32>(0.0, sl.y)).rgb * 0.16;

    var h = textureSample(heavy_tex, heavy_sampler, t).rgb * 0.36;
    h = h + textureSample(heavy_tex, heavy_sampler, t + vec2<f32>(sh.x, 0.0)).rgb * 0.16;
    h = h + textureSample(heavy_tex, heavy_sampler, t - vec2<f32>(sh.x, 0.0)).rgb * 0.16;
    h = h + textureSample(heavy_tex, heavy_sampler, t + vec2<f32>(0.0, sh.y)).rgb * 0.16;
    h = h + textureSample(heavy_tex, heavy_sampler, t - vec2<f32>(0.0, sh.y)).rgb * 0.16;

    return mix(l, h, clamp(blur_mix, 0.0, 1.0));
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let screen = max(params.viewport.xy, vec2<f32>(1.0));
    let p = (in.uv - vec2<f32>(0.5)) * in.size;
    let radii = in.border_radius_x;

    let d = sd_rounded_box(p, in.size, radii);
    let coverage = clamp(0.5 - d, 0.0, 1.0);

    // SDF 梯度 → 边缘法线
    let e = 1.0;
    let gx = sd_rounded_box(p + vec2<f32>(e, 0.0), in.size, radii)
        - sd_rounded_box(p - vec2<f32>(e, 0.0), in.size, radii);
    let gy = sd_rounded_box(p + vec2<f32>(0.0, e), in.size, radii)
        - sd_rounded_box(p - vec2<f32>(0.0, e), in.size, radii);
    let n = normalize(vec2<f32>(gx, gy) + vec2<f32>(1e-5, 1e-5));

    let screen_uv = in.position.xy / screen;

    // 边缘折射：在 bevel 带内沿法线反向采样，让背景像被透镜压缩到边缘。
    let bevel = max(min(in.size.x, in.size.y) * 0.065, 14.0);
    let edge_t = clamp(1.0 + d / bevel, 0.0, 1.0);
    let bend = edge_t * edge_t * (3.0 - 2.0 * edge_t);
    let refract = n * bend * params.optics.x / screen;
    let uv = clamp(screen_uv - refract, vec2<f32>(0.002), vec2<f32>(0.998));

    var color = sample_backdrop(uv, params.viewport.w);

    // 边缘色散：R / B 通道向相反方向偏移。
    if (params.optics.y > 0.01) {
        let disp = n * bend * params.optics.y / screen;
        let uv_r = clamp(uv + disp, vec2<f32>(0.002), vec2<f32>(0.998));
        let uv_b = clamp(uv - disp, vec2<f32>(0.002), vec2<f32>(0.998));
        color.r = sample_backdrop(uv_r, params.viewport.w).r;
        color.b = sample_backdrop(uv_b, params.viewport.w).b;
    }

    // 提高通透感并染色。
    let luma = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    color = mix(vec3<f32>(luma), color, 1.22);
    color = mix(color, params.tint.rgb, params.tint.a);

    // 顶部高光带 / 底部内阴影
    color = color + vec3<f32>(0.75, 0.88, 1.0) * exp(-in.uv.y * 6.0) * 0.055;
    color = color - vec3<f32>(0.018) * smoothstep(0.72, 1.0, in.uv.y);

    // 指针驱动镜面扫光
    let rel = in.uv - params.pointer.xy;
    let sweep = exp(-dot(rel, rel) * 5.5);
    color = color + vec3<f32>(0.85, 0.95, 1.0) * sweep * params.pointer.z * 0.14;

    // 边缘高光（左上来光）
    let rim_mask = smoothstep(-3.2, -0.4, d) * coverage;
    let facing = 0.55 + 0.45 * dot(n, normalize(vec2<f32>(-0.62, -0.78)));
    color = color + vec3<f32>(0.88, 0.96, 1.0) * rim_mask * facing * params.optics.z;

    // 底部内缘压暗，增加玻璃厚度感。
    color = color - vec3<f32>(0.022) * smoothstep(-4.0, -0.5, d) * max(n.y, 0.0) * coverage;

    // 按压高光
    color = color + vec3<f32>(0.70, 0.90, 1.0) * params.optics.w * 0.10;

    return vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), coverage);
}
