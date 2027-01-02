//! 动态内容重建：发现页推荐卡片、搜索面板、歌单详情、正在播放页、音乐库、播放队列。
//!
//! `AppState::revision` 变化时，销毁并重建对应根节点的子节点。播放进度等高频
//! 状态不递增 revision，由 `sync.rs` 直接写组件。

use std::sync::Arc;

use bevy::{
    ecs::system::SystemParam,
    input_focus::tab_navigation::TabIndex,
    prelude::*,
    text::{EditableText, TextCursorStyle},
    ui_widgets::TextInput,
};

use crate::format::{format_duration, format_play_count, truncate_chars};
use crate::source::{
    SourceCommand, SourceService,
    models::{Account, Playlist, Song},
};
use crate::state::{
    AppState, LibraryTab, LoadState, LoginQrState, SearchTab, StageMode, ToastTone, View,
    clear_upcoming, close_login_modal, close_queue_drawer, go_to_discover, leave_playlist, logout,
    next_track, open_login_modal, open_playlist, open_virtual_playlist, play_list, prev_track,
    refresh_user_playlists, remove_from_queue, request_new_qr, set_library_tab, set_search_tab,
    set_stage_mode, start_queue_index, submit_cookie_import, toggle_like, toggle_play,
    toggle_repeat, trigger_search,
};
use crate::visual::glass::{GlassLibrary, GlassMaterial};

use super::icons::{Icon, IconLibrary, icon};
use super::theme::*;
use super::{
    BarTarget, ContentPanel, CookieInput, DiscoverCardsRoot, DynamicIcon, DynamicLabel,
    FullLyricBar, FullLyricText, HoverFeedbackExt, LoginModalRoot, ProgressTrack, QueuePanel,
    SearchInput, UiFonts, spawn_text,
};

const HOT_KEYWORDS: [&str; 9] = [
    "起风了",
    "周杰伦",
    "华语",
    "Lofi",
    "陈奕迅",
    "告五人",
    "海阔天空",
    "轻音乐",
    "Taylor Swift",
];
const SEARCH_ROWS: usize = 8;
const PLAYLIST_ROWS: usize = 10;
const QUEUE_ROWS: usize = 9;

// ---------------------------------------------------------------------------
// 入口系统
// ---------------------------------------------------------------------------

#[derive(SystemParam)]
pub struct ContentQueries<'w, 's> {
    panels: Query<'w, 's, Entity, With<ContentPanel>>,
    cards_roots: Query<'w, 's, Entity, With<DiscoverCardsRoot>>,
    queue_panels: Query<'w, 's, Entity, With<QueuePanel>>,
    login_modals: Query<'w, 's, Entity, With<LoginModalRoot>>,
}

pub fn sync_content(
    mut commands: Commands,
    state: Res<AppState>,
    fonts: Res<UiFonts>,
    glass: Res<GlassLibrary>,
    icons: Res<IconLibrary>,
    mut last_revision: Local<u64>,
    queries: ContentQueries,
) {
    if *last_revision == state.revision {
        return;
    }
    *last_revision = state.revision;

    let (Ok(cards_entity), Ok(panel_entity), Ok(queue_entity), Ok(login_entity)) = (
        queries.cards_roots.single(),
        queries.panels.single(),
        queries.queue_panels.single(),
        queries.login_modals.single(),
    ) else {
        return;
    };

    // 发现页底部卡片
    commands.entity(cards_entity).despawn_children();
    if state.view == View::Discover {
        commands.entity(cards_entity).with_children(|parent| {
            build_discover_cards(parent, &state, &fonts, &glass, &icons);
        });
    }

    // 主内容浮层
    commands.entity(panel_entity).despawn_children();
    commands
        .entity(panel_entity)
        .with_children(|parent| match state.view {
            View::Search => build_search_panel(parent, &state, &fonts, &icons),
            View::Playlist => build_playlist_panel(parent, &state, &fonts, &icons),
            View::NowPlaying => build_now_playing_panel(parent, &state, &fonts, &icons),
            View::Library => build_library_panel(parent, &state, &fonts, &icons),
            View::Discover => {}
        });

    // 队列抽屉
    commands.entity(queue_entity).despawn_children();
    if state.queue_drawer_open {
        commands.entity(queue_entity).with_children(|parent| {
            build_queue_panel(parent, &state, &fonts, &icons);
        });
    }

    // 登录 / 账号弹窗
    commands.entity(login_entity).despawn_children();
    if state.login_modal_open {
        commands.entity(login_entity).with_children(|parent| {
            build_login_modal(parent, &state, &fonts, &glass, &icons);
        });
    }
}

