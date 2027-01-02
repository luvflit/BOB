//! 背景模糊链（预 UI）。
//!
//! 做法：
//! 1. 两台离屏 2D 相机把舞台分别渲染到 1/5 与 1/10 分辨率的 `Image` 目标；
//! 2. 玻璃材质直接采样这两张降采样（等价于盒式模糊）后的纹理，并在
//!    `glass.wesl` 中做 5-tap 平滑；
//! 3. 玻璃只模糊舞台层，不模糊其他 UI，避免反馈循环。
//!
//! 这比完整的 Dual-Kawase mip 链更简单，但在 1/5 与 1/10 分辨率 +
//! 双线性采样下已能提供两层不同强度的真实背景模糊。

use bevy::{
    camera::{RenderTarget, ScalingMode},
    prelude::*,
    render::render_resource::TextureFormat,
    window::PrimaryWindow,
};

use super::glass::{GlassLibrary, GlassMaterial};

/// 默认逻辑窗口尺寸。
pub const DEFAULT_LOGICAL: Vec2 = Vec2::new(1440.0, 900.0);
const LIGHT_DIVISOR: f32 = 5.0;
const HEAVY_DIVISOR: f32 = 10.0;
const CLEAR_COLOR: Color = Color::srgb(0.02, 0.027, 0.06);

/// 标记离屏模糊相机；`heavy = true` 表示 1/10 分辨率的那一台。
#[derive(Component, Debug)]
pub struct BlurCamera {
    pub heavy: bool,
}

/// 标记渲染到窗口的主舞台相机。
#[derive(Component, Debug)]
pub struct StageCamera;

/// 当前模糊链的离屏纹理与窗口尺寸。
#[derive(Resource, Clone, Debug)]
pub struct BackdropTargets {
    pub light: Handle<Image>,
    pub heavy: Handle<Image>,
    /// 窗口物理像素尺寸
    pub screen: Vec2,
    /// 窗口逻辑尺寸（用于相机正交投影）
    pub logical: Vec2,
}

/// 将物理像素尺寸换算为离屏目标尺寸。
pub fn target_dimensions(physical: Vec2, divisor: f32) -> (u32, u32) {
    let width = (physical.x / divisor).round().clamp(8.0, 4096.0) as u32;
    let height = (physical.y / divisor).round().clamp(8.0, 4096.0) as u32;
    (width, height)
}

/// 固定为逻辑像素大小的 2D 正交投影，保证主相机与离屏相机构图一致。
pub fn fixed_projection(logical: Vec2) -> Projection {
    Projection::Orthographic(OrthographicProjection {
        scaling_mode: ScalingMode::Fixed {
            width: logical.x.max(1.0),
            height: logical.y.max(1.0),
        },
        ..OrthographicProjection::default_2d()
    })
}

/// 从主窗口读取 (物理尺寸, 逻辑尺寸)。
pub fn window_sizes(window: &Window) -> (Vec2, Vec2) {
    let logical = Vec2::new(
        window.resolution.width().max(1.0),
        window.resolution.height().max(1.0),
    );
    let screen = Vec2::new(
        window.resolution.physical_width().max(1) as f32,
        window.resolution.physical_height().max(1) as f32,
    );
    (screen, logical)
}

fn new_target_image(images: &mut Assets<Image>, physical: Vec2, divisor: f32) -> Handle<Image> {
    let (width, height) = target_dimensions(physical, divisor);
    images.add(Image::new_target_texture(
        width,
        height,
        TextureFormat::Bgra8UnormSrgb,
        None,
    ))
}

