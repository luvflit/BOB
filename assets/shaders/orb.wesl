//! BOB · 声波星云 — L1 封面星球 / 黑胶唱片
//! - 星云模式：圆角 SDF + 边缘折射/色散 + 高光 + 外圈光晕
//! - 黑胶模式：圆形唱片 + 旋转封面 + 沟槽明暗 + 中心标签 + 主轴孔
//! - 极光模式：实体在 ECS 层隐藏，不着色

import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct OrbParams {
    time: f32,
    energy: f32,
    beat: f32,
    presence: f32,
    // 0 = 星云，1 = 黑胶，2 = 极光
    mode: f32,
    // 黑胶旋转角度（弧度）
    spin: f32,
    tint: vec4<f32>,
    tint2: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: OrbParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var cover: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var cover_sampler: sampler;

@fragment
fn fragment(mesh: VertexOutput) -> @location(0) vec4<f32> {
    let p = (mesh.uv - vec2<f32>(0.5)) * 2.0;
    let is_vinyl = params.mode > 0.5 && params.mode < 1.5;
    let hs = 0.84;

    // 形状 SDF：星云为圆角方块，黑胶为圆形唱片。
    var d = 0.0;
    if is_vinyl {
        d = length(p) - 0.82;
    } else {
        let radius = 0.21;
        let q = abs(p) - vec2<f32>(hs - radius);
        d = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
    }
    let aa = 0.010;
    let shape = 1.0 - smoothstep(-aa, aa, d);

    // 外圈光晕
    let halo = exp(-max(d, 0.0) * 9.0) * (0.20 + 0.16 * params.beat);
    let halo_col = mix(params.tint.rgb, params.tint2.rgb, clamp(p.x * 0.5 + 0.5, 0.0, 1.0));

    // 边缘折射：越靠近边缘，采样位置越向外偏移，形成透镜压缩感。
    let dir = normalize(p + vec2<f32>(1e-5, 1e-5));
    let edge_t = clamp(1.0 + d / 0.26, 0.0, 1.0);
    let bend = edge_t * edge_t * (3.0 - 2.0 * edge_t);
    let parallax = vec2<f32>(sin(params.time * 0.6) * 0.006, cos(params.time * 0.47) * 0.006);
    let zoom = 0.93 + 0.03 * params.beat;

    // 黑胶模式下旋转采样坐标，让封面随唱片一起转动。
    var sample_p = p;
    if is_vinyl {
        let ca = cos(params.spin);
        let sa = sin(params.spin);
        sample_p = vec2<f32>(p.x * ca - p.y * sa, p.x * sa + p.y * ca);
    }

    let cuv = clamp(
        (sample_p / (2.0 * hs)) * zoom + vec2<f32>(0.5) + parallax - dir * bend * 0.05,
        vec2<f32>(0.0),
        vec2<f32>(1.0),
    );
    var color = textureSample(cover, cover_sampler, cuv).rgb;

    if is_vinyl {
        let r = length(p);
        // 沟槽
        let grooves = 0.5 + 0.5 * sin(r * 165.0);
        color = color * (0.46 + 0.20 * grooves);
        color = mix(color, params.tint.rgb, 0.18);

        // 中心标签（随唱片旋转的渐变色）
        let label_r = 0.205;
        let label_mask = 1.0 - smoothstep(label_r - 0.008, label_r + 0.008, r);
        let label_mix = 0.5 + 0.5 * sin(params.time * 0.6 + p.x * 3.0 + p.y * 3.0);
        let label_col = mix(params.tint.rgb, params.tint2.rgb, label_mix);
        let label_glow = 1.0 - smoothstep(0.0, label_r, r);
        let label_color = mix(label_col, vec3<f32>(0.92, 0.97, 1.0), 0.18 + 0.22 * label_glow);
        color = mix(color, label_color, label_mask);
        let label_ring = exp(-pow((r - label_r) * 150.0, 2.0));
        color = color + vec3<f32>(0.90, 0.97, 1.0) * label_ring * 0.35;

        // 主轴孔
        let hole = 1.0 - smoothstep(0.016, 0.026, r);
        color = mix(color, vec3<f32>(0.012, 0.016, 0.028), hole);

        // 旋转高光弧
        let sweep_angle = sin(atan2(p.y, p.x) - params.spin);
        let sheen_arc = smoothstep(0.50, 0.95, sweep_angle) * smoothstep(0.30, 0.62, r);
        color = color + vec3<f32>(0.80, 0.92, 1.0) * sheen_arc * 0.10;
    }

    // 轻微调色，让封面与整体氛围融合。
    let luma = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    color = mix(vec3<f32>(luma), color, 1.16);
    color = mix(color, params.tint.rgb, 0.10);

    // 左上镜面高光
    let hi = exp(-pow(length(p - vec2<f32>(-0.30, -0.38)), 2.0) * 5.5);
    color = color + vec3<f32>(0.90, 0.97, 1.0) * hi * (0.34 + 0.10 * params.presence);

    // 缓慢扫过的高光
    let sweep_d = p.x * 0.55 + p.y * 0.45 - sin(params.time * 0.35) * 0.35 - 0.05;
    let sweep = exp(-sweep_d * sweep_d * 25.0);
    color = color + vec3<f32>(0.75, 0.92, 1.0) * sweep * 0.08;

    // 边缘高光（左上来光）
    let rim = smoothstep(-0.055, 0.0, d) * shape;
    let facing = 0.52 + 0.48 * dot(dir, normalize(vec2<f32>(-0.62, -0.78)));
    color = color + vec3<f32>(0.88, 0.96, 1.0) * rim * facing * (0.72 + 0.20 * params.energy);

    // 底部内阴影，增加玻璃厚度感。
    let bottom = smoothstep(-0.07, 0.0, d) * max(dir.y, 0.0) * 0.35;
    color = color * (1.0 - bottom);

    let out_alpha = clamp(shape + halo * (1.0 - shape), 0.0, 1.0);
    let out_rgb = mix(halo_col * 0.9, color, shape);
    return vec4<f32>(out_rgb, out_alpha);
}
