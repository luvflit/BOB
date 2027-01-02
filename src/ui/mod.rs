//! BOB 的 Bevy UI：静态外壳（`shell`）、动态内容（`dynamic`）与每帧同步（`sync`）。
//!
//! 布局以 1440×900 逻辑像素为基准：
//! - 主舞台世界坐标：屏幕 (720, 360) = 世界 (0, 90)
//! - 侧边栏 x 28..260，内容面板 x 288..1040，正在播放面板 x 1072..1412
//! - 推荐卡片 / 列表行 y 636..760，播放坞 y 778..872

pub mod dynamic;
pub mod icons;
pub mod shell;
pub mod sync;
pub mod theme;

pub use dynamic::Panels;

use bevy::{
    input_focus::InputFocus,
    prelude::*,
    text::{FontSize, TextLayout},
};

use crate::sets::BobSet;
use crate::state::StageMode;

/// 记录通过自定义标题栏触发的最大化状态（用于切换最大化 / 还原）。
#[derive(Resource, Debug, Default)]
pub struct MaximizedState(pub bool);

pub struct BobUiPlugin;

impl Plugin for BobUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MaximizedState>()
            .add_systems(PreStartup, setup_fonts)
            .add_systems(Startup, shell::setup_ui)
            .add_observer(clear_input_focus_on_click)
            .add_systems(
                Update,
                (
                    sync::startup_automation,
                    sync::handle_search_input,
                    sync::handle_cookie_input,
                    sync::capture_cookie_input,
                    sync::global_shortcuts,
                    sync::poll_login_qr,
                )
                    .chain()
                    .in_set(BobSet::Input),
            )
            .add_systems(
                Update,
                sync::handle_source_events.in_set(BobSet::SourceEvents),
            )
            .add_systems(
                Update,
                (sync::handle_audio_events, sync::tick_playback)
                    .chain()
                    .in_set(BobSet::AudioEvents),
            )
            .add_systems(
                Update,
                (
                    sync::sync_layout,
                    dynamic::sync_visibility,
                    dynamic::sync_content,
                    sync::sync_dock,
                    sync::sync_now_playing,
                    sync::sync_full_lyrics,
                    sync::sync_mode_buttons,
                    sync::sync_search_placeholder,
                    sync::sync_nav,
                    sync::sync_toast,
                )
                    .in_set(BobSet::UiSync),
            );
    }
}

/// 随包字体句柄（Regular / Medium / Bold 三个字重）。
#[derive(Resource, Clone, Debug)]
pub struct UiFonts {
    pub regular: Handle<Font>,
    pub medium: Handle<Font>,
    pub bold: Handle<Font>,
}

fn setup_fonts(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(UiFonts {
        regular: assets.load("fonts/NotoSansCJKsc-Regular.otf"),
        medium: assets.load("fonts/NotoSansCJKsc-Medium.otf"),
        bold: assets.load("fonts/NotoSansCJKsc-Bold.otf"),
    });
    commands.insert_resource(icons::IconLibrary::load(&assets));
}

type InputTargets = Or<(With<SearchInput>, With<CookieInput>)>;

/// 点击非输入框区域时清除输入焦点，避免空格等快捷键被输入框吞掉。
fn clear_input_focus_on_click(
    click: On<PointerClick>,
    mut focus: ResMut<InputFocus>,
    inputs: Query<(), InputTargets>,
) {
    if !inputs.contains(click.entity) {
        focus.clear();
    }
}

// ---------------------------------------------------------------------------
// 组件标记
// ---------------------------------------------------------------------------

#[derive(Component)]
pub struct SearchInput;

/// 登录弹窗中用于手动导入 Cookie 的文本输入框。
#[derive(Component)]
pub struct CookieInput;

#[derive(Component)]
pub struct SearchPlaceholder;

/// 搜索 / 歌单内容浮层（玻璃面板）。
#[derive(Component)]
pub struct ContentPanel;

/// 发现页底部三张推荐卡片的容器。
#[derive(Component)]
pub struct DiscoverCardsRoot;

#[derive(Component)]
pub struct ToastRoot;

#[derive(Component)]
pub struct ToastText;

#[derive(Component)]
pub struct ProgressTrack;

#[derive(Component)]
pub struct VolumeTrack;

