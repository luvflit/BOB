//! 舞台层：极光背景、封面星球与声波星环。
//!
//! M0 的频谱由 [`demo_bands`] 合成；M1 会替换为真实音频 FFT 结果。

use bevy::{
    prelude::*,
    reflect::TypePath,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
    sprite_render::{AlphaMode2d, Material2d},
};

use super::palette::BobPalette;

/// 舞台的逻辑尺寸基线（与主窗口默认逻辑尺寸一致）。
pub const STAGE_WIDTH: f32 = 1440.0;
pub const STAGE_HEIGHT: f32 = 900.0;

/// 星球 / 星环在舞台世界坐标中的中心位置。
///
/// 界面采用固定边距 + 弹性宽度的响应式布局（顶部 40px 为自定义标题栏）：
/// - 左侧内容区从 x=288 到 `W-400`，中心屏幕 x = `W/2 - 56`；
/// - 舞台纵向区域从 y=108 到推荐卡片顶部 `H-262`，中心屏幕 y = `(H-154)/2`。
///
/// 换算到以窗口中心为原点的世界坐标后恒为 `(-56, 77)`，
/// 因此无论窗口大小或最大化，星球都稳定地居中在左侧舞台区。
pub const STAGE_CENTER: Vec2 = Vec2::new(-56.0, 77.0);

#[derive(ShaderType, Debug, Clone)]
pub struct AbyssParams {
    pub time: f32,
    pub energy: f32,
    pub beat: f32,
    pub aurora: f32,
    pub aspect: f32,
    pub col0: Vec4,
    pub col1: Vec4,
    pub col2: Vec4,
    pub col3: Vec4,
    pub col4: Vec4,
}

impl AbyssParams {
    pub fn from_palette(palette: &BobPalette) -> Self {
        let colors = palette.as_array();
        Self {
            time: 0.0,
            energy: 0.4,
            beat: 0.0,
            aurora: 0.0,
            aspect: STAGE_WIDTH / STAGE_HEIGHT,
            col0: colors[0],
            col1: colors[1],
            col2: colors[2],
            col3: colors[3],
            col4: colors[4],
        }
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct AbyssMaterial {
    #[uniform(0)]
    pub params: AbyssParams,
}

impl Material2d for AbyssMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/abyss.wesl".into()
    }
}

#[derive(ShaderType, Debug, Clone)]
pub struct OrbParams {
    pub time: f32,
    pub energy: f32,
    pub beat: f32,
    pub presence: f32,
    /// 0 = 星云（圆角方块），1 = 黑胶（圆形旋转唱片），2 = 极光（隐藏）
    pub mode: f32,
    /// 黑胶旋转角度（弧度）
    pub spin: f32,
    pub tint: Vec4,
    pub tint2: Vec4,
}