/// 每帧同步各面板的显示/隐藏与舞台可见性。
pub fn sync_visibility(
    state: Res<AppState>,
    mut panels: Query<(&mut Node, &Panels)>,
    mut stage_layers: Query<&mut Visibility, With<crate::visual::stage::StageReactive>>,
) {
    for (mut node, panel) in &mut panels {
        let show = match panel {
            Panels::Content => state.view != View::Discover,
            Panels::DiscoverCards => state.view == View::Discover,
            Panels::NowPlaying => !state.queue_drawer_open,
            Panels::Queue => state.queue_drawer_open,
            Panels::Login => state.login_modal_open,
        };
        let target = if show { Display::Flex } else { Display::None };
        if node.display != target {
            node.display = target;
        }
    }

    let stage_visible = state.view == View::Discover && state.stage_mode != StageMode::Aurora;
    let target = if stage_visible {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut stage_layers {
        if *visibility != target {
            *visibility = target;
        }
    }
}

/// 标记各个根节点的面板类型，供 `sync_visibility` 统一控制显示。
#[derive(Component, Clone, Copy, Debug)]
pub enum Panels {
    Content,
    DiscoverCards,
    NowPlaying,
    Queue,
    Login,
}

// ---------------------------------------------------------------------------
// 发现页卡片
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum CardAction {
    OpenPlaylist(u64),
    OpenNewSongs(Arc<Vec<Song>>),
    PlayNewSongs(Arc<Vec<Song>>),
}

fn build_discover_cards(
    parent: &mut ChildSpawnerCommands,
    state: &AppState,
    fonts: &UiFonts,
    glass: &GlassLibrary,
    icons: &IconLibrary,
) {
    match &state.home {
        LoadState::Idle | LoadState::Loading => {
            for (index, material) in glass.cards.iter().enumerate() {
                spawn_discover_card(
                    parent,
                    fonts,
                    icons,
                    material,
                    &format!("0{}", index + 1),
                    "发现",
                    "正在加载…",
                    "正在从网易云音乐获取推荐",
                    "…",
                    accent_ice(),
                    None,
                );
            }
        }
        LoadState::Failed(message) => {
            spawn_discover_error_card(parent, fonts, &glass.cards[0], message);
        }
        LoadState::Loaded(home) => {
            let new_songs = Arc::new(home.new_songs.clone());
            let count = new_songs.len();
            if count > 0 {
                spawn_discover_card(
                    parent,
                    fonts,
                    icons,
                    &glass.cards[0],
                    "01",
                    "每日推荐",
                    "新歌速递",
                    &format!("{count} 首新歌 · 每日更新"),
                    "查看",
                    accent_ice(),
                    Some(CardAction::OpenNewSongs(new_songs.clone())),
                );
            } else {
                spawn_discover_card(
                    parent,
                    fonts,
                    icons,
                    &glass.cards[0],
                    "01",
                    "每日推荐",
                    "新歌速递",
                    "暂无新歌推荐",
                    "查看",
                    accent_ice(),
                    Some(CardAction::OpenNewSongs(new_songs.clone())),
                );
            }

            for offset in 0..2 {
                let index = offset + 1;
                let accent = if index == 1 {
                    accent_violet()
                } else {
                    accent_coral()
                };
                match home.playlists.get(offset) {
                    Some(playlist) => {
                        spawn_discover_card(
                            parent,
                            fonts,
                            icons,
                            &glass.cards[index],
                            &format!("0{}", index + 1),
                            "推荐歌单",
                            &truncate_chars(&playlist.name, 11),
                            &format!(
                                "{} 首 · {}",
                                playlist.track_count,
                                format_play_count(playlist.play_count)
                            ),
                            "打开",
                            accent,
                            Some(CardAction::OpenPlaylist(playlist.id)),
                        );
                    }
                    None => {
                        spawn_discover_card(
                            parent,
                            fonts,
                            icons,
                            &glass.cards[index],
                            &format!("0{}", index + 1),
                            "推荐歌单",
                            "声波电台",
                            "让 BOB 替你选下一首",
                            "播放",
                            accent,
                            Some(CardAction::PlayNewSongs(new_songs.clone())),
                        );
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_discover_card(
    parent: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    icons: &IconLibrary,
    material: &Handle<GlassMaterial>,
    number: &str,
    kind_label: &str,
    title: &str,
    description: &str,
    action_label: &str,
    accent: Color,
    on_click: Option<CardAction>,
) {
    let mut entity = parent.spawn((
        Node {
            flex_grow: 1.0,
            flex_basis: px(0.0),
            min_width: px(0.0),
            height: px(124.0),
            border_radius: BorderRadius::all(px(26.0)),
            padding: UiRect::all(px(16.0)),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SpaceBetween,
            flex_shrink: 0.0,
            ..default()
        },
        MaterialNode(material.clone()),
    ));

    if let Some(action) = on_click {
        entity.observe(
            move |_: On<PointerClick>, mut state: ResMut<AppState>, source: Res<SourceService>| {
                match &action {
                    CardAction::OpenPlaylist(id) => open_playlist(&mut state, &source, *id),
                    CardAction::OpenNewSongs(songs) => {
                        if songs.is_empty() {
                            state.show_toast("暂时没有新歌推荐", ToastTone::Info, 2.5);
                        } else {
                            let playlist = Playlist {
                                id: 0,
                                name: "新歌速递".to_string(),
                                cover_url: songs
                                    .first()
                                    .map(|song| song.cover_url.clone())
                                    .unwrap_or_default(),
                                creator: "BOB 精选".to_string(),
                                description: "来自网易云音乐的新歌推荐".to_string(),
                                play_count: 0,
                                track_count: songs.len() as u64,
                                tracks: songs.as_ref().clone(),
                            };
                            open_virtual_playlist(&mut state, playlist);
                        }
                    }
                    CardAction::PlayNewSongs(songs) => {
                        if songs.is_empty() {
                            state.show_toast("暂时没有可播放的推荐歌曲", ToastTone::Info, 2.5);
                        } else {
                            play_list(&mut state, &source, songs, 0);
                        }
                    }
                }
            },
        );
    }

    entity.with_children(|card| {
        // 顶部：编号 + 类型标签；右侧动作
        card.spawn(Node {
            width: percent(100.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: px(6.0),
            ..default()
        })
        .with_children(|row| {
            row.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(7.0),
                ..default()
            })
            .with_children(|left| {
                left.spawn((
                    Node {
                        padding: UiRect::axes(px(6.0), px(2.0)),
                        border_radius: BorderRadius::all(px(7.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.08)),
                    Pickable::IGNORE,
                ))
                .with_children(|tag| {
                    spawn_text(tag, &fonts.medium, number, 11.0, text_secondary());
                });
                spawn_text(left, &fonts.medium, kind_label, 11.0, text_tertiary());
            });

            row.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(3.0),
                flex_shrink: 0.0,
                ..default()
            })
            .with_children(|right| {
                spawn_text(right, &fonts.medium, action_label, 11.0, accent);
                right.spawn(icon(icons, Icon::ArrowUpRight, accent, 11.0));
            });
        });

        // 主标题
        spawn_text(card, &fonts.bold, title, 18.0, text_primary());

        // 底部：指标描述 + 迷你均衡器
        card.spawn(Node {
            width: percent(100.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: px(8.0),
            height: px(16.0),
            ..default()
        })
        .with_children(|bottom| {
            spawn_text(bottom, &fonts.regular, description, 12.0, text_secondary());

            bottom
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::FlexEnd,
                        column_gap: px(3.0),
                        height: px(14.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|bars| {
                    for (j, height) in [5.0f32, 10.0, 7.0, 13.0, 9.0, 4.0, 11.0]
                        .into_iter()
                        .enumerate()
                    {
                        let alpha = 0.72 - j as f32 * 0.06;
                        bars.spawn((
                            Node {
                                width: px(3.0),
                                height: px(height),
                                border_radius: BorderRadius::all(px(2.0)),
                                ..default()
                            },
                            BackgroundColor(accent.with_alpha(alpha)),
                            Pickable::IGNORE,
                        ));
                    }
                });
        });
    });
}

fn spawn_discover_error_card(
    parent: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    material: &Handle<GlassMaterial>,
    message: &str,
) {
    parent
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: px(0.0),
                height: px(124.0),
                border_radius: BorderRadius::all(px(26.0)),
                padding: UiRect::axes(px(24.0), px(16.0)),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            MaterialNode(material.clone()),
        ))
        .observe(
            |_: On<PointerClick>, mut state: ResMut<AppState>, source: Res<SourceService>| {
                state.home = LoadState::Loading;
                state.bump();
                source.send(SourceCommand::LoadHome);
            },
        )
        .with_children(|card| {
            card.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(6.0),
                ..default()
            })
            .with_children(|col| {
                spawn_text(col, &fonts.bold, "发现页加载失败", 19.0, text_primary());
                spawn_text(
                    col,
                    &fonts.regular,
                    &truncate_chars(message, 56),
                    12.5,
                    text_secondary(),
                );
                spawn_text(
                    col,
                    &fonts.regular,
                    "点击此处或右侧按钮重试",
                    11.0,
                    text_tertiary(),
                );
            });

            card.spawn((
                Node {
                    padding: UiRect::axes(px(18.0), px(9.0)),
                    border_radius: BorderRadius::all(px(14.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.545, 0.914, 1.0, 0.18)),
            ))
            .with_children(|button| {
                spawn_text(button, &fonts.bold, "重试", 13.0, accent_ice());
            });
        });
}

// ---------------------------------------------------------------------------
// 搜索面板
// ---------------------------------------------------------------------------

fn build_search_panel(
    parent: &mut ChildSpawnerCommands,
    state: &AppState,
    fonts: &UiFonts,
    icons: &IconLibrary,
) {
    let has_keyword = !state.search_keyword.trim().is_empty();
    let tab = state.search_tab;

    let meta = if !has_keyword {
        "输入关键词开始搜索".to_string()
    } else {
        match tab {
            SearchTab::Songs => match &state.search {
                LoadState::Loading => "正在搜索…".to_string(),
                LoadState::Loaded(result) => format!("共 {} 首", result.total),
                LoadState::Failed(_) => "搜索失败".to_string(),
                LoadState::Idle => "单曲".to_string(),
            },
            SearchTab::Playlists => match &state.search_playlists {
                LoadState::Loading => "正在搜索…".to_string(),
                LoadState::Loaded(result) => format!("共 {} 个歌单", result.total),
                LoadState::Failed(_) => "搜索失败".to_string(),
                LoadState::Idle => "歌单".to_string(),
            },
        }
    };

    // 头部
    parent
        .spawn(Node {
            width: percent(100.0),
            height: px(52.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            row.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2.0),
                ..default()
            })
            .with_children(|col| {
                spawn_text(col, &fonts.bold, "搜索", 10.5, accent_ice());
                let title = if has_keyword {
                    format!("“{}”", truncate_chars(&state.search_keyword, 16))
                } else {
                    "搜索音乐".to_string()
                };
                spawn_text(col, &fonts.bold, &title, 24.0, text_primary());
            });

            row.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(12.0),
                ..default()
            })
            .with_children(|right| {
                spawn_text(right, &fonts.regular, &meta, 11.5, text_tertiary());

                right
                    .spawn((
                        Node {
                            padding: UiRect::axes(px(12.0), px(6.0)),
                            border_radius: BorderRadius::all(px(11.0)),
                            ..default()
                        },
                        BackgroundColor(fill_chip()),
                    ))
                    .observe(|_: On<PointerClick>, mut state: ResMut<AppState>| {
                        go_to_discover(&mut state);
                    })
                    .with_children(|button| {
                        spawn_text(button, &fonts.regular, "返回发现", 11.5, text_secondary());
                    });
            });
        });

    parent.spawn((
        Node {
            width: percent(100.0),
            height: px(1.0),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(hairline()),
    ));

    // 单曲 / 歌单 Tab
    parent
        .spawn(Node {
            width: percent(100.0),
            height: px(44.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(8.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            for tab_value in [SearchTab::Songs, SearchTab::Playlists] {
                let active = tab == tab_value;
                row.spawn((
                    Node {
                        padding: UiRect::axes(px(14.0), px(6.0)),
                        border_radius: BorderRadius::all(px(11.0)),
                        ..default()
                    },
                    BackgroundColor(if active {
                        Color::srgba(0.545, 0.914, 1.0, 0.18)
                    } else {
                        Color::srgba(1.0, 1.0, 1.0, 0.045)
                    }),
                ))
                .observe(
                    move |_: On<PointerClick>,
                          mut state: ResMut<AppState>,
                          source: Res<SourceService>| {
                        set_search_tab(&mut state, tab_value);
                        // 如果这是旧搜索（例如启动时只搜了单曲），切到歌单时补发请求。
                        if tab_value == SearchTab::Playlists
                            && matches!(state.search_playlists, LoadState::Idle)
                            && !state.search_keyword.trim().is_empty()
                        {
                            let keyword = state.search_keyword.clone();
                            trigger_search(&mut state, &source, &keyword);
                        }
                    },
                )
                .with_children(|button| {
                    spawn_text(
                        button,
                        if active { &fonts.bold } else { &fonts.regular },
                        tab_value.label(),
                        12.5,
                        if active {
                            accent_ice()
                        } else {
                            text_secondary()
                        },
                    );
                });
            }
        });

    // 内容区
    if !has_keyword {
        build_search_landing(parent, fonts);
        return;
    }

    match tab {
        SearchTab::Songs => build_song_search_results(parent, state, fonts, icons),
        SearchTab::Playlists => build_playlist_search_results(parent, state, fonts, icons),
    }
}

fn build_song_search_results(
    parent: &mut ChildSpawnerCommands,
    state: &AppState,
    fonts: &UiFonts,
    icons: &IconLibrary,
) {
    match &state.search {
        LoadState::Loading | LoadState::Idle => {
            spawn_text(
                parent,
                &fonts.regular,
                &format!("正在搜索「{}」…", state.search_keyword),
                13.5,
                text_secondary(),
            );
            for _ in 0..5 {
                spawn_skeleton_row(parent);
            }
        }
        LoadState::Failed(message) => {
            spawn_search_error(parent, fonts, state.search_keyword.clone(), message);
        }
        LoadState::Loaded(result) => {
            if result.items.is_empty() {
                spawn_song_empty_state(parent, fonts, &state.search_keyword);
                return;
            }
            let songs = Arc::new(result.items.clone());
            let visible = result.items.len().min(SEARCH_ROWS);
            parent
                .spawn(Node {
                    width: percent(100.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(3.0),
                    ..default()
                })
                .with_children(|list| {
                    for (index, song) in result.items.iter().take(visible).enumerate() {
                        let is_current = state.current_song().map(|s| s.id) == Some(song.id);
                        let is_playing =
                            is_current && state.status == crate::audio::PlaybackStatus::Playing;
                        spawn_song_row(
                            list,
                            fonts,
                            icons,
                            song,
                            index,
                            is_current,
                            is_playing,
                            songs.clone(),
                        );
                    }
                });

            let footer = if result.items.len() > visible {
                format!(
                    "共 {} 首，已显示前 {} 首 · 点击任意歌曲即可播放",
                    result.total, visible
                )
            } else {
                format!("共 {} 首 · 点击任意歌曲即可播放", result.items.len())
            };
            spawn_text(parent, &fonts.regular, &footer, 10.5, text_tertiary());
        }
    }
}

fn spawn_song_empty_state(parent: &mut ChildSpawnerCommands, fonts: &UiFonts, keyword: &str) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(8.0),
            padding: UiRect::top(px(24.0)),
            ..default()
        })
        .with_children(|col| {
            spawn_text(col, &fonts.bold, "没有找到相关歌曲", 17.0, text_primary());
            spawn_text(
                col,
                &fonts.regular,
                &format!(
                    "没有找到「{}」，换个关键词试试，例如：起风了 / 周杰伦",
                    truncate_chars(keyword, 18)
                ),
                12.5,
                text_secondary(),
            );
        });
}

