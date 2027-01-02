//! BOB · 声波星云 — L2 声波星环
//! 64 段环形频谱，由 16 个 Uniform 频段插值而来。

import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct SpectrumParams {
    time: f32,
    energy: f32,
    beat: f32,
    gain: f32,
    bands0: vec4<f32>,
    bands1: vec4<f32>,
    bands2: vec4<f32>,
    bands3: vec4<f32>,
    col_a: vec4<f32>,
    col_b: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: SpectrumParams;

fn band_at(i_in: i32) -> f32 {
    let i = clamp(i_in, 0, 15);
    let group = i / 4;
    let lane = i % 4;
    var v = params.bands0;
    if (group == 1) {
        v = params.bands1;
    } else if (group == 2) {
        v = params.bands2;
    } else if (group == 3) {
        v = params.bands3;
    }
    var out = v.x;
    if (lane == 1) {
        out = v.y;
    } else if (lane == 2) {
        out = v.z;
    } else if (lane == 3) {
        out = v.w;
    }
    return out;
}

@fragment
fn fragment(mesh: VertexOutput) -> @location(0) vec4<f32> {
    let p = (mesh.uv - vec2<f32>(0.5)) * 2.0;
    let r = length(p);

    // 角度归一化到 [0, 1)，从正上方顺时针展开。
    let angle = atan2(p.x, -p.y);
    let t = fract(angle / 6.28318530718 + 1.0);

    // 将 16 个频段平滑映射到 64 根频谱柱。
    let seg_f = t * 64.0;
    let seg = floor(seg_f);
    let frac = fract(seg_f);
    let band_f = (seg / 64.0) * 15.0;
    let i0 = i32(floor(band_f));
    let i1 = min(i0 + 1, 15);
    let bf = fract(band_f);
    let amp = clamp(mix(band_at(i0), band_at(i1), bf) * params.gain, 0.0, 1.0);

    // 频谱柱：径向内外边界 + 角向间隙。
    // quad 半宽为 290px：r0=0.76 → 220px，略大于星球半径 210px；
    // 最高柱 0.95 → 275px。
    let r0 = 0.760;
    let r1 = 0.790 + amp * 0.160;
    let gap = smoothstep(0.08, 0.24, frac) * (1.0 - smoothstep(0.76, 0.92, frac));
    let bar = smoothstep(r0 - 0.005, r0 + 0.005, r) * (1.0 - smoothstep(r1 - 0.008, r1 + 0.008, r));
    let bar_mask = bar * gap;

    // 频谱柱颜色：沿圆周从 col_a 渐变到 col_b，顶部提亮。
    let grad_t = fract(t + 0.12);
    let base_col = mix(params.col_a.rgb, params.col_b.rgb, grad_t);
    let tip_col = mix(base_col, vec3<f32>(1.0, 1.0, 1.0), 0.36);
    let tip_t = clamp((r - r0) / max(r1 - r0, 0.001), 0.0, 1.0);
    var color = mix(base_col, tip_col, tip_t * tip_t) * bar_mask;

    // 柱顶光点
    let tip = exp(-pow((r - r1) * 190.0, 2.0)) * gap * amp;
    color = color + tip_col * tip * 0.85;

    // 底环与内圈光晕
    let base_ring = exp(-pow((r - 0.752) * 190.0, 2.0)) * 0.46;
    let halo = exp(-abs(r - 0.775) * 38.0) * (0.10 + 0.08 * params.energy);
    let ring_col = mix(params.col_a.rgb, params.col_b.rgb, grad_t);
    color = color + ring_col * base_ring + mix(params.col_a.rgb, params.col_b.rgb, 0.5) * halo;

    // 节拍时整圈泛光
    let pulse = exp(-abs(r - 0.83) * 18.0) * params.beat * 0.08;
    color = color + ring_col * pulse;

    let out_alpha = clamp(bar_mask + tip * 0.9 + base_ring * 0.8 + halo * 0.7 + pulse, 0.0, 1.0);
    return vec4<f32>(color, out_alpha);
}
