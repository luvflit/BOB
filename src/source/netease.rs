//! 网易云音乐官方 REST 接口客户端。
//!
//! 直接请求 `https://music.163.com/api/...`，纯 Rust `reqwest` 实现。
//! 所有解析逻辑集中在这里，接口结构变化时只需调整本文件。
//!
//! 已实测接口（2027-01-02）：
//! - `GET /api/search/get/web? s type limit offset`
//! - `GET /api/song/detail?ids=[...]`
//! - `GET /api/song/enhance/player/url/v1?ids=[id]&level=exhigh&encodeType=mp3`
//! - `GET /api/song/enhance/player/url?ids=[id]&br=320000`（回退）
//! - `GET /api/song/lyric?id=&lv=1&tv=-1&kv=1`
//! - `GET /api/personalized/newsong?limit=`
//! - `GET /api/personalized/playlist?limit=`
//! - `GET /api/playlist/detail?id=`

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::header::{COOKIE, HeaderMap, REFERER, SET_COOKIE, USER_AGENT};
use serde_json::{Value, json};

use crate::source::cache;
use crate::source::error::{SourceError, SourceErrorKind};
use crate::source::models::{
    Account, Artist, HomeData, Lyric, PlayableUrl, Playlist, SearchResult, Song,
};

pub const DEFAULT_BASE_URL: &str = "https://music.163.com";

/// 扫码登录轮询结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QrLoginOutcome {
    /// 800：二维码已过期
    Expired,
    /// 801：等待扫码
    Waiting,
    /// 802：已扫码，等待手机确认
    Scanned,
    /// 803：登录成功，携带合并后的 Cookie 字符串
    Confirmed { cookie: String },
}

/// 二维码登录码：`key` 用于轮询，`url` 是二维码内容（带新版 `chainId`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrLoginCode {
    pub key: String,
    pub url: String,
}

#[derive(Clone)]
pub struct NeteaseClient {
    http: reqwest::Client,
    base_url: String,
    /// EAPI 客户端通道地址（官方为 interfacepc.music.163.com；测试时指向 mock）
    eapi_base_url: String,
    cookie: Arc<RwLock<String>>,
    /// 匿名设备指纹（EAPI 登录通道的 `deviceId` 头）
    device_id: String,
    /// 服务端下发的 NMTID（EAPI 请求会回传）
    nmtid: Arc<RwLock<String>>,
}

