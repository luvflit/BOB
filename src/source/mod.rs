//! 数据源层：网易云官方 REST 客户端 + 后台 worker 服务。
//!
//! UI 通过 [`SourceService::send`] 发送 [`SourceCommand`]，主线程每帧用
//! [`SourceService::drain_events`] 拉取 [`SourceEvent`]。所有网络与磁盘缓存
//! 操作都在独立 Tokio 线程中完成，ECS 系统不做阻塞 IO。

pub mod cache;
pub mod eapi;
pub mod error;
pub mod models;
pub mod netease;

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::Receiver;

use bevy::prelude::Resource;

use crate::source::{
    error::SourceError,
    models::{Account, HomeData, Lyric, Playlist, SearchResult, Song},
    netease::{DEFAULT_BASE_URL, NeteaseClient, QrLoginCode, QrLoginOutcome},
};

#[derive(Clone, Debug)]
pub enum SourceCommand {
    LoadHome,
    SearchSongs {
        request_id: u64,
        keyword: String,
        limit: u32,
        offset: u32,
    },
    SearchPlaylists {
        request_id: u64,
        keyword: String,
        limit: u32,
        offset: u32,
    },
    LoadPlaylist {
        playlist_id: u64,
    },
    /// 解析播放地址并下载到本地缓存。
    PrepareAudio {
        request_id: u64,
        song_id: u64,
    },
    FetchCover {
        url: String,
    },
    LoadLyric {
        song_id: u64,
    },
    /// 批量拉取歌曲详情（用于 `--play-ids` 自动化 / 测试）。
    LoadSongs {
        ids: Vec<u64>,
    },
    /// 获取扫码登录的 unikey。
    QrKey,
    /// 轮询扫码状态。
    QrCheck {
        key: String,
    },
    /// 手动导入 Cookie（扫码被风控拦截时的兜底方案）：设置 Cookie 并立即校验账号。
    ImportCookie {
        cookie: String,
    },
    /// 用当前 Cookie 读取账号资料（同时用于校验持久化的登录态）。
    LoadAccount,
    /// 读取账号的网易云歌单。
    LoadUserPlaylists {
        user_id: u64,
    },
    /// 清除本地 Cookie（不请求网易云）。
    Logout,
}

/// 已下载并缓存到本地的可播放音频。
#[derive(Clone, Debug)]
pub struct PreparedAudio {
    pub path: PathBuf,
    pub bitrate: u32,
    pub trial: bool,
}

#[derive(Debug)]
pub enum SourceEvent {
    HomeLoaded(Result<HomeData, SourceError>),
    SearchLoaded {
        request_id: u64,
        keyword: String,
        result: Result<SearchResult<Song>, SourceError>,
    },
    SearchPlaylistsLoaded {
        request_id: u64,
        keyword: String,
        result: Result<SearchResult<Playlist>, SourceError>,
    },
    PlaylistLoaded {
        playlist_id: u64,
        result: Result<Playlist, SourceError>,
    },
    AudioPrepared {
        request_id: u64,
        song_id: u64,
        result: Result<PreparedAudio, SourceError>,
    },
    CoverLoaded {
        url: String,
        result: Result<Vec<u8>, SourceError>,
    },
    LyricLoaded {
        song_id: u64,
        result: Result<Lyric, SourceError>,
    },
    SongsLoaded(Result<Vec<Song>, SourceError>),
    QrKeyLoaded {
        result: Result<QrLoginCode, SourceError>,
    },
    QrChecked {
        key: String,
        result: Result<QrLoginOutcome, SourceError>,
    },
    /// 手动导入 Cookie 后的校验结果
    CookieImported {
        cookie: String,
        result: Result<Option<Account>, SourceError>,
    },
    AccountLoaded {
        result: Result<Option<Account>, SourceError>,
    },
    UserPlaylistsLoaded {
        result: Result<Vec<Playlist>, SourceError>,
    },
    LoggedOut,
}

#[derive(Resource)]
pub struct SourceService {
    command_tx: tokio::sync::mpsc::UnboundedSender<SourceCommand>,
    event_rx: Mutex<Receiver<SourceEvent>>,
    base_url: String,
}