impl OrbParams {
    pub fn from_palette(palette: &BobPalette) -> Self {
        Self {
            time: 0.0,
            energy: 0.4,
            beat: 0.0,
            presence: 0.6,
            mode: 0.0,
            spin: 0.0,
            tint: palette.ice,
            tint2: palette.violet,
        }
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct OrbMaterial {
    #[uniform(0)]
    pub params: OrbParams,
    #[texture(1)]
    #[sampler(2)]
    pub cover: Handle<Image>,
}

impl Material2d for OrbMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/orb.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

#[derive(ShaderType, Debug, Clone)]
pub struct SpectrumParams {
    pub time: f32,
    pub energy: f32,
    pub beat: f32,
    pub gain: f32,
    pub bands0: Vec4,
    pub bands1: Vec4,
    pub bands2: Vec4,
    pub bands3: Vec4,
    pub col_a: Vec4,
    pub col_b: Vec4,
}

impl SpectrumParams {
    pub fn from_palette(palette: &BobPalette) -> Self {
        Self {
            time: 0.0,
            energy: 0.4,
            beat: 0.0,
            gain: 1.0,
            bands0: Vec4::splat(0.25),
            bands1: Vec4::splat(0.20),
            bands2: Vec4::splat(0.15),
            bands3: Vec4::splat(0.10),
            col_a: palette.ice,
            col_b: palette.violet,
        }
    }

    pub fn set_bands(&mut self, bands: &[f32; 16]) {
        self.bands0 = Vec4::new(bands[0], bands[1], bands[2], bands[3]);
        self.bands1 = Vec4::new(bands[4], bands[5], bands[6], bands[7]);
        self.bands2 = Vec4::new(bands[8], bands[9], bands[10], bands[11]);
        self.bands3 = Vec4::new(bands[12], bands[13], bands[14], bands[15]);
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct SpectrumMaterial {
    #[uniform(0)]
    pub params: SpectrumParams,
}

impl Material2d for SpectrumMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/spectrum_ring.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

/// 舞台三个材质的句柄，供动画系统逐帧更新 uniform。
#[derive(Resource, Clone, Debug)]
pub struct StageMaterials {
    pub abyss: Handle<AbyssMaterial>,
    pub orb: Handle<OrbMaterial>,
    pub spectrum: Handle<SpectrumMaterial>,
}

/// 舞台前景标记（封面星球、声波星环）：搜索/歌单浮层打开时整体隐藏，
/// 避免背景细节干扰文字阅读。
#[derive(Component, Debug)]
pub struct StageReactive;

/// 在 PreStartup 中创建相机、舞台材质与舞台实体。
pub fn setup_stage(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut abyss_materials: ResMut<Assets<AbyssMaterial>>,
    mut orb_materials: ResMut<Assets<OrbMaterial>>,
    mut spectrum_materials: ResMut<Assets<SpectrumMaterial>>,
    assets: Res<AssetServer>,
) {
    let palette = BobPalette::default_dark();

    let abyss = abyss_materials.add(AbyssMaterial {
        params: AbyssParams::from_palette(&palette),
    });
    let orb = orb_materials.add(OrbMaterial {
        params: OrbParams::from_palette(&palette),
        cover: assets.load("textures/cover_demo.png"),
    });
    let spectrum = spectrum_materials.add(SpectrumMaterial {
        params: SpectrumParams::from_palette(&palette),
    });

    commands.insert_resource(StageMaterials {
        abyss: abyss.clone(),
        orb: orb.clone(),
        spectrum: spectrum.clone(),
    });

    // L0：全屏极光背景（足够覆盖舞台世界，无论窗口如何缩放）。
    commands.spawn((
        Mesh2d(meshes.add(Rectangle::new(6000.0, 4000.0))),
        MeshMaterial2d(abyss),
        Transform::from_xyz(0.0, 0.0, -100.0),
    ));

    // L2：声波星环（位于星球后方，内缘略大于星球半径 210px）。
    commands.spawn((
        StageReactive,
        Mesh2d(meshes.add(Rectangle::new(580.0, 580.0))),
        MeshMaterial2d(spectrum),
        Transform::from_xyz(STAGE_CENTER.x, STAGE_CENTER.y, -5.0),
    ));

    // L1：封面星球（quad 500，实心区域半径 210px）。
    commands.spawn((
        StageReactive,
        Mesh2d(meshes.add(Rectangle::new(500.0, 500.0))),
        MeshMaterial2d(orb),
        Transform::from_xyz(STAGE_CENTER.x, STAGE_CENTER.y, 0.0),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_bands_maps_all_16_values() {
        let mut params = SpectrumParams::from_palette(&BobPalette::default_dark());
        let bands = [
            0.01, 0.02, 0.03, 0.04, 0.05, 0.06, 0.07, 0.08, 0.09, 0.10, 0.11, 0.12, 0.13, 0.14,
            0.15, 0.16,
        ];
        params.set_bands(&bands);
        assert_eq!(params.bands0, Vec4::new(0.01, 0.02, 0.03, 0.04));
        assert_eq!(params.bands1, Vec4::new(0.05, 0.06, 0.07, 0.08));
        assert_eq!(params.bands2, Vec4::new(0.09, 0.10, 0.11, 0.12));
        assert_eq!(params.bands3, Vec4::new(0.13, 0.14, 0.15, 0.16));
    }
}
