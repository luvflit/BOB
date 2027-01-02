//! BOB 视觉层：舞台着色器、预 UI 模糊链、玻璃材质、封面调色板。

pub mod backdrop;
pub mod cover;
pub mod glass;
pub mod palette;
pub mod stage;

use bevy::{ecs::system::SystemParam, prelude::*, sprite_render::Material2dPlugin};

use crate::audio::AudioService;
use crate::sets::BobSet;
use crate::state::{AppState, StageMode};
use crate::visual::{
    backdrop::{BackdropTargets, sync_backdrop},
    cover::{CoverCache, CoverInbox, apply_cover_inbox},
    glass::GlassLibrary,
    palette::PaletteState,
    stage::StageMaterials,
};

pub struct BobVisualPlugin;

impl Plugin for BobVisualPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.02, 0.027, 0.06)))
            .init_resource::<CoverInbox>()
            .init_resource::<CoverCache>()
            .init_resource::<PaletteState>()
            .add_plugins((
                Material2dPlugin::<stage::AbyssMaterial>::default(),
                Material2dPlugin::<stage::OrbMaterial>::default(),
                Material2dPlugin::<stage::SpectrumMaterial>::default(),
                UiMaterialPlugin::<glass::GlassMaterial>::default(),
                UiMaterialPlugin::<glass::CoverThumbMaterial>::default(),
            ))
            .add_systems(
                PreStartup,
                (
                    backdrop::setup_backdrop,
                    glass::setup_glass_library,
                    stage::setup_stage,
                )
                    .chain(),
            )
            .add_systems(Update, sync_backdrop.in_set(BobSet::Visual))
            .add_systems(Update, apply_cover_inbox.in_set(BobSet::Cover))
            .add_systems(Update, animate_visuals.in_set(BobSet::Visual));
    }
}

/// 每帧需要写入的舞台与玻璃材质资产。
#[derive(SystemParam)]
struct VisualMaterials<'w> {
    abyss: ResMut<'w, Assets<stage::AbyssMaterial>>,
    orb: ResMut<'w, Assets<stage::OrbMaterial>>,
    spectrum: ResMut<'w, Assets<stage::SpectrumMaterial>>,
    glass: ResMut<'w, Assets<glass::GlassMaterial>>,
}

/// 动画系统只读的场景输入。
#[derive(SystemParam)]
struct VisualScene<'w> {
    time: Res<'w, Time>,
    targets: Res<'w, BackdropTargets>,
    stage: Res<'w, StageMaterials>,
    glass_library: Res<'w, GlassLibrary>,
    audio: Res<'w, AudioService>,
    state: Res<'w, AppState>,
}

/// 空闲（未播放）时缓慢呼吸的频谱，让舞台保持生命感。
fn idle_bands(time: f32) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for (index, band) in out.iter_mut().enumerate() {
        let f = index as f32 / 15.0;
        let wave = 0.5 + 0.5 * (time * 0.9 + index as f32 * 0.55).sin();
        *band = (0.08 + 0.14 * (1.0 - f * 0.6) * (0.45 + 0.55 * wave)).clamp(0.04, 0.4);
    }
    out
}

/// 每帧更新调色板、真实频谱、舞台模式与玻璃扫光。
fn animate_visuals(
    scene: VisualScene,
    mut palette_state: ResMut<PaletteState>,
    mut materials: VisualMaterials,
) {
    let t = scene.time.elapsed_secs();
    let spectrum = scene.audio.spectrum();
    let reduced_motion = scene.state.reduced_motion;
    let has_real_audio = spectrum.energy > 0.003 && !reduced_motion;
    let mode = scene.state.stage_mode;
    // 降低动态效果时把动画时间放慢到 20%，频谱保持静态低值。
    let motion_time = if reduced_motion { t * 0.2 } else { t };

    let mut energy = if has_real_audio {
        spectrum.energy.clamp(0.0, 1.0)
    } else if reduced_motion {
        0.12
    } else {
        0.28 + 0.06 * (t * 0.45).sin()
    };
    if mode == StageMode::Aurora && !reduced_motion {
        // 极光模式下即使安静也有明显的流动感。
        energy = energy.max(0.35);
    }
    let beat = if has_real_audio { spectrum.beat } else { 0.0 };
    let bands = if has_real_audio {
        spectrum.folded_16()
    } else if reduced_motion {
        [0.08; 16]
    } else {
        idle_bands(t)
    };

    let palette = palette_state.tick(scene.time.delta_secs());

    if let Some(mut material) = materials.abyss.get_mut(&scene.stage.abyss) {
        material.params.time = motion_time;
        material.params.energy = energy;
        material.params.beat = beat;
        material.params.aurora = if mode == StageMode::Aurora { 1.0 } else { 0.0 };
        material.params.aspect =
            (scene.targets.logical.x / scene.targets.logical.y.max(1.0)).max(0.1);
        let colors = palette.as_array();
        material.params.col0 = colors[0];
        material.params.col1 = colors[1];
        material.params.col2 = colors[2];
        material.params.col3 = colors[3];
        material.params.col4 = colors[4];
    }

    if let Some(mut material) = materials.orb.get_mut(&scene.stage.orb) {
        material.params.time = motion_time;
        material.params.energy = energy;
        material.params.beat = beat;
        material.params.presence = 0.55 + 0.35 * energy + 0.10 * (motion_time * 0.5).sin();
        material.params.mode = mode.shader_mode();
        material.params.spin = if mode == StageMode::Vinyl {
            motion_time * 0.55
        } else {
            0.0
        };
        material.params.tint = palette.ice;
        material.params.tint2 = palette.violet;
    }

    if let Some(mut material) = materials.spectrum.get_mut(&scene.stage.spectrum) {
        material.params.time = motion_time;
        material.params.energy = energy;
        material.params.beat = beat;
        material.params.gain = if has_real_audio { 1.0 } else { 0.9 };
        material.params.set_bands(&bands);
        material.params.col_a = palette.ice;
        material.params.col_b = palette.violet;
    }

    for (index, handle) in scene.glass_library.handles.iter().enumerate() {
        if let Some(mut material) = materials.glass.get_mut(handle) {
            let phase = index as f32 * 0.37;
            material.params.viewport.z = t;
            material.params.pointer.x = 0.5 + 0.36 * (t * 0.21 + phase).sin();
            material.params.pointer.y = 0.5 + 0.28 * (t * 0.27 + phase * 1.3).cos();
            material.params.pointer.z = 0.5;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_bands_are_soft_and_in_range() {
        for step in 0..200 {
            let bands = idle_bands(step as f32 * 0.05);
            for band in bands {
                assert!((0.04..=0.4).contains(&band));
            }
        }
    }
}
