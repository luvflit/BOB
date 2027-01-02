//! 玻璃 UI 材质：采样预 UI 模糊纹理，叠加染色、边缘折射、色散、边缘高光。

use bevy::{
    prelude::*,
    reflect::TypePath,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};

use super::backdrop::BackdropTargets;

#[derive(ShaderType, Debug, Clone)]
pub struct GlassParams {
    /// rgb = 染色，a = 染色强度
    pub tint: Vec4,
    /// xy = 屏幕物理像素，z = 时间，w = 模糊混合（0=light，1=heavy）
    pub viewport: Vec4,
    /// x = 折射像素，y = 色散像素，z = 边缘高光强度，w = 按压强度
    pub optics: Vec4,
    /// xy = 指针 uv，z = 扫光强度，w = 保留
    pub pointer: Vec4,
}

impl GlassParams {
    pub fn new(tint: Vec4, screen: Vec2, blur_mix: f32, optics: Vec4) -> Self {
        Self {
            tint,
            viewport: Vec4::new(screen.x, screen.y, 0.0, blur_mix),
            optics,
            pointer: Vec4::new(0.5, 0.5, 0.4, 0.0),
        }
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct GlassMaterial {
    #[uniform(0)]
    pub params: GlassParams,
    #[texture(1)]
    #[sampler(2)]
    pub light: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub heavy: Handle<Image>,
}

impl UiMaterial for GlassMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/glass.wesl".into()
    }
}

/// 圆角封面缩略图材质（Bevy 0.20 的 `ImageNode` 不裁剪圆角）。
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct CoverThumbMaterial {
    /// x = 边缘高光强度，y = 顶部高光强度
    #[uniform(0)]
    pub params: Vec4,
    #[texture(1)]
    #[sampler(2)]
    pub cover: Handle<Image>,
}

impl UiMaterial for CoverThumbMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/cover_thumb.wesl".into()
    }
}

/// 预创建的玻璃材质变体，UI 各处直接克隆句柄使用。
#[derive(Resource, Clone, Debug)]
pub struct GlassLibrary {
    pub sidebar: Handle<GlassMaterial>,
    pub now_playing: Handle<GlassMaterial>,
    pub search: Handle<GlassMaterial>,
    pub status: Handle<GlassMaterial>,
    pub dock: Handle<GlassMaterial>,
    pub cards: [Handle<GlassMaterial>; 3],
    /// 搜索/歌单等内容浮层的玻璃材质
    pub content: Handle<GlassMaterial>,
    /// 自定义窗口标题栏的玻璃材质
    pub titlebar: Handle<GlassMaterial>,
    /// 播放坞里的圆角封面缩略图材质（换封面时由封面系统更新）
    pub dock_cover: Handle<CoverThumbMaterial>,
    /// 全部玻璃材质句柄，用于统一更新时间 / 扫光 / 窗口尺寸。
    pub handles: Vec<Handle<GlassMaterial>>,
}

struct Preset {
    tint: Vec4,
    blur_mix: f32,
    optics: Vec4,
}

impl Preset {
    fn new(tint: Vec4, blur_mix: f32, refraction: f32, dispersion: f32, rim: f32) -> Self {
        Self {
            tint,
            blur_mix,
            optics: Vec4::new(refraction, dispersion, rim, 0.0),
        }
    }
}

fn tint(r: f32, g: f32, b: f32, alpha: f32) -> Vec4 {
    let linear = Color::srgb(r, g, b).to_linear();
    Vec4::new(linear.red, linear.green, linear.blue, alpha)
}

fn build_material(
    materials: &mut Assets<GlassMaterial>,
    targets: &BackdropTargets,
    preset: Preset,
) -> Handle<GlassMaterial> {
    materials.add(GlassMaterial {
        params: GlassParams::new(preset.tint, targets.screen, preset.blur_mix, preset.optics),
        light: targets.light.clone(),
        heavy: targets.heavy.clone(),
    })
}

/// 在 `setup_backdrop` 之后运行（二者在 PreStartup 中串联）。
pub fn setup_glass_library(
    mut commands: Commands,
    targets: Res<BackdropTargets>,
    asset_server: Res<AssetServer>,
    mut materials: ResMut<Assets<GlassMaterial>>,
    mut thumb_materials: ResMut<Assets<CoverThumbMaterial>>,
) {
    let presets = [
        // sidebar
        Preset::new(tint(0.035, 0.060, 0.140, 0.42), 0.58, 16.0, 6.0, 0.52),
        // now_playing
        Preset::new(tint(0.070, 0.075, 0.220, 0.38), 0.68, 18.0, 7.0, 0.50),
        // search
        Preset::new(tint(0.040, 0.075, 0.160, 0.42), 0.50, 12.0, 4.0, 0.46),
        // status
        Preset::new(tint(0.040, 0.075, 0.160, 0.44), 0.50, 10.0, 3.0, 0.42),
        // dock
        Preset::new(tint(0.030, 0.055, 0.130, 0.44), 0.58, 16.0, 6.0, 0.50),
        // card a
        Preset::new(tint(0.040, 0.095, 0.180, 0.38), 0.46, 13.0, 5.0, 0.44),
        // card b
        Preset::new(tint(0.080, 0.065, 0.210, 0.38), 0.46, 13.0, 5.0, 0.44),
        // card c
        Preset::new(tint(0.120, 0.060, 0.130, 0.36), 0.46, 13.0, 5.0, 0.44),
        // content overlay：内容页需要更高的不透明度保证文字可读，同时保留边缘折射与背景极光透出
        Preset::new(tint(0.018, 0.028, 0.075, 0.92), 0.92, 24.0, 8.0, 0.46),
        // titlebar：细长的客户端标题栏，低折射、轻边缘光
        Preset::new(tint(0.022, 0.035, 0.090, 0.62), 0.58, 8.0, 2.0, 0.34),
    ];

    let built: Vec<Handle<GlassMaterial>> = presets
        .into_iter()
        .map(|preset| build_material(&mut materials, &targets, preset))
        .collect();

    let dock_cover = thumb_materials.add(CoverThumbMaterial {
        params: Vec4::new(0.42, 0.10, 0.0, 0.0),
        cover: asset_server.load("textures/cover_demo.png"),
    });

    commands.insert_resource(GlassLibrary {
        sidebar: built[0].clone(),
        now_playing: built[1].clone(),
        search: built[2].clone(),
        status: built[3].clone(),
        dock: built[4].clone(),
        cards: [built[5].clone(), built[6].clone(), built[7].clone()],
        content: built[8].clone(),
        titlebar: built[9].clone(),
        dock_cover,
        handles: built,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_store_screen_size_and_optics() {
        let params = GlassParams::new(
            Vec4::new(0.1, 0.2, 0.3, 0.4),
            Vec2::new(1440.0, 900.0),
            0.6,
            Vec4::new(16.0, 6.0, 0.5, 0.0),
        );
        assert_eq!(params.viewport.x, 1440.0);
        assert_eq!(params.viewport.y, 900.0);
        assert_eq!(params.viewport.w, 0.6);
        assert_eq!(params.optics.x, 16.0);
        assert_eq!(params.pointer.x, 0.5);
    }

    #[test]
    fn tint_alpha_is_preserved() {
        let c = tint(0.1, 0.2, 0.3, 0.25);
        assert_eq!(c.w, 0.25);
        assert!(c.x >= 0.0 && c.x < 0.1);
    }
}
