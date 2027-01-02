//! 命令行参数解析。
//!
//! 支持：
//! - `--screenshot <path>`：等待暖机帧后由 Bevy 内置截图导出 PNG 并退出
//! - `--warmup-frames <n>`：截图前等待的帧数（默认 45）
//! - `--exit-after <seconds>`：运行指定秒数后退出（用于冒烟测试）
//! - `--screenshot-after <seconds>`：等待指定秒数后再截图（与 `--warmup-frames` 同时满足）
//! - `--search <keyword>`：启动后立即搜索该关键词
//! - `--play-first`：搜索结果 / 发现页数据就绪后自动播放第一首
//! - `--play-ids <id,id,...>`：拉取指定歌曲并按顺序播放（用于自动化验证）
//! - `--playlist <id>`：启动后直接打开指定歌单
//! - `--after-play <scene>`：播放成功后切换到指定场景
//!   （`queue` / `nowplaying` / `library-liked` / `library-recent` /
//!   `search-playlists` / `vinyl` / `aurora`）
//! - `--open-login`：启动后打开扫码登录弹窗
//! - `--import-cookie <cookie>`：启动后直接校验并导入 Cookie（扫码受限时的兜底）
//! - `--window-size <WxH>`：指定初始窗口逻辑尺寸（默认 1440x900，例如 1920x1200）

use std::path::PathBuf;

use bevy::prelude::Resource;

pub const DEFAULT_WARMUP_FRAMES: u32 = 45;

#[derive(Resource, Debug, Clone, PartialEq, Default)]
pub struct AppOptions {
    pub screenshot: Option<PathBuf>,
    pub warmup_frames: u32,
    pub screenshot_after: Option<f32>,
    pub exit_after: Option<f32>,
    pub search: Option<String>,
    pub play_first: bool,
    pub play_ids: Option<Vec<u64>>,
    pub playlist: Option<u64>,
    pub after_play: Option<String>,
    pub open_login: bool,
    pub import_cookie: Option<String>,
    pub window_size: Option<(u32, u32)>,
}

impl AppOptions {
    /// 解析命令行参数（不含 argv[0]）。
    ///
    /// 未知参数会被忽略，方便 `cargo run -- ...` 附带其他调试开关。
    pub fn parse<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut options = Self {
            warmup_frames: DEFAULT_WARMUP_FRAMES,
            ..Self::default()
        };
        let mut iter = args.into_iter();
        while let Some(arg) = iter.next() {
            match arg.as_ref() {
                "--screenshot" => {
                    if let Some(path) = iter.next() {
                        options.screenshot = Some(PathBuf::from(path.as_ref()));
                    }
                }
                "--warmup-frames" => {
                    if let Some(value) = iter.next()
                        && let Ok(frames) = value.as_ref().parse::<u32>()
                    {
                        options.warmup_frames = frames.max(1);
                    }
                }
                "--screenshot-after" => {
                    if let Some(value) = iter.next()
                        && let Ok(seconds) = value.as_ref().parse::<f32>()
                        && seconds.is_finite()
                        && seconds >= 0.0
                    {
                        options.screenshot_after = Some(seconds);
                    }
                }
                "--exit-after" => {
                    if let Some(value) = iter.next()
                        && let Ok(seconds) = value.as_ref().parse::<f32>()
                        && seconds.is_finite()
                        && seconds > 0.0
                    {
                        options.exit_after = Some(seconds);
                    }
                }
                "--search" => {
                    if let Some(keyword) = iter.next() {
                        let keyword = keyword.as_ref().trim();
                        if !keyword.is_empty() {
                            options.search = Some(keyword.to_string());
                        }
                    }
                }
                "--play-first" => {
                    options.play_first = true;
                }
                "--play-ids" => {
                    if let Some(value) = iter.next() {
                        let ids: Vec<u64> = value
                            .as_ref()
                            .split(',')
                            .filter_map(|part| part.trim().parse::<u64>().ok())
                            .collect();
                        if !ids.is_empty() {
                            options.play_ids = Some(ids);
                        }
                    }
                }
                "--playlist" => {
                    if let Some(value) = iter.next()
                        && let Ok(id) = value.as_ref().parse::<u64>()
                        && id > 0
                    {
                        options.playlist = Some(id);
                    }
                }
                "--after-play" => {
                    if let Some(value) = iter.next() {
                        let value = value.as_ref().trim();
                        if !value.is_empty() {
                            options.after_play = Some(value.to_string());
                        }
                    }
                }
                "--open-login" => {
                    options.open_login = true;
                }
                "--import-cookie" => {
                    if let Some(cookie) = iter.next() {
                        let cookie = cookie.as_ref().trim();
                        if !cookie.is_empty() {
                            options.import_cookie = Some(cookie.to_string());
                        }
                    }
                }
                "--window-size" => {
                    if let Some(value) = iter.next()
                        && let Some((w, h)) = parse_window_size(value.as_ref())
                    {
                        options.window_size = Some((w, h));
                    }
                }
                _ => {}
            }
        }
        options
    }
}

