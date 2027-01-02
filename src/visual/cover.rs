//! 封面加载结果处理：解码图片、提取调色板、更新星球与播放坞缩略图。

use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    ecs::system::SystemParam,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use crate::state::AppState;

use super::glass::{CoverThumbMaterial, GlassLibrary};
use super::palette::{BobPalette, PaletteState, extract_palette};
use super::stage::{OrbMaterial, StageMaterials};

/// 数据源线程送来的待处理封面（url, 图片字节）。
#[derive(Resource, Default)]
pub struct CoverInbox {
    pub items: Vec<(String, Vec<u8>)>,
}

impl CoverInbox {
    pub fn push(&mut self, url: String, bytes: Vec<u8>) {
        self.items.push((url, bytes));
    }
}

/// 已解码封面的内存缓存。
#[derive(Resource, Default)]
pub struct CoverCache {
    pub images: HashMap<String, Handle<Image>>,
    pub palettes: HashMap<String, BobPalette>,
}

/// 解码封面字节：返回用于纹理的 512×512 RGBA 与提取出的调色板。
pub fn decode_cover(bytes: &[u8]) -> Result<(image::RgbaImage, BobPalette), String> {
    let dynamic =
        image::load_from_memory(bytes).map_err(|error| format!("解码封面失败: {error}"))?;
    let original = dynamic.to_rgba8();
    let palette = extract_palette(&original);
    let resized = dynamic
        .resize_to_fill(512, 512, image::imageops::FilterType::Triangle)
        .to_rgba8();
    Ok((resized, palette))
}

#[derive(SystemParam)]
pub struct CoverAssets<'w> {
    images: ResMut<'w, Assets<Image>>,
    orb_materials: ResMut<'w, Assets<OrbMaterial>>,
    thumb_materials: ResMut<'w, Assets<CoverThumbMaterial>>,
}

pub fn apply_cover_inbox(
    mut inbox: ResMut<CoverInbox>,
    mut cache: ResMut<CoverCache>,
    mut assets: CoverAssets,
    stage: Res<StageMaterials>,
    glass: Res<GlassLibrary>,
    mut palette: ResMut<PaletteState>,
    state: Res<AppState>,
) {
    if !inbox.items.is_empty() {
        let items = std::mem::take(&mut inbox.items);
        for (url, bytes) in items {
            if cache.images.contains_key(&url) {
                continue;
            }
            match decode_cover(&bytes) {
                Ok((rgba, extracted)) => {
                    let (width, height) = rgba.dimensions();
                    let image = Image::new(
                        Extent3d {
                            width,
                            height,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        rgba.into_raw(),
                        TextureFormat::Rgba8UnormSrgb,
                        RenderAssetUsages::default(),
                    );
                    let handle = assets.images.add(image);
                    cache.images.insert(url.clone(), handle);
                    cache.palettes.insert(url, extracted);
                }
                Err(error) => {
                    eprintln!("BOB_COVER_ERROR {error}");
                }
            }
        }
    }

    // 仅当当前歌曲的封面已在缓存中时更新舞台与播放坞。
    let Some(song) = state.current_song() else {
        return;
    };
    if song.cover_url.is_empty() {
        return;
    }
    let Some(handle) = cache.images.get(&song.cover_url).cloned() else {
        return;
    };

    if let Some(mut orb) = assets.orb_materials.get_mut(&stage.orb)
        && orb.cover != handle
    {
        orb.cover = handle.clone();
    }
    if let Some(mut thumb) = assets.thumb_materials.get_mut(&glass.dock_cover)
        && thumb.cover != handle
    {
        thumb.cover = handle;
    }
    if let Some(extracted) = cache.palettes.get(&song.cover_url)
        && palette.target != *extracted
    {
        palette.set_target(*extracted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_bundled_cover_and_produces_valid_palette() {
        let bytes = include_bytes!("../../assets/textures/cover_demo.png");
        let (rgba, palette) = decode_cover(bytes).expect("cover should decode");
        assert_eq!(rgba.dimensions(), (512, 512));
        assert_ne!(palette, BobPalette::default_dark());
        for color in palette.as_array() {
            assert!(color.is_finite());
            assert_eq!(color.w, 1.0);
        }
    }

    #[test]
    fn invalid_bytes_return_error() {
        assert!(decode_cover(b"not an image").is_err());
    }
}
