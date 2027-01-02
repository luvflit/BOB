//! 本地持久化：应用状态（`state.json`）与登录会话（`session.json`）。
//!
//! - 配置目录：`$BOB_CONFIG_DIR`，否则 `dirs::config_dir()/bob`，否则 `~/.config/bob`。
//! - 写入采用“临时文件 + 原子重命名”。
//! - `session.json` 在 Unix 上设置为 `0600`。
//! - 损坏的 `state.json` 会被备份为 `state.json.bak` 并使用默认值。

use std::path::{Path, PathBuf};

use bevy::{app::AppExit, prelude::*};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::source::models::{Account, Song};
use crate::state::{AppState, RECENT_LIMIT, RepeatMode, StageMode};

pub const STATE_VERSION: u32 = 1;
pub const AUTOSAVE_DELAY_SECS: f32 = 0.8;

/// 写入 `state.json` 的可持久化状态。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PersistedState {
    pub version: u32,
    pub volume: f32,
    pub muted: bool,
    pub repeat: RepeatMode,
    pub stage_mode: StageMode,
    pub reduced_motion: bool,
    pub liked: Vec<Song>,
    pub recent: Vec<Song>,
    pub queue: Vec<Song>,
    pub current_index: Option<usize>,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            volume: 0.85,
            muted: false,
            repeat: RepeatMode::All,
            stage_mode: StageMode::Nebula,
            reduced_motion: false,
            liked: Vec::new(),
            recent: Vec::new(),
            queue: Vec::new(),
            current_index: None,
        }
    }
}

impl PersistedState {
    /// 只截取需要持久化的字段（不包含播放进度等高频变化的数据）。
    pub fn from_app(state: &AppState) -> Self {
        Self {
            version: STATE_VERSION,
            volume: state.volume,
            muted: state.muted,
            repeat: state.repeat,
            stage_mode: state.stage_mode,
            reduced_motion: state.reduced_motion,
            liked: state.liked.clone(),
            recent: state.recent.clone(),
            queue: state.queue.clone(),
            current_index: state.current_index,
        }
    }

    /// 恢复到 `AppState`；不自动播放，只恢复界面信息（封面/歌词由启动系统补拉）。
    pub fn apply_to(&self, state: &mut AppState) {
        state.volume = if self.volume.is_finite() {
            self.volume.clamp(0.0, 1.0)
        } else {
            0.85
        };
        state.muted = self.muted;
        state.repeat = self.repeat;
        state.stage_mode = self.stage_mode;
        state.reduced_motion = self.reduced_motion;
        state.liked = self.liked.clone();
        state.recent = self.recent.clone();
        state.recent.truncate(RECENT_LIMIT);
        state.queue = self.queue.clone();
        state.current_index = self
            .current_index
            .filter(|index| *index < state.queue.len());
        state.position_ms = 0;
        state.loading_audio = false;
        state.status = crate::audio::PlaybackStatus::Idle;
        state.duration_ms = state
            .current_index
            .and_then(|index| state.queue.get(index))
            .map(|song| song.duration_ms)
            .unwrap_or(0);
    }
}

/// `session.json`：本地登录会话。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct Session {
    pub cookie: String,
    pub account: Option<Account>,
}

pub fn config_root() -> PathBuf {
    if let Ok(dir) = std::env::var("BOB_CONFIG_DIR")
        && !dir.trim().is_empty()
    {
        return PathBuf::from(dir);
    }
    dirs::config_dir()
        .map(|dir| dir.join("bob"))
        .or_else(|| dirs::home_dir().map(|home| home.join(".config").join("bob")))
        .unwrap_or_else(|| std::env::temp_dir().join("bob-config"))
}

pub fn state_path() -> PathBuf {
    config_root().join("state.json")
}

pub fn session_path() -> PathBuf {
    config_root().join("session.json")
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    serde_json::from_str::<T>(&text).map_err(|error| error.to_string())
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T, private: bool) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text).map_err(|error| error.to_string())?;
    if private {
        set_private_permissions(&tmp)?;
    }
    std::fs::rename(&tmp, path).map_err(|error| error.to_string())?;
    Ok(())
}

