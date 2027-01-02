//! 生成扫码登录二维码纹理。
//!
//! 使用 `qrcode` crate 生成模块矩阵，自己绘制带白边（quiet zone）的 RGBA 纹理，
//! 不依赖图像渲染 feature。

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use qrcode::{Color as QrColor, QrCode};

pub const QR_QUIET_ZONE: usize = 4;
pub const QR_SCALE: usize = 6;

/// 二维码深色模块颜色（与 BOB 深空墨蓝一致）。
pub const QR_DARK: [u8; 3] = [8, 14, 28];
/// 二维码浅色背景。
pub const QR_LIGHT: [u8; 3] = [255, 255, 255];

/// 二维码的纯像素矩阵（RGBA8），便于单测。
pub struct QrBitmap {
    pub size: u32,
    pub rgba: Vec<u8>,
}

/// 把二维码 URL 编码为 RGBA 位图。
pub fn qr_bitmap(url: &str) -> Result<QrBitmap, String> {
    let code = QrCode::new(url.as_bytes()).map_err(|error| format!("生成二维码失败: {error}"))?;
    let width = code.width();
    let colors = code.to_colors();
    let modules = width + QR_QUIET_ZONE * 2;
    let size = modules * QR_SCALE;

    let mut rgba = vec![0u8; size * size * 4];
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel[0] = QR_LIGHT[0];
        pixel[1] = QR_LIGHT[1];
        pixel[2] = QR_LIGHT[2];
        pixel[3] = 255;
    }

    for y in 0..width {
        for x in 0..width {
            if colors[y * width + x] != QrColor::Dark {
                continue;
            }
            for dy in 0..QR_SCALE {
                for dx in 0..QR_SCALE {
                    let px = (x + QR_QUIET_ZONE) * QR_SCALE + dx;
                    let py = (y + QR_QUIET_ZONE) * QR_SCALE + dy;
                    let index = (py * size + px) * 4;
                    rgba[index] = QR_DARK[0];
                    rgba[index + 1] = QR_DARK[1];
                    rgba[index + 2] = QR_DARK[2];
                    rgba[index + 3] = 255;
                }
            }
        }
    }

    Ok(QrBitmap {
        size: size as u32,
        rgba,
    })
}

/// 生成二维码并加入 Bevy 图片资产。
pub fn build_qr_image(url: &str, images: &mut Assets<Image>) -> Result<Handle<Image>, String> {
    let bitmap = qr_bitmap(url)?;
    let image = Image::new(
        Extent3d {
            width: bitmap.size,
            height: bitmap.size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        bitmap.rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    Ok(images.add(image))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap_has_white_quiet_zone_and_dark_modules() {
        let url = "https://music.163.com/login?codekey=00000000-0000-0000-0000-000000000000";
        let bitmap = qr_bitmap(url).unwrap();
        assert!(bitmap.size >= 200);
        assert_eq!(bitmap.rgba.len(), (bitmap.size * bitmap.size * 4) as usize);

        let size = bitmap.size as usize;
        let pixel = |x: usize, y: usize| {
            let index = (y * size + x) * 4;
            [
                bitmap.rgba[index],
                bitmap.rgba[index + 1],
                bitmap.rgba[index + 2],
                bitmap.rgba[index + 3],
            ]
        };

        // 左上角 quiet zone 必须是白色
        assert_eq!(pixel(0, 0), [255, 255, 255, 255]);
        assert_eq!(
            pixel(QR_QUIET_ZONE * QR_SCALE - 1, QR_QUIET_ZONE * QR_SCALE - 1),
            [255, 255, 255, 255]
        );

        // 至少存在深色模块，且所有像素 alpha 为 255
        for px in bitmap.rgba.as_chunks::<4>().0 {
            assert_eq!(px[3], 255);
        }
        assert!(
            bitmap
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| [px[0], px[1], px[2]] == QR_DARK)
        );
    }

    #[test]
    fn image_is_added_to_assets() {
        let mut images = Assets::<Image>::default();
        let handle =
            build_qr_image("https://music.163.com/login?codekey=abc", &mut images).unwrap();
        let image = images.get(&handle).expect("image should exist");
        assert_eq!(image.width(), image.height());
    }
}