/// 在 PreStartup 中创建离屏纹理目标与三台相机。
///
/// - 主相机：`order = 0`，渲染到窗口，同时是默认 UI 相机。
/// - 离屏 light 相机：`order = -2`，1/5 分辨率。
/// - 离屏 heavy 相机：`order = -1`，1/10 分辨率。
pub fn setup_backdrop(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    window: Query<&Window, With<PrimaryWindow>>,
) {
    let (screen, logical) = window
        .single()
        .map(window_sizes)
        .unwrap_or((DEFAULT_LOGICAL, DEFAULT_LOGICAL));

    let light = new_target_image(&mut images, screen, LIGHT_DIVISOR);
    let heavy = new_target_image(&mut images, screen, HEAVY_DIVISOR);

    commands.insert_resource(BackdropTargets {
        light: light.clone(),
        heavy: heavy.clone(),
        screen,
        logical,
    });

    // 离屏：light 模糊层
    commands.spawn((
        Camera2d,
        Camera {
            order: -2,
            clear_color: ClearColorConfig::Custom(CLEAR_COLOR),
            ..default()
        },
        RenderTarget::Image(light.clone().into()),
        fixed_projection(logical),
        BlurCamera { heavy: false },
    ));

    // 离屏：heavy 模糊层
    commands.spawn((
        Camera2d,
        Camera {
            order: -1,
            clear_color: ClearColorConfig::Custom(CLEAR_COLOR),
            ..default()
        },
        RenderTarget::Image(heavy.clone().into()),
        fixed_projection(logical),
        BlurCamera { heavy: true },
    ));

    // 主舞台相机 + 默认 UI 相机
    commands.spawn((
        Camera2d,
        Camera {
            order: 0,
            clear_color: ClearColorConfig::Custom(CLEAR_COLOR),
            ..default()
        },
        fixed_projection(logical),
        IsDefaultUiCamera,
        StageCamera,
    ));
}

/// 窗口尺寸变化时重建离屏纹理、更新相机投影与全部玻璃材质。
pub fn sync_backdrop(
    window: Query<&Window, With<PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut targets: ResMut<BackdropTargets>,
    glass_library: Res<GlassLibrary>,
    mut glass_materials: ResMut<Assets<GlassMaterial>>,
    mut cameras: Query<(&mut RenderTarget, &mut Projection, Option<&BlurCamera>)>,
) {
    let Ok(window) = window.single() else {
        return;
    };
    let (screen, logical) = window_sizes(window);
    if screen.x < 8.0 || screen.y < 8.0 {
        return;
    }
    if (screen - targets.screen).abs().max_element() < 2.0
        && (logical - targets.logical).abs().max_element() < 0.5
    {
        return;
    }

    let light = new_target_image(&mut images, screen, LIGHT_DIVISOR);
    let heavy = new_target_image(&mut images, screen, HEAVY_DIVISOR);

    for (mut target, mut projection, blur) in &mut cameras {
        *projection = fixed_projection(logical);
        if let Some(blur) = blur {
            let image = if blur.heavy {
                heavy.clone()
            } else {
                light.clone()
            };
            *target = RenderTarget::Image(image.into());
        }
    }

    for handle in &glass_library.handles {
        if let Some(mut material) = glass_materials.get_mut(handle) {
            material.light = light.clone();
            material.heavy = heavy.clone();
            material.params.viewport.x = screen.x;
            material.params.viewport.y = screen.y;
        }
    }

    targets.light = light;
    targets.heavy = heavy;
    targets.screen = screen;
    targets.logical = logical;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_dimensions_are_clamped_and_proportional() {
        assert_eq!(target_dimensions(Vec2::new(1440.0, 900.0), 5.0), (288, 180));
        assert_eq!(target_dimensions(Vec2::new(1440.0, 900.0), 10.0), (144, 90));
        assert_eq!(target_dimensions(Vec2::new(2.0, 2.0), 10.0), (8, 8));
    }

    #[test]
    fn fixed_projection_keeps_logical_size() {
        let projection = fixed_projection(Vec2::new(1440.0, 900.0));
        let Projection::Orthographic(ortho) = projection else {
            panic!("expected orthographic projection");
        };
        match ortho.scaling_mode {
            ScalingMode::Fixed { width, height } => {
                assert_eq!(width, 1440.0);
                assert_eq!(height, 900.0);
            }
            other => panic!("unexpected scaling mode: {other:?}"),
        }
    }

    #[test]
    fn fixed_projection_never_uses_zero_size() {
        let projection = fixed_projection(Vec2::new(0.0, -5.0));
        let Projection::Orthographic(ortho) = projection else {
            panic!("expected orthographic projection");
        };
        match ortho.scaling_mode {
            ScalingMode::Fixed { width, height } => {
                assert_eq!(width, 1.0);
                assert_eq!(height, 1.0);
            }
            other => panic!("unexpected scaling mode: {other:?}"),
        }
    }
}
