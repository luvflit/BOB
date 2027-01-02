//! 后台事件消费、播放状态同步、播放坞/歌词/导航/Toast 的每帧刷新。
//!
//! 系统顺序由 `BobSet` 保证：
//! `Input → SourceEvents → AudioEvents → Cover → UiSync → Visual`。

use bevy::{
    input_focus::{FocusCause, InputFocus},
    prelude::*,
    text::{EditableText, FontSize},
};

use crate::audio::{AudioCommand, AudioEvent, AudioService, PlaybackStatus};
use crate::format::{format_duration, truncate_chars};
use crate::lyric::{active_line, parse_lrc};
use crate::source::{SourceCommand, SourceEvent, SourceService};
use crate::state::{
    AppState, Automation, LoadState, StageMode, ToastTone, View, apply_after_play,
    close_login_modal, close_queue_drawer, go_to_discover, handle_play_failure, next_on_finish,
    play_list, seek_relative, source_error_can_skip, start_queue_index, submit_cookie_import,
    toggle_mute, toggle_play, toggle_queue_drawer, trigger_search,
};
use crate::visual::cover::CoverInbox;

use super::theme::*;
use super::{
    BarTarget, CookieInput, DynamicIcon, DynamicLabel, FullLyricBar, FullLyricText, LayoutSlot,
    LyricBar, LyricText, ModeButton, ModeButtonLabel, NavChip, NavLabel, NavRow, NavTarget,
    SearchInput, SearchPlaceholder, ToastRoot, ToastText, UiFonts,
};

// ---------------------------------------------------------------------------
// 响应式布局
// ---------------------------------------------------------------------------

/// 布局常量：
/// - 顶部客户端标题栏高 40，内容从 y=52 开始
/// - 左右边距 28、底边距 24、侧边栏 232、右侧栏 340
/// - 播放坞高 94、推荐卡片高 124
const LAYOUT_MARGIN: f32 = 28.0;
const LAYOUT_BOTTOM: f32 = 24.0;
const LAYOUT_TOP: f32 = 52.0;
const LAYOUT_SIDEBAR_W: f32 = 232.0;
const LAYOUT_MAIN_LEFT: f32 = 288.0;
const LAYOUT_RIGHT_W: f32 = 340.0;
const LAYOUT_COLUMN_GAP: f32 = 32.0;
const LAYOUT_DOCK_H: f32 = 94.0;
const LAYOUT_CARDS_H: f32 = 124.0;
const LAYOUT_CONTENT_TOP: f32 = 108.0;
const LAYOUT_RIGHT_TOP: f32 = 112.0;
const LAYOUT_STATUS_W: f32 = 180.0;

