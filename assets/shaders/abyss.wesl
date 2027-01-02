//! BOB · 声波星云 — L0 深空极光背景
//! 域扭曲 FBM 噪声生成流动极光 / 星云 / 星尘 / 暗角 / 胶片颗粒。

import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct AbyssParams {
    time: f32,
    energy: f32,
    beat: f32,
    aurora: f32,
    aspect: f32,
    col0: vec4<f32>,
    col1: vec4<f32>,
    col2: vec4<f32>,
    col3: vec4<f32>,
    col4: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: AbyssParams;

fn hash21(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453123);
}

fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var value = 0.0;
    var amp = 0.5;
    for (var i = 0; i < 5; i = i + 1) {
        value = value + amp * noise2(p);
        p = p * 2.02 + vec2<f32>(13.7, 7.3);
        amp = amp * 0.5;
    }
    return value;
}

@fragment
fn fragment(mesh: VertexOutput) -> @location(0) vec4<f32> {
    let uv = mesh.uv;
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(params.aspect, 1.0);
    let t = params.time * (0.055 + 0.030 * params.energy);
    let drift = vec2<f32>(t, -t * 0.62);

    // 域扭曲：先算一层流场，再让主噪声被流场牵引。
    let flow = vec2<f32>(
        fbm(p * 1.55 + drift + vec2<f32>(1.7, 9.2)),
        fbm(p * 1.55 + drift + vec2<f32>(8.3, 2.8)),
    );
    let n1 = fbm(p * 1.15 + flow * 1.9 + vec2<f32>(t * 0.35, 0.0));
    let n2 = fbm(p * 2.35 - flow * 1.35 + vec2<f32>(-t * 0.28, 3.7));

    // 深空底色
    let base_mix = smoothstep(0.0, 1.0, clamp(p.y * 0.5 + 0.5 + (n1 - 0.5) * 0.45, 0.0, 1.0));
    var color = mix(params.col0.rgb, params.col1.rgb, base_mix);

    // 极光主带：两条沿 x 流动的弯曲光带，用噪声调制亮度。
    // `params.aurora = 1` 时（极光舞台模式）显著增强光带。
    let aurora_boost = 1.0 + params.aurora * 0.85;
    let ribbon_color = mix(params.col2.rgb, params.col3.rgb, smoothstep(0.22, 0.82, n2));
    let curve_a = -0.17 + 0.14 * sin(p.x * 2.8 + t * 0.7) + (n1 - 0.5) * 0.26;
    let dist_a = p.y - curve_a;
    let curtain_a = exp(-dist_a * dist_a * 110.0);
    let mod_a = smoothstep(0.26, 0.72, n1);
    color = color + ribbon_color * curtain_a * mod_a * (0.28 + 0.10 * params.energy) * aurora_boost;
    color = color + params.col2.rgb * exp(-dist_a * dist_a * 1400.0) * mod_a * (0.12 + 0.05 * params.energy) * aurora_boost;

    let curve_b = 0.27 + 0.10 * sin(p.x * 3.6 - t * 0.55 + 1.3) + (n2 - 0.5) * 0.22;
    let dist_b = p.y - curve_b;
    let curtain_b = exp(-dist_b * dist_b * 150.0);
    let mod_b = smoothstep(0.32, 0.78, n2);
    color = color + params.col3.rgb * curtain_b * mod_b * (0.17 + 0.06 * params.energy) * aurora_boost;
    let curve_c = 0.02 + 0.10 * sin(p.x * 2.2 - t * 0.4 + 2.4) + (n2 - 0.5) * 0.18;
    let dist_c = p.y - curve_c;
    color = color + ribbon_color * exp(-dist_c * dist_c * 320.0) * params.aurora * 0.22;

    // 紫色薄纱
    let veil = smoothstep(0.64, 0.92, n2);
    color = color + params.col3.rgb * veil * 0.050;

    // 右下暖色辉光
    let warm = exp(-length((p - vec2<f32>(0.62, 0.32)) * vec2<f32>(0.82, 1.0)) * 2.6);
    color = color + params.col4.rgb * warm * (0.065 + 0.030 * params.beat);

    // 星球背后的聚焦辉光（星球大致位于屏幕 (0.5, 0.4)）
    let focus = exp(-length((p - vec2<f32>(0.0, -0.10)) * vec2<f32>(0.9, 1.15)) * 3.0);
    color = color + mix(params.col2.rgb, params.col3.rgb, 0.45) * focus * (0.055 + 0.030 * params.energy);

    // 星尘
    let star_grid = vec2<f32>(150.0, 94.0);
    let star_cell = floor(uv * star_grid);
    let star_rand = hash21(star_cell);
    let star_pos = fract(uv * star_grid) - vec2<f32>(0.5);
    let star = (1.0 - smoothstep(0.0, 0.11, length(star_pos))) * step(0.991, star_rand);
    let twinkle = 0.55 + 0.45 * sin(params.time * (1.2 + star_rand * 3.0) + star_rand * 30.0);
    color = color + vec3<f32>(0.72, 0.88, 1.0) * star * twinkle * 0.60;

    // L3 光尘：缓慢漂移的柔光点（程序化生成，无需额外渲染通道）
    let mote_grid = vec2<f32>(26.0, 16.0);
    let mote_layer = uv * mote_grid + vec2<f32>(t * 1.25, -t * 0.85);
    let mote_cell = floor(mote_layer);
    let mote_rand = hash21(mote_cell + vec2<f32>(17.3, 5.1));
    let mote_center = vec2<f32>(0.22 + 0.56 * fract(mote_rand * 7.31), 0.22 + 0.56 * fract(mote_rand * 13.73));
    let mote_dist = length(fract(mote_layer) - mote_center);
    let mote = (1.0 - smoothstep(0.0, 0.14, mote_dist)) * step(0.925, mote_rand);
    let mote_color = mix(params.col2.rgb, params.col4.rgb, fract(mote_rand * 31.7));
    color = color + mote_color * mote * (0.34 + 0.28 * params.energy + 0.20 * params.aurora);

    // 暗角
    let vig = 1.0 - smoothstep(0.24, 0.95, length(p * vec2<f32>(0.92, 1.0))) * 0.72;
    color = color * vig;

    // 胶片颗粒
    let grain = (hash21(uv * vec2<f32>(1440.0, 900.0) + params.time * 37.0) - 0.5) * 0.018;
    color = max(color + vec3<f32>(grain), vec3<f32>(0.0));

    return vec4<f32>(color, 1.0);
}
