//! 数据源层的领域模型。
//!
//! 这些类型与网易云原始 JSON 解耦：`netease.rs` 负责把各种形态的响应
//! （搜索、歌曲详情、歌单详情、云搜索等）归一化成下面的结构。

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Artist {
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Song {
    pub id: u64,
    pub name: String,
    pub artists: Vec<Artist>,
    pub album: String,
    pub cover_url: String,
    pub duration_ms: u64,
    /// 网易云 fee 字段：0 免费、1 VIP、4 购买专辑、8 低音质免费/试听等
    pub fee: u32,
}

impl Song {
    /// 歌手名用 " / " 连接，例如 "周杰伦 / 温岚"。
    pub fn artist_names(&self) -> String {
        if self.artists.is_empty() {
            "未知歌手".to_string()
        } else {
            self.artists
                .iter()
                .map(|artist| artist.name.as_str())
                .collect::<Vec<_>>()
                .join(" / ")
        }
    }

    /// 列表中展示的短歌手名：多位歌手取前两位。
    pub fn short_artist(&self) -> String {
        if self.artists.is_empty() {
            "未知歌手".to_string()
        } else if self.artists.len() <= 2 {
            self.artist_names()
        } else {
            format!(
                "{} 等",
                self.artists[..2]
                    .iter()
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" / ")
            )
        }
    }

    /// 仅用于测试的占位歌曲（例如只关心 ID 的播放失败测试）。
    #[cfg(test)]
    pub fn placeholder(id: u64, name: &str) -> Self {
        Self {
            id,
            name: name.to_string(),
            artists: Vec::new(),
            album: String::new(),
            cover_url: String::new(),
            duration_ms: 0,
            fee: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Playlist {
    pub id: u64,
    pub name: String,
    pub cover_url: String,
    pub creator: String,
    pub description: String,
    pub play_count: u64,
    pub track_count: u64,
    /// 列表场景为空；详情场景填充。
    pub tracks: Vec<Song>,
}

impl Playlist {
    /// 播放量不够时仍给出一个体面的默认值。
    pub fn display_creator(&self) -> &str {
        if self.creator.is_empty() {
            "网易云音乐"
        } else {
            &self.creator
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HomeData {
    pub new_songs: Vec<Song>,
    pub playlists: Vec<Playlist>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SearchResult<T> {
    pub items: Vec<T>,
    pub total: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlayableUrl {
    pub song_id: u64,
    pub url: String,
    pub bitrate: u32,
    pub size: u64,
    /// 是否为试听片段（`freeTrialInfo` 非空）
    pub trial: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct Lyric {
    pub lrc: String,
    pub translation: String,
}

/// 登录后的网易云账号资料（只保留展示需要的字段）。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Account {
    pub user_id: u64,
    pub nickname: String,
    pub avatar_url: String,
    pub vip_type: u32,
}

impl Account {
    pub fn display_name(&self) -> &str {
        if self.nickname.trim().is_empty() {
            "网易云用户"
        } else {
            &self.nickname
        }
    }

    pub fn vip_label(&self) -> &'static str {
        if self.vip_type > 0 {
            "黑胶会员"
        } else {
            "网易云用户"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artist_names_joins_with_slash() {
        let song = Song {
            id: 1,
            name: "屋顶".into(),
            artists: vec![
                Artist {
                    id: 1,
                    name: "周杰伦".into(),
                },
                Artist {
                    id: 2,
                    name: "温岚".into(),
                },
            ],
            album: "x".into(),
            cover_url: String::new(),
            duration_ms: 0,
            fee: 0,
        };
        assert_eq!(song.artist_names(), "周杰伦 / 温岚");
        assert_eq!(song.short_artist(), "周杰伦 / 温岚");
    }

    #[test]
    fn short_artist_elides_after_two() {
        let song = Song {
            id: 1,
            name: "x".into(),
            artists: vec![
                Artist {
                    id: 1,
                    name: "A".into(),
                },
                Artist {
                    id: 2,
                    name: "B".into(),
                },
                Artist {
                    id: 3,
                    name: "C".into(),
                },
            ],
            album: String::new(),
            cover_url: String::new(),
            duration_ms: 0,
            fee: 0,
        };
        assert_eq!(song.short_artist(), "A / B 等");
    }

    #[test]
    fn empty_artist_falls_back() {
        let song = Song::placeholder(1, "x");
        assert_eq!(song.artist_names(), "未知歌手");
        assert_eq!(song.short_artist(), "未知歌手");
    }
}