fn set_private_permissions(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(path, permissions).map_err(|error| error.to_string())?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

/// 从指定路径读取状态；损坏文件备份为 `.bak` 并返回 `None`。
pub fn load_state_from(path: &Path) -> Option<PersistedState> {
    if !path.exists() {
        return None;
    }
    match read_json::<PersistedState>(path) {
        Ok(state) => Some(state),
        Err(error) => {
            eprintln!("BOB_STATE_LOAD_ERROR {error}");
            let backup = path.with_extension("json.bak");
            let _ = std::fs::rename(path, &backup);
            None
        }
    }
}

pub fn save_state_to(path: &Path, state: &PersistedState) -> Result<(), String> {
    write_json_atomic(path, state, false)
}

pub fn load_state() -> Option<PersistedState> {
    load_state_from(&state_path())
}

pub fn load_session_from(path: &Path) -> Option<Session> {
    read_json::<Session>(path).ok()
}

pub fn save_session_to(path: &Path, session: &Session) -> Result<(), String> {
    write_json_atomic(path, session, true)
}

pub fn clear_session_at(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

pub fn load_session() -> Option<Session> {
    load_session_from(&session_path())
}

pub fn save_session(session: &Session) -> Result<(), String> {
    save_session_to(&session_path(), session)
}

pub fn clear_session() -> Result<(), String> {
    clear_session_at(&session_path())
}

// ---------------------------------------------------------------------------
// Bevy 插件：自动保存
// ---------------------------------------------------------------------------

#[derive(Resource, Debug)]
pub struct Persistence {
    pub last_saved: PersistedState,
    pub pending: Option<PersistedState>,
    pub timer: f32,
    pub state_path: PathBuf,
}

impl Persistence {
    pub fn new(initial: PersistedState) -> Self {
        Self::with_path(initial, state_path())
    }

    pub fn with_path(initial: PersistedState, path: PathBuf) -> Self {
        Self {
            last_saved: initial,
            pending: None,
            timer: 0.0,
            state_path: path,
        }
    }

    /// 立即写入当前状态（如果有变化），返回是否写入成功。
    pub fn flush(&mut self, state: &AppState) -> bool {
        let snapshot = PersistedState::from_app(state);
        if snapshot == self.last_saved {
            self.pending = None;
            return true;
        }
        match save_state_to(&self.state_path, &snapshot) {
            Ok(()) => {
                self.last_saved = snapshot;
                self.pending = None;
                self.timer = 0.0;
                true
            }
            Err(error) => {
                eprintln!("BOB_STATE_SAVE_ERROR {error}");
                false
            }
        }
    }
}

pub struct BobPersistPlugin;

impl Plugin for BobPersistPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, autosave_state.in_set(crate::sets::BobSet::UiSync))
            .add_systems(Last, save_on_exit);
    }
}

/// 状态变化后等待 0.8 秒再落盘，避免拖动音量等连续操作频繁写文件。
pub fn autosave_state(
    state: Res<AppState>,
    time: Res<Time<Real>>,
    mut persistence: ResMut<Persistence>,
) {
    let snapshot = PersistedState::from_app(&state);
    if snapshot == persistence.last_saved {
        persistence.pending = None;
        persistence.timer = 0.0;
        return;
    }
    if persistence.pending.as_ref() != Some(&snapshot) {
        persistence.pending = Some(snapshot);
        persistence.timer = AUTOSAVE_DELAY_SECS;
        return;
    }
    persistence.timer -= time.delta_secs();
    if persistence.timer <= 0.0
        && let Some(pending) = persistence.pending.clone()
    {
        match save_state_to(&persistence.state_path, &pending) {
            Ok(()) => {
                persistence.last_saved = pending;
                persistence.pending = None;
                persistence.timer = 0.0;
            }
            Err(error) => {
                eprintln!("BOB_STATE_SAVE_ERROR {error}");
                persistence.timer = AUTOSAVE_DELAY_SECS;
            }
        }
    }
}