fn build_playlist_search_results(
    parent: &mut ChildSpawnerCommands,
    state: &AppState,
    fonts: &UiFonts,
    icons: &IconLibrary,
) {
    match &state.search_playlists {
        LoadState::Loading | LoadState::Idle => {
            spawn_text(
                parent,
                &fonts.regular,
                &format!("正在搜索「{}」相关的歌单…", state.search_keyword),
                13.5,
                text_secondary(),
            );
            for _ in 0..5 {
                spawn_skeleton_row(parent);
            }
        }
        LoadState::Failed(message) => {
            spawn_search_error(parent, fonts, state.search_keyword.clone(), message);
        }
        LoadState::Loaded(result) => {
            if result.items.is_empty() {
                parent
                    .spawn(Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(8.0),
                        padding: UiRect::top(px(24.0)),
                        ..default()
                    })
                    .with_children(|col| {
                        spawn_text(col, &fonts.bold, "没有找到相关歌单", 17.0, text_primary());
                        spawn_text(
                            col,
                            &fonts.regular,
                            &format!(
                                "没有找到「{}」相关的歌单，换个关键词试试",
                                truncate_chars(&state.search_keyword, 18)
                            ),
                            12.5,
                            text_secondary(),
                        );
                    });
                return;
            }
            let visible = result.items.len().min(SEARCH_ROWS);
            parent
                .spawn(Node {
                    width: percent(100.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4.0),
                    ..default()
                })
                .with_children(|list| {
                    for playlist in result.items.iter().take(visible) {
                        spawn_playlist_row(list, fonts, icons, playlist);
                    }
                });
            spawn_text(
                parent,
                &fonts.regular,
                &format!("共 {} 个歌单 · 点击任意歌单查看曲目", result.total),
                10.5,
                text_tertiary(),
            );
        }
    }
}

fn spawn_playlist_row(
    parent: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    icons: &IconLibrary,
    playlist: &Playlist,
) {
    let playlist_id = playlist.id;
    let initial = playlist
        .name
        .chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_else(|| "歌".to_string());
    let meta = format!(
        "{} · {} 首 · {} 播放",
        truncate_chars(playlist.display_creator(), 10),
        playlist.track_count,
        format_play_count(playlist.play_count)
    );

    parent
        .spawn((
            Node {
                width: percent(100.0),
                height: px(54.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(12.0),
                padding: UiRect::axes(px(10.0), px(0.0)),
                border_radius: BorderRadius::all(px(14.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.035)),
        ))
        .observe(
            move |_: On<PointerClick>, mut state: ResMut<AppState>, source: Res<SourceService>| {
                open_playlist(&mut state, &source, playlist_id);
            },
        )
        .with_children(|row| {
            row.spawn((
                Node {
                    width: px(38.0),
                    height: px(38.0),
                    border_radius: BorderRadius::all(px(12.0)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.608, 0.549, 1.0, 0.22)),
                Pickable::IGNORE,
            ))
            .with_children(|tile| {
                spawn_text(tile, &fonts.bold, &initial, 14.0, text_primary());
            });

            row.spawn(Node {
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                row_gap: px(2.0),
                ..default()
            })
            .with_children(|col| {
                spawn_text(
                    col,
                    &fonts.bold,
                    &truncate_chars(&playlist.name, 22),
                    14.0,
                    text_primary(),
                );
                spawn_text(
                    col,
                    &fonts.regular,
                    &truncate_chars(&meta, 34),
                    11.0,
                    text_tertiary(),
                );
            });

            row.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(3.0),
                ..default()
            })
            .with_children(|right| {
                spawn_text(right, &fonts.medium, "打开", 11.0, accent_ice());
                right.spawn(icon(icons, Icon::ChevronRight, accent_ice(), 12.0));
            });
        });
}

fn build_search_landing(parent: &mut ChildSpawnerCommands, fonts: &UiFonts) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(14.0),
            padding: UiRect::top(px(8.0)),
            ..default()
        })
        .with_children(|col| {
            spawn_text(col, &fonts.bold, "热门搜索", 12.0, text_primary());

            col.spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                row_gap: px(10.0),
                column_gap: px(10.0),
                ..default()
            })
            .with_children(|row| {
                for keyword in HOT_KEYWORDS {
                    spawn_keyword_chip(row, fonts, keyword);
                }
            });

            spawn_text(
                col,
                &fonts.regular,
                "点击上方热词，或在上方输入框输入歌名、歌手、专辑，按 Enter 搜索。",
                12.5,
                text_secondary(),
            );
            spawn_text(
                col,
                &fonts.regular,
                "搜索到歌曲后，点击任意一行即可播放；真实频谱会立即点亮星环与极光。",
                12.0,
                text_tertiary(),
            );
        });
}