/// 需要按播放进度 / 音量更新尺寸的进度条元素。
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum BarTarget {
    /// 播放进度填充条：更新 width
    ProgressFill,
    /// 播放进度滑块：更新 left
    ProgressThumb,
    /// 音量填充条：更新 width
    VolumeFill,
}

#[derive(Component)]
pub struct LyricBar(pub usize);

#[derive(Component)]
pub struct LyricText(pub usize);

/// 全屏「正在播放」页里的 7 行歌词槽位。
#[derive(Component)]
pub struct FullLyricBar(pub usize);

#[derive(Component)]
pub struct FullLyricText(pub usize);

/// 右侧「正在播放」面板（队列抽屉打开时隐藏）。
#[derive(Component)]
pub struct NowPlayingPanel;

/// 右侧播放队列抽屉（覆盖在正在播放面板之上）。
#[derive(Component)]
pub struct QueuePanel;

/// 舞台模式切换按钮（右侧面板中的固定按钮）。
#[derive(Component)]
pub struct ModeButton(pub StageMode);

/// 舞台模式切换按钮的文字。
#[derive(Component)]
pub struct ModeButtonLabel(pub StageMode);

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum NavTarget {
    Discover,
    Search,
    NowPlaying,
    Library,
}

#[derive(Component)]
pub struct NavRow(pub NavTarget);

#[derive(Component)]
pub struct NavChip(pub NavTarget);

#[derive(Component)]
pub struct NavLabel(pub NavTarget);

/// 需要每帧根据状态更新的文字标签。
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum DynamicLabel {
    DockTitle,
    DockArtist,
    CurrentTime,
    TotalTime,
    Repeat,
    Status,
    LikedCount,
    NowTitle,
    NowArtist,
    NowMeta,
    NowQuality,
    FullTitle,
    FullArtist,
    FullMeta,
    FullQuality,
    AccountName,
    AccountSub,
    MotionLabel,
}

/// 登录弹窗的根节点（全屏遮罩，子节点按状态重建）。
#[derive(Component)]
pub struct LoginModalRoot;

/// 需要随播放状态动态更新的图标。
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum DynamicIcon {
    /// 红心（空心 / 实心 + 颜色）
    Heart,
    /// 播放键（▶ / Ⅱ / 加载中）
    PlayGlyph,
    /// 循环模式（列表循环 / 单曲循环 / 顺序播放）
    Repeat,
}

/// 需要随窗口尺寸自适应布局的顶层面板。
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayoutSlot {
    Sidebar,
    SearchBar,
    StatusPill,
    NowPlaying,
    Queue,
    Content,
    DiscoverCards,
    PlayerDock,
    ToastRow,
}

// ---------------------------------------------------------------------------
// 通用 UI 小工具
// ---------------------------------------------------------------------------

pub(crate) fn spawn_text(
    parent: &mut ChildSpawnerCommands,
    font: &Handle<Font>,
    content: &str,
    size: f32,
    color: Color,
) -> Entity {
    parent
        .spawn((
            Text::new(content),
            TextFont {
                font: font.clone().into(),
                font_size: FontSize::Px(size),
                ..default()
            },
            TextColor(color),
            TextLayout::no_wrap(),
            Pickable::IGNORE,
        ))
        .id()
}

pub(crate) fn spacer(parent: &mut ChildSpawnerCommands, height: f32) {
    parent.spawn((
        Node {
            height: px(height),
            flex_shrink: 0.0,
            ..default()
        },
        Pickable::IGNORE,
    ));
}

/// 为可点击控件添加统一的 hover 背景反馈。
pub trait HoverFeedbackExt {
    fn hover_background(&mut self, idle: Color, hover: Color) -> &mut Self;
}

impl HoverFeedbackExt for EntityCommands<'_> {
    fn hover_background(&mut self, idle: Color, hover: Color) -> &mut Self {
        self.observe(
            move |_over: On<PointerOver>, mut colors: Query<&mut BackgroundColor>| {
                if let Ok(mut color) = colors.get_mut(_over.entity) {
                    color.0 = hover;
                }
            },
        )
        .observe(
            move |_out: On<PointerOut>, mut colors: Query<&mut BackgroundColor>| {
                if let Ok(mut color) = colors.get_mut(_out.entity) {
                    color.0 = idle;
                }
            },
        )
    }
}