impl SourceService {
    /// 读取 `BOB_NETEASE_BASE_URL`（测试/代理场景），否则使用官方地址。
    pub fn base_url_from_env() -> String {
        std::env::var("BOB_NETEASE_BASE_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
    }

    #[cfg(test)]
    pub fn start(base_url: String) -> Self {
        Self::start_with_cookie(base_url, String::new())
    }

    /// 启动后台 worker，并注入已持久化的登录 Cookie。
    pub fn start_with_cookie(base_url: String, cookie: String) -> Self {
        let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel::<SourceCommand>();
        let (event_tx, event_rx) = std::sync::mpsc::channel::<SourceEvent>();
        let worker_base_url = base_url.clone();
        let worker_cookie = cookie;

        let spawn_result = std::thread::Builder::new()
            .name("bob-source".to_string())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .thread_name("bob-http")
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        let _ = event_tx.send(SourceEvent::HomeLoaded(Err(SourceError::network(
                            format!("初始化异步运行时失败: {error}"),
                        ))));
                        return;
                    }
                };

                runtime.block_on(async move {
                    let client = match NeteaseClient::new(worker_base_url) {
                        Ok(client) => client.with_cookie(worker_cookie),
                        Err(error) => {
                            while let Some(command) = command_rx.recv().await {
                                let error = error.clone();
                                let _ = event_tx.send(error_for_command(command, error));
                            }
                            return;
                        }
                    };

                    while let Some(command) = command_rx.recv().await {
                        let client = client.clone();
                        let event_tx = event_tx.clone();
                        tokio::spawn(async move {
                            let event = handle_command(&client, command).await;
                            let _ = event_tx.send(event);
                        });
                    }
                });
            });

        if let Err(error) = spawn_result {
            eprintln!("无法启动数据源线程: {error}");
        }

        Self {
            command_tx,
            event_rx: Mutex::new(event_rx),
            base_url,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// 发送命令；如果 worker 已退出则静默忽略（UI 会因超时/错误状态提示）。
    pub fn send(&self, command: SourceCommand) {
        if let Err(error) = self.command_tx.send(command) {
            eprintln!("数据源命令发送失败: {error}");
        }
    }

    pub fn drain_events(&self) -> Vec<SourceEvent> {
        let Ok(receiver) = self.event_rx.lock() else {
            return Vec::new();
        };
        receiver.try_iter().collect()
    }
}

fn error_for_command(command: SourceCommand, error: SourceError) -> SourceEvent {
    match command {
        SourceCommand::LoadHome => SourceEvent::HomeLoaded(Err(error)),
        SourceCommand::SearchSongs {
            request_id,
            keyword,
            ..
        } => SourceEvent::SearchLoaded {
            request_id,
            keyword,
            result: Err(error),
        },
        SourceCommand::SearchPlaylists {
            request_id,
            keyword,
            ..
        } => SourceEvent::SearchPlaylistsLoaded {
            request_id,
            keyword,
            result: Err(error),
        },
        SourceCommand::LoadPlaylist { playlist_id } => SourceEvent::PlaylistLoaded {
            playlist_id,
            result: Err(error),
        },
        SourceCommand::PrepareAudio {
            request_id,
            song_id,
        } => SourceEvent::AudioPrepared {
            request_id,
            song_id,
            result: Err(error),
        },
        SourceCommand::FetchCover { url } => SourceEvent::CoverLoaded {
            url,
            result: Err(error),
        },
        SourceCommand::LoadLyric { song_id } => SourceEvent::LyricLoaded {
            song_id,
            result: Err(error),
        },
        SourceCommand::LoadSongs { .. } => SourceEvent::SongsLoaded(Err(error)),
        SourceCommand::QrKey => SourceEvent::QrKeyLoaded { result: Err(error) },
        SourceCommand::QrCheck { key } => SourceEvent::QrChecked {
            key,
            result: Err(error),
        },
        SourceCommand::ImportCookie { cookie } => SourceEvent::CookieImported {
            cookie,
            result: Err(error),
        },
        SourceCommand::LoadAccount => SourceEvent::AccountLoaded { result: Err(error) },
        SourceCommand::LoadUserPlaylists { .. } => {
            SourceEvent::UserPlaylistsLoaded { result: Err(error) }
        }
        SourceCommand::Logout => SourceEvent::LoggedOut,
    }
}