/// 解析 `1920x1200` 形式的窗口尺寸，宽高限制在 1120..=7680 / 720..=4320。
fn parse_window_size(value: &str) -> Option<(u32, u32)> {
    let (width, height) = value.trim().split_once(['x', 'X'])?;
    let width: u32 = width.trim().parse().ok()?;
    let height: u32 = height.trim().parse().ok()?;
    if width < 1120 || height < 720 || width > 7680 || height > 4320 {
        return None;
    }
    Some((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let options = AppOptions::parse(Vec::<String>::new());
        assert_eq!(
            options,
            AppOptions {
                warmup_frames: DEFAULT_WARMUP_FRAMES,
                ..AppOptions::default()
            }
        );
        assert_eq!(options.warmup_frames, DEFAULT_WARMUP_FRAMES);
    }

    #[test]
    fn parses_all_options() {
        let options = AppOptions::parse([
            "--screenshot",
            "artifacts/screenshots/m0.png",
            "--warmup-frames",
            "90",
            "--exit-after",
            "5.5",
            "--screenshot-after",
            "3.5",
            "--search",
            "起风了",
            "--play-first",
            "--play-ids",
            "28815250,1330348068",
            "--playlist",
            "3778678",
            "--after-play",
            "queue",
            "--open-login",
            "--import-cookie",
            "MUSIC_U=abc; __csrf=def",
            "--window-size",
            "1920x1200",
            "--unknown",
            "x",
        ]);
        assert_eq!(
            options.screenshot,
            Some(PathBuf::from("artifacts/screenshots/m0.png"))
        );
        assert_eq!(options.warmup_frames, 90);
        assert_eq!(options.screenshot_after, Some(3.5));
        assert_eq!(options.exit_after, Some(5.5));
        assert_eq!(options.search.as_deref(), Some("起风了"));
        assert!(options.play_first);
        assert_eq!(options.play_ids, Some(vec![28815250, 1330348068]));
        assert_eq!(options.playlist, Some(3778678));
        assert_eq!(options.after_play.as_deref(), Some("queue"));
        assert!(options.open_login);
        assert_eq!(
            options.import_cookie.as_deref(),
            Some("MUSIC_U=abc; __csrf=def")
        );
        assert_eq!(options.window_size, Some((1920, 1200)));
    }

    #[test]
    fn window_size_validation() {
        assert_eq!(parse_window_size("1440x900"), Some((1440, 900)));
        assert_eq!(parse_window_size("1920X1200"), Some((1920, 1200)));
        assert_eq!(parse_window_size("1000x700"), None);
        assert_eq!(parse_window_size("9000x9000"), None);
        assert_eq!(parse_window_size("abc"), None);
        let options = AppOptions::parse(["--window-size", "800x600"]);
        assert_eq!(options.window_size, None);
    }

    #[test]
    fn invalid_numbers_keep_defaults() {
        let options = AppOptions::parse(["--warmup-frames", "abc", "--exit-after", "-2"]);
        assert_eq!(options.warmup_frames, DEFAULT_WARMUP_FRAMES);
        assert_eq!(options.exit_after, None);
    }

    #[test]
    fn warmup_frames_minimum_is_one() {
        let options = AppOptions::parse(["--warmup-frames", "0"]);
        assert_eq!(options.warmup_frames, 1);
    }

    #[test]
    fn missing_value_is_ignored() {
        let options = AppOptions::parse(["--screenshot"]);
        assert_eq!(options.screenshot, None);
    }

    #[test]
    fn empty_search_and_bad_ids_are_ignored() {
        let options = AppOptions::parse(["--search", "   ", "--play-ids", "abc,"]);
        assert_eq!(options.search, None);
        assert_eq!(options.play_ids, None);
    }
}
