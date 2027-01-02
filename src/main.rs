//! BOB · 声波星云 — 网易云音乐播放器（Rust + Bevy）。
//!
//! M3 登录与打磨：
//! - 原生 Wayland（Bevy winit 默认后端，不写死 X11）
//! - 直连网易云官方 REST 接口（纯 Rust reqwest），不依赖任何 Node.js 服务
//! - 真实音频播放（rodio）+ PCM 采样 + FFT 频谱（rustfft）驱动星环/极光/星球
//! - 发现、搜索（单曲/歌单）、歌单详情、正在播放、音乐库、播放队列、红心、最近播放
//! - 扫码登录、账号资料、网易云歌单、本地状态与会话持久化
//! - 采样真实舞台背景的玻璃 UI（1/5 与 1/10 两级离屏模糊）

mod audio;
mod cli;
mod format;
mod lyric;
mod persist;
mod qr;
mod screenshot;
mod sets;
mod source;
mod state;
mod ui;
mod visual;

use bevy::{
    input_focus::tab_navigation::TabNavigationPlugin,
    prelude::*,
    window::{PresentMode, WindowResolution},
};
use bevy_embedded_assets::{EmbeddedAssetPlugin, PluginMode};

use audio::AudioService;
use cli::AppOptions;
use persist::Persistence;
use sets::BobSet;
use source::SourceService;
use state::{AppState, Automation, StartupAuth};

fn main() {
    let options = AppOptions::parse(std::env::args().skip(1));
    let automation = Automation {
        search: options.search.clone(),
        play_first: options.play_first,
        play_ids: options.play_ids.clone(),
        playlist: options.playlist,
        after_play: options
            .after_play
            .as_deref()
            .and_then(state::AfterPlay::parse),
        open_login: options.open_login,
        import_cookie: options.import_cookie.clone(),
        ..Default::default()
    };

    // 恢复本地状态与登录会话。
    let persisted = persist::load_state().unwrap_or_default();
    let session = persist::load_session();
    let cookie = session
        .as_ref()
        .map(|session| session.cookie.clone())
        .unwrap_or_default();
    let startup_auth = StartupAuth {
        had_cookie: !cookie.trim().is_empty(),
    };

    let mut initial_state = AppState::default();
    persisted.apply_to(&mut initial_state);
    if let Some(session) = &session {
        initial_state.account = session.account.clone();
    }

    let audio = AudioService::start();
    let source = SourceService::start_with_cookie(SourceService::base_url_from_env(), cookie);
    let (window_width, window_height) = options.window_size.unwrap_or((1440, 900));

    App::new()
        // 把 assets/ 打包进二进制：release 可执行文件可以脱离源码目录直接运行。
        // 找不到嵌入资源时回退到磁盘 assets/，便于开发时热重载。
        .add_plugins(EmbeddedAssetPlugin {
            mode: PluginMode::ReplaceAndFallback {
                path: "assets".to_string(),
            },
        })
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "BOB · 网易云音乐".into(),
                resolution: WindowResolution::new(window_width, window_height),
                // 使用自绘的玻璃标题栏 + 窗口控制按钮，去掉桌面环境默认标题栏。
                decorations: false,
                present_mode: PresentMode::AutoVsync,
                ..default()
            }),
            ..default()
        }))
        .add_plugins(TabNavigationPlugin)
        .insert_resource(options)
        .insert_resource(initial_state)
        .insert_resource(automation)
        .insert_resource(startup_auth)
        .insert_resource(Persistence::new(persisted))
        .insert_resource(audio)
        .insert_resource(source)
        .configure_sets(
            Update,
            (
                BobSet::Input,
                BobSet::SourceEvents,
                BobSet::AudioEvents,
                BobSet::Cover,
                BobSet::UiSync,
                BobSet::Visual,
            )
                .chain(),
        )
        .add_plugins((
            visual::BobVisualPlugin,
            ui::BobUiPlugin,
            persist::BobPersistPlugin,
            screenshot::BobCapturePlugin,
        ))
        .run();
}