async fn handle_command(client: &NeteaseClient, command: SourceCommand) -> SourceEvent {
    match command {
        SourceCommand::LoadHome => SourceEvent::HomeLoaded(client.home().await),
        SourceCommand::SearchSongs {
            request_id,
            keyword,
            limit,
            offset,
        } => {
            let result = client.search_songs(&keyword, limit, offset).await;
            SourceEvent::SearchLoaded {
                request_id,
                keyword,
                result,
            }
        }
        SourceCommand::SearchPlaylists {
            request_id,
            keyword,
            limit,
            offset,
        } => {
            let result = client.search_playlists(&keyword, limit, offset).await;
            SourceEvent::SearchPlaylistsLoaded {
                request_id,
                keyword,
                result,
            }
        }
        SourceCommand::LoadPlaylist { playlist_id } => SourceEvent::PlaylistLoaded {
            playlist_id,
            result: client.playlist_detail(playlist_id).await,
        },
        SourceCommand::PrepareAudio {
            request_id,
            song_id,
        } => {
            let result = match client.playable_url(song_id).await {
                Ok(playable) => {
                    let bitrate = playable.bitrate;
                    let trial = playable.trial;
                    cache::ensure_audio(client.http(), &playable.url, song_id)
                        .await
                        .map(|path| PreparedAudio {
                            path,
                            bitrate,
                            trial,
                        })
                }
                Err(error) => Err(error),
            };
            SourceEvent::AudioPrepared {
                request_id,
                song_id,
                result,
            }
        }
        SourceCommand::FetchCover { url } => {
            let result = if url.trim().is_empty() {
                Err(SourceError::parse("封面地址为空"))
            } else {
                cache::ensure_cover(client.http(), &url).await
            };
            SourceEvent::CoverLoaded { url, result }
        }
        SourceCommand::LoadLyric { song_id } => SourceEvent::LyricLoaded {
            song_id,
            result: client.lyric(song_id).await,
        },
        SourceCommand::LoadSongs { ids } => {
            SourceEvent::SongsLoaded(client.song_details(&ids).await)
        }
        SourceCommand::QrKey => SourceEvent::QrKeyLoaded {
            result: client.qr_key().await,
        },
        SourceCommand::QrCheck { key } => {
            let result = client.qr_check(&key).await;
            SourceEvent::QrChecked { key, result }
        }
        SourceCommand::ImportCookie { cookie } => {
            client.set_cookie(cookie.clone());
            let result = client.account().await;
            if !matches!(result, Ok(Some(_))) {
                // 校验失败时不保留无效 Cookie，避免污染后续请求。
                client.clear_cookie();
            }
            SourceEvent::CookieImported { cookie, result }
        }
        SourceCommand::LoadAccount => SourceEvent::AccountLoaded {
            result: client.account().await,
        },
        SourceCommand::LoadUserPlaylists { user_id } => SourceEvent::UserPlaylistsLoaded {
            result: client.user_playlists(user_id).await,
        },
        SourceCommand::Logout => {
            client.clear_cookie();
            SourceEvent::LoggedOut
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::error::SourceErrorKind;

    #[test]
    fn error_for_command_keeps_request_identity() {
        let event = error_for_command(
            SourceCommand::SearchSongs {
                request_id: 7,
                keyword: "起风了".into(),
                limit: 10,
                offset: 0,
            },
            SourceError::network("boom"),
        );
        match event {
            SourceEvent::SearchLoaded {
                request_id,
                keyword,
                result,
            } => {
                assert_eq!(request_id, 7);
                assert_eq!(keyword, "起风了");
                assert_eq!(result.unwrap_err().kind, SourceErrorKind::Network);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[tokio::test]
    async fn import_cookie_command_validates_account() {
        use std::time::Duration;
        use wiremock::matchers::{header, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/w/nuser/account/get"))
            .and(header("cookie", "os=pc; appver=8.10.35; MUSIC_U=manual-cookie"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"code":200,"account":{"id":1},"profile":{"userId":1,"nickname":"小波","avatarUrl":"","vipType":0}}"#,
            ))
            .mount(&server)
            .await;

        let service = SourceService::start(server.uri());
        service.send(SourceCommand::ImportCookie {
            cookie: "MUSIC_U=manual-cookie".to_string(),
        });

        let mut imported = None;
        for _ in 0..150 {
            for event in service.drain_events() {
                if let SourceEvent::CookieImported { cookie, result } = event {
                    imported = Some((cookie, result));
                }
            }
            if imported.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        let (cookie, result) = imported.expect("CookieImported event");
        assert_eq!(cookie, "MUSIC_U=manual-cookie");
        let account = result.unwrap().unwrap();
        assert_eq!(account.user_id, 1);
        assert_eq!(account.nickname, "小波");
    }

    #[test]
    fn error_for_audio_keeps_request_id() {
        let event = error_for_command(
            SourceCommand::PrepareAudio {
                request_id: 3,
                song_id: 42,
            },
            SourceError::unavailable("版权受限，暂时无法播放"),
        );
        match event {
            SourceEvent::AudioPrepared {
                request_id,
                song_id,
                result,
            } => {
                assert_eq!(request_id, 3);
                assert_eq!(song_id, 42);
                assert_eq!(result.unwrap_err().kind, SourceErrorKind::Unavailable);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
