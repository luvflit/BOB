//! 封面调色板：品牌默认色 + 从专辑封面提取 5 色舞台调色板。
//!
//! 所有颜色在线性空间存储，可直接传给着色器。

use bevy::prelude::*;

/// BOB 的 5 色舞台调色板，全部为线性空间颜色，可直接传给着色器。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BobPalette {
    /// 最深背景色
    pub deep: Vec4,
    /// 背景渐变上界
    pub mid: Vec4,
    /// 主强调：冰川青
    pub ice: Vec4,
    /// 次强调：月紫
    pub violet: Vec4,
    /// 暖色点缀：珊瑚
    pub coral: Vec4,
}

impl BobPalette {
    /// 默认品牌调色板：对应 `assets/textures/cover_demo.png` 的主色。
    pub fn default_dark() -> Self {
        Self {
            deep: linear_vec4(0.020, 0.027, 0.059),
            mid: linear_vec4(0.043, 0.063, 0.133),
            ice: linear_vec4(0.545, 0.914, 1.000),
            violet: linear_vec4(0.608, 0.549, 1.000),
            coral: linear_vec4(1.000, 0.557, 0.478),
        }
    }

    /// 返回 [deep, mid, ice, violet, coral] 的顺序数组。
    pub fn as_array(&self) -> [Vec4; 5] {
        [self.deep, self.mid, self.ice, self.violet, self.coral]
    }

    /// 线性插值，用于换歌时的配色过渡。
    pub fn lerp(&self, target: &BobPalette, t: f32) -> BobPalette {
        let t = t.clamp(0.0, 1.0);
        BobPalette {
            deep: self.deep.lerp(target.deep, t),
            mid: self.mid.lerp(target.mid, t),
            ice: self.ice.lerp(target.ice, t),
            violet: self.violet.lerp(target.violet, t),
            coral: self.coral.lerp(target.coral, t),
        }
    }
}

impl Default for BobPalette {
    fn default() -> Self {
        Self::default_dark()
    }
}

/// 当前显示的调色板与目标调色板。
#[derive(Resource, Clone, Debug, Default)]
pub struct PaletteState {
    pub current: BobPalette,
    pub target: BobPalette,
}

impl PaletteState {
    pub fn set_target(&mut self, palette: BobPalette) {
        self.target = palette;
    }

    /// 每帧向目标色平滑靠近，返回当前色。
    pub fn tick(&mut self, dt: f32) -> BobPalette {
        // 约 0.6s 完成过渡（帧率无关）。
        let factor = 1.0 - (-dt * 5.0).exp();
        self.current = self.current.lerp(&self.target, factor.clamp(0.0, 1.0));
        self.current
    }
}

fn linear_vec4(r: f32, g: f32, b: f32) -> Vec4 {
    let linear = Color::srgb(r, g, b).to_linear();
    Vec4::new(linear.red, linear.green, linear.blue, 1.0)
}

