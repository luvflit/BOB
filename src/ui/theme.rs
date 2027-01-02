//! BOB 的 UI 主题 Token（与 docs/DESIGN.md 第 4.2 节保持一致）。

use bevy::prelude::*;

// ---------- 文字 ----------

/// 主要文字（#F5F8FF / 96%）
pub fn text_primary() -> Color {
    Color::srgba(0.961, 0.973, 1.0, 0.96)
}

/// 次要文字（#F5F8FF / 72%）
pub fn text_secondary() -> Color {
    Color::srgba(0.961, 0.973, 1.0, 0.72)
}

/// 辅助说明文字（#F5F8FF / 58%，对深色面板约 4.8:1）
pub fn text_tertiary() -> Color {
    Color::srgba(0.961, 0.973, 1.0, 0.58)
}

/// 更弱的提示文字 / 远离当前句的歌词（#F5F8FF / 44%）
pub fn text_hint() -> Color {
    Color::srgba(0.961, 0.973, 1.0, 0.44)
}

// ---------- 强调色 ----------

/// 冰川青 #8BE9FF
pub fn accent_ice() -> Color {
    Color::srgb(0.545, 0.914, 1.0)
}

/// 月紫 #9B8CFF
pub fn accent_violet() -> Color {
    Color::srgb(0.608, 0.549, 1.0)
}

/// 珊瑚 #FF8E7A
pub fn accent_coral() -> Color {
    Color::srgb(1.0, 0.557, 0.478)
}

// ---------- 表面 ----------

/// 极深墨蓝（用于深色文字/播放键内部）
pub fn ink_deep() -> Color {
    Color::srgb(0.025, 0.05, 0.10)
}

/// 玻璃 / 卡片底上的微弱填色
pub fn fill_glass_soft() -> Color {
    Color::srgba(1.0, 1.0, 1.0, 0.055)
}

/// 导航激活态
pub fn fill_nav_active() -> Color {
    Color::srgba(0.545, 0.914, 1.0, 0.14)
}

/// 小标签 / 键位提示底
pub fn fill_chip() -> Color {
    Color::srgba(1.0, 1.0, 1.0, 0.07)
}

/// 分割线
pub fn hairline() -> Color {
    Color::srgba(1.0, 1.0, 1.0, 0.10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_colors_match_design_tokens() {
        let closest = |color: Color, expected: [u8; 3]| {
            let srgb = color.to_srgba();
            let got = [
                (srgb.red * 255.0).round() as u8,
                (srgb.green * 255.0).round() as u8,
                (srgb.blue * 255.0).round() as u8,
            ];
            for (g, e) in got.iter().zip(expected.iter()) {
                assert!(g.abs_diff(*e) <= 1, "expected {expected:?}, got {got:?}");
            }
        };
        closest(accent_ice(), [139, 233, 255]);
        closest(accent_violet(), [155, 140, 255]);
        closest(accent_coral(), [255, 142, 122]);
    }
}