/// 退出前把尚未落盘的变化立即写入。
pub fn save_on_exit(
    state: Res<AppState>,
    mut persistence: ResMut<Persistence>,
    mut exit: MessageReader<AppExit>,
) {
    if exit.read().next().is_some() {
        persistence.flush(&state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::models::Song;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bob-persist-test-{}-{}-{name}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_song(id: u64, name: &str) -> Song {
        Song {
            id,
            name: name.to_string(),
            artists: vec![crate::source::models::Artist {
                id: 1,
                name: "歌手".into(),
            }],
            album: "专辑".into(),
            cover_url: "https://p1.music.126.net/a.jpg".into(),
            duration_ms: 200_000,
            fee: 0,
        }
    }

    #[test]
    fn persisted_state_roundtrip() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("state.json");

        let state = AppState {
            volume: 0.42,
            muted: true,
            repeat: RepeatMode::One,
            stage_mode: StageMode::Vinyl,
            reduced_motion: true,
            liked: vec![sample_song(1, "喜欢")],
            recent: vec![sample_song(2, "最近")],
            queue: vec![sample_song(3, "队列1"), sample_song(4, "队列2")],
            current_index: Some(1),
            ..AppState::default()
        };

        let snapshot = PersistedState::from_app(&state);
        save_state_to(&path, &snapshot).unwrap();
        let loaded = load_state_from(&path).unwrap();
        assert_eq!(loaded, snapshot);

        let mut restored = AppState::default();
        loaded.apply_to(&mut restored);
        assert!((restored.volume - 0.42).abs() < 1e-6);
        assert!(restored.muted);
        assert_eq!(restored.repeat, RepeatMode::One);
        assert_eq!(restored.stage_mode, StageMode::Vinyl);
        assert!(restored.reduced_motion);
        assert_eq!(restored.liked.len(), 1);
        assert_eq!(restored.recent[0].id, 2);
        assert_eq!(restored.queue.len(), 2);
        assert_eq!(restored.current_index, Some(1));
        assert_eq!(restored.current_song().unwrap().id, 4);
        assert_eq!(restored.duration_ms, 200_000);
        assert_eq!(restored.position_ms, 0);
        assert!(!restored.loading_audio);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let dir = temp_dir("partial");
        let path = dir.join("state.json");
        std::fs::write(&path, r#"{"volume":0.5}"#).unwrap();
        let loaded = load_state_from(&path).unwrap();
        assert_eq!(loaded.volume, 0.5);
        assert_eq!(loaded.repeat, RepeatMode::All);
        assert_eq!(loaded.stage_mode, StageMode::Nebula);
        assert_eq!(loaded.version, STATE_VERSION);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_state_is_backed_up() {
        let dir = temp_dir("corrupt");
        let path = dir.join("state.json");
        std::fs::write(&path, "{ this is not json").unwrap();
        assert!(load_state_from(&path).is_none());
        assert!(!path.exists());
        assert!(path.with_extension("json.bak").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn out_of_range_current_index_is_dropped() {
        let persisted = PersistedState {
            queue: vec![sample_song(1, "only")],
            current_index: Some(5),
            ..PersistedState::default()
        };
        let mut state = AppState::default();
        persisted.apply_to(&mut state);
        assert_eq!(state.current_index, None);
        assert_eq!(state.duration_ms, 0);
    }

    #[test]
    fn invalid_volume_is_clamped() {
        let persisted = PersistedState {
            volume: 3.5,
            ..PersistedState::default()
        };
        let mut state = AppState::default();
        persisted.apply_to(&mut state);
        assert_eq!(state.volume, 1.0);

        let persisted = PersistedState {
            volume: f32::NAN,
            ..PersistedState::default()
        };
        let mut state = AppState::default();
        persisted.apply_to(&mut state);
        assert_eq!(state.volume, 0.85);
    }

    #[test]
    fn session_roundtrip_and_private_permissions() {
        let dir = temp_dir("session");
        let path = dir.join("session.json");
        let session = Session {
            cookie: "MUSIC_U=abc; __csrf=def".into(),
            account: Some(Account {
                user_id: 10001,
                nickname: "小波".into(),
                avatar_url: "https://p1.music.126.net/a.jpg".into(),
                vip_type: 11,
            }),
        };
        save_session_to(&path, &session).unwrap();
        assert_eq!(load_session_from(&path).unwrap(), session);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "session file should be 0600, got {mode:o}");
        }

        clear_session_at(&path).unwrap();
        assert!(load_session_from(&path).is_none());
        // 再次清除不报错
        clear_session_at(&path).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn save_on_exit_writes_pending_state() {
        let dir = temp_dir("exit");
        let path = dir.join("state.json");
        let initial = PersistedState::from_app(&AppState::default());
        let state = AppState {
            volume: 0.4,
            ..AppState::default()
        };
        let persistence = Persistence::with_path(initial, path.clone());

        let mut app = App::new();
        app.add_message::<AppExit>()
            .insert_resource(state)
            .insert_resource(persistence)
            .add_systems(Last, save_on_exit);
        app.world_mut().write_message(AppExit::Success);
        app.update();

        let loaded = load_state_from(&path).expect("state should be written on exit");
        assert!((loaded.volume - 0.4).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn persistence_flush_writes_changes() {
        let dir = temp_dir("flush");
        let path = dir.join("state.json");
        let initial = PersistedState::from_app(&AppState::default());
        let mut persistence = Persistence::with_path(initial, path.clone());

        let state = AppState {
            volume: 0.3,
            ..AppState::default()
        };
        assert!(persistence.flush(&state));
        let loaded = load_state_from(&path).unwrap();
        assert!((loaded.volume - 0.3).abs() < 1e-6);
        assert_eq!(persistence.pending, None);

        // 没有变化时再次 flush 不会重写，但返回 true
        assert!(persistence.flush(&state));
        let _ = std::fs::remove_dir_all(dir);
    }
}