impl NeteaseClient {
    pub fn new(base_url: impl Into<String>) -> Result<Self, SourceError> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .user_agent(cache::DEFAULT_USER_AGENT)
            .build()
            .map_err(|error| SourceError::network(format!("初始化 HTTP 客户端失败: {error}")))?;
        let base_url = base_url.into().trim_end_matches('/').to_string();
        let eapi_base_url = if base_url == DEFAULT_BASE_URL {
            "https://interfacepc.music.163.com".to_string()
        } else {
            // 测试 / 代理场景：EAPI 通道使用与 base_url 相同的地址。
            base_url.clone()
        };
        Ok(Self {
            http,
            base_url,
            eapi_base_url,
            cookie: Arc::new(RwLock::new(String::new())),
            device_id: generate_device_id(),
            nmtid: Arc::new(RwLock::new(String::new())),
        })
    }

    pub fn cookie(&self) -> String {
        self.cookie.read().map(|c| c.clone()).unwrap_or_default()
    }

    /// 普通 API 请求使用的 Cookie：登录后自动补充 `os=pc; appver=...`，
    /// 让网易云把请求识别为桌面客户端，从而正确识别会员与音质。
    fn auth_cookie(&self) -> String {
        let cookie = self.cookie();
        if cookie.trim().is_empty() {
            return String::new();
        }
        if cookie.split(';').any(|part| part.trim().starts_with("os=")) {
            cookie
        } else {
            format!("os=pc; appver=8.10.35; {cookie}")
        }
    }

    pub fn set_cookie(&self, cookie: impl Into<String>) {
        if let Ok(mut guard) = self.cookie.write() {
            *guard = cookie.into();
        }
    }

    pub fn clear_cookie(&self) {
        self.set_cookie(String::new());
    }

    pub fn with_cookie(self, cookie: impl Into<String>) -> Self {
        self.set_cookie(cookie);
        self
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    async fn post_form(
        &self,
        path: &str,
        form: &[(&str, String)],
    ) -> Result<(Value, HeaderMap), SourceError> {
        let url = format!("{}{}", self.base_url, path);
        let mut request = self
            .http
            .post(&url)
            .form(form)
            .header(USER_AGENT, cache::DEFAULT_USER_AGENT)
            .header(REFERER, cache::REFERER);
        let cookie = self.auth_cookie();
        if !cookie.is_empty() {
            request = request.header(COOKIE, cookie);
        }
        let response = request
            .send()
            .await
            .map_err(|error| SourceError::network(format!("请求 {path} 失败: {error}")))?;
        let status = response.status();
        let headers = response.headers().clone();
        if !status.is_success() {
            if matches!(status.as_u16(), 403 | 429 | 503) {
                return Err(SourceError::risk_control(format!(
                    "{path} 返回 HTTP {status}"
                )));
            }
            return Err(SourceError::upstream(format!("{path} 返回 HTTP {status}")));
        }
        let text = response
            .text()
            .await
            .map_err(|error| SourceError::network(format!("读取 {path} 响应失败: {error}")))?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| SourceError::parse(format!("{path} 响应不是合法 JSON: {error}")))?;
        Ok((value, headers))
    }

    async fn get_json(&self, path: &str, query: &[(&str, String)]) -> Result<Value, SourceError> {
        let url = format!("{}{}", self.base_url, path);
        let mut request = self
            .http
            .get(&url)
            .query(query)
            .header(USER_AGENT, cache::DEFAULT_USER_AGENT)
            .header(REFERER, cache::REFERER);

        let cookie = self.auth_cookie();
        if !cookie.is_empty() {
            request = request.header(COOKIE, cookie);
        }

        let response = request
            .send()
            .await
            .map_err(|error| SourceError::network(format!("请求 {path} 失败: {error}")))?;

        let status = response.status();
        if !status.is_success() {
            return Err(SourceError::upstream(format!("{path} 返回 HTTP {status}")));
        }

        let value: Value = response
            .json()
            .await
            .map_err(|error| SourceError::parse(format!("{path} 响应不是合法 JSON: {error}")))?;

        check_upstream_code(&value, path)?;
        Ok(value)
    }

    /// 搜索歌曲。搜索接口本身不返回专辑封面，因此再用 `/api/song/detail` 补全。
    pub async fn search_songs(
        &self,
        keyword: &str,
        limit: u32,
        offset: u32,
    ) -> Result<SearchResult<Song>, SourceError> {
        let value = self
            .get_json(
                "/api/search/get/web",
                &[
                    ("s", keyword.to_string()),
                    ("type", "1".to_string()),
                    ("limit", limit.max(1).to_string()),
                    ("offset", offset.to_string()),
                ],
            )
            .await?;

        let result = value
            .get("result")
            .ok_or_else(|| SourceError::parse("搜索响应缺少 result"))?;
        let raw_songs = result
            .get("songs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let total = result
            .get("songCount")
            .map(parse_u64)
            .unwrap_or(raw_songs.len() as u64);

        let ids: Vec<u64> = raw_songs
            .iter()
            .filter_map(|song| song.get("id").and_then(Value::as_u64))
            .collect();

        let details = self.song_details(&ids).await.unwrap_or_default();
        let by_id: HashMap<u64, Song> = details.into_iter().map(|song| (song.id, song)).collect();

        let items = raw_songs
            .iter()
            .filter_map(|raw| {
                let id = raw.get("id").and_then(Value::as_u64)?;
                by_id.get(&id).cloned().or_else(|| parse_song(raw))
            })
            .collect();

        Ok(SearchResult { items, total })
    }

    /// 批量获取歌曲详情（含专辑封面、时长）。
    pub async fn song_details(&self, ids: &[u64]) -> Result<Vec<Song>, SourceError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids_param = format!(
            "[{}]",
            ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",")
        );
        let value = self
            .get_json("/api/song/detail", &[("ids", ids_param)])
            .await?;
        let raw = value
            .get("songs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let parsed: Vec<Song> = raw.iter().filter_map(parse_song).collect();
        let mut by_id: HashMap<u64, Song> =
            parsed.into_iter().map(|song| (song.id, song)).collect();
        let mut ordered = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(song) = by_id.remove(id) {
                ordered.push(song);
            }
        }
        Ok(ordered)
    }

    /// 搜索歌单。
    pub async fn search_playlists(
        &self,
        keyword: &str,
        limit: u32,
        offset: u32,
    ) -> Result<SearchResult<Playlist>, SourceError> {
        let value = self
            .get_json(
                "/api/search/get/web",
                &[
                    ("s", keyword.to_string()),
                    ("type", "1000".to_string()),
                    ("limit", limit.max(1).to_string()),
                    ("offset", offset.to_string()),
                ],
            )
            .await?;

        let result = value
            .get("result")
            .ok_or_else(|| SourceError::parse("歌单搜索响应缺少 result"))?;
        let raw = result
            .get("playlists")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let total = result
            .get("playlistCount")
            .map(parse_u64)
            .unwrap_or(raw.len() as u64);
        let items = raw.iter().filter_map(parse_playlist_summary).collect();
        Ok(SearchResult { items, total })
    }

    /// 发现页数据：新歌速递 + 推荐歌单。
    pub async fn home(&self) -> Result<HomeData, SourceError> {
        let newsong_query = [("limit", "10".to_string())];
        let playlist_query = [("limit", "8".to_string())];
        let (new_song_value, playlist_value) = tokio::try_join!(
            self.get_json("/api/personalized/newsong", &newsong_query),
            self.get_json("/api/personalized/playlist", &playlist_query),
        )?;

        let raw_new = new_song_value
            .get("result")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let ids: Vec<u64> = raw_new
            .iter()
            .filter_map(|item| {
                item.get("song")
                    .and_then(|song| song.get("id"))
                    .or_else(|| item.get("id"))
                    .and_then(Value::as_u64)
            })
            .collect();

        let details = self.song_details(&ids).await.unwrap_or_default();
        let by_id: HashMap<u64, Song> = details.into_iter().map(|song| (song.id, song)).collect();
        let mut new_songs = Vec::with_capacity(ids.len());
        for (id, raw) in ids.iter().zip(raw_new.iter()) {
            if let Some(song) = by_id.get(id).cloned() {
                new_songs.push(song);
            } else if let Some(song) = raw.get("song").and_then(parse_song) {
                new_songs.push(song);
            }
        }

        let raw_playlists = playlist_value
            .get("result")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let playlists = raw_playlists
            .iter()
            .filter_map(parse_playlist_summary)
            .collect();

        Ok(HomeData {
            new_songs,
            playlists,
        })
    }

    /// 歌单详情（含曲目）。
    ///
    /// 官方直连接口返回 `{ "result": { ...playlist... } }`；兼容
    /// `{ "result": { "playlist": { ... } } }` 的形态。
    pub async fn playlist_detail(&self, playlist_id: u64) -> Result<Playlist, SourceError> {
        let value = self
            .get_json("/api/playlist/detail", &[("id", playlist_id.to_string())])
            .await?;
        let result = value
            .get("result")
            .ok_or_else(|| SourceError::parse("歌单详情缺少 result"))?;
        let playlist_value = result.get("playlist").unwrap_or(result);

        let mut playlist = parse_playlist_summary(playlist_value)
            .ok_or_else(|| SourceError::parse("歌单详情缺少必要字段"))?;

        let tracks = playlist_value
            .get("tracks")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        playlist.tracks = tracks.iter().filter_map(parse_song).collect();
        if playlist.track_count == 0 {
            playlist.track_count = playlist.tracks.len() as u64;
        }
        Ok(playlist)
    }

    /// 歌词（原文 + 翻译）。
    pub async fn lyric(&self, song_id: u64) -> Result<Lyric, SourceError> {
        let value = self
            .get_json(
                "/api/song/lyric",
                &[
                    ("id", song_id.to_string()),
                    ("lv", "1".to_string()),
                    ("tv", "-1".to_string()),
                    ("kv", "1".to_string()),
                ],
            )
            .await?;
        let lrc = value
            .get("lrc")
            .and_then(|lrc| lrc.get("lyric"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let translation = value
            .get("tlyric")
            .and_then(|lrc| lrc.get("lyric"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Ok(Lyric { lrc, translation })
    }

    /// 获取可播放地址。
    ///
    /// 优先 `/enhance/player/url/v1`（`exhigh`，320kbps MP3），失败则回退
    /// `/enhance/player/url`（`br=320000`）。无地址时返回 `Unavailable`。
    pub async fn playable_url(&self, song_id: u64) -> Result<PlayableUrl, SourceError> {
        let ids = format!("[{song_id}]");
        let mut last_error: Option<SourceError> = None;

        match self
            .get_json(
                "/api/song/enhance/player/url/v1",
                &[
                    ("ids", ids.clone()),
                    ("level", "exhigh".to_string()),
                    ("encodeType", "mp3".to_string()),
                ],
            )
            .await
        {
            Ok(value) => {
                if let Some(found) = parse_playable_item(song_id, &value) {
                    return Ok(found);
                }
            }
            Err(error) => last_error = Some(error),
        }

        match self
            .get_json(
                "/api/song/enhance/player/url",
                &[("ids", ids), ("br", "320000".to_string())],
            )
            .await
        {
            Ok(value) => {
                if let Some(found) = parse_playable_item(song_id, &value) {
                    return Ok(found);
                }
            }
            Err(error) => last_error = Some(error),
        }

        if let Some(error) = last_error {
            return Err(error);
        }
        Err(SourceError::unavailable("版权受限，暂时无法播放"))
    }

    // -----------------------------------------------------------------------
    // 扫码登录与账号
    // -----------------------------------------------------------------------

    /// 获取扫码登录码。
    ///
    /// 优先使用新版 EAPI 客户端通道（`interfacepc.music.163.com/eapi/...`，
    /// 带完整客户端指纹），失败时回退到旧版 `music.163.com/api/...` 表单接口。
    /// 两条通道都不可用时，如果其中任意一条返回风控码（-462/-460/8810/8821 等），
    /// 优先返回 [`SourceErrorKind::RiskControl`] 以便界面给出明确指引。
    pub async fn qr_key(&self) -> Result<QrLoginCode, SourceError> {
        match self.qr_key_eapi().await {
            Ok(code) => Ok(code),
            Err(primary_error) => match self.qr_key_legacy().await {
                Ok(code) => Ok(code),
                Err(legacy_error) => Err(combine_login_errors(primary_error, legacy_error)),
            },
        }
    }

    async fn qr_key_eapi(&self) -> Result<QrLoginCode, SourceError> {
        let (value, _headers) = self
            .eapi_post("/api/login/qrcode/unikey", json!({ "type": 3 }))
            .await?;
        let key = parse_qr_key_response(&value)?;
        Ok(self.qr_code_for_key(key))
    }

    async fn qr_key_legacy(&self) -> Result<QrLoginCode, SourceError> {
        let form = [("type", "3".to_string())];
        let (value, _headers) = self.post_form("/api/login/qrcode/unikey", &form).await?;
        let key = parse_qr_key_response(&value)?;
        Ok(self.qr_code_for_key(key))
    }

    fn qr_code_for_key(&self, key: String) -> QrLoginCode {
        let url = self.qr_login_url(&key);
        QrLoginCode { key, url }
    }

    /// 生成二维码 URL。新版登录会带上 `chainId`（`v1_<device>_web_login_<ms>`）。
    pub fn qr_login_url(&self, key: &str) -> String {
        let now_ms = now_millis();
        let random = now_ms % 1_000_000;
        format!(
            "https://music.163.com/login?codekey={key}&chainId=v1_unknown-{random}_web_login_{now_ms}"
        )
    }

    /// 轮询二维码状态；803 时合并 `Set-Cookie` 与响应体中的 Cookie 并写回客户端。
    ///
    /// 同样优先 EAPI 客户端通道，失败时回退旧 API 通道。
    pub async fn qr_check(&self, key: &str) -> Result<QrLoginOutcome, SourceError> {
        if key.trim().is_empty() {
            return Err(SourceError::parse("二维码 key 为空"));
        }
        match self.qr_check_eapi(key).await {
            Ok(outcome) => Ok(outcome),
            Err(primary_error) => match self.qr_check_legacy(key).await {
                Ok(outcome) => Ok(outcome),
                Err(legacy_error) => Err(combine_login_errors(primary_error, legacy_error)),
            },
        }
    }

    async fn qr_check_eapi(&self, key: &str) -> Result<QrLoginOutcome, SourceError> {
        let (value, headers) = self
            .eapi_post(
                "/api/login/qrcode/client/login",
                json!({ "key": key, "type": 3 }),
            )
            .await?;
        let outcome = parse_qr_check_response(&value, &headers)?;
        if let QrLoginOutcome::Confirmed { cookie } = &outcome {
            self.set_cookie(cookie.clone());
        }
        Ok(outcome)
    }

    async fn qr_check_legacy(&self, key: &str) -> Result<QrLoginOutcome, SourceError> {
        let form = [("key", key.to_string()), ("type", "3".to_string())];
        let (value, headers) = self
            .post_form("/api/login/qrcode/client/login", &form)
            .await?;
        let outcome = parse_qr_check_response(&value, &headers)?;
        if let QrLoginOutcome::Confirmed { cookie } = &outcome {
            self.set_cookie(cookie.clone());
        }
        Ok(outcome)
    }

    /// 通过 EAPI 客户端通道发送登录相关请求。
    async fn eapi_post(
        &self,
        path: &str,
        mut data: Value,
    ) -> Result<(Value, HeaderMap), SourceError> {
        let now_ms = now_millis();
        let csrf = cookie_value(&self.cookie(), "__csrf").unwrap_or_default();
        let nmtid = self
            .nmtid
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let request_id = format!(
            "{now_ms}_{:04}",
            now_ms.wrapping_add(u64::from(std::process::id())) % 10_000
        );

        let mut header = serde_json::Map::new();
        header.insert(
            "osver".to_string(),
            json!("Microsoft-Windows-10-Professional-build-19045-64bit"),
        );
        header.insert("deviceId".to_string(), json!(self.device_id));
        header.insert("os".to_string(), json!("pc"));
        header.insert("appver".to_string(), json!("3.1.17.204416"));
        header.insert("versioncode".to_string(), json!("140"));
        header.insert("mobilename".to_string(), json!(""));
        header.insert("buildver".to_string(), json!((now_ms / 1000).to_string()));
        header.insert("resolution".to_string(), json!("1920x1080"));
        header.insert("__csrf".to_string(), json!(csrf));
        header.insert("channel".to_string(), json!("netease"));
        header.insert("requestId".to_string(), json!(request_id));
        if !nmtid.is_empty() {
            header.insert("NMTID".to_string(), json!(nmtid));
        }

        // 与官方客户端一致：Cookie 里回传 header 字段（URL 编码）。
        // 注意：登录二维码请求不携带旧的 MUSIC_U，避免触发风控。
        let cookie_header = header
            .iter()
            .map(|(name, value)| {
                format!(
                    "{}={}",
                    encode_uri_component(name),
                    encode_uri_component(value.as_str().unwrap_or(""))
                )
            })
            .collect::<Vec<_>>()
            .join("; ");

        data["header"] = Value::Object(header);
        data["e_r"] = Value::Bool(false);
        let text = serde_json::to_string(&data)
            .map_err(|error| SourceError::parse(format!("序列化 EAPI 请求失败: {error}")))?;
        let params = crate::source::eapi::eapi_params(path, &text);
        let url = format!(
            "{}/eapi{}",
            self.eapi_base_url,
            path.trim_start_matches("/api")
        );

        let response = self
            .http
            .post(&url)
            .form(&[("params", params)])
            .header(
                USER_AGENT,
                "NeteaseMusic 9.0.90/5038 (iPhone; iOS 16.2; zh_CN)",
            )
            .header(REFERER, cache::REFERER)
            .header(COOKIE, cookie_header)
            .send()
            .await
            .map_err(|error| SourceError::network(format!("EAPI {path} 请求失败: {error}")))?;

        let status = response.status();
        let headers = response.headers().clone();
        if !status.is_success() {
            if matches!(status.as_u16(), 403 | 429 | 503) {
                return Err(SourceError::risk_control(format!(
                    "EAPI {path} 返回 HTTP {status}"
                )));
            }
            return Err(SourceError::upstream(format!(
                "EAPI {path} 返回 HTTP {status}"
            )));
        }
        let body = response
            .text()
            .await
            .map_err(|error| SourceError::network(format!("读取 EAPI {path} 响应失败: {error}")))?;
        let value: Value = serde_json::from_str(&body).map_err(|error| {
            SourceError::parse(format!("EAPI {path} 响应不是合法 JSON: {error}"))
        })?;

        // 记录服务端下发的 NMTID，后续 EAPI 请求回传。
        for set_cookie in headers.get_all(SET_COOKIE) {
            if let Ok(raw) = set_cookie.to_str()
                && let Some(value) = cookie_value(raw, "NMTID")
                && let Ok(mut guard) = self.nmtid.write()
            {
                *guard = value;
            }
        }

        Ok((value, headers))
    }

    /// 读取当前 Cookie 对应的账号资料；未登录 / 登录失效返回 `None`。
    pub async fn account(&self) -> Result<Option<Account>, SourceError> {
        let value = self.get_json("/api/w/nuser/account/get", &[]).await?;
        let account = value.get("account").filter(|item| !item.is_null());
        let profile = value.get("profile").filter(|item| !item.is_null());
        if account.is_none() && profile.is_none() {
            return Ok(None);
        }

        let user_id = profile
            .and_then(|item| item.get("userId"))
            .map(parse_u64)
            .filter(|id| *id > 0)
            .or_else(|| account.and_then(|item| item.get("id")).map(parse_u64))
            .unwrap_or(0);
        if user_id == 0 {
            return Ok(None);
        }

        let nickname = profile
            .and_then(|item| item.get("nickname"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let avatar_url = profile
            .and_then(|item| item.get("avatarUrl"))
            .and_then(Value::as_str)
            .map(normalize_image_url)
            .unwrap_or_default();
        let vip_type = profile
            .and_then(|item| item.get("vipType"))
            .map(parse_u64)
            .unwrap_or(0) as u32;

        Ok(Some(Account {
            user_id,
            nickname,
            avatar_url,
            vip_type,
        }))
    }

    /// 当前登录用户的歌单列表。
    pub async fn user_playlists(&self, user_id: u64) -> Result<Vec<Playlist>, SourceError> {
        let value = self
            .get_json(
                "/api/user/playlist",
                &[
                    ("uid", user_id.to_string()),
                    ("limit", "30".to_string()),
                    ("offset", "0".to_string()),
                ],
            )
            .await?;
        let raw = value
            .get("playlist")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(raw.iter().filter_map(parse_playlist_summary).collect())
    }
}

// ---------------------------------------------------------------------------
// 登录 Cookie 解析
// ---------------------------------------------------------------------------

const COOKIE_ATTRIBUTES: [&str; 9] = [
    "max-age",
    "expires",
    "path",
    "domain",
    "secure",
    "httponly",
    "samesite",
    "priority",
    "partitioned",
];

fn push_cookie_pair(pairs: &mut Vec<(String, String)>, raw: &str) {
    let Some((name, value)) = raw.split_once('=') else {
        return;
    };
    let name = name.trim();
    let value = value.trim();
    if name.is_empty()
        || value.is_empty()
        || COOKIE_ATTRIBUTES.contains(&name.to_ascii_lowercase().as_str())
    {
        return;
    }
    if let Some(existing) = pairs.iter_mut().find(|(key, _)| key == name) {
        existing.1 = value.to_string();
    } else {
        pairs.push((name.to_string(), value.to_string()));
    }
}

fn push_cookie_string(pairs: &mut Vec<(String, String)>, cookie: &str) {
    for part in cookie.split(';') {
        push_cookie_pair(pairs, part);
    }
}

/// 合并响应头 `Set-Cookie` 与响应体里的 `cookie` 字段，输出 `name=value; ...`。
pub fn merge_login_cookies(headers: &HeaderMap, body_cookie: Option<&str>) -> String {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for header in headers.get_all(SET_COOKIE) {
        if let Ok(raw) = header.to_str() {
            // 每条 Set-Cookie 只取第一个 name=value，其余是属性。
            if let Some(first) = raw.split(';').next() {
                push_cookie_pair(&mut pairs, first);
            }
        }
    }
    if let Some(body) = body_cookie {
        push_cookie_string(&mut pairs, body);
    }
    pairs
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// 从 `name=value; ...` 字符串中取某个 Cookie 的值。
pub fn cookie_value(cookie: &str, name: &str) -> Option<String> {
    for part in cookie.split(';') {
        if let Some((key, value)) = part.trim().split_once('=')
            && key.trim() == name
        {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// 生成 52 位十六进制匿名设备指纹（EAPI `deviceId`）。
fn generate_device_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0x1234_5678_9abc_def0);
    let mut x = nanos ^ (u64::from(std::process::id()) << 32) ^ 0x9E37_79B9_7F4A_7C15;
    let mut out = String::with_capacity(52);
    for _ in 0..52 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let digit = (x % 16) as u32;
        if let Some(ch) = char::from_digit(digit, 16) {
            out.push(ch.to_ascii_uppercase());
        }
    }
    out
}

/// 等价于 JS 的 `encodeURIComponent`（用于 EAPI Cookie 头）。
fn encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let ch = byte as char;
        if ch.is_ascii_alphanumeric()
            || matches!(ch, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')')
        {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// 网易云登录风控业务码。
pub fn is_risk_control_code(code: i64) -> bool {
    matches!(code, -462 | -461 | -460 | 450 | 460 | 8810 | 8821)
}

/// 两条登录通道都失败时的错误选择：优先保留风控错误。
fn combine_login_errors(primary: SourceError, legacy: SourceError) -> SourceError {
    if primary.kind == SourceErrorKind::RiskControl {
        primary
    } else if legacy.kind == SourceErrorKind::RiskControl
        || primary.kind == SourceErrorKind::Network
    {
        legacy
    } else {
        primary
    }
}

/// 解析 `/api/login/qrcode/unikey` 的响应（兼容 `{unikey}` 与 `{data:{unikey}}`）。
pub fn parse_qr_key_response(value: &Value) -> Result<String, SourceError> {
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(-1);
    let message = value.get("message").and_then(Value::as_str).unwrap_or("");
    if is_risk_control_code(code) {
        return Err(SourceError::risk_control(format!(
            "获取二维码触发网易云风控 code={code} {message}"
        )));
    }
    if code != 200 {
        return Err(SourceError::upstream(format!(
            "获取二维码失败 code={code} {message}"
        )));
    }
    let key = value
        .get("unikey")
        .or_else(|| value.get("data").and_then(|data| data.get("unikey")))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if key.is_empty() {
        return Err(SourceError::parse("二维码 key 响应缺少 unikey"));
    }
    Ok(key)
}

/// 解析 `/api/login/qrcode/client/login` 的响应。
///
/// 800 过期、801 等待、802 已扫码、803 成功；命中风控码返回 `RiskControl`。
pub fn parse_qr_check_response(
    value: &Value,
    headers: &HeaderMap,
) -> Result<QrLoginOutcome, SourceError> {
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(-1);
    let message = value.get("message").and_then(Value::as_str).unwrap_or("");
    match code {
        800 => Ok(QrLoginOutcome::Expired),
        801 => Ok(QrLoginOutcome::Waiting),
        802 => Ok(QrLoginOutcome::Scanned),
        803 => {
            let cookie = merge_login_cookies(headers, value.get("cookie").and_then(Value::as_str));
            if cookie.is_empty() {
                return Err(SourceError::upstream("登录成功但网易云未返回 Cookie"));
            }
            Ok(QrLoginOutcome::Confirmed { cookie })
        }
        other if is_risk_control_code(other) => Err(SourceError::risk_control(format!(
            "二维码登录触发网易云风控 code={other} {message}"
        ))),
        other => Err(SourceError::upstream(format!(
            "二维码状态异常 code={other} {message}"
        ))),
    }
}

// ---------------------------------------------------------------------------
// 解析辅助函数（全部为纯函数，便于用 fixture 单测）
// ---------------------------------------------------------------------------

fn check_upstream_code(value: &Value, context: &str) -> Result<(), SourceError> {
    if let Some(code) = value.get("code").and_then(Value::as_i64) {
        if code == 301 {
            return Err(SourceError::auth(format!("{context} 返回 301（需要登录）")));
        }
        if code != 200 {
            let message = value
                .get("message")
                .or_else(|| value.get("msg"))
                .and_then(Value::as_str)
                .unwrap_or("未知错误");
            return Err(SourceError::upstream(format!(
                "{context} 返回业务码 {code}: {message}"
            )));
        }
    }
    Ok(())
}

pub fn parse_u64(value: &Value) -> u64 {
    if let Some(number) = value.as_u64() {
        number
    } else if let Some(number) = value.as_f64() {
        if number.is_finite() && number > 0.0 {
            number.round() as u64
        } else {
            0
        }
    } else if let Some(text) = value.as_str() {
        text.trim().parse::<u64>().unwrap_or(0)
    } else {
        0
    }
}

/// 把网易云图片地址统一升级为 https。
pub fn normalize_image_url(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("https://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        trimmed.to_string()
    }
}

/// 兼容搜索/详情/歌单/云搜索里不同形态的歌曲对象。
pub fn parse_song(value: &Value) -> Option<Song> {
    let id = value.get("id").and_then(Value::as_u64)?;
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("未知歌曲")
        .to_string();

    let artists = parse_artists(value);
    let album_value = value.get("album").or_else(|| value.get("al"));
    let album = album_value
        .and_then(|album| album.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let cover_url = album_value
        .and_then(|album| {
            album
                .get("picUrl")
                .or_else(|| album.get("blurPicUrl"))
                .or_else(|| album.get("coverImgUrl"))
        })
        .and_then(Value::as_str)
        .map(normalize_image_url)
        .unwrap_or_default();

    let duration_ms = value
        .get("duration")
        .or_else(|| value.get("dt"))
        .map(parse_u64)
        .unwrap_or(0);
    let fee = value.get("fee").map(parse_u64).unwrap_or(0) as u32;

    Some(Song {
        id,
        name,
        artists,
        album,
        cover_url,
        duration_ms,
        fee,
    })
}

fn parse_artists(value: &Value) -> Vec<Artist> {
    let raw = value
        .get("artists")
        .or_else(|| value.get("ar"))
        .and_then(Value::as_array);
    let Some(raw) = raw else {
        return Vec::new();
    };
    raw.iter()
        .filter_map(|artist| {
            let name = artist.get("name")?.as_str()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let id = artist.get("id").and_then(Value::as_u64).unwrap_or(0);
            Some(Artist { id, name })
        })
        .collect()
}

pub fn parse_playlist_summary(value: &Value) -> Option<Playlist> {
    let id = value.get("id").and_then(Value::as_u64)?;
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("未命名歌单")
        .to_string();
    let cover_url = value
        .get("coverImgUrl")
        .or_else(|| value.get("picUrl"))
        .or_else(|| value.get("coverUrl"))
        .and_then(Value::as_str)
        .map(normalize_image_url)
        .unwrap_or_default();
    let creator = value
        .get("creator")
        .and_then(|creator| creator.get("nickname"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let description = value
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let play_count = value
        .get("playCount")
        .or_else(|| value.get("playcount"))
        .map(parse_u64)
        .unwrap_or(0);
    let track_count = value.get("trackCount").map(parse_u64).unwrap_or(0);

    Some(Playlist {
        id,
        name,
        cover_url,
        creator,
        description,
        play_count,
        track_count,
        tracks: Vec::new(),
    })
}

/// 解析 `/song/enhance/player/url` 系列响应里的第一条可播放数据。
pub fn parse_playable_item(song_id: u64, value: &Value) -> Option<PlayableUrl> {
    let item = value.get("data")?.as_array()?.first()?;
    let code = item.get("code").and_then(Value::as_i64).unwrap_or(200);
    let url = item
        .get("url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|url| !url.is_empty())?;
    if code != 200 {
        return None;
    }
    let bitrate = item.get("br").map(parse_u64).unwrap_or(0) as u32;
    let size = item.get("size").map(parse_u64).unwrap_or(0);
    let trial = item
        .get("freeTrialInfo")
        .map(|info| !info.is_null())
        .unwrap_or(false);
    Some(PlayableUrl {
        song_id,
        url: url.to_string(),
        bitrate,
        size,
        trial,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_string_contains, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const SEARCH_FIXTURE: &str = include_str!("../../tests/fixtures/search_songs.json");
    const DETAIL_FIXTURE: &str = include_str!("../../tests/fixtures/song_detail.json");
    const URL_FIXTURE: &str = include_str!("../../tests/fixtures/song_url.json");
    const URL_UNAVAILABLE_FIXTURE: &str =
        include_str!("../../tests/fixtures/song_url_unavailable.json");
    const PLAYLIST_FIXTURE: &str = include_str!("../../tests/fixtures/playlist_detail.json");
    const LYRIC_FIXTURE: &str = include_str!("../../tests/fixtures/lyric.json");
    const NEWSONG_FIXTURE: &str = include_str!("../../tests/fixtures/newsong.json");
    const RECOMMEND_PLAYLIST_FIXTURE: &str =
        include_str!("../../tests/fixtures/personalized_playlist.json");
    const SEARCH_PLAYLISTS_FIXTURE: &str =
        include_str!("../../tests/fixtures/search_playlists.json");

    fn json(text: &str) -> Value {
        serde_json::from_str(text).expect("valid fixture json")
    }

    #[test]
    fn parses_song_detail_fixture() {
        let value = json(DETAIL_FIXTURE);
        let songs: Vec<Song> = value["songs"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(parse_song)
            .collect();
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].id, 1330348068);
        assert_eq!(songs[0].name, "起风了");
        assert_eq!(songs[0].artists[0].name, "冯沁苑(买辣椒也用券)");
        assert_eq!(songs[0].duration_ms, 325868);
        assert!(songs[0].cover_url.starts_with("https://p2.music.126.net/"));
        assert_eq!(songs[1].name, "海阔天空");
    }

    #[test]
    fn normalizes_image_urls() {
        assert_eq!(
            normalize_image_url("http://p1.music.126.net/a.jpg"),
            "https://p1.music.126.net/a.jpg"
        );
        assert_eq!(
            normalize_image_url("//p1.music.126.net/a.jpg"),
            "https://p1.music.126.net/a.jpg"
        );
        assert_eq!(
            normalize_image_url("https://p1.music.126.net/a.jpg"),
            "https://p1.music.126.net/a.jpg"
        );
        assert_eq!(normalize_image_url(""), "");
        assert_eq!(normalize_image_url("   "), "");
    }

    #[test]
    fn parses_playable_url_fixture() {
        let value = json(URL_FIXTURE);
        let item = parse_playable_item(1330348068, &value).expect("playable");
        assert_eq!(item.song_id, 1330348068);
        assert_eq!(item.bitrate, 320000);
        assert!(!item.trial);
        assert!(item.size > 0);
        assert!(item.url.starts_with("http://"));
    }

    #[test]
    fn parses_unavailable_url_fixture_as_none() {
        let value = json(URL_UNAVAILABLE_FIXTURE);
        assert!(parse_playable_item(28815250, &value).is_none());
    }

    #[test]
    fn parses_lyric_fixture() {
        let value = json(LYRIC_FIXTURE);
        let lrc = value["lrc"]["lyric"].as_str().unwrap();
        assert!(lrc.contains("这一路上走走停停"));
        let translation = value["tlyric"]["lyric"].as_str().unwrap_or("");
        assert!(translation.is_empty() || translation.contains('['));
    }

    #[test]
    fn parses_playlist_detail_fixture() {
        let value = json(PLAYLIST_FIXTURE);
        let result = &value["result"];
        let playlist_value = result.get("playlist").unwrap_or(result);
        let mut playlist = parse_playlist_summary(playlist_value).expect("playlist");
        assert_eq!(playlist.id, 3778678);
        assert_eq!(playlist.name, "热歌榜");
        assert_eq!(playlist.track_count, 200);
        assert_eq!(playlist.creator, "网易云音乐");
        playlist.tracks = playlist_value["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(parse_song)
            .collect();
        assert_eq!(playlist.tracks.len(), 2);
        assert!(!playlist.tracks[0].name.is_empty());
        assert!(!playlist.tracks[0].artists.is_empty());
    }

    #[test]
    fn parse_u64_handles_float_and_string() {
        assert_eq!(parse_u64(&json("123")), 123);
        assert_eq!(parse_u64(&json("2.5308794E7")), 25308794);
        assert_eq!(parse_u64(&json("456")), 456);
        assert_eq!(parse_u64(&json("null")), 0);
        assert_eq!(parse_u64(&json("-3")), 0);
    }

    #[test]
    fn upstream_error_code_maps_to_auth_or_upstream() {
        let auth =
            check_upstream_code(&json(r#"{"code":301,"message":"需要登录"}"#), "x").unwrap_err();
        assert_eq!(auth.kind, crate::source::error::SourceErrorKind::Auth);
        let upstream =
            check_upstream_code(&json(r#"{"code":-462,"message":"检验失败"}"#), "x").unwrap_err();
        assert_eq!(
            upstream.kind,
            crate::source::error::SourceErrorKind::Upstream
        );
        assert!(check_upstream_code(&json(r#"{"code":200}"#), "x").is_ok());
        assert!(check_upstream_code(&json(r#"{"result":{}}"#), "x").is_ok());
    }

    #[tokio::test]
    async fn search_songs_calls_search_and_detail_endpoints() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/search/get/web"))
            .and(query_param("s", "起风了"))
            .and(query_param("type", "1"))
            .respond_with(ResponseTemplate::new(200).set_body_string(SEARCH_FIXTURE))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/song/detail"))
            .respond_with(ResponseTemplate::new(200).set_body_string(DETAIL_FIXTURE))
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        let result = client.search_songs("起风了", 3, 0).await.unwrap();
        assert_eq!(result.total, 329);
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].id, 1330348068);
        assert_eq!(result.items[0].name, "起风了");
        assert!(
            result.items[0]
                .cover_url
                .starts_with("https://p2.music.126.net/")
        );
    }

    #[tokio::test]
    async fn playable_url_prefers_v1_endpoint() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/song/enhance/player/url/v1"))
            .and(query_param("level", "exhigh"))
            .and(query_param("encodeType", "mp3"))
            .respond_with(ResponseTemplate::new(200).set_body_string(URL_FIXTURE))
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        let result = client.playable_url(1330348068).await.unwrap();
        assert_eq!(result.bitrate, 320000);
        assert!(!result.trial);
    }

    #[tokio::test]
    async fn playable_url_falls_back_then_reports_unavailable() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/song/enhance/player/url/v1"))
            .respond_with(ResponseTemplate::new(200).set_body_string(URL_UNAVAILABLE_FIXTURE))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/song/enhance/player/url"))
            .and(query_param("br", "320000"))
            .respond_with(ResponseTemplate::new(200).set_body_string(URL_UNAVAILABLE_FIXTURE))
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        let error = client.playable_url(28815250).await.unwrap_err();
        assert_eq!(
            error.kind,
            crate::source::error::SourceErrorKind::Unavailable
        );
        assert_eq!(error.user_message(), "版权受限，暂时无法播放");
    }

    #[tokio::test]
    async fn search_playlists_calls_type_1000_endpoint() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/search/get/web"))
            .and(query_param("s", "华语"))
            .and(query_param("type", "1000"))
            .respond_with(ResponseTemplate::new(200).set_body_string(SEARCH_PLAYLISTS_FIXTURE))
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        let result = client.search_playlists("华语", 3, 0).await.unwrap();
        assert_eq!(result.total, 519);
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].id, 17461074468);
        assert!(result.items[0].name.contains("华语经典"));
        assert!(result.items[0].cover_url.starts_with("https://"));
        assert!(!result.items[0].creator.is_empty());
    }

    #[tokio::test]
    async fn home_combines_new_songs_and_playlists() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/personalized/newsong"))
            .respond_with(ResponseTemplate::new(200).set_body_string(NEWSONG_FIXTURE))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/personalized/playlist"))
            .respond_with(ResponseTemplate::new(200).set_body_string(RECOMMEND_PLAYLIST_FIXTURE))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/song/detail"))
            .respond_with(ResponseTemplate::new(200).set_body_string(DETAIL_FIXTURE))
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        let home = client.home().await.unwrap();
        assert!(!home.new_songs.is_empty());
        assert!(!home.playlists.is_empty());
        assert_eq!(home.playlists[0].id, 2075587022);
        assert!(home.new_songs[0].cover_url.starts_with("https://"));
        assert!(!home.new_songs[0].artist_names().is_empty());
    }

    #[tokio::test]
    async fn playlist_detail_accepts_direct_result_shape() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/playlist/detail"))
            .and(query_param("id", "3778678"))
            .respond_with(ResponseTemplate::new(200).set_body_string(PLAYLIST_FIXTURE))
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        let playlist = client.playlist_detail(3778678).await.unwrap();
        assert_eq!(playlist.name, "热歌榜");
        assert_eq!(playlist.tracks.len(), 2);
    }

    #[tokio::test]
    #[ignore = "访问真实 music.163.com 接口，使用 cargo test -- --ignored 运行"]
    async fn live_netease_smoke() {
        let client = NeteaseClient::new(DEFAULT_BASE_URL).unwrap();
        let home = client.home().await.expect("home");
        assert!(!home.new_songs.is_empty(), "home.new_songs");
        assert!(!home.playlists.is_empty(), "home.playlists");

        let search = client.search_songs("起风了", 5, 0).await.expect("search");
        assert!(!search.items.is_empty(), "search.items");
        let target = search
            .items
            .iter()
            .find(|song| song.id == 1330348068)
            .unwrap_or(&search.items[0]);
        assert!(!target.cover_url.is_empty(), "cover url");

        let playable = client.playable_url(target.id).await.expect("playable url");
        assert!(playable.url.starts_with("http"), "playable url");

        let lyric = client.lyric(target.id).await.expect("lyric");
        assert!(!lyric.lrc.is_empty(), "lyric");

        let playlist = client.playlist_detail(3778678).await.expect("playlist");
        assert!(!playlist.tracks.is_empty(), "playlist tracks");

        // 扫码登录：真实获取 unikey，并确认首次轮询返回未扫码状态。
        let code = client.qr_key().await.expect("qr key");
        assert!(!code.key.is_empty(), "qr key");
        assert!(code.url.contains("codekey="), "qr url");
        assert!(code.url.contains("chainId="), "qr chainId");
        let outcome = client.qr_check(&code.key).await.expect("qr check");
        assert!(
            matches!(
                outcome,
                QrLoginOutcome::Waiting | QrLoginOutcome::Scanned | QrLoginOutcome::Expired
            ),
            "unexpected QR status without scanning: {outcome:?}"
        );

        // 单独验证新版 EAPI 客户端通道本身可用（不走旧 API 回退）。
        let eapi_code = client.qr_key_eapi().await.expect("eapi qr key");
        assert!(!eapi_code.key.is_empty(), "eapi qr key");
        let eapi_outcome = client
            .qr_check_eapi(&eapi_code.key)
            .await
            .expect("eapi qr check");
        assert!(
            matches!(
                eapi_outcome,
                QrLoginOutcome::Waiting | QrLoginOutcome::Scanned | QrLoginOutcome::Expired
            ),
            "unexpected EAPI QR status without scanning: {eapi_outcome:?}"
        );
    }

    #[test]
    fn merge_login_cookies_combines_headers_and_body() {
        let mut headers = HeaderMap::new();
        headers.append(
            SET_COOKIE,
            reqwest::header::HeaderValue::from_static(
                "MUSIC_U=abc123; Max-Age=1296000; Path=/; HttpOnly",
            ),
        );
        headers.append(
            SET_COOKIE,
            reqwest::header::HeaderValue::from_static("__csrf=csrf456; Path=/"),
        );
        let merged = merge_login_cookies(
            &headers,
            Some("NMTID=nmt789; Max-Age=315360000; Path=/; __csrf=csrf456"),
        );
        assert_eq!(merged, "MUSIC_U=abc123; __csrf=csrf456; NMTID=nmt789");
        assert!(!merged.to_lowercase().contains("max-age"));
        assert!(!merged.to_lowercase().contains("path="));
    }

    #[test]
    fn merge_login_cookies_handles_empty_inputs() {
        let headers = HeaderMap::new();
        assert_eq!(merge_login_cookies(&headers, None), "");
        assert_eq!(merge_login_cookies(&headers, Some("")), "");
        assert_eq!(
            merge_login_cookies(&headers, Some("Path=/; Max-Age=10")),
            ""
        );
    }

    #[tokio::test]
    async fn qr_key_parses_unikey() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/login/qrcode/unikey"))
            .and(body_string_contains("type=3"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(r#"{"code":200,"unikey":"key-123"}"#),
            )
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        let code = client.qr_key().await.unwrap();
        assert_eq!(code.key, "key-123");
        assert!(code.url.contains("codekey=key-123"));
        assert!(code.url.contains("chainId=v1_unknown-"));
    }

    #[tokio::test]
    async fn qr_key_uses_eapi_when_available() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/eapi/login/qrcode/unikey"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(r#"{"code":200,"unikey":"eapi-key-9"}"#),
            )
            .mount(&server)
            .await;
        // 旧通道故意不挂载：如果实现错误地先走旧通道会得到 404。
        let client = NeteaseClient::new(server.uri()).unwrap();
        let code = client.qr_key().await.unwrap();
        assert_eq!(code.key, "eapi-key-9");
    }

    #[test]
    fn risk_control_codes_are_detected() {
        for code in [-462, -461, -460, 450, 460, 8810, 8821] {
            assert!(is_risk_control_code(code), "{code}");
        }
        for code in [0, 200, 800, 801, 802, 803, 400, 500] {
            assert!(!is_risk_control_code(code), "{code}");
        }
        let value = serde_json::json!({"code": -462, "message": "请完成验证操作"});
        let error = parse_qr_key_response(&value).unwrap_err();
        assert_eq!(
            error.kind,
            crate::source::error::SourceErrorKind::RiskControl
        );
        assert!(error.user_message().contains("安全风控"));
        let error = parse_qr_check_response(&value, &HeaderMap::new()).unwrap_err();
        assert_eq!(
            error.kind,
            crate::source::error::SourceErrorKind::RiskControl
        );
    }

    #[test]
    fn qr_key_response_accepts_nested_data() {
        let value = serde_json::json!({"code": 200, "data": {"code": 200, "unikey": "nested-key"}});
        assert_eq!(parse_qr_key_response(&value).unwrap(), "nested-key");
    }

    #[test]
    fn cookie_value_extracts_named_cookie() {
        let cookie = "MUSIC_U=abc; __csrf=def; NMTID=xyz";
        assert_eq!(cookie_value(cookie, "MUSIC_U").as_deref(), Some("abc"));
        assert_eq!(cookie_value(cookie, "__csrf").as_deref(), Some("def"));
        assert_eq!(cookie_value(cookie, "missing"), None);
        assert_eq!(cookie_value("", "MUSIC_U"), None);
    }

    #[test]
    fn combine_prefers_risk_control_error() {
        let risk = SourceError::risk_control("risk");
        let network = SourceError::network("net");
        let upstream = SourceError::upstream("up");
        assert_eq!(
            combine_login_errors(network.clone(), risk.clone()).kind,
            SourceErrorKind::RiskControl
        );
        assert_eq!(
            combine_login_errors(risk.clone(), network.clone()).kind,
            SourceErrorKind::RiskControl
        );
        // 无风控时：主通道网络错误 → 回退通道错误
        assert_eq!(
            combine_login_errors(network.clone(), upstream.clone()).kind,
            SourceErrorKind::Upstream
        );
        // 无风控时：主通道业务错误优先
        assert_eq!(
            combine_login_errors(upstream.clone(), network.clone()).kind,
            SourceErrorKind::Upstream
        );
    }

    #[test]
    fn qr_login_url_contains_codekey_and_chain_id() {
        let client = NeteaseClient::new(DEFAULT_BASE_URL).unwrap();
        let url = client.qr_login_url("abc-123");
        assert!(url.starts_with("https://music.163.com/login?codekey=abc-123&chainId=v1_unknown-"));
        assert!(url.contains("_web_login_"));
    }

    #[test]
    fn encode_uri_component_matches_javascript() {
        assert_eq!(encode_uri_component("abc-123_XYZ"), "abc-123_XYZ");
        assert_eq!(encode_uri_component("a b;c=d"), "a%20b%3Bc%3Dd");
        assert_eq!(encode_uri_component("1920x1080"), "1920x1080");
    }

    #[tokio::test]
    async fn qr_check_uses_eapi_when_available() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/eapi/login/qrcode/client/login"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(r#"{"code":801,"message":"等待扫码"}"#),
            )
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        assert_eq!(
            client.qr_check("some-key").await.unwrap(),
            QrLoginOutcome::Waiting
        );
    }

    #[tokio::test]
    async fn qr_check_reports_risk_control_when_both_channels_are_blocked() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/eapi/login/qrcode/client/login"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(
                    r#"{"code":8821,"message":"请切换其他登录方式或升级新版本再试"}"#,
                ),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/login/qrcode/client/login"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"code":-462,"message":"请完成验证操作"}"#),
            )
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        let error = client.qr_check("some-key").await.unwrap_err();
        assert_eq!(
            error.kind,
            crate::source::error::SourceErrorKind::RiskControl
        );
        assert!(error.user_message().contains("安全风控"));
    }

    #[tokio::test]
    async fn qr_check_eapi_confirmed_sets_cookie() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/eapi/login/qrcode/client/login"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Set-Cookie", "MUSIC_U=eapi-cookie; Path=/; HttpOnly")
                    .append_header("Set-Cookie", "__csrf=eapi-csrf; Path=/")
                    .set_body_string(r#"{"code":803,"message":"授权登录成功"}"#),
            )
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        let outcome = client.qr_check("some-key").await.unwrap();
        match outcome {
            QrLoginOutcome::Confirmed { cookie } => {
                assert_eq!(cookie, "MUSIC_U=eapi-cookie; __csrf=eapi-csrf");
            }
            other => panic!("expected confirmed, got {other:?}"),
        }
        assert_eq!(client.cookie(), "MUSIC_U=eapi-cookie; __csrf=eapi-csrf");
    }

    #[tokio::test]
    async fn qr_check_reports_waiting_expired_and_scanned() {
        for (body, expected) in [
            (
                r#"{"code":801,"message":"等待扫码"}"#,
                QrLoginOutcome::Waiting,
            ),
            (
                r#"{"code":802,"message":"已扫码"}"#,
                QrLoginOutcome::Scanned,
            ),
            (
                r#"{"code":800,"message":"二维码不存在或已过期"}"#,
                QrLoginOutcome::Expired,
            ),
        ] {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path("/api/login/qrcode/client/login"))
                .respond_with(ResponseTemplate::new(200).set_body_string(body))
                .mount(&server)
                .await;

            let client = NeteaseClient::new(server.uri()).unwrap();
            let outcome = client.qr_check("some-key").await.unwrap();
            assert_eq!(outcome, expected);
        }
    }

    #[tokio::test]
    async fn qr_check_confirmed_merges_cookie_from_set_cookie_headers() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/login/qrcode/client/login"))
            .and(body_string_contains("key=the-key"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header(
                        "Set-Cookie",
                        "MUSIC_U=music-cookie; Max-Age=1296000; Path=/; HttpOnly",
                    )
                    .append_header("Set-Cookie", "__csrf=csrf-token; Path=/")
                    .set_body_string(r#"{"code":803,"message":"授权登录成功"}"#),
            )
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        let outcome = client.qr_check("the-key").await.unwrap();
        match outcome {
            QrLoginOutcome::Confirmed { cookie } => {
                assert_eq!(cookie, "MUSIC_U=music-cookie; __csrf=csrf-token");
            }
            other => panic!("expected confirmed, got {other:?}"),
        }
        assert_eq!(client.cookie(), "MUSIC_U=music-cookie; __csrf=csrf-token");
    }

    #[tokio::test]
    async fn account_parses_profile_and_normalizes_avatar() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/w/nuser/account/get"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"code":200,"account":{"id":10001,"anonimousUser":false},"profile":{"userId":10001,"nickname":"小波","avatarUrl":"http://p1.music.126.net/avatar.jpg","vipType":11}}"#,
            ))
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        let account = client.account().await.unwrap().expect("account");
        assert_eq!(account.user_id, 10001);
        assert_eq!(account.nickname, "小波");
        assert_eq!(account.avatar_url, "https://p1.music.126.net/avatar.jpg");
        assert_eq!(account.vip_type, 11);
        assert_eq!(account.vip_label(), "黑胶会员");
    }

    #[tokio::test]
    async fn account_returns_none_when_not_logged_in() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/w/nuser/account/get"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"code":200,"account":null,"profile":null}"#),
            )
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        assert_eq!(client.account().await.unwrap(), None);
    }

    #[tokio::test]
    async fn user_playlists_parses_playlist_array() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/user/playlist"))
            .and(query_param("uid", "10001"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"code":200,"more":false,"playlist":[{"id":123,"name":"我喜欢的音乐","coverImgUrl":"http://p1.music.126.net/a.jpg","creator":{"nickname":"小波"},"trackCount":5,"playCount":10,"description":"喜欢"},{"id":456,"name":"深夜电台","coverImgUrl":"https://p1.music.126.net/b.jpg","creator":{"nickname":"小波"},"trackCount":8,"playCount":20}]}"#,
            ))
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri()).unwrap();
        let playlists = client.user_playlists(10001).await.unwrap();
        assert_eq!(playlists.len(), 2);
        assert_eq!(playlists[0].id, 123);
        assert_eq!(playlists[0].name, "我喜欢的音乐");
        assert_eq!(playlists[0].creator, "小波");
        assert_eq!(playlists[0].cover_url, "https://p1.music.126.net/a.jpg");
        assert_eq!(playlists[1].track_count, 8);
    }

    #[tokio::test]
    async fn requests_include_cookie_header_after_login() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/w/nuser/account/get"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"code":200,"account":null,"profile":null}"#),
            )
            .mount(&server)
            .await;

        let client = NeteaseClient::new(server.uri())
            .unwrap()
            .with_cookie("MUSIC_U=test-cookie");
        assert_eq!(client.account().await.unwrap(), None);

        let requests = server.received_requests().await.unwrap();
        let cookie_header = requests[0]
            .headers
            .get("cookie")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        assert!(
            cookie_header.contains("MUSIC_U=test-cookie"),
            "{cookie_header}"
        );
        assert!(cookie_header.contains("os=pc"), "{cookie_header}");
        assert!(cookie_header.contains("appver=8.10.35"), "{cookie_header}");
    }

    #[tokio::test]
    async fn network_error_is_mapped() {
        // 绑定后立即释放的端口，连接应当失败。
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let client = NeteaseClient::new(format!("http://{addr}")).unwrap();
        let error = client.search_songs("x", 1, 0).await.unwrap_err();
        assert_eq!(error.kind, crate::source::error::SourceErrorKind::Network);
    }
}