pub fn spawn_keyword_chip(parent: &mut ChildSpawnerCommands, fonts: &UiFonts, keyword: &str) {
    let keyword_owned = keyword.to_string();
    parent
        .spawn((
            Node {
                padding: UiRect::axes(px(14.0), px(9.0)),
                border_radius: BorderRadius::all(px(13.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.065)),
        ))
        .observe(
            move |_: On<PointerClick>,
                  mut state: ResMut<AppState>,
                  source: Res<SourceService>,
                  mut input: Query<&mut EditableText, With<SearchInput>>| {
                if let Ok(mut editable) = input.single_mut() {
                    editable.editor.set_text(&keyword_owned);
                }
                trigger_search(&mut state, &source, &keyword_owned);
            },
        )
        .with_children(|chip| {
            spawn_text(chip, &fonts.regular, keyword, 13.5, text_primary());
        });
}

// ---------------------------------------------------------------------------
// 歌单详情
// ---------------------------------------------------------------------------

fn build_playlist_panel(
    parent: &mut ChildSpawnerCommands,
    state: &AppState,
    fonts: &UiFonts,
    icons: &IconLibrary,
) {
    let loaded_songs: Option<Arc<Vec<Song>>> = match &state.playlist {
        LoadState::Loaded(playlist) => Some(Arc::new(playlist.tracks.clone())),
        _ => None,
    };

    parent
        .spawn(Node {
            width: percent(100.0),
            height: px(64.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(14.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Node {
                    padding: UiRect::axes(px(11.0), px(7.0)),
                    border_radius: BorderRadius::all(px(11.0)),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(3.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(fill_chip()),
            ))
            .hover_background(fill_chip(), Color::srgba(1.0, 1.0, 1.0, 0.12))
            .observe(|_: On<PointerClick>, mut state: ResMut<AppState>| {
                leave_playlist(&mut state);
            })
            .with_children(|button| {
                button.spawn(icon(icons, Icon::ChevronLeft, text_secondary(), 13.0));
                spawn_text(button, &fonts.medium, "返回", 11.5, text_secondary());
            });

            row.spawn(Node {
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                row_gap: px(2.0),
                ..default()
            })
            .with_children(|col| match &state.playlist {
                LoadState::Loaded(playlist) => {
                    spawn_text(
                        col,
                        &fonts.bold,
                        &truncate_chars(&playlist.name, 18),
                        22.0,
                        text_primary(),
                    );
                    let meta = format!(
                        "{} · {} 首",
                        truncate_chars(playlist.display_creator(), 12),
                        playlist.track_count.max(playlist.tracks.len() as u64)
                    );
                    spawn_text(col, &fonts.regular, &meta, 11.5, text_secondary());
                    if !playlist.description.is_empty() {
                        spawn_text(
                            col,
                            &fonts.regular,
                            &truncate_chars(&playlist.description, 36),
                            10.5,
                            text_tertiary(),
                        );
                    }
                }
                LoadState::Loading | LoadState::Idle => {
                    spawn_text(col, &fonts.bold, "歌单", 22.0, text_primary());
                    spawn_text(col, &fonts.regular, "正在加载歌单…", 11.5, text_secondary());
                }
                LoadState::Failed(_) => {
                    spawn_text(col, &fonts.bold, "歌单加载失败", 22.0, text_primary());
                    spawn_text(col, &fonts.regular, "请稍后重试", 11.5, text_secondary());
                }
            });

            if let Some(songs) = loaded_songs.clone() {
                row.spawn((
                    Node {
                        padding: UiRect::axes(px(16.0), px(9.0)),
                        border_radius: BorderRadius::all(px(13.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(accent_ice()),
                ))
                .observe(
                    move |_: On<PointerClick>,
                          mut state: ResMut<AppState>,
                          source: Res<SourceService>| {
                        if songs.is_empty() {
                            state.show_toast("这个歌单里还没有可播放的歌曲", ToastTone::Info, 2.5);
                        } else {
                            play_list(&mut state, &source, &songs, 0);
                        }
                    },
                )
                .with_children(|button| {
                    spawn_text(button, &fonts.bold, "▶ 播放全部", 12.0, ink_deep());
                });
            }
        });

    parent.spawn((
        Node {
            width: percent(100.0),
            height: px(1.0),
            margin: UiRect::vertical(px(8.0)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(hairline()),
    ));

    match &state.playlist {
        LoadState::Idle | LoadState::Loading => {
            for _ in 0..5 {
                spawn_skeleton_row(parent);
            }
        }
        LoadState::Failed(message) => {
            let playlist_id = state.playlist_id;
            parent
                .spawn(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(12.0),
                    padding: UiRect::top(px(20.0)),
                    ..default()
                })
                .with_children(|col| {
                    spawn_text(col, &fonts.bold, "无法加载歌单", 17.0, text_primary());
                    spawn_text(col, &fonts.regular, message, 12.5, text_secondary());
                    col.spawn((
                        Node {
                            padding: UiRect::axes(px(16.0), px(8.0)),
                            border_radius: BorderRadius::all(px(12.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.545, 0.914, 1.0, 0.18)),
                    ))
                    .observe(
                        move |_: On<PointerClick>,
                              mut state: ResMut<AppState>,
                              source: Res<SourceService>| {
                            if let Some(id) = playlist_id {
                                state.playlist = LoadState::Loading;
                                state.bump();
                                source.send(SourceCommand::LoadPlaylist { playlist_id: id });
                            }
                        },
                    )
                    .with_children(|button| {
                        spawn_text(button, &fonts.bold, "重试", 13.0, accent_ice());
                    });
                });
        }
        LoadState::Loaded(playlist) => {
            if playlist.tracks.is_empty() {
                spawn_text(
                    parent,
                    &fonts.regular,
                    "这个歌单里还没有可播放的歌曲",
                    13.5,
                    text_secondary(),
                );
                return;
            }
            let songs = Arc::new(playlist.tracks.clone());
            let visible = playlist.tracks.len().min(PLAYLIST_ROWS);
            parent
                .spawn(Node {
                    width: percent(100.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(3.0),
                    ..default()
                })
                .with_children(|list| {
                    for (index, song) in playlist.tracks.iter().take(visible).enumerate() {
                        let is_current = state.current_song().map(|s| s.id) == Some(song.id);
                        let is_playing =
                            is_current && state.status == crate::audio::PlaybackStatus::Playing;
                        spawn_song_row(
                            list,
                            fonts,
                            icons,
                            song,
                            index,
                            is_current,
                            is_playing,
                            songs.clone(),
                        );
                    }
                });

            if playlist.tracks.len() > visible {
                spawn_text(
                    parent,
                    &fonts.regular,
                    &format!(
                        "已显示前 {} 首 · 「播放全部」会把全部 {} 首加入播放队列",
                        visible,
                        playlist.tracks.len()
                    ),
                    10.5,
                    text_tertiary(),
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 正在播放全屏页
// ---------------------------------------------------------------------------

fn build_now_playing_panel(
    parent: &mut ChildSpawnerCommands,
    state: &AppState,
    fonts: &UiFonts,
    icons: &IconLibrary,
) {
    parent
        .spawn(Node {
            width: percent(100.0),
            flex_direction: FlexDirection::Column,
            row_gap: px(8.0),
            ..default()
        })
        .with_children(|col| {
            // 标题区
            col.spawn(Node {
                width: percent(100.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(12.0),
                ..default()
            })
            .with_children(|row| {
                row.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(2.0),
                    flex_grow: 1.0,
                    ..default()
                })
                .with_children(|title_col| {
                    spawn_text(title_col, &fonts.bold, "正在播放", 10.5, accent_ice());
                    title_col.spawn((
                        DynamicLabel::FullTitle,
                        Text::new("等待第一首歌"),
                        TextFont {
                            font: fonts.bold.clone().into(),
                            font_size: FontSize::Px(28.0),
                            ..default()
                        },
                        TextColor(text_primary()),
                        TextLayout::no_wrap(),
                        Pickable::IGNORE,
                    ));
                });

                row.spawn((
                    Node {
                        padding: UiRect::axes(px(10.0), px(5.0)),
                        border_radius: BorderRadius::all(px(10.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.08)),
                ))
                .with_children(|pill| {
                    pill.spawn((
                        DynamicLabel::FullQuality,
                        Text::new("320kbps · MP3"),
                        TextFont {
                            font: fonts.regular.clone().into(),
                            font_size: FontSize::Px(10.5),
                            ..default()
                        },
                        TextColor(text_secondary()),
                        TextLayout::no_wrap(),
                        Pickable::IGNORE,
                    ));
                });
            });

            col.spawn((
                DynamicLabel::FullArtist,
                Text::new("BOB · 网易云音乐"),
                TextFont {
                    font: fonts.regular.clone().into(),
                    font_size: FontSize::Px(13.5),
                    ..default()
                },
                TextColor(text_secondary()),
                TextLayout::no_wrap(),
                Pickable::IGNORE,
            ));
            col.spawn((
                DynamicLabel::FullMeta,
                Text::new("在发现页或搜索页开始播放"),
                TextFont {
                    font: fonts.regular.clone().into(),
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(text_tertiary()),
                TextLayout::no_wrap(),
                Pickable::IGNORE,
            ));

            // 7 行歌词（当前句固定在第 4 行，即 slot 3）
            col.spawn(Node {
                width: percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: px(6.0),
                margin: UiRect::top(px(10.0)),
                ..default()
            })
            .with_children(|lyrics| {
                for slot in 0..7 {
                    let is_active = slot == 3;
                    let size = if is_active {
                        21.0
                    } else if slot == 2 || slot == 4 {
                        15.0
                    } else {
                        13.5
                    };
                    let color = if is_active {
                        text_primary()
                    } else if slot == 2 || slot == 4 {
                        text_secondary()
                    } else {
                        text_hint()
                    };
                    lyrics
                        .spawn(Node {
                            min_height: px(if is_active { 32.0 } else { 26.0 }),
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: px(10.0),
                            ..default()
                        })
                        .with_children(|row| {
                            row.spawn((
                                FullLyricBar(slot),
                                Node {
                                    width: px(3.0),
                                    height: px(if is_active { 24.0 } else { 14.0 }),
                                    border_radius: BorderRadius::all(px(2.0)),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                BackgroundColor(if is_active { accent_ice() } else { Color::NONE }),
                                Pickable::IGNORE,
                            ));
                            row.spawn((
                                FullLyricText(slot),
                                Text::new(""),
                                TextFont {
                                    font: if is_active {
                                        fonts.bold.clone().into()
                                    } else {
                                        fonts.regular.clone().into()
                                    },
                                    font_size: FontSize::Px(size),
                                    ..default()
                                },
                                TextColor(color),
                                TextLayout::no_wrap(),
                                Pickable::IGNORE,
                            ));
                        });
                }
            });

            col.spawn(Node {
                flex_grow: 1.0,
                ..default()
            });

            // 进度条
            col.spawn(Node {
                width: percent(100.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(10.0),
                ..default()
            })
            .with_children(|progress| {
                spawn_dynamic_text(progress, fonts, "00:00", 10.5, DynamicLabel::CurrentTime);
                spawn_seek_track(progress);
                spawn_dynamic_text(progress, fonts, "00:00", 10.5, DynamicLabel::TotalTime);
            });

            // 控制按钮
            col.spawn(Node {
                width: percent(100.0),
                height: px(46.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                column_gap: px(14.0),
                ..default()
            })
            .with_children(|controls| {
                // 红心
                controls
                    .spawn((
                        Node {
                            width: px(36.0),
                            height: px(36.0),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            border_radius: BorderRadius::all(px(50.0)),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(Color::srgba(1.0, 0.557, 0.478, 0.12)),
                    ))
                    .hover_background(
                        Color::srgba(1.0, 0.557, 0.478, 0.12),
                        Color::srgba(1.0, 0.557, 0.478, 0.24),
                    )
                    .observe(|_: On<PointerClick>, mut state: ResMut<AppState>| {
                        if state.current_song().is_some() {
                            toggle_like(&mut state);
                        }
                    })
                    .with_children(|button| {
                        button.spawn((
                            DynamicIcon::Heart,
                            icon(icons, Icon::Heart, text_tertiary(), 16.0),
                        ));
                    });

                // 上一首
                controls
                    .spawn((
                        Node {
                            width: px(38.0),
                            height: px(38.0),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            border_radius: BorderRadius::all(px(12.0)),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                    ))
                    .hover_background(Color::NONE, Color::srgba(1.0, 1.0, 1.0, 0.07))
                    .observe(
                        |_: On<PointerClick>,
                         mut state: ResMut<AppState>,
                         source: Res<SourceService>,
                         audio: Res<crate::audio::AudioService>| {
                            prev_track(&mut state, &source, &audio);
                        },
                    )
                    .with_children(|button| {
                        button.spawn(icon(icons, Icon::Previous, text_secondary(), 19.0));
                    });

                // 播放 / 暂停
                controls
                    .spawn((
                        Node {
                            width: px(48.0),
                            height: px(48.0),
                            border_radius: BorderRadius::all(px(50.0)),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(accent_ice()),
                    ))
                    .hover_background(accent_ice(), Color::srgba(0.68, 0.96, 1.0, 1.0))
                    .observe(
                        |_: On<PointerClick>,
                         mut state: ResMut<AppState>,
                         source: Res<SourceService>,
                         audio: Res<crate::audio::AudioService>| {
                            toggle_play(&mut state, &source, &audio);
                        },
                    )
                    .with_children(|play| {
                        play.spawn((
                            DynamicIcon::PlayGlyph,
                            icon(icons, Icon::Play, ink_deep(), 19.0),
                        ));
                    });

                // 下一首
                controls
                    .spawn((
                        Node {
                            width: px(38.0),
                            height: px(38.0),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            border_radius: BorderRadius::all(px(12.0)),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                    ))
                    .hover_background(Color::NONE, Color::srgba(1.0, 1.0, 1.0, 0.07))
                    .observe(
                        |_: On<PointerClick>,
                         mut state: ResMut<AppState>,
                         source: Res<SourceService>| {
                            next_track(&mut state, &source);
                        },
                    )
                    .with_children(|button| {
                        button.spawn(icon(icons, Icon::Next, text_secondary(), 19.0));
                    });

                // 循环模式
                controls
                    .spawn((
                        Node {
                            padding: UiRect::axes(px(11.0), px(7.0)),
                            border_radius: BorderRadius::all(px(11.0)),
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: px(6.0),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(fill_chip()),
                    ))
                    .hover_background(fill_chip(), Color::srgba(1.0, 1.0, 1.0, 0.12))
                    .observe(|_: On<PointerClick>, mut state: ResMut<AppState>| {
                        toggle_repeat(&mut state);
                    })
                    .with_children(|button| {
                        button.spawn((
                            DynamicIcon::Repeat,
                            icon(icons, Icon::Repeat, text_secondary(), 15.0),
                        ));
                        spawn_dynamic_text(button, fonts, "列表循环", 11.0, DynamicLabel::Repeat);
                    });
            });

            // 舞台模式
            col.spawn(Node {
                width: percent(100.0),
                flex_direction: FlexDirection::Row,
                column_gap: px(8.0),
                ..default()
            })
            .with_children(|row| {
                for mode in StageMode::ALL {
                    let active = mode == state.stage_mode;
                    row.spawn((
                        Node {
                            flex_grow: 1.0,
                            height: px(32.0),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            border_radius: BorderRadius::all(px(12.0)),
                            ..default()
                        },
                        BackgroundColor(if active {
                            Color::srgba(0.545, 0.914, 1.0, 0.18)
                        } else {
                            Color::srgba(1.0, 1.0, 1.0, 0.045)
                        }),
                    ))
                    .observe(move |_: On<PointerClick>, mut state: ResMut<AppState>| {
                        set_stage_mode(&mut state, mode);
                    })
                    .with_children(|button| {
                        spawn_text(
                            button,
                            if active { &fonts.bold } else { &fonts.regular },
                            mode.label(),
                            12.0,
                            if active {
                                accent_ice()
                            } else {
                                text_secondary()
                            },
                        );
                    });
                }
            });
        });
}

fn spawn_dynamic_text(
    parent: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    initial: &str,
    size: f32,
    label: super::DynamicLabel,
) -> Entity {
    parent
        .spawn((
            label,
            Text::new(initial),
            TextFont {
                font: fonts.regular.clone().into(),
                font_size: FontSize::Px(size),
                ..default()
            },
            TextColor(text_secondary()),
            TextLayout::no_wrap(),
            Pickable::IGNORE,
        ))
        .id()
}

fn spawn_seek_track(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            ProgressTrack,
            Node {
                flex_grow: 1.0,
                height: px(20.0),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .observe(
            |click: On<PointerClick>,
             mut state: ResMut<AppState>,
             audio: Res<crate::audio::AudioService>| {
                if state.duration_ms == 0 {
                    return;
                }
                let fraction = click
                    .hit
                    .position
                    .map(|p| (p.x + 0.5).clamp(0.0, 1.0))
                    .unwrap_or(0.0);
                let target = (state.duration_ms as f32 * fraction) as u64;
                crate::state::seek_to(&mut state, &audio, target);
            },
        )
        .with_children(|hit| {
            hit.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0.0),
                    top: px(8.0),
                    width: percent(100.0),
                    height: px(4.0),
                    border_radius: BorderRadius::all(px(2.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.12)),
                Pickable::IGNORE,
            ))
            .with_children(|track| {
                track.spawn((
                    BarTarget::ProgressFill,
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(0.0),
                        top: px(0.0),
                        width: percent(0.0),
                        height: px(4.0),
                        border_radius: BorderRadius::all(px(2.0)),
                        ..default()
                    },
                    BackgroundColor(accent_ice()),
                    Pickable::IGNORE,
                ));
                track.spawn((
                    BarTarget::ProgressThumb,
                    Node {
                        position_type: PositionType::Absolute,
                        left: percent(0.0),
                        top: px(-3.0),
                        width: px(10.0),
                        height: px(10.0),
                        border_radius: BorderRadius::all(px(5.0)),
                        ..default()
                    },
                    BackgroundColor(Color::WHITE),
                    Pickable::IGNORE,
                ));
            });
        });
}

// ---------------------------------------------------------------------------
// 音乐库
// ---------------------------------------------------------------------------

fn build_library_panel(
    parent: &mut ChildSpawnerCommands,
    state: &AppState,
    fonts: &UiFonts,
    icons: &IconLibrary,
) {
    let tab = state.library_tab;

    parent
        .spawn(Node {
            width: percent(100.0),
            height: px(52.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            row.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2.0),
                ..default()
            })
            .with_children(|col| {
                spawn_text(col, &fonts.bold, "我的音乐", 10.5, accent_ice());
                spawn_text(col, &fonts.bold, "音乐库", 24.0, text_primary());
            });

            let account_hint = match &state.account {
                Some(account) => format!("{} · 已登录", truncate_chars(account.display_name(), 10)),
                None => "未登录 · 点击左侧扫码登录".to_string(),
            };
            spawn_text(row, &fonts.regular, &account_hint, 11.0, text_tertiary());
        });

    parent.spawn((
        Node {
            width: percent(100.0),
            height: px(1.0),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(hairline()),
    ));

    // 我喜欢的音乐 / 最近播放 / 网易云歌单 Tab
    parent
        .spawn(Node {
            width: percent(100.0),
            height: px(44.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(8.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            for tab_value in [LibraryTab::Liked, LibraryTab::Recent, LibraryTab::Cloud] {
                let active = tab == tab_value;
                let label = match tab_value {
                    LibraryTab::Liked => format!("{} {}", tab_value.label(), state.liked.len()),
                    LibraryTab::Recent => format!("{} {}", tab_value.label(), state.recent.len()),
                    LibraryTab::Cloud => tab_value.label().to_string(),
                };
                row.spawn((
                    Node {
                        padding: UiRect::axes(px(14.0), px(6.0)),
                        border_radius: BorderRadius::all(px(11.0)),
                        ..default()
                    },
                    BackgroundColor(if active {
                        Color::srgba(0.545, 0.914, 1.0, 0.18)
                    } else {
                        Color::srgba(1.0, 1.0, 1.0, 0.045)
                    }),
                ))
                .observe(move |_: On<PointerClick>, mut state: ResMut<AppState>| {
                    set_library_tab(&mut state, tab_value);
                })
                .with_children(|button| {
                    spawn_text(
                        button,
                        if active { &fonts.bold } else { &fonts.regular },
                        &label,
                        12.5,
                        if active {
                            accent_ice()
                        } else {
                            text_secondary()
                        },
                    );
                });
            }
        });

    if tab == LibraryTab::Cloud {
        build_cloud_playlists(parent, state, fonts, icons);
        return;
    }

    let (title, songs, empty_title, empty_desc): (&str, &[Song], &str, &str) = match tab {
        LibraryTab::Liked => (
            "我喜欢的音乐",
            &state.liked,
            "还没有收藏的歌曲",
            "播放一首歌后，点击播放坞的 ♥ 收藏它，这里就会出现你喜欢的音乐。",
        ),
        LibraryTab::Recent => (
            "最近播放",
            &state.recent,
            "还没有播放记录",
            "从发现页或搜索页播放一首歌，BOB 会在这里记住最近的 50 首。",
        ),
        LibraryTab::Cloud => unreachable!("cloud tab handled above"),
    };

    if songs.is_empty() {
        spawn_library_empty(parent, fonts, empty_title, empty_desc, None);
        return;
    }

    // 播放全部 + 列表
    let all_songs = Arc::new(songs.to_vec());
    spawn_list_header(parent, fonts, title, all_songs.clone());

    let visible = songs.len().min(PLAYLIST_ROWS);
    parent
        .spawn(Node {
            width: percent(100.0),
            flex_direction: FlexDirection::Column,
            row_gap: px(3.0),
            ..default()
        })
        .with_children(|list| {
            for (index, song) in songs.iter().take(visible).enumerate() {
                let is_current = state.current_song().map(|s| s.id) == Some(song.id);
                let is_playing =
                    is_current && state.status == crate::audio::PlaybackStatus::Playing;
                spawn_song_row(
                    list,
                    fonts,
                    icons,
                    song,
                    index,
                    is_current,
                    is_playing,
                    all_songs.clone(),
                );
            }
        });

    if songs.len() > visible {
        spawn_text(
            parent,
            &fonts.regular,
            &format!(
                "已显示前 {} 首 · 「播放全部」会播放全部 {} 首",
                visible,
                songs.len()
            ),
            10.5,
            text_tertiary(),
        );
    }
}

fn spawn_library_empty(
    parent: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    title: &str,
    description: &str,
    login_action: Option<()>,
) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            flex_grow: 1.0,
            row_gap: px(10.0),
            ..default()
        })
        .with_children(|col| {
            spawn_text(col, &fonts.bold, title, 19.0, text_primary());
            col.spawn(Node {
                max_width: px(460.0),
                justify_content: JustifyContent::Center,
                ..default()
            })
            .with_children(|wrap| {
                spawn_text(wrap, &fonts.regular, description, 12.5, text_secondary());
            });

            if login_action.is_some() {
                col.spawn((
                    Node {
                        padding: UiRect::axes(px(18.0), px(9.0)),
                        border_radius: BorderRadius::all(px(13.0)),
                        ..default()
                    },
                    BackgroundColor(accent_ice()),
                ))
                .observe(
                    |_: On<PointerClick>,
                     mut state: ResMut<AppState>,
                     source: Res<SourceService>| {
                        open_login_modal(&mut state, &source);
                    },
                )
                .with_children(|button| {
                    spawn_text(button, &fonts.bold, "扫码登录", 13.0, ink_deep());
                });
            } else {
                col.spawn((
                    Node {
                        padding: UiRect::axes(px(18.0), px(9.0)),
                        border_radius: BorderRadius::all(px(13.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.545, 0.914, 1.0, 0.18)),
                ))
                .observe(|_: On<PointerClick>, mut state: ResMut<AppState>| {
                    go_to_discover(&mut state);
                })
                .with_children(|button| {
                    spawn_text(button, &fonts.bold, "去发现好音乐", 13.0, accent_ice());
                });
            }
        });
}

fn spawn_list_header(
    parent: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    title: &str,
    all_songs: Arc<Vec<Song>>,
) {
    parent
        .spawn(Node {
            width: percent(100.0),
            height: px(36.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            spawn_text(row, &fonts.bold, title, 13.5, text_primary());
            row.spawn((
                Node {
                    padding: UiRect::axes(px(14.0), px(6.0)),
                    border_radius: BorderRadius::all(px(11.0)),
                    ..default()
                },
                BackgroundColor(accent_ice()),
            ))
            .observe(
                move |_: On<PointerClick>,
                      mut state: ResMut<AppState>,
                      source: Res<SourceService>| {
                    play_list(&mut state, &source, &all_songs, 0);
                },
            )
            .with_children(|button| {
                spawn_text(button, &fonts.bold, "▶ 播放全部", 11.5, ink_deep());
            });
        });
}

fn build_cloud_playlists(
    parent: &mut ChildSpawnerCommands,
    state: &AppState,
    fonts: &UiFonts,
    icons: &IconLibrary,
) {
    let Some(account) = &state.account else {
        spawn_library_empty(
            parent,
            fonts,
            "登录后查看你的网易云歌单",
            "点击左侧账号卡片或下方按钮，用网易云音乐 App 扫码登录。Cookie 只保存在本机。",
            Some(()),
        );
        return;
    };

    parent
        .spawn(Node {
            width: percent(100.0),
            height: px(38.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            spawn_text(
                row,
                &fonts.bold,
                &format!(
                    "{} 的歌单 · UID {}",
                    truncate_chars(account.display_name(), 12),
                    account.user_id
                ),
                13.0,
                text_primary(),
            );
            row.spawn((
                Node {
                    padding: UiRect::axes(px(12.0), px(5.0)),
                    border_radius: BorderRadius::all(px(10.0)),
                    ..default()
                },
                BackgroundColor(fill_chip()),
            ))
            .observe(
                |_: On<PointerClick>, mut state: ResMut<AppState>, source: Res<SourceService>| {
                    refresh_user_playlists(&mut state, &source);
                },
            )
            .with_children(|button| {
                spawn_text(button, &fonts.regular, "刷新", 11.0, text_secondary());
            });
        });

    match &state.user_playlists {
        LoadState::Idle | LoadState::Loading => {
            spawn_text(
                parent,
                &fonts.regular,
                "正在同步你的网易云歌单…",
                12.5,
                text_secondary(),
            );
            for _ in 0..4 {
                spawn_skeleton_row(parent);
            }
        }
        LoadState::Failed(message) => {
            parent
                .spawn(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(10.0),
                    padding: UiRect::top(px(16.0)),
                    ..default()
                })
                .with_children(|col| {
                    spawn_text(col, &fonts.bold, "歌单加载失败", 16.0, text_primary());
                    spawn_text(col, &fonts.regular, message, 12.5, text_secondary());
                    col.spawn((
                        Node {
                            padding: UiRect::axes(px(16.0), px(8.0)),
                            border_radius: BorderRadius::all(px(12.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.545, 0.914, 1.0, 0.18)),
                    ))
                    .observe(
                        |_: On<PointerClick>,
                         mut state: ResMut<AppState>,
                         source: Res<SourceService>| {
                            refresh_user_playlists(&mut state, &source);
                        },
                    )
                    .with_children(|button| {
                        spawn_text(button, &fonts.bold, "重试", 13.0, accent_ice());
                    });
                });
        }
        LoadState::Loaded(playlists) => {
            if playlists.is_empty() {
                spawn_text(
                    parent,
                    &fonts.regular,
                    "这个账号下还没有可见的歌单",
                    13.0,
                    text_secondary(),
                );
                return;
            }
            parent
                .spawn(Node {
                    width: percent(100.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4.0),
                    ..default()
                })
                .with_children(|list| {
                    for playlist in playlists.iter().take(8) {
                        spawn_playlist_row(list, fonts, icons, playlist);
                    }
                });
            spawn_text(
                parent,
                &fonts.regular,
                &format!(
                    "共 {} 个歌单 · 点击任意歌单查看曲目（含「我喜欢的音乐」）",
                    playlists.len()
                ),
                10.5,
                text_tertiary(),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 播放队列抽屉
// ---------------------------------------------------------------------------

fn build_queue_panel(
    parent: &mut ChildSpawnerCommands,
    state: &AppState,
    fonts: &UiFonts,
    icons: &IconLibrary,
) {
    parent
        .spawn(Node {
            width: percent(100.0),
            height: px(36.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            row.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(8.0),
                ..default()
            })
            .with_children(|left| {
                spawn_text(left, &fonts.bold, "播放队列", 11.5, accent_ice());
                spawn_text(
                    left,
                    &fonts.regular,
                    &format!("{} 首", state.queue.len()),
                    11.0,
                    text_tertiary(),
                );
            });

            row.spawn((
                Node {
                    padding: UiRect::axes(px(10.0), px(5.0)),
                    border_radius: BorderRadius::all(px(10.0)),
                    ..default()
                },
                BackgroundColor(fill_chip()),
            ))
            .observe(|_: On<PointerClick>, mut state: ResMut<AppState>| {
                close_queue_drawer(&mut state);
            })
            .with_children(|button| {
                spawn_text(button, &fonts.regular, "关闭", 11.0, text_secondary());
            });
        });

    parent.spawn((
        Node {
            width: percent(100.0),
            height: px(1.0),
            margin: UiRect::vertical(px(8.0)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(hairline()),
    ));

    if state.queue.is_empty() {
        parent
            .spawn(Node {
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(8.0),
                ..default()
            })
            .with_children(|col| {
                spawn_text(col, &fonts.bold, "播放队列是空的", 16.0, text_primary());
                spawn_text(
                    col,
                    &fonts.regular,
                    "搜索并播放一首歌，队列会自动建立",
                    11.5,
                    text_secondary(),
                );
            });
        return;
    }

    let current = state.current_index.unwrap_or(0);
    let items: Vec<(usize, Song)> = state
        .queue
        .iter()
        .enumerate()
        .skip(current)
        .take(QUEUE_ROWS)
        .map(|(index, song)| (index, song.clone()))
        .collect();
    let remaining = state.queue.len().saturating_sub(current + items.len());

    parent
        .spawn(Node {
            width: percent(100.0),
            flex_direction: FlexDirection::Column,
            row_gap: px(4.0),
            ..default()
        })
        .with_children(|list| {
            for (queue_index, song) in items {
                let is_current = Some(queue_index) == state.current_index;
                let initial = song
                    .name
                    .chars()
                    .next()
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "♪".to_string());
                let title_color = if is_current {
                    accent_ice()
                } else {
                    text_primary()
                };

                list.spawn((
                    Node {
                        width: percent(100.0),
                        height: px(42.0),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(8.0),
                        padding: UiRect::axes(px(8.0), px(0.0)),
                        border_radius: BorderRadius::all(px(13.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(if is_current {
                        Color::srgba(0.545, 0.914, 1.0, 0.13)
                    } else {
                        Color::srgba(1.0, 1.0, 1.0, 0.035)
                    }),
                ))
                .with_children(|row| {
                    // 点击主体：播放 / 暂停
                    row.spawn(Node {
                        flex_grow: 1.0,
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(9.0),
                        height: percent(100.0),
                        ..default()
                    })
                    .observe(
                        move |_: On<PointerClick>,
                              mut state: ResMut<AppState>,
                              source: Res<SourceService>,
                              audio: Res<crate::audio::AudioService>| {
                            if state.current_index == Some(queue_index) {
                                toggle_play(&mut state, &source, &audio);
                            } else {
                                state.failures_in_a_row = 0;
                                start_queue_index(&mut state, &source, queue_index);
                            }
                        },
                    )
                    .with_children(|body| {
                        body.spawn((
                            Node {
                                width: px(30.0),
                                height: px(30.0),
                                border_radius: BorderRadius::all(px(10.0)),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                flex_shrink: 0.0,
                                ..default()
                            },
                            BackgroundColor(if is_current {
                                Color::srgba(0.545, 0.914, 1.0, 0.28)
                            } else {
                                Color::srgba(0.608, 0.549, 1.0, 0.18)
                            }),
                            Pickable::IGNORE,
                        ))
                        .with_children(|tile| {
                            spawn_text(tile, &fonts.bold, &initial, 12.0, title_color);
                        });

                        body.spawn(Node {
                            flex_grow: 1.0,
                            flex_direction: FlexDirection::Column,
                            row_gap: px(1.0),
                            ..default()
                        })
                        .with_children(|col| {
                            spawn_text(
                                col,
                                &fonts.bold,
                                &truncate_chars(&song.name, 12),
                                13.0,
                                title_color,
                            );
                            spawn_text(
                                col,
                                &fonts.regular,
                                &truncate_chars(&song.short_artist(), 13),
                                10.5,
                                text_tertiary(),
                            );
                        });

                        if is_current {
                            spawn_text(body, &fonts.bold, "当前", 10.0, accent_ice());
                        }
                    });

                    // 移除按钮（独立于可点击主体，避免点击 × 时同时触发播放）
                    row.spawn((
                        Node {
                            width: px(24.0),
                            height: px(24.0),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            border_radius: BorderRadius::all(px(8.0)),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.055)),
                    ))
                    .observe(
                        move |_: On<PointerClick>,
                              mut state: ResMut<AppState>,
                              source: Res<SourceService>| {
                            remove_from_queue(&mut state, &source, queue_index);
                        },
                    )
                    .with_children(|button| {
                        button.spawn(icon(icons, Icon::Close, text_secondary(), 12.0));
                    });
                });
            }
        });

    if remaining > 0 {
        spawn_text(
            parent,
            &fonts.regular,
            &format!("后面还有 {remaining} 首待播"),
            10.5,
            text_tertiary(),
        );
    }

    parent.spawn(Node {
        flex_grow: 1.0,
        ..default()
    });

    parent
        .spawn((
            Node {
                height: px(32.0),
                width: percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(px(12.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(fill_chip()),
        ))
        .observe(|_: On<PointerClick>, mut state: ResMut<AppState>| {
            clear_upcoming(&mut state);
        })
        .with_children(|button| {
            spawn_text(button, &fonts.regular, "清空待播", 11.5, text_secondary());
        });
}

// ---------------------------------------------------------------------------
// 通用列表 / 空态 / 错误组件
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn spawn_song_row(
    parent: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    icons: &IconLibrary,
    song: &Song,
    index: usize,
    is_current: bool,
    is_playing: bool,
    songs: Arc<Vec<Song>>,
) {
    let title_color = if is_current {
        accent_ice()
    } else {
        text_primary()
    };
    let initial = song
        .name
        .chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_else(|| "♪".to_string());
    let subtitle = if song.album.is_empty() {
        song.short_artist()
    } else {
        format!("{} · {}", song.short_artist(), song.album)
    };
    let glyph_icon = if is_playing { Icon::Pause } else { Icon::Play };
    let idle_background = if is_current {
        Color::srgba(0.545, 0.914, 1.0, 0.13)
    } else {
        Color::srgba(1.0, 1.0, 1.0, 0.035)
    };
    let hover_background_color = if is_current {
        Color::srgba(0.545, 0.914, 1.0, 0.19)
    } else {
        Color::srgba(1.0, 1.0, 1.0, 0.075)
    };

    parent
        .spawn((
            Node {
                width: percent(100.0),
                height: px(46.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(10.0),
                padding: UiRect::axes(px(10.0), px(0.0)),
                border_radius: BorderRadius::all(px(14.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(idle_background),
        ))
        .hover_background(idle_background, hover_background_color)
        .observe(
            move |_: On<PointerClick>,
                  mut state: ResMut<AppState>,
                  source: Res<SourceService>,
                  audio: Res<crate::audio::AudioService>| {
                if let Some(target) = songs.get(index) {
                    if state.current_song().map(|s| s.id) == Some(target.id) {
                        toggle_play(&mut state, &source, &audio);
                    } else {
                        play_list(&mut state, &source, &songs, index);
                    }
                }
            },
        )
        .with_children(|row| {
            spawn_text(
                row,
                &fonts.regular,
                &format!("{:02}", index + 1),
                10.5,
                text_tertiary(),
            );

            row.spawn((
                Node {
                    width: px(34.0),
                    height: px(34.0),
                    border_radius: BorderRadius::all(px(11.0)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(if is_current {
                    Color::srgba(0.545, 0.914, 1.0, 0.28)
                } else {
                    Color::srgba(0.608, 0.549, 1.0, 0.18)
                }),
                Pickable::IGNORE,
            ))
            .with_children(|tile| {
                spawn_text(
                    tile,
                    &fonts.bold,
                    &initial,
                    13.0,
                    if is_current {
                        accent_ice()
                    } else {
                        text_primary()
                    },
                );
            });

            row.spawn(Node {
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                row_gap: px(1.0),
                ..default()
            })
            .with_children(|col| {
                spawn_text(
                    col,
                    &fonts.bold,
                    &truncate_chars(&song.name, 22),
                    14.0,
                    title_color,
                );
                spawn_text(
                    col,
                    &fonts.regular,
                    &truncate_chars(&subtitle, 30),
                    11.0,
                    text_tertiary(),
                );
            });

            spawn_text(
                row,
                &fonts.regular,
                &format_duration(song.duration_ms),
                11.0,
                text_tertiary(),
            );
            row.spawn(icon(
                icons,
                glyph_icon,
                if is_current {
                    accent_ice()
                } else {
                    text_tertiary()
                },
                12.0,
            ));
        });
}

fn spawn_skeleton_row(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            Node {
                width: percent(100.0),
                height: px(44.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(12.0),
                padding: UiRect::axes(px(10.0), px(0.0)),
                border_radius: BorderRadius::all(px(14.0)),
                margin: UiRect::top(px(8.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.035)),
        ))
        .with_children(|row| {
            row.spawn((
                Node {
                    width: px(34.0),
                    height: px(34.0),
                    border_radius: BorderRadius::all(px(11.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.06)),
            ));
            row.spawn((
                Node {
                    width: percent(46.0),
                    height: px(12.0),
                    border_radius: BorderRadius::all(px(6.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.06)),
            ));
        });
}

fn spawn_search_error(
    parent: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    keyword: String,
    message: &str,
) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(12.0),
            padding: UiRect::top(px(20.0)),
            ..default()
        })
        .with_children(|col| {
            spawn_text(col, &fonts.bold, "搜索失败", 17.0, text_primary());
            spawn_text(col, &fonts.regular, message, 12.5, text_secondary());
            col.spawn((
                Node {
                    padding: UiRect::axes(px(16.0), px(8.0)),
                    border_radius: BorderRadius::all(px(12.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.545, 0.914, 1.0, 0.18)),
            ))
            .observe(
                move |_: On<PointerClick>,
                      mut state: ResMut<AppState>,
                      source: Res<SourceService>| {
                    trigger_search(&mut state, &source, &keyword);
                },
            )
            .with_children(|button| {
                spawn_text(button, &fonts.bold, "重试", 13.0, accent_ice());
            });
        });
}

// ---------------------------------------------------------------------------
// 登录 / 账号弹窗
// ---------------------------------------------------------------------------

fn spawn_wrapped_text(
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
            Pickable::IGNORE,
        ))
        .id()
}

fn build_login_modal(
    parent: &mut ChildSpawnerCommands,
    state: &AppState,
    fonts: &UiFonts,
    glass: &GlassLibrary,
    icons: &IconLibrary,
) {
    parent
        .spawn((
            Node {
                width: px(490.0),
                height: px(690.0),
                border_radius: BorderRadius::all(px(32.0)),
                padding: UiRect::all(px(28.0)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Stretch,
                row_gap: px(10.0),
                ..default()
            },
            MaterialNode(glass.content.clone()),
        ))
        .with_children(|panel| {
            // 头部
            panel
                .spawn(Node {
                    width: percent(100.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    flex_shrink: 0.0,
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(2.0),
                        ..default()
                    })
                    .with_children(|col| {
                        spawn_text(col, &fonts.bold, "网易云音乐", 10.5, accent_ice());
                        let title = if state.account.is_some() {
                            "账号"
                        } else {
                            "扫码登录"
                        };
                        spawn_text(col, &fonts.bold, title, 24.0, text_primary());
                    });

                    row.spawn((
                        Node {
                            width: px(32.0),
                            height: px(32.0),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            border_radius: BorderRadius::all(px(10.0)),
                            ..default()
                        },
                        BackgroundColor(fill_chip()),
                    ))
                    .observe(
                        |_: On<PointerClick>,
                         mut state: ResMut<AppState>,
                         _source: Res<SourceService>| {
                            close_login_modal(&mut state);
                        },
                    )
                    .with_children(|button| {
                        button.spawn(icon(icons, Icon::Close, text_secondary(), 15.0));
                    });
                });

            panel.spawn((
                Node {
                    width: percent(100.0),
                    height: px(1.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(hairline()),
            ));

            if let Some(account) = &state.account {
                build_account_view(panel, account, fonts);
            } else {
                build_qr_view(panel, state, fonts, icons);
            }
        });
}

fn build_account_view(parent: &mut ChildSpawnerCommands, account: &Account, fonts: &UiFonts) {
    let initial = account
        .display_name()
        .chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_else(|| "B".to_string());

    parent
        .spawn(Node {
            width: percent(100.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(8.0),
            padding: UiRect::top(px(12.0)),
            flex_grow: 1.0,
            ..default()
        })
        .with_children(|col| {
            col.spawn((
                Node {
                    width: px(88.0),
                    height: px(88.0),
                    border_radius: BorderRadius::all(px(50.0)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.608, 0.549, 1.0, 0.45)),
            ))
            .with_children(|avatar| {
                spawn_text(avatar, &fonts.bold, &initial, 36.0, text_primary());
            });

            spawn_text(
                col,
                &fonts.bold,
                &truncate_chars(account.display_name(), 14),
                26.0,
                text_primary(),
            );
            spawn_text(
                col,
                &fonts.regular,
                &format!("UID {} · {}", account.user_id, account.vip_label()),
                12.0,
                text_secondary(),
            );

            col.spawn(Node {
                max_width: px(380.0),
                justify_content: JustifyContent::Center,
                ..default()
            })
            .with_children(|wrap| {
                spawn_wrapped_text(
                    wrap,
                    &fonts.regular,
                    "已登录网易云音乐。在「音乐库 → 网易云歌单」可以查看并播放你的歌单。",
                    12.0,
                    text_tertiary(),
                );
            });

            col.spawn(Node {
                flex_grow: 1.0,
                ..default()
            });

            col.spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: px(10.0),
                ..default()
            })
            .with_children(|buttons| {
                buttons
                    .spawn((
                        Node {
                            padding: UiRect::axes(px(18.0), px(9.0)),
                            border_radius: BorderRadius::all(px(12.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(1.0, 0.557, 0.478, 0.18)),
                    ))
                    .observe(
                        |_: On<PointerClick>,
                         mut state: ResMut<AppState>,
                         source: Res<SourceService>| {
                            logout(&mut state, &source);
                        },
                    )
                    .with_children(|button| {
                        spawn_text(button, &fonts.bold, "退出登录", 13.0, accent_coral());
                    });

                buttons
                    .spawn((
                        Node {
                            padding: UiRect::axes(px(18.0), px(9.0)),
                            border_radius: BorderRadius::all(px(12.0)),
                            ..default()
                        },
                        BackgroundColor(fill_chip()),
                    ))
                    .observe(
                        |_: On<PointerClick>,
                         mut state: ResMut<AppState>,
                         _source: Res<SourceService>| {
                            close_login_modal(&mut state);
                        },
                    )
                    .with_children(|button| {
                        spawn_text(button, &fonts.bold, "关闭", 13.0, text_secondary());
                    });
            });
        });
}

fn build_qr_view(
    parent: &mut ChildSpawnerCommands,
    state: &AppState,
    fonts: &UiFonts,
    icons: &IconLibrary,
) {
    // 二维码区域
    parent
        .spawn(Node {
            width: percent(100.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(10.0),
            padding: UiRect::top(px(4.0)),
            ..default()
        })
        .with_children(|col| {
            match (&state.qr_image, &state.qr_state) {
                (
                    Some(handle),
                    LoginQrState::Waiting | LoginQrState::Scanned | LoginQrState::Confirmed,
                ) => {
                    col.spawn((
                        Node {
                            width: px(288.0),
                            height: px(288.0),
                            border_radius: BorderRadius::all(px(24.0)),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(Color::WHITE),
                    ))
                    .with_children(|frame| {
                        frame.spawn((
                            ImageNode::new(handle.clone()),
                            Node {
                                width: px(272.0),
                                height: px(272.0),
                                ..default()
                            },
                        ));
                    });
                }
                (Some(handle), LoginQrState::Expired) => {
                    col.spawn((
                        Node {
                            width: px(288.0),
                            height: px(288.0),
                            border_radius: BorderRadius::all(px(24.0)),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(Color::WHITE),
                    ))
                    .with_children(|frame| {
                        frame.spawn((
                            ImageNode {
                                color: Color::srgba(1.0, 1.0, 1.0, 0.18),
                                ..ImageNode::new(handle.clone())
                            },
                            Node {
                                width: px(272.0),
                                height: px(272.0),
                                ..default()
                            },
                        ));
                    });
                }
                _ => {
                    let (headline, detail) = match &state.qr_state {
                        LoginQrState::Failed(message) => {
                            ("获取二维码失败", truncate_chars(message, 26))
                        }
                        LoginQrState::Expired => ("二维码已过期", "点击下方按钮刷新".to_string()),
                        _ => ("正在获取二维码…", "请稍候".to_string()),
                    };
                    col.spawn((
                        Node {
                            width: px(288.0),
                            height: px(288.0),
                            border_radius: BorderRadius::all(px(24.0)),
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            row_gap: px(8.0),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.055)),
                    ))
                    .with_children(|frame| {
                        spawn_text(frame, &fonts.bold, headline, 16.0, text_primary());
                        spawn_text(frame, &fonts.regular, &detail, 11.5, text_tertiary());
                    });
                }
            }

            // 状态文案
            let status_color = match state.qr_state {
                LoginQrState::Waiting | LoginQrState::Scanned => accent_ice(),
                LoginQrState::Expired => Color::srgb(1.0, 0.78, 0.45),
                LoginQrState::Failed(_) => accent_coral(),
                _ => text_secondary(),
            };
            spawn_text(
                col,
                if matches!(
                    state.qr_state,
                    LoginQrState::Waiting | LoginQrState::Scanned
                ) {
                    &fonts.bold
                } else {
                    &fonts.regular
                },
                &state.qr_state.message(),
                13.5,
                status_color,
            );

            // 过期 / 失败时的刷新按钮
            if matches!(
                state.qr_state,
                LoginQrState::Expired | LoginQrState::Failed(_)
            ) {
                col.spawn((
                    Node {
                        padding: UiRect::axes(px(18.0), px(8.0)),
                        border_radius: BorderRadius::all(px(12.0)),
                        ..default()
                    },
                    BackgroundColor(accent_ice()),
                ))
                .observe(
                    |_: On<PointerClick>,
                     mut state: ResMut<AppState>,
                     source: Res<SourceService>| {
                        request_new_qr(&mut state, &source);
                    },
                )
                .with_children(|button| {
                    button.spawn(icon(icons, Icon::Refresh, ink_deep(), 14.0));
                    spawn_text(button, &fonts.bold, "刷新二维码", 13.0, ink_deep());
                });
            }

            if matches!(
                state.qr_state,
                LoginQrState::Waiting | LoginQrState::Scanned
            ) {
                spawn_text(
                    col,
                    &fonts.regular,
                    "打开网易云音乐 App → 扫一扫 · 二维码约 2 分钟后过期",
                    10.5,
                    text_tertiary(),
                );
            }

            // 手动导入 Cookie：扫码被网易云风控拦截时的兜底方案。
            col.spawn((
                Node {
                    width: percent(100.0),
                    height: px(1.0),
                    margin: UiRect::vertical(px(4.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(hairline()),
            ));
            spawn_text(
                col,
                &fonts.bold,
                "扫码被风控？手动导入 Cookie",
                11.5,
                text_primary(),
            );

            col.spawn((
                Node {
                    width: percent(100.0),
                    height: px(38.0),
                    border_radius: BorderRadius::all(px(12.0)),
                    padding: UiRect::axes(px(12.0), px(0.0)),
                    align_items: AlignItems::Center,
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.06)),
            ))
            .with_children(|wrap| {
                let mut editable = EditableText {
                    allow_newlines: false,
                    max_characters: Some(4096),
                    visible_width: Some(36.0),
                    ..default()
                };
                if !state.cookie_input_text.is_empty() {
                    editable.editor.set_text(&state.cookie_input_text);
                }
                wrap.spawn((
                    CookieInput,
                    TextInput,
                    editable,
                    TextFont {
                        font: fonts.regular.clone().into(),
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(text_primary()),
                    TextCursorStyle {
                        color: accent_ice(),
                        ..default()
                    },
                    TextLayout::no_wrap(),
                    TabIndex(1),
                    Node {
                        width: percent(100.0),
                        height: px(24.0),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(Color::NONE),
                ));
            });

            col.spawn(Node {
                width: percent(100.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(10.0),
                ..default()
            })
            .with_children(|row| {
                spawn_text(
                    row,
                    &fonts.regular,
                    "格式：MUSIC_U=...; __csrf=...",
                    10.0,
                    text_tertiary(),
                );
                row.spawn((
                    Node {
                        padding: UiRect::axes(px(14.0), px(7.0)),
                        border_radius: BorderRadius::all(px(11.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(accent_ice()),
                ))
                .observe(
                    |_: On<PointerClick>,
                     mut state: ResMut<AppState>,
                     source: Res<SourceService>,
                     input: Query<&EditableText, With<CookieInput>>| {
                        if state.cookie_import_pending {
                            return;
                        }
                        let raw = input
                            .single()
                            .map(|editable| editable.value().to_string())
                            .unwrap_or_default();
                        submit_cookie_import(&mut state, &source, &raw);
                    },
                )
                .with_children(|button| {
                    let label = if state.cookie_import_pending {
                        "验证中…"
                    } else {
                        "使用 Cookie 登录"
                    };
                    spawn_text(button, &fonts.bold, label, 11.5, ink_deep());
                });
            });
        });

    // 底部说明
    parent.spawn((
        Node {
            width: percent(100.0),
            height: px(1.0),
            margin: UiRect::top(px(6.0)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(hairline()),
    ));
    parent
        .spawn(Node {
            width: percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_children(|center| {
            spawn_wrapped_text(
                center,
                &fonts.regular,
                "登录后可同步你的网易云歌单；登录 Cookie 仅保存在本机 ~/.config/bob/session.json。",
                10.5,
                text_tertiary(),
            );
        });
}