/// 根据窗口逻辑尺寸重新计算所有顶层玻璃面板的位置与大小。
///
/// 设计基准为 1440×900，但所有面板都会随窗口缩放/最大化：
/// - 侧边栏、搜索框、状态胶囊保持固定尺寸，贴合左右边距；
/// - 右侧「正在播放 / 队列」列固定在右边（宽 340）；
/// - 左侧内容区与推荐卡片横向拉伸到右侧列之前（`W - 688`）；
/// - 播放坞贴底，高度固定 94；
/// - 主舞台世界坐标恒为 `(-56, 85)`，与内容区中心对齐（见 `visual/stage.rs`）。
pub fn sync_layout(
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut slots: Query<(&LayoutSlot, &mut Node)>,
    mut last_size: Local<Vec2>,
) {
    let Ok(window) = window.single() else {
        return;
    };
    let width = window.resolution.width().max(1.0);
    let height = window.resolution.height().max(1.0);
    let size = Vec2::new(width, height);
    if *last_size == size {
        return;
    }
    *last_size = size;

    let right_left = width - LAYOUT_MARGIN - LAYOUT_RIGHT_W;
    let main_width = (right_left - LAYOUT_COLUMN_GAP - LAYOUT_MAIN_LEFT).max(320.0);
    let dock_top = height - LAYOUT_BOTTOM - LAYOUT_DOCK_H;
    let cards_top = dock_top - 20.0 - LAYOUT_CARDS_H;
    let content_bottom = dock_top - 18.0;
    let content_height = (content_bottom - LAYOUT_CONTENT_TOP).max(300.0);
    let right_height = (content_bottom - LAYOUT_RIGHT_TOP).max(300.0);

    for (slot, mut node) in &mut slots {
        match slot {
            LayoutSlot::Sidebar => {
                node.left = px(LAYOUT_MARGIN);
                node.top = px(LAYOUT_TOP);
                node.width = px(LAYOUT_SIDEBAR_W);
                node.height = px((height - LAYOUT_TOP - LAYOUT_BOTTOM).max(420.0));
            }
            LayoutSlot::SearchBar => {
                node.left = px(LAYOUT_MAIN_LEFT);
                node.top = px(LAYOUT_TOP);
                node.width = px(470.0_f32.min((right_left - 24.0 - LAYOUT_MAIN_LEFT).max(200.0)));
                node.height = px(48.0);
            }
            LayoutSlot::StatusPill => {
                node.left = px(width - LAYOUT_MARGIN - LAYOUT_STATUS_W);
                node.top = px(LAYOUT_TOP);
                node.width = px(LAYOUT_STATUS_W);
                node.height = px(48.0);
            }
            LayoutSlot::NowPlaying | LayoutSlot::Queue => {
                node.left = px(right_left);
                node.top = px(LAYOUT_RIGHT_TOP);
                node.width = px(LAYOUT_RIGHT_W);
                node.height = px(right_height);
            }
            LayoutSlot::Content => {
                node.left = px(LAYOUT_MAIN_LEFT);
                node.top = px(LAYOUT_CONTENT_TOP);
                node.width = px(main_width);
                node.height = px(content_height);
            }
            LayoutSlot::DiscoverCards => {
                node.left = px(LAYOUT_MAIN_LEFT);
                node.top = px(cards_top);
                node.width = px(main_width);
                node.height = px(LAYOUT_CARDS_H);
            }
            LayoutSlot::PlayerDock => {
                node.left = px(LAYOUT_MAIN_LEFT);
                node.top = px(dock_top);
                node.width = px((width - LAYOUT_MAIN_LEFT - LAYOUT_MARGIN).max(320.0));
                node.height = px(LAYOUT_DOCK_H);
            }
            LayoutSlot::ToastRow => {
                node.top = px(height - 196.0);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 输入 / 自动化
// ---------------------------------------------------------------------------

pub fn startup_automation(
    mut automation: ResMut<Automation>,
    mut state: ResMut<AppState>,
    source: Res<SourceService>,
    startup_auth: Res<crate::state::StartupAuth>,
    audio: Res<AudioService>,
    mut input: Query<&mut EditableText, With<SearchInput>>,
) {
    if automation.started {
        return;
    }
    automation.started = true;
    info!(target: "bob::source", "网易云数据源: {}", source.base_url());

    // 恢复音量到音频线程。
    audio.send(AudioCommand::SetVolume {
        volume: if state.muted { 0.0 } else { state.volume },
    });

    // 发现页数据总是启动即加载（即使自动化参数要求进入搜索页）。
    if matches!(state.home, LoadState::Idle) {
        state.home = LoadState::Loading;
        state.bump();
        source.send(SourceCommand::LoadHome);
    }

    // 如果本地存在登录 Cookie，启动时向网易云校验并刷新账号资料。
    if startup_auth.had_cookie {
        source.send(SourceCommand::LoadAccount);
    }

    // 恢复上次队列的当前歌曲信息（封面 / 歌词），但不自动播放。
    if let Some(song) = state.current_song().cloned() {
        if !song.cover_url.is_empty() {
            source.send(SourceCommand::FetchCover {
                url: song.cover_url,
            });
        }
        source.send(SourceCommand::LoadLyric { song_id: song.id });
    }

    if let Some(keyword) = automation.search.clone() {
        if let Ok(mut editable) = input.single_mut() {
            editable.editor.set_text(&keyword);
        }
        trigger_search(&mut state, &source, &keyword);
    }

    if let Some(playlist_id) = automation.playlist {
        crate::state::open_playlist(&mut state, &source, playlist_id);
    }

    if let Some(ids) = automation.play_ids.clone() {
        automation.sent_play_ids = true;
        source.send(SourceCommand::LoadSongs { ids });
    }

    if automation.open_login {
        crate::state::open_login_modal(&mut state, &source);
    }

    if let Some(cookie) = automation.import_cookie.clone() {
        submit_cookie_import(&mut state, &source, &cookie);
    }
}

pub fn handle_search_input(
    keys: Res<ButtonInput<KeyCode>>,
    mut focus: ResMut<InputFocus>,
    input: Query<(Entity, &EditableText), With<SearchInput>>,
    mut state: ResMut<AppState>,
    source: Res<SourceService>,
) {
    let Ok((entity, editable)) = input.single() else {
        return;
    };
    if focus.get() != Some(entity) {
        return;
    }

    if keys.just_pressed(KeyCode::Enter) {
        if editable.is_composing() {
            return;
        }
        let keyword = editable.value().to_string();
        let keyword = keyword.trim().to_string();
        if !keyword.is_empty() {
            trigger_search(&mut state, &source, &keyword);
        }
        focus.clear();
    }
}

/// 在手动导入 Cookie 输入框中按 Enter 提交。
pub fn handle_cookie_input(
    keys: Res<ButtonInput<KeyCode>>,
    focus: Res<InputFocus>,
    input: Query<(Entity, &EditableText), With<CookieInput>>,
    mut state: ResMut<AppState>,
    source: Res<SourceService>,
) {
    let Ok((entity, editable)) = input.single() else {
        return;
    };
    if focus.get() != Some(entity) || !keys.just_pressed(KeyCode::Enter) {
        return;
    }
    if editable.is_composing() || state.cookie_import_pending {
        return;
    }
    let raw = editable.value().to_string();
    submit_cookie_import(&mut state, &source, &raw);
}

/// 把手动 Cookie 输入框的当前内容镜像到 `AppState`，以便弹窗重建时保留输入。
pub fn capture_cookie_input(
    input: Query<&EditableText, With<CookieInput>>,
    mut state: ResMut<AppState>,
) {
    if let Ok(editable) = input.single() {
        let value = editable.value().to_string();
        if value != state.cookie_input_text {
            state.cookie_input_text = value;
        }
    }
}

pub fn global_shortcuts(
    keys: Res<ButtonInput<KeyCode>>,
    mut focus: ResMut<InputFocus>,
    input: Query<Entity, With<SearchInput>>,
    cookie_input: Query<Entity, With<CookieInput>>,
    mut state: ResMut<AppState>,
    source: Res<SourceService>,
    audio: Res<AudioService>,
) {
    let input_entity = input.single().ok();
    let cookie_entity = cookie_input.single().ok();
    let modifier = keys.pressed(KeyCode::ControlLeft)
        || keys.pressed(KeyCode::ControlRight)
        || keys.pressed(KeyCode::SuperLeft)
        || keys.pressed(KeyCode::SuperRight);

    if modifier && keys.just_pressed(KeyCode::KeyK) {
        if let Some(entity) = input_entity {
            focus.set(entity, FocusCause::Navigated);
        }
        return;
    }

    let typing =
        focus.get().is_some() && (focus.get() == input_entity || focus.get() == cookie_entity);

    if keys.just_pressed(KeyCode::Escape) {
        if typing {
            focus.clear();
        } else if state.login_modal_open {
            close_login_modal(&mut state);
        } else if state.queue_drawer_open {
            close_queue_drawer(&mut state);
        } else if state.view != View::Discover {
            go_to_discover(&mut state);
        }
        return;
    }

    if typing {
        return;
    }

    if keys.just_pressed(KeyCode::KeyQ) {
        toggle_queue_drawer(&mut state);
    }
    if keys.just_pressed(KeyCode::Space) {
        toggle_play(&mut state, &source, &audio);
    }
    if keys.just_pressed(KeyCode::ArrowLeft) {
        seek_relative(&mut state, &audio, -5_000);
    }
    if keys.just_pressed(KeyCode::ArrowRight) {
        seek_relative(&mut state, &audio, 5_000);
    }
    if keys.just_pressed(KeyCode::KeyM) {
        toggle_mute(&mut state, &audio);
    }
}

/// 登录弹窗打开期间每 2 秒轮询一次二维码状态。
///
/// 用户正在手动导入 Cookie 输入框里输入时暂停轮询，避免状态刷新触发界面重建。
pub fn poll_login_qr(
    time: Res<Time<Real>>,
    source: Res<SourceService>,
    focus: Res<InputFocus>,
    cookie_input: Query<Entity, With<CookieInput>>,
    mut state: ResMut<AppState>,
    mut timer: Local<f32>,
) {
    let editing_cookie = cookie_input
        .single()
        .ok()
        .is_some_and(|entity| focus.get() == Some(entity));
    let should_poll = state.login_modal_open
        && state.account.is_none()
        && !state.qr_check_in_flight
        && !editing_cookie
        && state.qr_key.is_some()
        && matches!(
            state.qr_state,
            crate::state::LoginQrState::Waiting | crate::state::LoginQrState::Scanned
        );
    if !should_poll {
        *timer = 0.0;
        return;
    }
    *timer += time.delta_secs();
    if *timer >= 2.0 {
        *timer = 0.0;
        state.qr_check_in_flight = true;
        let key = state.qr_key.clone().unwrap_or_default();
        source.send(SourceCommand::QrCheck { key });
    }
}

// ---------------------------------------------------------------------------
// 数据源事件
// ---------------------------------------------------------------------------

pub fn handle_source_events(
    mut state: ResMut<AppState>,
    source: Res<SourceService>,
    audio: Res<AudioService>,
    mut inbox: ResMut<CoverInbox>,
    mut automation: ResMut<Automation>,
    mut images: ResMut<Assets<Image>>,
    startup_auth: Res<crate::state::StartupAuth>,
) {
    let events = source.drain_events();
    for event in events {
        match event {
            SourceEvent::HomeLoaded(result) => match result {
                Ok(home) => {
                    info!(
                        target: "bob::source",
                        "发现页数据已加载：{} 首新歌，{} 个推荐歌单",
                        home.new_songs.len(),
                        home.playlists.len()
                    );
                    let songs = home.new_songs.clone();
                    state.home = LoadState::Loaded(home);
                    state.bump();

                    if automation.play_first
                        && !automation.did_auto_play
                        && automation.search.is_none()
                        && automation.play_ids.is_none()
                        && !songs.is_empty()
                    {
                        automation.did_auto_play = true;
                        play_list(&mut state, &source, &songs, 0);
                    }
                }
                Err(error) => {
                    warn!(target: "bob::source", "发现页加载失败: {error}");
                    state.home = LoadState::Failed(error.user_message());
                    state.bump();
                }
            },
            SourceEvent::SearchLoaded {
                request_id,
                keyword,
                result,
            } => {
                if request_id != state.search_request_id {
                    continue;
                }
                match result {
                    Ok(search_result) => {
                        info!(
                            target: "bob::source",
                            "搜索「{}」成功：{} 首（共 {} 首）",
                            keyword,
                            search_result.items.len(),
                            search_result.total
                        );
                        let songs = search_result.items.clone();
                        let matches_automation =
                            automation.search.as_deref() == Some(keyword.as_str());
                        state.search = LoadState::Loaded(search_result);
                        state.bump();

                        if automation.play_first
                            && !automation.did_auto_play
                            && matches_automation
                            && !songs.is_empty()
                        {
                            automation.did_auto_play = true;
                            play_list(&mut state, &source, &songs, 0);
                        }
                    }
                    Err(error) => {
                        warn!(target: "bob::source", "搜索「{}」失败: {error}", keyword);
                        state.search = LoadState::Failed(error.user_message());
                        state.bump();
                    }
                }
            }
            SourceEvent::SearchPlaylistsLoaded {
                request_id,
                keyword,
                result,
            } => {
                if request_id != state.search_request_id {
                    continue;
                }
                match result {
                    Ok(search_result) => {
                        info!(
                            target: "bob::source",
                            "歌单搜索「{}」成功：{} 个（共 {} 个）",
                            keyword,
                            search_result.items.len(),
                            search_result.total
                        );
                        state.search_playlists = LoadState::Loaded(search_result);
                    }
                    Err(error) => {
                        warn!(target: "bob::source", "歌单搜索「{}」失败: {error}", keyword);
                        state.search_playlists = LoadState::Failed(error.user_message());
                    }
                }
                state.bump();
            }
            SourceEvent::PlaylistLoaded {
                playlist_id,
                result,
            } => {
                if state.playlist_id != Some(playlist_id) {
                    continue;
                }
                match result {
                    Ok(playlist) => {
                        info!(
                            target: "bob::source",
                            "歌单「{}」已加载：{} 首",
                            playlist.name,
                            playlist.tracks.len()
                        );
                        state.playlist = LoadState::Loaded(playlist);
                    }
                    Err(error) => {
                        warn!(target: "bob::source", "歌单 {playlist_id} 加载失败: {error}");
                        state.playlist = LoadState::Failed(error.user_message());
                    }
                }
                state.bump();
            }
            SourceEvent::AudioPrepared {
                request_id,
                song_id,
                result,
            } => {
                if request_id != state.play_request_id {
                    continue;
                }
                if state.current_song().map(|song| song.id) != Some(song_id) {
                    continue;
                }
                match result {
                    Ok(prepared) => {
                        info!(
                            target: "bob::player",
                            "音频已准备：song_id={} bitrate={} trial={}",
                            song_id,
                            prepared.bitrate,
                            prepared.trial
                        );
                        state.bitrate = prepared.bitrate;
                        state.trial = prepared.trial;
                        let duration_ms = state
                            .current_song()
                            .map(|song| song.duration_ms)
                            .unwrap_or(0);
                        audio.send(AudioCommand::PlayFile {
                            song_id,
                            path: prepared.path,
                            duration_ms,
                        });
                    }
                    Err(error) => {
                        warn!(target: "bob::player", "准备音频失败: song_id={song_id} {error}");
                        let message = error.user_message();
                        let can_skip = source_error_can_skip(&error);
                        handle_play_failure(&mut state, &source, &message, can_skip);
                    }
                }
            }
            SourceEvent::CoverLoaded { url, result } => match result {
                Ok(bytes) => inbox.push(url, bytes),
                Err(error) => {
                    warn!(target: "bob::cover", "封面加载失败: {url} {error}");
                }
            },
            SourceEvent::LyricLoaded { song_id, result } => {
                if state.current_song().map(|song| song.id) != Some(song_id) {
                    continue;
                }
                match result {
                    Ok(lyric) => {
                        state.lyric_lines = parse_lrc(&lyric.lrc, &lyric.translation);
                        state.active_lyric = active_line(&state.lyric_lines, state.position_ms);
                        state.lyric = LoadState::Loaded(lyric);
                    }
                    Err(error) => {
                        warn!(target: "bob::source", "歌词加载失败: song_id={song_id} {error}");
                        state.lyric = LoadState::Failed(error.user_message());
                        state.lyric_lines.clear();
                        state.active_lyric = None;
                    }
                }
            }
            SourceEvent::SongsLoaded(result) => match result {
                Ok(songs) if !songs.is_empty() => {
                    info!(target: "bob::source", "已拉取 {} 首歌曲详情", songs.len());
                    automation.did_auto_play = true;
                    play_list(&mut state, &source, &songs, 0);
                }
                Ok(_) => {
                    state.show_toast("没有找到指定的歌曲", ToastTone::Error, 3.5);
                }
                Err(error) => {
                    state.show_toast(error.user_message(), ToastTone::Error, 3.5);
                }
            },
            SourceEvent::QrKeyLoaded { result } => {
                state.qr_check_in_flight = false;
                match result {
                    Ok(code) => {
                        let key = code.key;
                        let url = code.url;
                        match crate::qr::build_qr_image(&url, &mut images) {
                            Ok(handle) => {
                                info!(target: "bob::login", "已获取登录二维码 key={key} url={url}");
                                state.qr_key = Some(key);
                                state.qr_image = Some(handle);
                                state.qr_state = crate::state::LoginQrState::Waiting;
                            }
                            Err(error) => {
                                warn!(target: "bob::login", "生成二维码失败: {error}");
                                state.qr_key = None;
                                state.qr_image = None;
                                state.qr_state = crate::state::LoginQrState::Failed(error);
                            }
                        }
                    }
                    Err(error) => {
                        warn!(target: "bob::login", "获取二维码 key 失败: {error}");
                        state.qr_image = None;
                        state.qr_state = crate::state::LoginQrState::Failed(error.user_message());
                    }
                }
                state.bump();
            }
            SourceEvent::QrChecked { key, result } => {
                state.qr_check_in_flight = false;
                if state.qr_key.as_deref() != Some(key.as_str()) {
                    continue;
                }
                let previous_state = state.qr_state.clone();
                match result {
                    Ok(crate::source::netease::QrLoginOutcome::Expired) => {
                        state.qr_state = crate::state::LoginQrState::Expired;
                    }
                    Ok(crate::source::netease::QrLoginOutcome::Waiting) => {
                        state.qr_state = crate::state::LoginQrState::Waiting;
                    }
                    Ok(crate::source::netease::QrLoginOutcome::Scanned) => {
                        state.qr_state = crate::state::LoginQrState::Scanned;
                    }
                    Ok(crate::source::netease::QrLoginOutcome::Confirmed { cookie }) => {
                        info!(target: "bob::login", "扫码登录成功，正在获取账号资料");
                        state.qr_state = crate::state::LoginQrState::Confirmed;
                        state.qr_check_in_flight = false;
                        // 先用 Cookie 拉取账号资料，再由 AccountLoaded 分支落盘会话。
                        state.account = None;
                        state.qr_key = None;
                        state.login_modal_open = false;
                        // 暂存待写入的 Cookie 由下方 LoadAccount 流程使用：
                        // 先写入 session（account 暂时为空），成功后再补全。
                        let session = crate::persist::Session {
                            cookie: cookie.clone(),
                            account: None,
                        };
                        if let Err(error) = crate::persist::save_session(&session) {
                            warn!(target: "bob::login", "保存登录会话失败: {error}");
                        }
                        source.send(SourceCommand::LoadAccount);
                        state.bump();
                        continue;
                    }
                    Err(error) => {
                        warn!(target: "bob::login", "轮询二维码状态失败: {error}");
                        state.qr_state = crate::state::LoginQrState::Failed(error.user_message());
                    }
                }
                // 801 → 801 这种状态未变化时不递增 revision，避免无谓重建弹窗、
                // 打断用户正在输入的手动 Cookie。
                if state.qr_state != previous_state {
                    state.bump();
                }
            }
            SourceEvent::CookieImported { cookie, result } => {
                state.cookie_import_pending = false;
                match result {
                    Ok(Some(account)) => {
                        info!(
                            target: "bob::login",
                            "Cookie 登录成功：{} (UID {})",
                            account.display_name(),
                            account.user_id
                        );
                        let welcome = account.display_name().to_string();
                        let session = crate::persist::Session {
                            cookie,
                            account: Some(account.clone()),
                        };
                        if let Err(error) = crate::persist::save_session(&session) {
                            warn!(target: "bob::login", "保存登录会话失败: {error}");
                        }
                        state.account = Some(account);
                        state.login_modal_open = false;
                        state.qr_state = crate::state::LoginQrState::Confirmed;
                        state.qr_check_in_flight = false;
                        state.cookie_input_text.clear();
                        state.cookie_import_pending = false;
                        state.user_playlists = LoadState::Loading;
                        if let Some(account) = &state.account {
                            source.send(SourceCommand::LoadUserPlaylists {
                                user_id: account.user_id,
                            });
                        }
                        state.show_toast(
                            format!("登录成功，欢迎 {welcome}"),
                            ToastTone::Success,
                            3.0,
                        );
                    }
                    Ok(None) => {
                        warn!(target: "bob::login", "手动导入的 Cookie 无效或已过期");
                        state.show_toast(
                            "Cookie 无效或已过期，请检查后重试",
                            ToastTone::Error,
                            3.5,
                        );
                    }
                    Err(error) => {
                        warn!(target: "bob::login", "校验手动导入的 Cookie 失败: {error}");
                        state.show_toast(error.user_message(), ToastTone::Error, 3.5);
                    }
                }
                state.bump();
            }
            SourceEvent::AccountLoaded { result } => match result {
                Ok(Some(account)) => {
                    info!(
                        target: "bob::login",
                        "账号已加载：{} (UID {})",
                        account.display_name(),
                        account.user_id
                    );
                    let welcome = account.display_name().to_string();
                    state.account = Some(account);
                    state.qr_state = crate::state::LoginQrState::Confirmed;
                    state.qr_check_in_flight = false;
                    state.cookie_input_text.clear();
                    state.cookie_import_pending = false;
                    state.user_playlists = LoadState::Loading;
                    // 补全会话文件中的账号资料。
                    if let Some(session) = crate::persist::load_session() {
                        let session = crate::persist::Session {
                            account: state.account.clone(),
                            ..session
                        };
                        if let Err(error) = crate::persist::save_session(&session) {
                            warn!(target: "bob::login", "保存登录会话失败: {error}");
                        }
                    }
                    if let Some(account) = &state.account {
                        source.send(SourceCommand::LoadUserPlaylists {
                            user_id: account.user_id,
                        });
                    }
                    state.show_toast(format!("登录成功，欢迎 {welcome}"), ToastTone::Success, 3.0);
                    state.bump();
                }
                Ok(None) => {
                    let just_logged_in = state.qr_state == crate::state::LoginQrState::Confirmed;
                    if startup_auth.had_cookie || just_logged_in {
                        info!(target: "bob::login", "登录态无效或已失效");
                        state.account = None;
                        state.user_playlists = LoadState::Idle;
                        if state.library_tab == crate::state::LibraryTab::Cloud {
                            state.library_tab = crate::state::LibraryTab::Liked;
                        }
                        if let Err(error) = crate::persist::clear_session() {
                            warn!(target: "bob::login", "清除失效会话失败: {error}");
                        }
                        let message = if just_logged_in && !startup_auth.had_cookie {
                            "登录失败，请重试"
                        } else {
                            "登录已过期，请重新扫码登录"
                        };
                        state.show_toast(message, ToastTone::Warning, 4.0);
                        state.bump();
                    }
                }
                Err(error) => {
                    warn!(target: "bob::login", "读取账号资料失败: {error}");
                    if startup_auth.had_cookie && state.account.is_none() {
                        state.show_toast(
                            "暂时无法验证登录状态，请检查网络",
                            ToastTone::Warning,
                            3.5,
                        );
                    }
                    state.qr_check_in_flight = false;
                }
            },
            SourceEvent::UserPlaylistsLoaded { result } => match result {
                Ok(playlists) => {
                    info!(
                        target: "bob::login",
                        "已加载 {} 个网易云歌单",
                        playlists.len()
                    );
                    state.user_playlists = LoadState::Loaded(playlists);
                }
                Err(error) => {
                    warn!(target: "bob::login", "加载网易云歌单失败: {error}");
                    state.user_playlists = LoadState::Failed(error.user_message());
                }
            },
            SourceEvent::LoggedOut => {
                state.account = None;
                state.user_playlists = LoadState::Idle;
                state.bump();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 音频事件与进度快照
// ---------------------------------------------------------------------------

pub fn handle_audio_events(
    mut state: ResMut<AppState>,
    source: Res<SourceService>,
    audio: Res<AudioService>,
    mut automation: ResMut<Automation>,
) {
    let events = audio.drain_events();
    for event in events {
        match event {
            AudioEvent::Started {
                song_id,
                duration_ms,
            } => {
                if state.current_song().map(|song| song.id) != Some(song_id) {
                    continue;
                }
                state.loading_audio = false;
                state.status = PlaybackStatus::Playing;
                if duration_ms > 0 {
                    state.duration_ms = duration_ms;
                }
                state.failures_in_a_row = 0;
                if let Some(song) = state.current_song().cloned() {
                    state.record_recent(&song);
                }
                state.bump();
                if let Some(action) = automation.after_play.take() {
                    apply_after_play(&mut state, action);
                    info!(target: "bob::player", "自动化场景切换：{:?}", action);
                }
                info!(
                    target: "bob::player",
                    "开始播放：song_id={} duration_ms={}",
                    song_id,
                    state.duration_ms
                );
            }
            AudioEvent::Failed { song_id, message } => {
                if state.current_song().map(|song| song.id) != Some(song_id) {
                    continue;
                }
                warn!(target: "bob::player", "音频播放失败：song_id={song_id} {message}");
                handle_play_failure(&mut state, &source, "无法播放音频", true);
            }
            AudioEvent::Finished { song_id } => {
                if state.current_song().map(|song| song.id) != Some(song_id) {
                    continue;
                }
                let current = state.current_index.unwrap_or(0);
                let next = next_on_finish(state.queue.len(), current, state.repeat);
                state.loading_audio = false;
                match next {
                    Some(index) => {
                        state.failures_in_a_row = 0;
                        start_queue_index(&mut state, &source, index);
                    }
                    None => {
                        state.status = PlaybackStatus::Finished;
                        state.position_ms = state.duration_ms;
                        state.bump();
                    }
                }
            }
        }
    }
}

pub fn tick_playback(time: Res<Time<Real>>, audio: Res<AudioService>, mut state: ResMut<AppState>) {
    let snapshot = audio.snapshot();

    if let Some(song_id) = state.current_song().map(|song| song.id) {
        if snapshot.song_id == Some(song_id) {
            if snapshot.duration_ms > 0 {
                state.duration_ms = snapshot.duration_ms;
            }
            state.position_ms = if state.duration_ms > 0 {
                snapshot.position_ms.min(state.duration_ms)
            } else {
                snapshot.position_ms
            };
            if !state.loading_audio {
                state.status = snapshot.status;
            }
        }
    } else {
        state.status = PlaybackStatus::Idle;
        state.position_ms = 0;
    }

    state.active_lyric = active_line(&state.lyric_lines, state.position_ms);

    let delta = time.delta_secs();
    if let Some(toast) = state.toast.as_mut() {
        toast.ttl -= delta;
        if toast.ttl <= 0.0 {
            state.toast = None;
        }
    }
}

// ---------------------------------------------------------------------------
// 播放坞 / 标签同步
// ---------------------------------------------------------------------------

fn quality_label(state: &AppState, has_song: bool) -> String {
    if !has_song {
        "320kbps · MP3".to_string()
    } else if state.loading_audio {
        "正在缓冲…".to_string()
    } else if state.trial {
        "试听片段 · MP3".to_string()
    } else if state.bitrate >= 320_000 {
        "极高 320kbps".to_string()
    } else if state.bitrate >= 192_000 {
        "较高 192kbps".to_string()
    } else if state.bitrate >= 128_000 {
        "标准 128kbps".to_string()
    } else {
        "网易云 · MP3".to_string()
    }
}

pub fn sync_dock(
    state: Res<AppState>,
    icons: Res<super::icons::IconLibrary>,
    mut labels: Query<(&mut Text, &mut TextColor, &DynamicLabel)>,
    mut dynamic_icons: Query<(&mut ImageNode, &DynamicIcon)>,
    mut bars: Query<(&mut Node, &BarTarget)>,
) {
    let current = state.current_song();
    for (mut text, mut color, label) in &mut labels {
        let (new_text, new_color): (String, Color) = match label {
            DynamicLabel::DockTitle => (
                current
                    .map(|song| truncate_chars(&song.name, 12))
                    .unwrap_or_else(|| "尚未播放".to_string()),
                text_primary(),
            ),
            DynamicLabel::DockArtist => (
                current
                    .map(|song| truncate_chars(&song.short_artist(), 12))
                    .unwrap_or_else(|| "搜索一首歌开始".to_string()),
                text_secondary(),
            ),
            DynamicLabel::CurrentTime => (format_duration(state.position_ms), text_tertiary()),
            DynamicLabel::TotalTime => (format_duration(state.duration_ms), text_tertiary()),
            DynamicLabel::Repeat => (state.repeat.label().to_string(), text_secondary()),
            DynamicLabel::Status => {
                let status = if state.loading_audio {
                    "正在缓冲…".to_string()
                } else if state.status == PlaybackStatus::Playing {
                    "正在播放".to_string()
                } else if state.home.loaded().is_some() {
                    "网易云 · 在线".to_string()
                } else if state.home.failed().is_some() {
                    "连接失败".to_string()
                } else {
                    "正在连接…".to_string()
                };
                (status, text_secondary())
            }
            DynamicLabel::LikedCount => (state.liked.len().to_string(), text_tertiary()),
            DynamicLabel::NowTitle => (
                current
                    .map(|song| truncate_chars(&song.name, 12))
                    .unwrap_or_else(|| "等待第一首歌".to_string()),
                text_primary(),
            ),
            DynamicLabel::NowArtist => (
                current
                    .map(|song| truncate_chars(&song.short_artist(), 16))
                    .unwrap_or_else(|| "BOB · 网易云音乐".to_string()),
                text_secondary(),
            ),
            DynamicLabel::NowMeta => {
                let meta = match current {
                    Some(song) => {
                        let album = if song.album.is_empty() {
                            "未知专辑"
                        } else {
                            song.album.as_str()
                        };
                        format!(
                            "{} · {}",
                            truncate_chars(album, 10),
                            format_duration(state.duration_ms)
                        )
                    }
                    None => "声波星云 · Sonic Nebula".to_string(),
                };
                (meta, text_tertiary())
            }
            DynamicLabel::NowQuality | DynamicLabel::FullQuality => {
                (quality_label(&state, current.is_some()), text_secondary())
            }
            DynamicLabel::FullTitle => (
                current
                    .map(|song| truncate_chars(&song.name, 26))
                    .unwrap_or_else(|| "等待第一首歌".to_string()),
                text_primary(),
            ),
            DynamicLabel::FullArtist => (
                current
                    .map(|song| truncate_chars(&song.short_artist(), 28))
                    .unwrap_or_else(|| "BOB · 网易云音乐".to_string()),
                text_secondary(),
            ),
            DynamicLabel::FullMeta => {
                let meta = match current {
                    Some(song) => {
                        let album = if song.album.is_empty() {
                            "未知专辑"
                        } else {
                            song.album.as_str()
                        };
                        format!(
                            "《{}》 · {}",
                            truncate_chars(album, 20),
                            format_duration(state.duration_ms)
                        )
                    }
                    None => "在发现页或搜索页开始播放".to_string(),
                };
                (meta, text_tertiary())
            }
            DynamicLabel::AccountName => (
                state
                    .account
                    .as_ref()
                    .map(|account| truncate_chars(account.display_name(), 10))
                    .unwrap_or_else(|| "未登录".to_string()),
                text_primary(),
            ),
            DynamicLabel::AccountSub => (
                state
                    .account
                    .as_ref()
                    .map(|account| account.vip_label().to_string())
                    .unwrap_or_else(|| "扫码登录网易云音乐".to_string()),
                text_tertiary(),
            ),
            DynamicLabel::MotionLabel => (
                if state.reduced_motion {
                    "开".to_string()
                } else {
                    "关".to_string()
                },
                if state.reduced_motion {
                    accent_ice()
                } else {
                    text_tertiary()
                },
            ),
        };

        if text.0 != new_text {
            text.0 = new_text;
        }
        if color.0 != new_color {
            color.0 = new_color;
        }
    }

    // 动态图标：红心（空心/实心）、播放键（▶/Ⅱ/加载中）、循环模式。
    let heart_liked = current.map(|song| state.is_liked(song.id)).unwrap_or(false);
    for (mut image, kind) in &mut dynamic_icons {
        match kind {
            DynamicIcon::Heart => {
                let handle = if heart_liked {
                    icons.heart_filled.clone()
                } else {
                    icons.heart.clone()
                };
                let color = if heart_liked {
                    accent_coral()
                } else {
                    text_tertiary()
                };
                if image.image != handle {
                    image.image = handle;
                }
                if image.color != color {
                    image.color = color;
                }
            }
            DynamicIcon::PlayGlyph => {
                let handle = if state.loading_audio {
                    icons.refresh.clone()
                } else if state.status == PlaybackStatus::Playing {
                    icons.pause.clone()
                } else {
                    icons.play.clone()
                };
                if image.image != handle {
                    image.image = handle;
                }
                if image.color != ink_deep() {
                    image.color = ink_deep();
                }
            }
            DynamicIcon::Repeat => {
                let handle = if state.repeat == crate::state::RepeatMode::One {
                    icons.repeat_one.clone()
                } else {
                    icons.repeat.clone()
                };
                let color = match state.repeat {
                    crate::state::RepeatMode::One => accent_ice(),
                    crate::state::RepeatMode::All => text_secondary(),
                    crate::state::RepeatMode::Off => text_tertiary(),
                };
                if image.image != handle {
                    image.image = handle;
                }
                if image.color != color {
                    image.color = color;
                }
            }
        }
    }

    let fraction = if state.duration_ms > 0 {
        (state.position_ms as f32 / state.duration_ms as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let effective_volume = if state.muted { 0.0 } else { state.volume };
    for (mut node, target) in &mut bars {
        match target {
            BarTarget::ProgressFill => {
                let width = percent(fraction * 100.0);
                if node.width != width {
                    node.width = width;
                }
            }
            BarTarget::ProgressThumb => {
                let left = percent(fraction * 100.0);
                if node.left != left {
                    node.left = left;
                }
            }
            BarTarget::VolumeFill => {
                let width = percent(effective_volume * 100.0);
                if node.width != width {
                    node.width = width;
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 歌词面板同步
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NowPlayingKey {
    song_id: Option<u64>,
    active: Option<usize>,
    line_count: usize,
    lyric_state: u8,
    /// 界面重建会生成新的歌词文本实体；revision 变化时强制重新填充。
    revision: u64,
    /// 当前场景中存在的歌词文本实体数量（从 0 变为 7 时触发重新填充）。
    entity_count: usize,
}

pub fn sync_now_playing(
    state: Res<AppState>,
    fonts: Res<UiFonts>,
    mut texts: Query<(&LyricText, &mut Text, &mut TextColor, &mut TextFont)>,
    mut bars: Query<(&LyricBar, &mut BackgroundColor)>,
    mut last_key: Local<Option<NowPlayingKey>>,
) {
    const DEFAULT_LINES: [&str; 7] = [
        "夜色把城市调成静音",
        "我们在光里慢慢靠近",
        "听见心跳的回音",
        "穿过人海 穿过星河",
        "把这一刻留给你",
        "让所有喧嚣都慢慢退去",
        "在声波里与你相遇",
    ];

    let current_id = state.current_song().map(|song| song.id);
    let lyric_state: u8 = if current_id.is_none() {
        0
    } else {
        match &state.lyric {
            LoadState::Loading => 1,
            LoadState::Failed(_) => 2,
            LoadState::Loaded(lyric) if lyric.lrc.trim().is_empty() => 3,
            LoadState::Loaded(_) => 4,
            LoadState::Idle => 3,
        }
    };
    let key = NowPlayingKey {
        song_id: current_id,
        active: state.active_lyric,
        line_count: state.lyric_lines.len(),
        lyric_state,
        revision: state.revision,
        entity_count: texts.iter().len(),
    };
    if *last_key == Some(key) {
        return;
    }
    *last_key = Some(key);

    // 计算 7 个槽位要显示的文字与是否高亮；当前句固定居中在 slot 3。
    let mut slots: [(String, bool); 7] = std::array::from_fn(|_| (String::new(), false));

    if current_id.is_none() {
        for (slot, line) in DEFAULT_LINES.iter().enumerate() {
            slots[slot] = ((*line).to_string(), slot == 3);
        }
    } else if state.lyric_lines.is_empty() {
        slots[3] = (
            match lyric_state {
                1 => "正在加载歌词…",
                2 => "歌词加载失败",
                3 => "暂无歌词，请欣赏音乐",
                _ => "",
            }
            .to_string(),
            false,
        );
    } else {
        let center = state.active_lyric.unwrap_or(0) as isize;
        for (slot, item) in slots.iter_mut().enumerate() {
            let index = center + slot as isize - 3;
            if index >= 0 && (index as usize) < state.lyric_lines.len() {
                let line = &state.lyric_lines[index as usize];
                *item = (
                    line.text.clone(),
                    Some(index as usize) == state.active_lyric,
                );
            }
        }
    }

    for (lyric_text, mut text, mut color, mut text_font) in &mut texts {
        let slot = lyric_text.0;
        let (content, is_active) = &slots[slot];
        if text.0 != *content {
            text.0 = content.clone();
        }

        let (new_color, new_font, new_size) = if *is_active {
            (text_primary(), fonts.bold.clone(), 20.0)
        } else if content.is_empty() {
            (Color::NONE, fonts.regular.clone(), 13.5)
        } else if slot == 2 || slot == 4 {
            (text_secondary(), fonts.medium.clone(), 15.0)
        } else {
            (text_hint(), fonts.regular.clone(), 13.5)
        };

        if color.0 != new_color {
            color.0 = new_color;
        }
        let new_font_source: bevy::text::FontSource = new_font.into();
        if text_font.font != new_font_source {
            text_font.font = new_font_source;
        }
        if text_font.font_size != FontSize::Px(new_size) {
            text_font.font_size = FontSize::Px(new_size);
        }
    }

    for (bar, mut background) in &mut bars {
        let is_active = slots[bar.0].1;
        let new_color = if is_active { accent_ice() } else { Color::NONE };
        if background.0 != new_color {
            background.0 = new_color;
        }
    }
}

/// 全屏「正在播放」页的 7 行歌词（当前句固定居中在第 4 行）。
pub fn sync_full_lyrics(
    state: Res<AppState>,
    fonts: Res<UiFonts>,
    mut texts: Query<(&FullLyricText, &mut Text, &mut TextColor, &mut TextFont)>,
    mut bars: Query<(&FullLyricBar, &mut BackgroundColor)>,
    mut last_key: Local<Option<NowPlayingKey>>,
) {
    let current_id = state.current_song().map(|song| song.id);
    let lyric_state: u8 = if current_id.is_none() {
        0
    } else {
        match &state.lyric {
            LoadState::Loading => 1,
            LoadState::Failed(_) => 2,
            LoadState::Loaded(lyric) if lyric.lrc.trim().is_empty() => 3,
            LoadState::Loaded(_) => 4,
            LoadState::Idle => 3,
        }
    };
    let key = NowPlayingKey {
        song_id: current_id,
        active: state.active_lyric,
        line_count: state.lyric_lines.len(),
        lyric_state,
        revision: state.revision,
        entity_count: texts.iter().len(),
    };
    if *last_key == Some(key) {
        return;
    }
    *last_key = Some(key);

    let mut slots: [(String, bool); 7] = std::array::from_fn(|_| (String::new(), false));
    if current_id.is_none() {
        slots[3] = ("在发现页或搜索页开始播放".to_string(), false);
    } else if state.lyric_lines.is_empty() {
        slots[3] = (
            match lyric_state {
                1 => "正在加载歌词…",
                2 => "歌词加载失败",
                3 => "暂无歌词，请欣赏音乐",
                _ => "",
            }
            .to_string(),
            false,
        );
    } else {
        let center = state.active_lyric.unwrap_or(0) as isize;
        for (slot, item) in slots.iter_mut().enumerate() {
            let index = center + slot as isize - 3;
            if index >= 0 && (index as usize) < state.lyric_lines.len() {
                let line = &state.lyric_lines[index as usize];
                *item = (
                    line.text.clone(),
                    Some(index as usize) == state.active_lyric,
                );
            }
        }
    }

    for (marker, mut text, mut color, mut font) in &mut texts {
        let (content, active) = &slots[marker.0];
        if text.0 != *content {
            text.0 = content.clone();
        }

        let (new_color, new_font, new_size) = if *active {
            (text_primary(), fonts.bold.clone(), 21.0)
        } else if content.is_empty() {
            (Color::NONE, fonts.regular.clone(), 13.5)
        } else if marker.0 == 2 || marker.0 == 4 {
            (text_secondary(), fonts.regular.clone(), 15.0)
        } else {
            (text_hint(), fonts.regular.clone(), 13.5)
        };

        if color.0 != new_color {
            color.0 = new_color;
        }
        let new_font_source: bevy::text::FontSource = new_font.into();
        if font.font != new_font_source {
            font.font = new_font_source;
        }
        if font.font_size != FontSize::Px(new_size) {
            font.font_size = FontSize::Px(new_size);
        }
    }

    for (bar, mut background) in &mut bars {
        let new_color = if slots[bar.0].1 {
            accent_ice()
        } else {
            Color::NONE
        };
        if background.0 != new_color {
            background.0 = new_color;
        }
    }
}

/// 同步右侧面板中三个舞台模式按钮的激活态。
pub fn sync_mode_buttons(
    state: Res<AppState>,
    fonts: Res<UiFonts>,
    mut buttons: Query<(&ModeButton, &mut BackgroundColor)>,
    mut labels: Query<(&ModeButtonLabel, &mut TextColor, &mut TextFont)>,
    mut last_mode: Local<Option<StageMode>>,
) {
    if *last_mode == Some(state.stage_mode) {
        return;
    }
    *last_mode = Some(state.stage_mode);

    for (button, mut background) in &mut buttons {
        background.0 = if button.0 == state.stage_mode {
            Color::srgba(0.545, 0.914, 1.0, 0.18)
        } else {
            Color::srgba(1.0, 1.0, 1.0, 0.045)
        };
    }
    for (label, mut color, mut font) in &mut labels {
        let active = label.0 == state.stage_mode;
        color.0 = if active {
            accent_ice()
        } else {
            text_secondary()
        };
        let source: bevy::text::FontSource = if active {
            fonts.bold.clone().into()
        } else {
            fonts.regular.clone().into()
        };
        if font.font != source {
            font.font = source;
        }
    }
}

// ---------------------------------------------------------------------------
// 搜索占位符 / 导航高亮 / Toast
// ---------------------------------------------------------------------------

pub fn sync_search_placeholder(
    input: Query<&EditableText, With<SearchInput>>,
    mut placeholders: Query<&mut Visibility, With<SearchPlaceholder>>,
) {
    let is_empty = input
        .single()
        .map(|editable| editable.value().to_string().trim().is_empty())
        .unwrap_or(true);
    let target = if is_empty {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut placeholders {
        if *visibility != target {
            *visibility = target;
        }
    }
}

pub fn sync_nav(
    state: Res<AppState>,
    mut rows: Query<(&NavRow, &mut BackgroundColor)>,
    mut chips: Query<(&NavChip, &mut BackgroundColor), Without<NavRow>>,
    mut labels: Query<(&NavLabel, &mut TextColor, &mut TextFont)>,
    fonts: Option<Res<UiFonts>>,
    mut last_active: Local<Option<NavTarget>>,
) {
    let active = match state.view {
        View::Discover => NavTarget::Discover,
        View::Search | View::Playlist => NavTarget::Search,
        View::NowPlaying => NavTarget::NowPlaying,
        View::Library => NavTarget::Library,
    };
    if *last_active == Some(active) {
        return;
    }
    *last_active = Some(active);

    for (row, mut background) in &mut rows {
        background.0 = if row.0 == active {
            fill_nav_active()
        } else {
            Color::NONE
        };
    }
    for (chip, mut background) in &mut chips {
        background.0 = if chip.0 == active {
            Color::srgba(0.545, 0.914, 1.0, 0.22)
        } else {
            Color::srgba(1.0, 1.0, 1.0, 0.06)
        };
    }
    for (label, mut color, mut font) in &mut labels {
        let is_active = label.0 == active;
        color.0 = if is_active {
            text_primary()
        } else {
            text_secondary()
        };
        if let Some(fonts) = &fonts {
            let source: bevy::text::FontSource = if is_active {
                fonts.bold.clone().into()
            } else {
                fonts.regular.clone().into()
            };
            if font.font != source {
                font.font = source;
            }
        }
    }
}

pub fn sync_toast(
    state: Res<AppState>,
    mut roots: Query<(&mut Node, &mut BackgroundColor), With<ToastRoot>>,
    mut texts: Query<(&mut Text, &mut TextColor), With<ToastText>>,
) {
    let Ok((mut node, mut background)) = roots.single_mut() else {
        return;
    };
    let Ok((mut text, mut color)) = texts.single_mut() else {
        return;
    };

    match &state.toast {
        Some(toast) => {
            if node.display != Display::Flex {
                node.display = Display::Flex;
            }
            let tone_color = match toast.tone {
                ToastTone::Info => text_primary(),
                ToastTone::Success => accent_ice(),
                ToastTone::Warning => Color::srgb(1.0, 0.78, 0.45),
                ToastTone::Error => accent_coral(),
            };
            background.0 = Color::srgba(0.025, 0.04, 0.09, 0.95);
            if text.0 != toast.message {
                text.0 = toast.message.clone();
            }
            if color.0 != tone_color {
                color.0 = tone_color;
            }
        }
        None => {
            if node.display != Display::None {
                node.display = Display::None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{input::ButtonInput, input_focus::InputFocus};

    fn setup_app() -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<AppState>()
            .init_resource::<InputFocus>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(SourceService::start("http://127.0.0.1:9".to_string()))
            .add_systems(Update, handle_search_input);
        let entity = app
            .world_mut()
            .spawn((SearchInput, EditableText::default()))
            .id();
        (app, entity)
    }

    #[test]
    fn enter_submits_search_when_input_focused() {
        let (mut app, entity) = setup_app();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(entity, FocusCause::Navigated);
        app.world_mut()
            .get_mut::<EditableText>(entity)
            .unwrap()
            .editor
            .set_text("起风了");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);

        app.update();

        let state = app.world().resource::<AppState>();
        assert_eq!(state.view, View::Search);
        assert_eq!(state.search_keyword, "起风了");
        assert!(matches!(state.search, LoadState::Loading));
        assert_eq!(state.search_request_id, 1);
        assert!(app.world().resource::<InputFocus>().get().is_none());
    }

    #[test]
    fn enter_with_blank_keyword_does_not_search() {
        let (mut app, entity) = setup_app();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(entity, FocusCause::Navigated);
        app.world_mut()
            .get_mut::<EditableText>(entity)
            .unwrap()
            .editor
            .set_text("   ");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);

        app.update();

        let state = app.world().resource::<AppState>();
        assert_eq!(state.view, View::Discover);
        assert_eq!(state.search_request_id, 0);
        assert!(matches!(state.search, LoadState::Idle));
    }

    #[test]
    fn enter_is_ignored_when_input_is_not_focused() {
        let (mut app, entity) = setup_app();
        app.world_mut()
            .get_mut::<EditableText>(entity)
            .unwrap()
            .editor
            .set_text("起风了");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);

        app.update();

        let state = app.world().resource::<AppState>();
        assert_eq!(state.view, View::Discover);
        assert_eq!(state.search_request_id, 0);
    }
}
