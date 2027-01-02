//! 自动截图与冒烟退出。
//!
//! 使用 Bevy 内置 `Screenshot::primary_window()`，在 Wayland 下也能导出
//! 窗口内容，不依赖 X11 截图工具。
//!
//! 退出统一通过 `AppExit` 消息走 Bevy 的正常关闭流程，避免直接调用
//! `std::process::exit` 时与 Wayland / 渲染线程竞争导致异常退出码。

use bevy::{
    app::AppExit,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
};

use crate::audio::AudioService;
use crate::cli::AppOptions;
use crate::state::AppState;

pub struct BobCapturePlugin;

impl Plugin for BobCapturePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (capture_when_ready, exit_after_delay));
    }
}

/// 单行状态摘要，供自动化验收（截图 / 冒烟测试）解析。
pub fn status_line(state: &AppState, audio: &AudioService) -> String {
    let snapshot = audio.snapshot();
    let spectrum = audio.spectrum();
    let song = state.current_song();
    format!(
        "BOB_STATUS view={:?} song_id={} song_name={:?} playback={:?} snapshot_status={:?} position_ms={} duration_ms={} bitrate={} trial={} queue_len={} liked={} spectrum_energy={:.4} spectrum_bass={:.4} spectrum_beat={:.4} bands={:?}",
        state.view,
        song.map(|s| s.id).unwrap_or(0),
        song.map(|s| s.name.as_str()).unwrap_or(""),
        state.status,
        snapshot.status,
        state.position_ms,
        state.duration_ms,
        state.bitrate,
        state.trial,
        state.queue.len(),
        state.liked.len(),
        spectrum.energy,
        spectrum.bass,
        spectrum.beat,
        spectrum.folded_16()
    )
}

fn capture_when_ready(
    mut commands: Commands,
    options: Res<AppOptions>,
    time: Res<Time<Real>>,
    mut frames: Local<u32>,
    mut requested: Local<bool>,
) {
    if *requested {
        return;
    }
    let Some(path) = options.screenshot.clone() else {
        return;
    };
    *frames += 1;
    let frame_ready = *frames >= options.warmup_frames;
    let time_ready = options
        .screenshot_after
        .is_none_or(|seconds| time.elapsed_secs() >= seconds);
    if !(frame_ready && time_ready) {
        return;
    }
    *requested = true;

    commands.spawn(Screenshot::primary_window()).observe(
        move |trigger: On<ScreenshotCaptured>,
              mut exit: MessageWriter<AppExit>,
              state: Res<AppState>,
              audio: Res<AudioService>,
              mut persistence: ResMut<crate::persist::Persistence>| {
            println!("{}", status_line(&state, &audio));
            let image = trigger.image.clone();
            match image.try_into_dynamic() {
                Ok(dynamic) => {
                    if let Some(parent) = path.parent()
                        && !parent.as_os_str().is_empty()
                    {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    match dynamic
                        .to_rgb8()
                        .save_with_format(&path, image::ImageFormat::Png)
                    {
                        Ok(()) => println!("BOB_SCREENSHOT_SAVED {}", path.display()),
                        Err(error) => eprintln!("BOB_SCREENSHOT_FAILED {error}"),
                    }
                }
                Err(error) => eprintln!("BOB_SCREENSHOT_FAILED {error}"),
            }
            // 截图触发的退出可能晚于 Last 调度，这里主动把状态落盘。
            persistence.flush(&state);
            exit.write(AppExit::Success);
        },
    );
}

fn exit_after_delay(
    options: Res<AppOptions>,
    time: Res<Time<Real>>,
    state: Res<AppState>,
    audio: Res<AudioService>,
    mut exit: MessageWriter<AppExit>,
) {
    if let Some(seconds) = options.exit_after
        && time.elapsed_secs() >= seconds
    {
        println!("{}", status_line(&state, &audio));
        println!("BOB_EXIT_AFTER {:.2}s", time.elapsed_secs());
        exit.write(AppExit::Success);
    }
}