fn srgb_to_linear(channel: f32) -> f32 {
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb8_to_linear(rgb: [f32; 3]) -> Vec4 {
    Vec4::new(
        srgb_to_linear(rgb[0]),
        srgb_to_linear(rgb[1]),
        srgb_to_linear(rgb[2]),
        1.0,
    )
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn luminance(rgb: [f32; 3]) -> f32 {
    rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722
}

fn saturation(rgb: [f32; 3]) -> f32 {
    let max = rgb[0].max(rgb[1]).max(rgb[2]);
    let min = rgb[0].min(rgb[1]).min(rgb[2]);
    if max <= 1e-5 { 0.0 } else { (max - min) / max }
}

/// 在 HSV 空间保证最低饱和度与最低明度，再转回 RGB。
fn ensure_vivid(rgb: [f32; 3], min_saturation: f32, min_value: f32) -> [f32; 3] {
    let (h, mut s, mut v) = rgb_to_hsv(rgb);
    s = s.max(min_saturation).clamp(0.0, 1.0);
    v = v.max(min_value).clamp(0.0, 1.0);
    hsv_to_rgb(h, s, v)
}

fn rgb_to_hsv(rgb: [f32; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (rgb[0], rgb[1], rgb[2]);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let saturation = if max <= 1e-5 { 0.0 } else { delta / max };
    let hue = if delta <= 1e-5 {
        0.0
    } else if (max - r).abs() <= 1e-5 {
        ((g - b) / delta).rem_euclid(6.0) / 6.0
    } else if (max - g).abs() <= 1e-5 {
        ((b - r) / delta + 2.0) / 6.0
    } else {
        ((r - g) / delta + 4.0) / 6.0
    };
    (hue.clamp(0.0, 1.0), saturation, max)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h6 = (h.clamp(0.0, 1.0) * 6.0) % 6.0;
    let c = v * s;
    let x = c * (1.0 - (h6 % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if h6 < 1.0 {
        (c, x, 0.0)
    } else if h6 < 2.0 {
        (x, c, 0.0)
    } else if h6 < 3.0 {
        (0.0, c, x)
    } else if h6 < 4.0 {
        (0.0, x, c)
    } else if h6 < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [
        (r + m).clamp(0.0, 1.0),
        (g + m).clamp(0.0, 1.0),
        (b + m).clamp(0.0, 1.0),
    ]
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    dr * dr + dg * dg + db * db
}

/// 从 RGBA 封面提取 5 色舞台调色板。
///
/// 算法：
/// 1. 采样至多约 48×48 个像素，过滤透明、过暗、过亮与低饱和噪点，按饱和度加权；
/// 2. 取 3 个初始中心（均值 → 最远点 → 最远点），做 8 轮加权 k-means；
/// 3. 主色 → `ice`，次色 → `violet`，第三色 → `coral`（与品牌暖色融合）；
/// 4. `deep` / `mid` 由均值压暗后与品牌深空色融合。
///
/// 封面几乎全黑或全白时返回默认品牌调色板。
pub fn extract_palette(image: &image::RgbaImage) -> BobPalette {
    let default = BobPalette::default_dark();
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return default;
    }

    let step_x = (width / 48).max(1);
    let step_y = (height / 48).max(1);

    let mut samples: Vec<([f32; 3], f32)> = Vec::new();
    let mut y = 0;
    while y < height {
        let mut x = 0;
        while x < width {
            let pixel = image.get_pixel(x, y).0;
            let alpha = pixel[3] as f32 / 255.0;
            if alpha > 0.5 {
                let rgb = [
                    pixel[0] as f32 / 255.0,
                    pixel[1] as f32 / 255.0,
                    pixel[2] as f32 / 255.0,
                ];
                let luma = luminance(rgb);
                let sat = saturation(rgb);
                if luma > 0.035 && luma < 0.97 {
                    let weight =
                        0.12 + sat * 2.2 + (1.0 - (luma - 0.5).abs() * 2.0).max(0.0) * 0.25;
                    samples.push((rgb, weight));
                }
            }
            x += step_x;
        }
        y += step_y;
    }

    if samples.len() < 4 {
        return default;
    }

    let total_weight: f32 = samples.iter().map(|(_, w)| *w).sum();
    let mut mean = [0.0f32; 3];
    for (rgb, weight) in &samples {
        for c in 0..3 {
            mean[c] += rgb[c] * weight;
        }
    }
    mean = mean.map(|c| c / total_weight);

    // 初始中心 1：距离均值最远的样本
    let mut center1 = mean;
    let mut best = -1.0;
    for (rgb, _) in &samples {
        let d = dist2(*rgb, mean);
        if d > best {
            best = d;
            center1 = *rgb;
        }
    }

    // 初始中心 2：距离前两个中心最远的样本
    let mut center2 = center1;
    best = -1.0;
    for (rgb, _) in &samples {
        let d = dist2(*rgb, mean).min(dist2(*rgb, center1));
        if d > best {
            best = d;
            center2 = *rgb;
        }
    }

    let mut centers = [mean, center1, center2];

    // 加权 k-means
    for _ in 0..8 {
        let mut sums = [[0.0f32; 3]; 3];
        let mut weights = [0.0f32; 3];
        for (rgb, weight) in &samples {
            let mut nearest = 0;
            let mut nearest_dist = f32::INFINITY;
            for (index, center) in centers.iter().enumerate() {
                let d = dist2(*rgb, *center);
                if d < nearest_dist {
                    nearest_dist = d;
                    nearest = index;
                }
            }
            for c in 0..3 {
                sums[nearest][c] += rgb[c] * weight;
            }
            weights[nearest] += weight;
        }
        for index in 0..3 {
            if weights[index] > 1e-6 {
                for c in 0..3 {
                    centers[index][c] = sums[index][c] / weights[index];
                }
            } else {
                centers[index] = mean;
            }
        }
    }

    // 重新计算每个簇的权重并按权重从高到低排序
    let mut cluster_weights = [0.0f32; 3];
    for (rgb, weight) in &samples {
        let mut nearest = 0;
        let mut nearest_dist = f32::INFINITY;
        for (index, center) in centers.iter().enumerate() {
            let d = dist2(*rgb, *center);
            if d < nearest_dist {
                nearest_dist = d;
                nearest = index;
            }
        }
        let _ = rgb;
        cluster_weights[nearest] += weight;
    }
    let mut order = [0usize, 1, 2];
    order.sort_by(|a, b| {
        cluster_weights[*b]
            .partial_cmp(&cluster_weights[*a])
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let primary = centers[order[0]];
    let secondary = centers[order[1]];
    let tertiary = centers[order[2]];

    // 若两个主色几乎相同，则用更深/更浅的变化补足层次。
    let secondary = if dist2(primary, secondary) < 0.004 {
        let shifted = secondary.map(|c| (c * 1.25 + 0.08).clamp(0.0, 1.0));
        if dist2(primary, shifted) < 0.002 {
            default_secondary_srgb()
        } else {
            shifted
        }
    } else {
        secondary
    };

    // 与品牌色融合，并强制最低饱和度与亮度：
    // 即使封面是大面积白色/浅粉色，极光与强调色也保持鲜明而不会变成灰雾。
    const BRAND_ICE: [f32; 3] = [0.545, 0.914, 1.0];
    const BRAND_VIOLET: [f32; 3] = [0.608, 0.549, 1.0];
    const BRAND_CORAL: [f32; 3] = [1.0, 0.557, 0.478];

    let ice_srgb = ensure_vivid(lerp3(primary, BRAND_ICE, 0.38), 0.60, 0.86);
    let violet_srgb = ensure_vivid(lerp3(secondary, BRAND_VIOLET, 0.38), 0.55, 0.82);
    let coral_srgb = ensure_vivid(lerp3(tertiary, BRAND_CORAL, 0.45), 0.55, 0.88);

    // deep / mid：把平均色压暗，再与品牌深空色融合，保证深空感。
    let deep_srgb = lerp3([0.020, 0.027, 0.059], mean.map(|c| c * 0.16), 0.45);
    let mid_srgb = lerp3([0.043, 0.063, 0.133], mean.map(|c| c * 0.34), 0.50);

    BobPalette {
        deep: srgb8_to_linear(deep_srgb),
        mid: srgb8_to_linear(mid_srgb),
        ice: srgb8_to_linear(ice_srgb),
        violet: srgb8_to_linear(violet_srgb),
        coral: srgb8_to_linear(coral_srgb),
    }
}

fn default_secondary_srgb() -> [f32; 3] {
    [0.608, 0.549, 1.0]
}

/// 调色板提取测试用：返回 sRGB 空间的 [ice, violet, coral] 近似值。
#[cfg(test)]
fn palette_srgb(palette: &BobPalette) -> [[f32; 3]; 3] {
    let to_srgb = |c: Vec4| {
        let l = LinearRgba::new(c.x, c.y, c.z, 1.0);
        let s = Color::LinearRgba(l).to_srgba();
        [s.red, s.green, s.blue]
    };
    [
        to_srgb(palette.ice),
        to_srgb(palette.violet),
        to_srgb(palette.coral),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_palette_is_finite_and_alpha_one() {
        let palette = BobPalette::default_dark();
        for color in palette.as_array() {
            assert!(color.is_finite());
            assert_eq!(color.w, 1.0);
            assert!(color.x >= 0.0 && color.x <= 1.0);
            assert!(color.y >= 0.0 && color.y <= 1.0);
            assert!(color.z >= 0.0 && color.z <= 1.0);
        }
    }

    #[test]
    fn ice_is_brighter_than_deep() {
        let palette = BobPalette::default_dark();
        let lum = |c: Vec4| c.x * 0.2126 + c.y * 0.7152 + c.z * 0.0722;
        assert!(lum(palette.ice) > lum(palette.deep) * 10.0);
    }

    #[test]
    fn lerp_reaches_targets() {
        let a = BobPalette::default_dark();
        let mut b = a;
        b.ice = Vec4::new(0.9, 0.1, 0.2, 1.0);
        assert_eq!(a.lerp(&b, 0.0), a);
        assert_eq!(a.lerp(&b, 1.0), b);
        let half = a.lerp(&b, 0.5);
        assert!((half.ice.x - (a.ice.x + b.ice.x) * 0.5).abs() < 1e-6);
    }

    #[test]
    fn palette_state_eases_toward_target() {
        let mut state = PaletteState::default();
        let mut target = BobPalette::default_dark();
        target.ice = Vec4::new(1.0, 0.0, 0.0, 1.0);
        state.set_target(target);
        for _ in 0..120 {
            state.tick(1.0 / 60.0);
        }
        assert!((state.current.ice.x - 1.0).abs() < 0.01);
        assert!(state.current.ice.y < 0.05);
    }

    #[test]
    fn hsv_roundtrip_keeps_color() {
        for color in [
            [0.9f32, 0.2, 0.3],
            [0.2, 0.8, 0.4],
            [0.1, 0.3, 0.95],
            [0.5, 0.5, 0.5],
        ] {
            let (h, s, v) = rgb_to_hsv(color);
            let back = hsv_to_rgb(h, s, v);
            for i in 0..3 {
                assert!((back[i] - color[i]).abs() < 1e-4, "{color:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn ensure_vivid_raises_saturation_and_value() {
        let pale = ensure_vivid([0.80, 0.84, 0.90], 0.60, 0.86);
        let (_, s, v) = rgb_to_hsv(pale);
        assert!(s >= 0.599);
        assert!(v >= 0.859);
    }

    #[test]
    fn black_or_white_image_falls_back_to_default() {
        let black = image::RgbaImage::from_pixel(16, 16, image::Rgba([0, 0, 0, 255]));
        assert_eq!(extract_palette(&black), BobPalette::default_dark());
        let white = image::RgbaImage::from_pixel(16, 16, image::Rgba([255, 255, 255, 255]));
        assert_eq!(extract_palette(&white), BobPalette::default_dark());
    }

    #[test]
    fn colorful_image_produces_valid_and_distinct_palette() {
        let mut img = image::RgbaImage::new(96, 96);
        for (x, y, pixel) in img.enumerate_pixels_mut() {
            let color = if x < 32 {
                [20, 120, 255, 255]
            } else if x < 64 {
                [180, 70, 255, 255]
            } else {
                [255, 140, 90, 255]
            };
            let _ = y;
            *pixel = image::Rgba(color);
        }
        let palette = extract_palette(&img);
        for color in palette.as_array() {
            assert!(color.is_finite());
            assert_eq!(color.w, 1.0);
            assert!(color.x >= 0.0 && color.x <= 1.0);
            assert!(color.y >= 0.0 && color.y <= 1.0);
            assert!(color.z >= 0.0 && color.z <= 1.0);
        }
        assert_ne!(palette, BobPalette::default_dark());
        assert!(
            luminance([palette.ice.x, palette.ice.y, palette.ice.z])
                > luminance([palette.deep.x, palette.deep.y, palette.deep.z])
        );

        // 提取结果与品牌强调色融合后，应保持可见的饱和度。
        for color in palette_srgb(&palette) {
            assert!(
                saturation(color) > 0.25,
                "extracted accent should stay vivid: {color:?}"
            );
        }
    }

    #[test]
    fn transparent_image_falls_back() {
        let clear = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 0]));
        assert_eq!(extract_palette(&clear), BobPalette::default_dark());
    }
}
