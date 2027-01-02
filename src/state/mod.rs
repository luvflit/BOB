//! 应用状态、播放队列逻辑与动作函数。
//!
//! 所有“用户意图”都走这里的函数（由 UI 点击、键盘快捷键或自动化参数触发），
//! 这样 UI、键鼠和测试共享同一套行为。

use bevy::prelude::{Handle, Image, Resource};
use serde::{Deserialize, Serialize};

use crate::audio::{AudioCommand, AudioService, PlaybackStatus};
use crate::lyric::LyricLine;
use crate::source::{
    SourceCommand, SourceService,
    error::{SourceError, SourceErrorKind},
    models::{Account, HomeData, Lyric, Playlist, SearchResult, Song},
};

pub const RECENT_LIMIT: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Discover,
    Search,
    Playlist,
    NowPlaying,
    Library,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchTab {
    Songs,
    Playlists,
}

impl SearchTab {
    pub fn label(self) -> &'static str {
        match self {
            SearchTab::Songs => "单曲",
            SearchTab::Playlists => "歌单",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryTab {
    Liked,
    Recent,
    Cloud,
}

impl LibraryTab {
    pub fn label(self) -> &'static str {
        match self {
            LibraryTab::Liked => "我喜欢的音乐",
            LibraryTab::Recent => "最近播放",
            LibraryTab::Cloud => "网易云歌单",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageMode {
    Nebula,
    Vinyl,
    Aurora,
}

impl StageMode {
    pub const ALL: [StageMode; 3] = [StageMode::Nebula, StageMode::Vinyl, StageMode::Aurora];

    pub fn label(self) -> &'static str {
        match self {
            StageMode::Nebula => "星云",
            StageMode::Vinyl => "黑胶",
            StageMode::Aurora => "极光",
        }
    }

    /// 传给 `orb.wesl` 的模式值：0 = 星云，1 = 黑胶，2 = 极光。
    pub fn shader_mode(self) -> f32 {
        match self {
            StageMode::Nebula => 0.0,
            StageMode::Vinyl => 1.0,
            StageMode::Aurora => 2.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RepeatMode::Off => "顺序播放",
            RepeatMode::All => "列表循环",
            RepeatMode::One => "单曲循环",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum LoadState<T> {
    Idle,
    Loading,
    Loaded(T),
    Failed(String),
}

impl<T> LoadState<T> {
    pub fn loaded(&self) -> Option<&T> {
        match self {
            LoadState::Loaded(value) => Some(value),
            _ => None,
        }
    }

    pub fn failed(&self) -> Option<&str> {
        match self {
            LoadState::Failed(message) => Some(message.as_str()),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastTone {
    Info,
    Success,
    Warning,
    Error,
}

/// 扫码登录弹窗的界面状态。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginQrState {
    Idle,
    Loading,
    Waiting,
    Scanned,
    Expired,
    Confirmed,
    Failed(String),
}

impl LoginQrState {
    pub fn message(&self) -> String {
        match self {
            LoginQrState::Idle => "点击「扫码登录」获取二维码".to_string(),
            LoginQrState::Loading => "正在获取二维码…".to_string(),
            LoginQrState::Waiting => "请使用网易云音乐 App 扫码登录".to_string(),
            LoginQrState::Scanned => "已扫码，请在手机上确认登录".to_string(),
            LoginQrState::Expired => "二维码已过期，请点击刷新".to_string(),
            LoginQrState::Confirmed => "登录成功".to_string(),
            LoginQrState::Failed(message) => message.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub message: String,
    pub tone: ToastTone,
    /// 剩余秒数，由 `tick_playback` 递减
    pub ttl: f32,
}

#[derive(Resource, Debug)]
pub struct AppState {
    pub view: View,
    pub previous_view: View,

    pub home: LoadState<HomeData>,
    pub search: LoadState<SearchResult<Song>>,
    pub search_playlists: LoadState<SearchResult<Playlist>>,
    pub search_tab: SearchTab,
    pub search_keyword: String,
    pub search_request_id: u64,
    pub playlist: LoadState<Playlist>,
    pub playlist_id: Option<u64>,

    pub queue: Vec<Song>,
    pub current_index: Option<usize>,
    pub play_request_id: u64,
    pub loading_audio: bool,
    pub status: PlaybackStatus,
    pub position_ms: u64,
    pub duration_ms: u64,
    /// 当前歌曲实际解析到的码率（bps），0 表示尚未解析
    pub bitrate: u32,
    /// 是否为试听片段
    pub trial: bool,
    pub volume: f32,
    pub muted: bool,
    pub repeat: RepeatMode,

    /// 我喜欢的音乐（本地收藏，保存完整歌曲信息）
    pub liked: Vec<Song>,
    /// 最近播放（最新的在前，最多 50 首）
    pub recent: Vec<Song>,
    pub library_tab: LibraryTab,

    /// 右侧队列抽屉是否展开
    pub queue_drawer_open: bool,
    /// 舞台模式：星云 / 黑胶 / 极光
    pub stage_mode: StageMode,
    /// 是否降低动态效果（无障碍开关）
    pub reduced_motion: bool,

    /// 网易云账号（未登录为 None）
    pub account: Option<Account>,
    /// 账号的网易云歌单
    pub user_playlists: LoadState<Vec<Playlist>>,
    /// 扫码登录 / 账号弹窗是否打开
    pub login_modal_open: bool,
    /// 当前二维码 unikey
    pub qr_key: Option<String>,
    /// 二维码登录状态
    pub qr_state: LoginQrState,
    /// 二维码纹理（由 unikey 生成）
    pub qr_image: Option<Handle<Image>>,
    /// 是否已发出 QrCheck 命令、等待响应（避免重复轮询）
    pub qr_check_in_flight: bool,
    /// 是否正在校验手动导入的 Cookie
    pub cookie_import_pending: bool,
    /// 手动 Cookie 输入框的当前内容（重建弹窗时保留用户输入）
    pub cookie_input_text: String,

    pub lyric: LoadState<Lyric>,
    pub lyric_lines: Vec<LyricLine>,
    pub active_lyric: Option<usize>,

    pub toast: Option<Toast>,

    /// 结构性变化时递增，UI 据此决定是否重建动态内容
    pub revision: u64,
    /// 连续播放失败次数（用于自动跳过时防止无限循环）
    pub failures_in_a_row: usize,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            view: View::Discover,
            previous_view: View::Discover,
            home: LoadState::Idle,
            search: LoadState::Idle,
            search_playlists: LoadState::Idle,
            search_tab: SearchTab::Songs,
            search_keyword: String::new(),
            search_request_id: 0,
            playlist: LoadState::Idle,
            playlist_id: None,
            queue: Vec::new(),
            current_index: None,
            play_request_id: 0,
            loading_audio: false,
            status: PlaybackStatus::Idle,
            position_ms: 0,
            duration_ms: 0,
            bitrate: 0,
            trial: false,
            volume: 0.85,
            muted: false,
            repeat: RepeatMode::All,
            liked: Vec::new(),
            recent: Vec::new(),
            library_tab: LibraryTab::Liked,
            queue_drawer_open: false,
            stage_mode: StageMode::Nebula,
            reduced_motion: false,
            account: None,
            user_playlists: LoadState::Idle,
            login_modal_open: false,
            qr_key: None,
            qr_state: LoginQrState::Idle,
            qr_image: None,
            qr_check_in_flight: false,
            cookie_import_pending: false,
            cookie_input_text: String::new(),
            lyric: LoadState::Idle,
            lyric_lines: Vec::new(),
            active_lyric: None,
            toast: None,
            revision: 1,
            failures_in_a_row: 0,
        }
    }
}

impl AppState {
    pub fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn current_song(&self) -> Option<&Song> {
        self.current_index.and_then(|index| self.queue.get(index))
    }

    pub fn is_liked(&self, song_id: u64) -> bool {
        self.liked.iter().any(|song| song.id == song_id)
    }

    pub fn show_toast(&mut self, message: impl Into<String>, tone: ToastTone, ttl: f32) {
        self.toast = Some(Toast {
            message: message.into(),
            tone,
            ttl,
        });
    }

    /// 把一首歌放到最近播放最前面（去重、截断到 50 首）。
    pub fn record_recent(&mut self, song: &Song) {
        record_recent_entry(&mut self.recent, song, RECENT_LIMIT);
    }
}

/// 纯函数版本，便于单测。
pub fn record_recent_entry(recent: &mut Vec<Song>, song: &Song, limit: usize) {
    recent.retain(|item| item.id != song.id);
    recent.insert(0, song.clone());
    recent.truncate(limit);
}

// ---------------------------------------------------------------------------
// 纯队列逻辑（有单测）
// ---------------------------------------------------------------------------

/// 在长度为 `len` 的队列中向前/向后移动一步；到头时根据 `wrap` 决定回绕还是停止。
pub fn step_index(len: usize, current: usize, forward: bool, wrap: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    if forward {
        if current + 1 < len {
            Some(current + 1)
        } else if wrap {
            Some(0)
        } else {
            None
        }
    } else if current > 0 {
        Some(current - 1)
    } else if wrap {
        Some(len - 1)
    } else {
        None
    }
}

/// 自然播放结束时下一首的索引。
pub fn next_on_finish(len: usize, current: usize, repeat: RepeatMode) -> Option<usize> {
    match repeat {
        RepeatMode::One => Some(current),
        RepeatMode::All => step_index(len, current, true, true),
        RepeatMode::Off => step_index(len, current, true, false),
    }
}

/// 当前歌曲失败后，是否还能自动跳到下一首以及跳到哪一首。
///
/// `failures_so_far` 是本次连续失败链中已经失败的歌曲数（不含当前这首）。
/// 当已经尝试完整个队列时返回 `None`，避免无限循环。
pub fn next_on_failure(len: usize, current: usize, failures_so_far: usize) -> Option<usize> {
    if len <= 1 || failures_so_far + 1 >= len {
        None
    } else {
        step_index(len, current, true, true)
    }
}

// ---------------------------------------------------------------------------
// 动作函数（UI / 自动化共用）
// ---------------------------------------------------------------------------

pub fn trigger_search(state: &mut AppState, source: &SourceService, keyword: &str) {
    let keyword = keyword.trim();
    if keyword.is_empty() {
        return;
    }
    state.search_keyword = keyword.to_string();
    state.search_request_id = state.search_request_id.wrapping_add(1);
    state.search = LoadState::Loading;
    state.search_playlists = LoadState::Loading;
    if state.view != View::Search {
        state.previous_view = state.view;
        state.view = View::Search;
    }
    let request_id = state.search_request_id;
    source.send(SourceCommand::SearchSongs {
        request_id,
        keyword: state.search_keyword.clone(),
        limit: 30,
        offset: 0,
    });
    source.send(SourceCommand::SearchPlaylists {
        request_id,
        keyword: state.search_keyword.clone(),
        limit: 24,
        offset: 0,
    });
    state.bump();
}

pub fn set_search_tab(state: &mut AppState, tab: SearchTab) {
    if state.search_tab != tab {
        state.search_tab = tab;
        state.bump();
    }
}

pub fn open_playlist(state: &mut AppState, source: &SourceService, playlist_id: u64) {
    state.previous_view = state.view;
    state.view = View::Playlist;
    state.playlist_id = Some(playlist_id);
    state.playlist = LoadState::Loading;
    source.send(SourceCommand::LoadPlaylist { playlist_id });
    state.bump();
}

pub fn open_virtual_playlist(state: &mut AppState, playlist: Playlist) {
    state.previous_view = state.view;
    state.view = View::Playlist;
    state.playlist_id = None;
    state.playlist = LoadState::Loaded(playlist);
    state.bump();
}

pub fn go_to_discover(state: &mut AppState) {
    state.previous_view = View::Discover;
    state.view = View::Discover;
    state.bump();
}

pub fn go_to_search(state: &mut AppState) {
    state.previous_view = state.view;
    state.view = View::Search;
    state.bump();
}

pub fn go_to_now_playing(state: &mut AppState) {
    state.previous_view = state.view;
    state.view = View::NowPlaying;
    state.bump();
}

pub fn go_to_library(state: &mut AppState) {
    state.previous_view = state.view;
    state.view = View::Library;
    state.bump();
}

pub fn open_library_tab(state: &mut AppState, tab: LibraryTab) {
    state.library_tab = tab;
    state.previous_view = state.view;
    state.view = View::Library;
    state.bump();
}

pub fn set_library_tab(state: &mut AppState, tab: LibraryTab) {
    if state.library_tab != tab {
        state.library_tab = tab;
        state.bump();
    }
}

pub fn leave_playlist(state: &mut AppState) {
    if state.view == View::Playlist {
        state.view = match state.previous_view {
            View::Playlist => View::Discover,
            other => other,
        };
        state.bump();
    }
}

pub fn toggle_queue_drawer(state: &mut AppState) {
    state.queue_drawer_open = !state.queue_drawer_open;
    state.bump();
}

pub fn close_queue_drawer(state: &mut AppState) {
    if state.queue_drawer_open {
        state.queue_drawer_open = false;
        state.bump();
    }
}

pub fn set_stage_mode(state: &mut AppState, mode: StageMode) {
    if state.stage_mode != mode {
        state.stage_mode = mode;
        state.bump();
    }
}

// ---------------------------------------------------------------------------
// 登录 / 账号 / 可访问性
// ---------------------------------------------------------------------------

/// 打开登录弹窗：已登录时显示账号页，否则显示二维码。
pub fn open_login_modal(state: &mut AppState, source: &SourceService) {
    state.login_modal_open = true;
    // 首次打开 / 上次已过期 / 已确认时自动获取新二维码；
    // 若上一次是失败（例如风控），保留错误提示与手动导入入口，由用户决定重试或改用 Cookie。
    if state.account.is_none()
        && matches!(
            state.qr_state,
            LoginQrState::Idle | LoginQrState::Expired | LoginQrState::Confirmed
        )
    {
        request_new_qr(state, source);
    }
    state.bump();
}

/// 规范化手动粘贴的 Cookie：
/// - 去掉 `Cookie:` 前缀与换行
/// - 只保留 `name=value` 对，丢弃 `Path` / `Max-Age` 等属性
/// - 如果只粘贴了一个裸 `MUSIC_U` 值（不含 `=`），自动补上 `MUSIC_U=`
pub fn normalize_cookie_input(raw: &str) -> String {
    const ATTRIBUTES: [&str; 9] = [
        "path",
        "domain",
        "expires",
        "max-age",
        "secure",
        "httponly",
        "samesite",
        "priority",
        "partitioned",
    ];

    let cleaned: String = raw
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ';' } else { c })
        .collect();
    let mut trimmed = cleaned.trim();
    if let Some(rest) = trimmed.strip_prefix("Cookie:") {
        trimmed = rest.trim();
    }
    if trimmed.is_empty() {
        return String::new();
    }
    if !trimmed.contains('=') {
        return format!("MUSIC_U={}", trimmed);
    }

    let mut pairs: Vec<String> = Vec::new();
    for part in trimmed.split(';') {
        let part = part.trim();
        let Some((name, value)) = part.split_once('=') else {
            continue;
        };
        let name = name.trim();
        let value = value.trim();
        if name.is_empty() || value.is_empty() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if ATTRIBUTES.contains(&lower.as_str()) {
            continue;
        }
        if let Some(existing) = pairs.iter_mut().find(|pair| {
            pair.split_once('=')
                .map(|(key, _)| key == name)
                .unwrap_or(false)
        }) {
            *existing = format!("{name}={value}");
        } else {
            pairs.push(format!("{name}={value}"));
        }
    }
    pairs.join("; ")
}

/// 发送手动导入的 Cookie 进行校验。
pub fn submit_cookie_import(
    state: &mut AppState,
    source: &SourceService,
    raw_cookie: &str,
) -> bool {
    let cookie = normalize_cookie_input(raw_cookie);
    if cookie.is_empty() {
        state.show_toast("请先粘贴网易云 Cookie", ToastTone::Warning, 2.5);
        state.bump();
        return false;
    }
    state.cookie_import_pending = true;
    state.qr_check_in_flight = false;
    source.send(SourceCommand::ImportCookie { cookie });
    state.bump();
    true
}

/// 重新获取二维码（二维码过期 / 首次打开 / 重试）。
pub fn request_new_qr(state: &mut AppState, source: &SourceService) {
    state.qr_key = None;
    state.qr_image = None;
    state.qr_state = LoginQrState::Loading;
    state.qr_check_in_flight = false;
    source.send(SourceCommand::QrKey);
    state.bump();
}

pub fn close_login_modal(state: &mut AppState) {
    state.login_modal_open = false;
    state.cookie_import_pending = false;
    state.bump();
}

pub fn logout(state: &mut AppState, source: &SourceService) {
    state.account = None;
    state.user_playlists = LoadState::Idle;
    state.login_modal_open = false;
    state.qr_key = None;
    state.qr_image = None;
    state.qr_state = LoginQrState::Idle;
    state.qr_check_in_flight = false;
    if state.library_tab == LibraryTab::Cloud {
        state.library_tab = LibraryTab::Liked;
    }
    source.send(SourceCommand::Logout);
    state.show_toast("已退出登录", ToastTone::Info, 2.5);
    state.bump();
}

pub fn toggle_reduced_motion(state: &mut AppState) {
    state.reduced_motion = !state.reduced_motion;
    let message = if state.reduced_motion {
        "已开启降低动态效果：频谱与背景动画将减弱"
    } else {
        "已关闭降低动态效果"
    };
    state.show_toast(message, ToastTone::Info, 2.5);
    state.bump();
}

pub fn refresh_user_playlists(state: &mut AppState, source: &SourceService) {
    if let Some(account) = &state.account {
        state.user_playlists = LoadState::Loading;
        source.send(SourceCommand::LoadUserPlaylists {
            user_id: account.user_id,
        });
        state.bump();
    }
}

/// 用给定列表作为播放队列，并从 `index` 开始播放。
pub fn play_list(state: &mut AppState, source: &SourceService, songs: &[Song], index: usize) {
    if songs.is_empty() {
        return;
    }
    let index = index.min(songs.len() - 1);
    state.queue = songs.to_vec();
    state.failures_in_a_row = 0;
    start_queue_index(state, source, index);
}

pub fn start_queue_index(state: &mut AppState, source: &SourceService, index: usize) {
    if index >= state.queue.len() {
        return;
    }
    let song = state.queue[index].clone();
    state.current_index = Some(index);
    state.play_request_id = state.play_request_id.wrapping_add(1);
    let request_id = state.play_request_id;
    state.loading_audio = true;
    state.status = PlaybackStatus::Idle;
    state.position_ms = 0;
    state.duration_ms = song.duration_ms;
    state.bitrate = 0;
    state.trial = false;
    state.lyric = LoadState::Loading;
    state.lyric_lines.clear();
    state.active_lyric = None;

    source.send(SourceCommand::PrepareAudio {
        request_id,
        song_id: song.id,
    });
    if !song.cover_url.is_empty() {
        source.send(SourceCommand::FetchCover {
            url: song.cover_url.clone(),
        });
    }
    source.send(SourceCommand::LoadLyric { song_id: song.id });
    state.bump();
}

/// 播放 / 暂停按钮。
pub fn toggle_play(state: &mut AppState, source: &SourceService, audio: &AudioService) {
    if state.loading_audio {
        return;
    }
    let Some(index) = state.current_index else {
        if !state.queue.is_empty() {
            state.failures_in_a_row = 0;
            start_queue_index(state, source, 0);
        } else if let LoadState::Loaded(home) = &state.home {
            if !home.new_songs.is_empty() {
                let songs = home.new_songs.clone();
                play_list(state, source, &songs, 0);
            }
        } else {
            state.show_toast("先搜索一首歌，或从发现页开始播放", ToastTone::Info, 3.0);
        }
        return;
    };

    match state.status {
        PlaybackStatus::Playing => {
            audio.send(AudioCommand::Pause);
            state.status = PlaybackStatus::Paused;
            state.bump();
        }
        PlaybackStatus::Paused => {
            audio.send(AudioCommand::Resume);
            state.status = PlaybackStatus::Playing;
            state.bump();
        }
        PlaybackStatus::Finished | PlaybackStatus::Idle | PlaybackStatus::Error => {
            start_queue_index(state, source, index);
        }
    }
}

/// 手动下一首：总是回绕（列表末尾回到第一首）。
pub fn next_track(state: &mut AppState, source: &SourceService) {
    if state.queue.is_empty() {
        return;
    }
    let current = state.current_index.unwrap_or(0);
    if let Some(next) = step_index(state.queue.len(), current, true, true) {
        state.failures_in_a_row = 0;
        start_queue_index(state, source, next);
    }
}

/// 手动上一首：播放超过 3 秒时回到开头，否则切到上一首。
pub fn prev_track(state: &mut AppState, source: &SourceService, audio: &AudioService) {
    if state.current_index.is_none() {
        return;
    }
    if state.position_ms > 3_000 {
        seek_to(state, audio, 0);
        return;
    }
    let current = state.current_index.unwrap_or(0);
    if let Some(prev) = step_index(state.queue.len(), current, false, true) {
        state.failures_in_a_row = 0;
        start_queue_index(state, source, prev);
    }
}

pub fn seek_to(state: &mut AppState, audio: &AudioService, position_ms: u64) {
    if state.current_index.is_none() {
        return;
    }
    let target = if state.duration_ms > 0 {
        position_ms.min(state.duration_ms)
    } else {
        position_ms
    };
    audio.send(AudioCommand::Seek {
        position_ms: target,
    });
    state.position_ms = target;
}

pub fn seek_relative(state: &mut AppState, audio: &AudioService, delta_ms: i64) {
    let target = (state.position_ms as i64 + delta_ms).max(0) as u64;
    seek_to(state, audio, target);
}

pub fn toggle_repeat(state: &mut AppState) {
    state.repeat = state.repeat.next();
    state.bump();
}

pub fn toggle_like(state: &mut AppState) {
    let Some(song) = state.current_song().cloned() else {
        return;
    };
    if let Some(position) = state.liked.iter().position(|item| item.id == song.id) {
        state.liked.remove(position);
        state.show_toast("已取消收藏", ToastTone::Info, 2.2);
    } else {
        state.liked.insert(0, song);
        state.show_toast("已加入我喜欢的音乐", ToastTone::Success, 2.2);
    }
    state.bump();
}

/// 从队列中移除一首歌（队列抽屉里的 × 按钮）。
///
/// - 移除的是当前歌曲：停止当前播放并从同一位置开始下一首（若已到末尾则播最后一首）。
/// - 移除的是当前之前的歌曲：只修正 `current_index`，不打断播放。
/// - 移除的是当前之后的歌曲：直接删除。
pub fn remove_from_queue(state: &mut AppState, source: &SourceService, index: usize) {
    if index >= state.queue.len() {
        return;
    }
    let current = state.current_index;
    let removing_current = current == Some(index);
    state.queue.remove(index);

    if state.queue.is_empty() {
        state.current_index = None;
        state.loading_audio = false;
        state.status = PlaybackStatus::Idle;
        state.position_ms = 0;
        state.duration_ms = 0;
        state.lyric_lines.clear();
        state.active_lyric = None;
        state.bump();
        return;
    }

    match current {
        Some(_) if removing_current => {
            let new_index = index.min(state.queue.len() - 1);
            state.failures_in_a_row = 0;
            start_queue_index(state, source, new_index);
        }
        Some(cur) if index < cur => {
            state.current_index = Some(cur - 1);
            state.bump();
        }
        _ => state.bump(),
    }
}

/// 清空待播：保留当前歌曲及之前的条目。
pub fn clear_upcoming(state: &mut AppState) {
    match state.current_index {
        Some(current) if current + 1 < state.queue.len() => {
            state.queue.truncate(current + 1);
            state.show_toast("已清空待播歌曲", ToastTone::Info, 2.2);
            state.bump();
        }
        None if !state.queue.is_empty() => {
            state.queue.clear();
            state.show_toast("已清空播放队列", ToastTone::Info, 2.2);
            state.bump();
        }
        _ => {}
    }
}

pub fn set_volume(state: &mut AppState, audio: &AudioService, volume: f32) {
    state.volume = volume.clamp(0.0, 1.0);
    if state.volume > 0.0 {
        state.muted = false;
    }
    let effective = if state.muted { 0.0 } else { state.volume };
    audio.send(AudioCommand::SetVolume { volume: effective });
}

pub fn toggle_mute(state: &mut AppState, audio: &AudioService) {
    state.muted = !state.muted;
    let effective = if state.muted { 0.0 } else { state.volume };
    audio.send(AudioCommand::SetVolume { volume: effective });
    state.bump();
}

// ---------------------------------------------------------------------------
// 失败处理 / 自动跳过
// ---------------------------------------------------------------------------

/// 当前歌曲无法播放时的统一处理。
pub fn handle_play_failure(
    state: &mut AppState,
    source: &SourceService,
    base_message: &str,
    can_skip: bool,
) {
    state.loading_audio = false;
    if !can_skip {
        state.status = PlaybackStatus::Error;
        state.show_toast(base_message.to_string(), ToastTone::Error, 4.5);
        state.bump();
        return;
    }

    let current = state.current_index.unwrap_or(0);
    let next = next_on_failure(state.queue.len(), current, state.failures_in_a_row);
    state.failures_in_a_row += 1;
    match next {
        Some(next_index) => {
            state.show_toast(
                format!("{base_message}，已跳到下一首"),
                ToastTone::Warning,
                3.5,
            );
            start_queue_index(state, source, next_index);
        }
        None => {
            state.status = PlaybackStatus::Error;
            state.show_toast(
                format!("{base_message}，队列中没有其他可播放的歌曲"),
                ToastTone::Error,
                4.5,
            );
            state.bump();
        }
    }
}

pub fn source_error_can_skip(error: &SourceError) -> bool {
    matches!(error.kind, SourceErrorKind::Unavailable)
}

/// 启动时是否带有已保存的登录 Cookie（用于决定是否调用账号校验）。
#[derive(Resource, Debug, Default)]
pub struct StartupAuth {
    pub had_cookie: bool,
}

// ---------------------------------------------------------------------------
// 自动化参数（用于截图 / 端到端验证）
// ---------------------------------------------------------------------------

/// 自动化场景：播放成功后切换到指定界面，用于截图与端到端验证。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterPlay {
    Queue,
    NowPlaying,
    LibraryLiked,
    LibraryRecent,
    LibraryCloud,
    SearchPlaylists,
    Vinyl,
    Aurora,
}

impl AfterPlay {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "queue" => Some(AfterPlay::Queue),
            "nowplaying" | "now-playing" => Some(AfterPlay::NowPlaying),
            "library-liked" => Some(AfterPlay::LibraryLiked),
            "library-recent" => Some(AfterPlay::LibraryRecent),
            "library-cloud" => Some(AfterPlay::LibraryCloud),
            "search-playlists" => Some(AfterPlay::SearchPlaylists),
            "vinyl" => Some(AfterPlay::Vinyl),
            "aurora" => Some(AfterPlay::Aurora),
            _ => None,
        }
    }
}

/// 播放成功后执行指定场景切换。
pub fn apply_after_play(state: &mut AppState, action: AfterPlay) {
    match action {
        AfterPlay::Queue => state.queue_drawer_open = true,
        AfterPlay::NowPlaying => {
            state.previous_view = state.view;
            state.view = View::NowPlaying;
        }
        AfterPlay::LibraryLiked => {
            toggle_like(state);
            state.library_tab = LibraryTab::Liked;
            state.view = View::Library;
        }
        AfterPlay::LibraryRecent => {
            state.library_tab = LibraryTab::Recent;
            state.view = View::Library;
        }
        AfterPlay::LibraryCloud => {
            state.library_tab = LibraryTab::Cloud;
            state.view = View::Library;
        }
        AfterPlay::SearchPlaylists => {
            state.search_tab = SearchTab::Playlists;
            state.view = View::Search;
        }
        AfterPlay::Vinyl => {
            state.stage_mode = StageMode::Vinyl;
            state.view = View::Discover;
        }
        AfterPlay::Aurora => {
            state.stage_mode = StageMode::Aurora;
            state.view = View::Discover;
        }
    }
    state.bump();
}

#[derive(Resource, Debug, Default)]
pub struct Automation {
    pub started: bool,
    pub search: Option<String>,
    pub play_first: bool,
    pub did_auto_play: bool,
    pub play_ids: Option<Vec<u64>>,
    pub sent_play_ids: bool,
    pub playlist: Option<u64>,
    pub after_play: Option<AfterPlay>,
    pub open_login: bool,
    pub import_cookie: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_source() -> SourceService {
        SourceService::start("http://127.0.0.1:9".to_string())
    }

    fn songs(ids: &[u64]) -> Vec<Song> {
        ids.iter()
            .map(|id| Song::placeholder(*id, &format!("歌曲{id}")))
            .collect()
    }

    #[test]
    fn step_index_forward_and_backward() {
        assert_eq!(step_index(3, 0, true, false), Some(1));
        assert_eq!(step_index(3, 2, true, false), None);
        assert_eq!(step_index(3, 2, true, true), Some(0));
        assert_eq!(step_index(3, 0, false, false), None);
        assert_eq!(step_index(3, 0, false, true), Some(2));
        assert_eq!(step_index(0, 0, true, true), None);
    }

    #[test]
    fn finish_respects_repeat_mode() {
        assert_eq!(next_on_finish(3, 2, RepeatMode::Off), None);
        assert_eq!(next_on_finish(3, 2, RepeatMode::All), Some(0));
        assert_eq!(next_on_finish(3, 1, RepeatMode::One), Some(1));
        assert_eq!(next_on_finish(1, 0, RepeatMode::One), Some(0));
        assert_eq!(next_on_finish(1, 0, RepeatMode::All), Some(0));
    }

    #[test]
    fn repeat_cycles_through_all_modes() {
        assert_eq!(RepeatMode::Off.next(), RepeatMode::All);
        assert_eq!(RepeatMode::All.next(), RepeatMode::One);
        assert_eq!(RepeatMode::One.next(), RepeatMode::Off);
    }

    #[test]
    fn failure_skips_until_queue_exhausted() {
        assert_eq!(next_on_failure(3, 0, 0), Some(1));
        assert_eq!(next_on_failure(3, 1, 1), Some(2));
        assert_eq!(next_on_failure(3, 2, 2), None);
        assert_eq!(next_on_failure(1, 0, 0), None);
        assert_eq!(next_on_failure(0, 0, 0), None);
    }

    #[test]
    fn failure_skip_wraps_around() {
        assert_eq!(next_on_failure(4, 3, 0), Some(0));
        assert_eq!(next_on_failure(4, 0, 1), Some(1));
        assert_eq!(next_on_failure(4, 1, 2), Some(2));
        assert_eq!(next_on_failure(4, 2, 3), None);
    }

    #[test]
    fn unavailable_errors_can_skip_network_errors_cannot() {
        assert!(source_error_can_skip(&SourceError::unavailable("x")));
        assert!(!source_error_can_skip(&SourceError::network("x")));
        assert!(!source_error_can_skip(&SourceError::parse("x")));
    }

    #[test]
    fn toggle_like_adds_and_removes_current_song() {
        let mut state = AppState {
            queue: vec![Song::placeholder(7, "测试")],
            current_index: Some(0),
            ..AppState::default()
        };
        assert!(!state.is_liked(7));
        toggle_like(&mut state);
        assert!(state.is_liked(7));
        assert_eq!(state.liked.len(), 1);
        assert_eq!(state.liked[0].name, "测试");
        assert_eq!(
            state.toast.as_ref().map(|toast| toast.tone),
            Some(ToastTone::Success)
        );
        toggle_like(&mut state);
        assert!(!state.is_liked(7));
        assert!(state.liked.is_empty());
        assert_eq!(
            state.toast.as_ref().map(|toast| toast.tone),
            Some(ToastTone::Info)
        );
    }

    #[test]
    fn toggle_like_without_song_is_noop() {
        let mut state = AppState::default();
        let rev = state.revision;
        toggle_like(&mut state);
        assert!(state.liked.is_empty());
        assert_eq!(state.revision, rev);
    }

    #[test]
    fn load_state_helpers() {
        let loading: LoadState<u32> = LoadState::Loading;
        assert_eq!(loading.loaded(), None);
        assert_eq!(loading.failed(), None);
        let loaded: LoadState<u32> = LoadState::Loaded(5);
        assert_eq!(loaded.loaded(), Some(&5));
        let failed: LoadState<u32> = LoadState::Failed("x".into());
        assert_eq!(failed.failed(), Some("x"));
        let idle: LoadState<u32> = LoadState::Idle;
        assert_eq!(idle.loaded(), None);
    }

    #[test]
    fn recent_dedupes_and_caps() {
        let mut recent = Vec::new();
        let song = Song::placeholder(1, "一");
        record_recent_entry(&mut recent, &song, 3);
        record_recent_entry(&mut recent, &Song::placeholder(2, "二"), 3);
        record_recent_entry(&mut recent, &Song::placeholder(3, "三"), 3);
        record_recent_entry(&mut recent, &song, 3);
        let ids: Vec<u64> = recent.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![1, 3, 2]);

        record_recent_entry(&mut recent, &Song::placeholder(4, "四"), 3);
        let ids: Vec<u64> = recent.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![4, 1, 3]);
    }

    #[test]
    fn remove_before_current_keeps_playback() {
        let source = test_source();
        let mut state = AppState {
            queue: songs(&[1, 2, 3]),
            current_index: Some(2),
            ..AppState::default()
        };
        let before = state.play_request_id;
        remove_from_queue(&mut state, &source, 0);
        assert_eq!(
            state.queue.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![2, 3]
        );
        assert_eq!(state.current_index, Some(1));
        assert_eq!(state.play_request_id, before);
    }

    #[test]
    fn remove_after_current_keeps_playback() {
        let source = test_source();
        let mut state = AppState {
            queue: songs(&[1, 2, 3]),
            current_index: Some(0),
            ..AppState::default()
        };
        let before = state.play_request_id;
        remove_from_queue(&mut state, &source, 2);
        assert_eq!(
            state.queue.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(state.current_index, Some(0));
        assert_eq!(state.play_request_id, before);
    }

    #[test]
    fn remove_current_starts_next() {
        let source = test_source();
        let mut state = AppState {
            queue: songs(&[1, 2, 3]),
            current_index: Some(1),
            ..AppState::default()
        };
        let before = state.play_request_id;
        remove_from_queue(&mut state, &source, 1);
        assert_eq!(
            state.queue.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(state.current_index, Some(1));
        assert_eq!(state.queue[1].id, 3);
        assert_eq!(state.play_request_id, before + 1);
        assert!(state.loading_audio);
    }

    #[test]
    fn remove_last_remaining_song_stops_playback() {
        let source = test_source();
        let mut state = AppState {
            queue: songs(&[1]),
            current_index: Some(0),
            ..AppState::default()
        };
        remove_from_queue(&mut state, &source, 0);
        assert!(state.queue.is_empty());
        assert_eq!(state.current_index, None);
        assert_eq!(state.status, PlaybackStatus::Idle);
        assert!(!state.loading_audio);
    }

    #[test]
    fn clear_upcoming_keeps_current_and_history() {
        let mut state = AppState {
            queue: songs(&[1, 2, 3, 4]),
            current_index: Some(1),
            ..AppState::default()
        };
        clear_upcoming(&mut state);
        assert_eq!(
            state.queue.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(state.current_index, Some(1));
    }

    #[test]
    fn clear_upcoming_without_current_clears_all() {
        let mut state = AppState {
            queue: songs(&[1, 2]),
            current_index: None,
            ..AppState::default()
        };
        clear_upcoming(&mut state);
        assert!(state.queue.is_empty());
    }

    #[test]
    fn stage_modes_have_labels_and_shader_values() {
        assert_eq!(StageMode::ALL.len(), 3);
        assert_eq!(StageMode::Nebula.label(), "星云");
        assert_eq!(StageMode::Vinyl.label(), "黑胶");
        assert_eq!(StageMode::Aurora.label(), "极光");
        assert_eq!(StageMode::Nebula.shader_mode(), 0.0);
        assert_eq!(StageMode::Vinyl.shader_mode(), 1.0);
        assert_eq!(StageMode::Aurora.shader_mode(), 2.0);
    }

    #[test]
    fn set_stage_mode_bumps_only_on_change() {
        let mut state = AppState::default();
        let rev = state.revision;
        set_stage_mode(&mut state, StageMode::Nebula);
        assert_eq!(state.revision, rev);
        set_stage_mode(&mut state, StageMode::Vinyl);
        assert_eq!(state.stage_mode, StageMode::Vinyl);
        assert_eq!(state.revision, rev + 1);
    }

    #[test]
    fn set_search_tab_and_library_tab_bump_only_on_change() {
        let mut state = AppState::default();
        let rev = state.revision;
        set_search_tab(&mut state, SearchTab::Songs);
        set_library_tab(&mut state, LibraryTab::Liked);
        assert_eq!(state.revision, rev);
        set_search_tab(&mut state, SearchTab::Playlists);
        assert_eq!(state.search_tab, SearchTab::Playlists);
        assert_eq!(state.revision, rev + 1);
        set_library_tab(&mut state, LibraryTab::Recent);
        assert_eq!(state.library_tab, LibraryTab::Recent);
        assert_eq!(state.revision, rev + 2);
    }

    #[test]
    fn toggle_queue_drawer_flips_flag() {
        let mut state = AppState::default();
        assert!(!state.queue_drawer_open);
        toggle_queue_drawer(&mut state);
        assert!(state.queue_drawer_open);
        close_queue_drawer(&mut state);
        assert!(!state.queue_drawer_open);
    }

    #[test]
    fn toggle_reduced_motion_flips_flag() {
        let mut state = AppState::default();
        assert!(!state.reduced_motion);
        toggle_reduced_motion(&mut state);
        assert!(state.reduced_motion);
        assert_eq!(
            state.toast.as_ref().map(|toast| toast.tone),
            Some(ToastTone::Info)
        );
        toggle_reduced_motion(&mut state);
        assert!(!state.reduced_motion);
    }

    #[test]
    fn after_play_library_cloud_sets_view_and_tab() {
        let mut state = AppState::default();
        apply_after_play(&mut state, AfterPlay::LibraryCloud);
        assert_eq!(state.view, View::Library);
        assert_eq!(state.library_tab, LibraryTab::Cloud);
        assert!(!state.queue_drawer_open);
    }

    #[test]
    fn after_play_parses_all_scenes() {
        for (text, expected) in [
            ("queue", AfterPlay::Queue),
            ("nowplaying", AfterPlay::NowPlaying),
            ("now-playing", AfterPlay::NowPlaying),
            ("library-liked", AfterPlay::LibraryLiked),
            ("library-recent", AfterPlay::LibraryRecent),
            ("library-cloud", AfterPlay::LibraryCloud),
            ("search-playlists", AfterPlay::SearchPlaylists),
            ("vinyl", AfterPlay::Vinyl),
            ("aurora", AfterPlay::Aurora),
        ] {
            assert_eq!(AfterPlay::parse(text), Some(expected), "parse {text}");
        }
        assert_eq!(AfterPlay::parse("unknown"), None);
    }

    #[test]
    fn normalize_cookie_input_handles_common_formats() {
        assert_eq!(
            normalize_cookie_input("MUSIC_U=abc; __csrf=def"),
            "MUSIC_U=abc; __csrf=def"
        );
        assert_eq!(
            normalize_cookie_input("  MUSIC_U=abc;\n__csrf=def; Path=/; Max-Age=100 "),
            "MUSIC_U=abc; __csrf=def"
        );
        assert_eq!(
            normalize_cookie_input("Cookie: MUSIC_U=abc; __csrf=def"),
            "MUSIC_U=abc; __csrf=def"
        );
        assert_eq!(
            normalize_cookie_input("abcdef123456"),
            "MUSIC_U=abcdef123456"
        );
        assert_eq!(
            normalize_cookie_input("MUSIC_U=first; MUSIC_U=second"),
            "MUSIC_U=second"
        );
        assert_eq!(normalize_cookie_input("   "), "");
        assert_eq!(normalize_cookie_input("Path=/; Secure"), "");
    }

    #[test]
    fn logout_clears_account_and_resets_cloud_tab() {
        let source = test_source();
        let mut state = AppState {
            account: Some(Account {
                user_id: 1,
                nickname: "小波".into(),
                avatar_url: String::new(),
                vip_type: 11,
            }),
            login_modal_open: true,
            library_tab: LibraryTab::Cloud,
            user_playlists: LoadState::Loaded(Vec::new()),
            ..AppState::default()
        };
        logout(&mut state, &source);
        assert!(state.account.is_none());
        assert!(!state.login_modal_open);
        assert_eq!(state.library_tab, LibraryTab::Liked);
        assert!(matches!(state.user_playlists, LoadState::Idle));
        assert_eq!(state.qr_state, LoginQrState::Idle);
    }
}
