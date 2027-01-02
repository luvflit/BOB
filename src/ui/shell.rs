//! 静态 UI 外壳：侧边栏、搜索框、状态胶囊、正在播放面板、底部播放坞、Toast。
//!
//! 所有可点击控件都直接调用 `state` 模块的动作函数，与自动化参数走同一套逻辑。

use bevy::{
    app::AppExit,
    input_focus::{AutoFocus, tab_navigation::TabIndex},
    math::CompassOctant,
    prelude::*,
    text::{EditableText, FontSize, TextCursorStyle, TextLayout},
    ui_widgets::TextInput,
    window::PrimaryWindow,
};

use crate::state::{
    AppState, LibraryTab, StageMode, ToastTone, go_to_discover, go_to_library, go_to_now_playing,
    go_to_search, next_track, open_library_tab, open_login_modal, prev_track, seek_to,
    set_stage_mode, set_volume, toggle_like, toggle_play, toggle_queue_drawer,
    toggle_reduced_motion, toggle_repeat,
};
use crate::visual::glass::GlassLibrary;

use super::icons::{Icon, IconLibrary, icon};
use super::theme::*;
use super::{
    BarTarget, ContentPanel, DiscoverCardsRoot, DynamicIcon, DynamicLabel, HoverFeedbackExt,
    LayoutSlot, LoginModalRoot, ModeButton, ModeButtonLabel, NavChip, NavLabel, NavRow, NavTarget,
    NowPlayingPanel, Panels, ProgressTrack, QueuePanel, SearchInput, SearchPlaceholder, ToastRoot,
    ToastText, UiFonts, VolumeTrack, spacer, spawn_text,
};

// ---------------------------------------------------------------------------
// 入口
// ---------------------------------------------------------------------------

pub fn setup_ui(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    glass: Res<GlassLibrary>,
    icons: Res<super::icons::IconLibrary>,
) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                top: px(0.0),
                width: percent(100.0),
                height: percent(100.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            spawn_sidebar(root, &fonts, &glass, &icons);
            spawn_search_bar(root, &fonts, &glass, &icons);
            spawn_status_pill(root, &fonts, &glass);
            spawn_now_playing(root, &fonts, &glass, &icons);
            spawn_content_roots(root, &glass);
            spawn_dock(root, &fonts, &glass, &icons);
            spawn_toast(root, &fonts);
            spawn_login_overlay(root);
            spawn_title_bar(root, &fonts, &glass, &icons);
            spawn_resize_grips(root);
        });
}

// ---------------------------------------------------------------------------
// 侧边栏
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum SidebarAction {
    Liked,
    Recent,
}

fn spawn_sidebar(
    root: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    glass: &GlassLibrary,
    icons: &IconLibrary,
) {
    root.spawn((
        LayoutSlot::Sidebar,
        Node {
            position_type: PositionType::Absolute,
            left: px(28.0),
            top: px(52.0),
            width: px(232.0),
            height: px(824.0),
            border_radius: BorderRadius::all(px(32.0)),
            padding: UiRect::axes(px(18.0), px(22.0)),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            ..default()
        },
        MaterialNode(glass.sidebar.clone()),
    ))
    .with_children(|p| {
        // 品牌区
        p.spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(12.0),
            padding: UiRect::left(px(2.0)),
            ..default()
        })
        .with_children(|brand| {
            brand
                .spawn((
                    Node {
                        width: px(40.0),
                        height: px(40.0),
                        border_radius: BorderRadius::all(px(13.0)),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.545, 0.914, 1.0, 0.95)),
                ))
                .with_children(|mark| {
                    spawn_text(mark, &fonts.bold, "B", 21.0, ink_deep());
                });

            brand
                .spawn(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(1.0),
                    ..default()
                })
                .with_children(|col| {
                    spawn_text(col, &fonts.bold, "BOB", 26.0, text_primary());
                    spawn_text(col, &fonts.medium, "网易云音乐", 11.0, text_tertiary());
                });
        });

        spacer(p, 26.0);
        spawn_text(p, &fonts.medium, "探索", 11.0, text_tertiary());
        spacer(p, 8.0);

        nav_item(
            p,
            fonts,
            icons,
            Icon::Discover,
            "发现",
            NavTarget::Discover,
            true,
        );
        nav_item(
            p,
            fonts,
            icons,
            Icon::Search,
            "搜索",
            NavTarget::Search,
            false,
        );
        nav_item(
            p,
            fonts,
            icons,
            Icon::NowPlaying,
            "正在播放",
            NavTarget::NowPlaying,
            false,
        );
        nav_item(
            p,
            fonts,
            icons,
            Icon::Library,
            "音乐库",
            NavTarget::Library,
            false,
        );

        spacer(p, 24.0);
        spawn_text(p, &fonts.medium, "我的音乐", 11.0, text_tertiary());
        spacer(p, 8.0);

        sidebar_mini_row(
            p,
            fonts,
            icons,
            Icon::Heart,
            "我喜欢的音乐",
            Some(DynamicLabel::LikedCount),
            SidebarAction::Liked,
        );
        sidebar_mini_row(
            p,
            fonts,
            icons,
            Icon::History,
            "最近播放",
            None,
            SidebarAction::Recent,
        );

        spacer(p, 10.0);

        // 降低动态效果（无障碍开关）
        p.spawn((
            Node {
                height: px(36.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(10.0),
                padding: UiRect::axes(px(10.0), px(0.0)),
                border_radius: BorderRadius::all(px(12.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.035)),
        ))
        .hover_background(
            Color::srgba(1.0, 1.0, 1.0, 0.035),
            Color::srgba(1.0, 1.0, 1.0, 0.075),
        )
        .observe(|_: On<PointerClick>, mut state: ResMut<AppState>| {
            toggle_reduced_motion(&mut state);
        })
        .with_children(|row| {
            row.spawn(icon(icons, Icon::ReducedMotion, text_tertiary(), 15.0));
            spawn_text(row, &fonts.regular, "降低动态效果", 12.5, text_secondary());
            row.spawn(Node {
                flex_grow: 1.0,
                ..default()
            });
            row.spawn((
                DynamicLabel::MotionLabel,
                Text::new("关"),
                TextFont {
                    font: fonts.medium.clone().into(),
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(text_tertiary()),
                TextLayout::no_wrap(),
                Pickable::IGNORE,
            ));
        });

        // 推到底部
        p.spawn(Node {
            flex_grow: 1.0,
            ..default()
        });

        // 账号卡片：未登录时打开二维码弹窗；已登录时打开账号弹窗
        p.spawn((
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(10.0),
                padding: UiRect::all(px(10.0)),
                border_radius: BorderRadius::all(px(18.0)),
                ..default()
            },
            BackgroundColor(fill_glass_soft()),
        ))
        .hover_background(fill_glass_soft(), Color::srgba(1.0, 1.0, 1.0, 0.095))
        .observe(
            |_: On<PointerClick>,
             mut state: ResMut<AppState>,
             source: Res<crate::source::SourceService>| {
                open_login_modal(&mut state, &source);
            },
        )
        .with_children(|card| {
            card.spawn((
                Node {
                    width: px(36.0),
                    height: px(36.0),
                    border_radius: BorderRadius::all(px(50.0)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.608, 0.549, 1.0, 0.42)),
            ))
            .with_children(|avatar| {
                avatar.spawn(icon(icons, Icon::User, text_primary(), 17.0));
            });

            card.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2.0),
                flex_grow: 1.0,
                min_width: px(0.0),
                ..default()
            })
            .with_children(|col| {
                col.spawn((
                    DynamicLabel::AccountName,
                    Text::new("未登录"),
                    TextFont {
                        font: fonts.medium.clone().into(),
                        font_size: FontSize::Px(13.5),
                        ..default()
                    },
                    TextColor(text_primary()),
                    TextLayout::no_wrap(),
                    Pickable::IGNORE,
                ));
                col.spawn((
                    DynamicLabel::AccountSub,
                    Text::new("扫码登录网易云音乐"),
                    TextFont {
                        font: fonts.regular.clone().into(),
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(text_tertiary()),
                    TextLayout::no_wrap(),
                    Pickable::IGNORE,
                ));
            });

            card.spawn(icon(icons, Icon::ChevronRight, text_tertiary(), 14.0));
        });

        spacer(p, 12.0);
        p.spawn(Node {
            width: percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_children(|row| {
            spawn_text(
                row,
                &fonts.regular,
                "BOB v1.0 · 声波星云",
                10.5,
                text_hint(),
            );
        });
    });
}

fn sidebar_mini_row(
    parent: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    icons: &IconLibrary,
    icon_kind: Icon,
    label: &str,
    count_label: Option<DynamicLabel>,
    action: SidebarAction,
) {
    parent
        .spawn((
            Node {
                height: px(36.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(10.0),
                padding: UiRect::axes(px(10.0), px(0.0)),
                border_radius: BorderRadius::all(px(12.0)),
                ..default()
            },
            BackgroundColor(Color::NONE),
        ))
        .hover_background(Color::NONE, Color::srgba(1.0, 1.0, 1.0, 0.055))
        .observe(
            move |_: On<PointerClick>, mut state: ResMut<AppState>| match action {
                SidebarAction::Liked => open_library_tab(&mut state, LibraryTab::Liked),
                SidebarAction::Recent => open_library_tab(&mut state, LibraryTab::Recent),
            },
        )
        .with_children(|row| {
            row.spawn(icon(icons, icon_kind, text_tertiary(), 15.0));
            spawn_text(row, &fonts.regular, label, 13.0, text_secondary());
            if let Some(label_kind) = count_label {
                row.spawn(Node {
                    flex_grow: 1.0,
                    ..default()
                });
                row.spawn((
                    label_kind,
                    Text::new("0"),
                    TextFont {
                        font: fonts.medium.clone().into(),
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(text_tertiary()),
                    TextLayout::no_wrap(),
                    Pickable::IGNORE,
                ));
            }
        });
}

fn nav_item(
    parent: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    icons: &IconLibrary,
    icon_kind: Icon,
    label: &str,
    target: NavTarget,
    active: bool,
) {
    let background = if active {
        fill_nav_active()
    } else {
        Color::NONE
    };
    let hover_background_color = if active {
        fill_nav_active()
    } else {
        Color::srgba(1.0, 1.0, 1.0, 0.055)
    };
    let label_color = if active {
        text_primary()
    } else {
        text_secondary()
    };
    let icon_color = if active {
        accent_ice()
    } else {
        text_tertiary()
    };

    parent
        .spawn((
            NavRow(target),
            Node {
                height: px(42.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(10.0),
                padding: UiRect::axes(px(11.0), px(0.0)),
                border_radius: BorderRadius::all(px(14.0)),
                ..default()
            },
            BackgroundColor(background),
        ))
        .hover_background(background, hover_background_color)
        .observe(
            move |_: On<PointerClick>, mut state: ResMut<AppState>| match target {
                NavTarget::Discover => go_to_discover(&mut state),
                NavTarget::Search => go_to_search(&mut state),
                NavTarget::NowPlaying => go_to_now_playing(&mut state),
                NavTarget::Library => go_to_library(&mut state),
            },
        )
        .with_children(|row| {
            row.spawn((
                NavChip(target),
                Node {
                    width: px(26.0),
                    height: px(26.0),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(if active {
                    Color::srgba(0.545, 0.914, 1.0, 0.16)
                } else {
                    Color::NONE
                }),
                Pickable::IGNORE,
            ))
            .with_children(|chip| {
                chip.spawn(icon(icons, icon_kind, icon_color, 18.0));
            });

            row.spawn((
                NavLabel(target),
                Text::new(label),
                TextFont {
                    font: if active {
                        fonts.bold.clone().into()
                    } else {
                        fonts.medium.clone().into()
                    },
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(label_color),
                TextLayout::no_wrap(),
                Pickable::IGNORE,
            ));

            if active {
                row.spawn(Node {
                    flex_grow: 1.0,
                    ..default()
                });
                row.spawn((
                    Node {
                        width: px(5.0),
                        height: px(5.0),
                        border_radius: BorderRadius::all(px(3.0)),
                        ..default()
                    },
                    BackgroundColor(accent_ice()),
                ));
            }
        });
}

// ---------------------------------------------------------------------------
// 顶部搜索框
// ---------------------------------------------------------------------------

fn spawn_search_bar(
    root: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    glass: &GlassLibrary,
    icons: &IconLibrary,
) {
    root.spawn((
        LayoutSlot::SearchBar,
        Node {
            position_type: PositionType::Absolute,
            left: px(288.0),
            top: px(52.0),
            width: px(470.0),
            height: px(48.0),
            border_radius: BorderRadius::all(px(24.0)),
            padding: UiRect::axes(px(16.0), px(0.0)),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(10.0),
            ..default()
        },
        MaterialNode(glass.search.clone()),
    ))
    .with_children(|row| {
        row.spawn(icon(icons, Icon::Search, text_tertiary(), 17.0));

        // 文本输入区域：占位提示绝对定位在输入框下方，输入非空时隐藏。
        row.spawn(Node {
            flex_grow: 1.0,
            height: px(24.0),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|field| {
            field.spawn((
                SearchPlaceholder,
                Text::new("搜索歌曲、歌手、专辑"),
                TextFont {
                    font: fonts.regular.clone().into(),
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(text_tertiary()),
                TextLayout::no_wrap(),
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0.0),
                    top: px(1.0),
                    ..default()
                },
                Pickable::IGNORE,
            ));

            field.spawn((
                SearchInput,
                TextInput,
                EditableText {
                    allow_newlines: false,
                    max_characters: Some(64),
                    visible_width: Some(26.0),
                    ..default()
                },
                TextFont {
                    font: fonts.regular.clone().into(),
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(text_primary()),
                TextCursorStyle {
                    color: accent_ice(),
                    ..default()
                },
                TextLayout::no_wrap(),
                TabIndex(0),
                AutoFocus,
                Node {
                    width: percent(100.0),
                    height: px(24.0),
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(Color::NONE),
            ));
        });

        row.spawn((
            Node {
                padding: UiRect::axes(px(8.0), px(3.0)),
                border_radius: BorderRadius::all(px(8.0)),
                ..default()
            },
            BackgroundColor(fill_chip()),
        ))
        .with_children(|key| {
            spawn_text(key, &fonts.medium, "Enter", 11.0, text_tertiary());
        });
    });
}

fn spawn_status_pill(root: &mut ChildSpawnerCommands, fonts: &UiFonts, glass: &GlassLibrary) {
    root.spawn((
        LayoutSlot::StatusPill,
        Node {
            position_type: PositionType::Absolute,
            left: px(1232.0),
            top: px(28.0),
            width: px(180.0),
            height: px(48.0),
            border_radius: BorderRadius::all(px(24.0)),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            column_gap: px(8.0),
            ..default()
        },
        MaterialNode(glass.status.clone()),
    ))
    .with_children(|row| {
        row.spawn((
            Node {
                width: px(7.0),
                height: px(7.0),
                border_radius: BorderRadius::all(px(4.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(accent_ice()),
        ));
        row.spawn((
            DynamicLabel::Status,
            Text::new("正在连接…"),
            TextFont {
                font: fonts.regular.clone().into(),
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(text_secondary()),
            TextLayout::no_wrap(),
            Pickable::IGNORE,
        ));
    });
}

// ---------------------------------------------------------------------------
// 正在播放 / 歌词面板
// ---------------------------------------------------------------------------

fn spawn_now_playing(
    root: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    glass: &GlassLibrary,
    icons: &IconLibrary,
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

    root.spawn((
        NowPlayingPanel,
        Panels::NowPlaying,
        LayoutSlot::NowPlaying,
        Node {
            position_type: PositionType::Absolute,
            left: px(1072.0),
            top: px(112.0),
            width: px(340.0),
            height: px(652.0),
            border_radius: BorderRadius::all(px(30.0)),
            padding: UiRect::all(px(24.0)),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            ..default()
        },
        MaterialNode(glass.now_playing.clone()),
    ))
    .with_children(|p| {
        // 头部：状态点 + 标签 + 音质胶囊
        p.spawn(Node {
            width: percent(100.0),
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
                column_gap: px(7.0),
                ..default()
            })
            .with_children(|left| {
                left.spawn((
                    Node {
                        width: px(6.0),
                        height: px(6.0),
                        border_radius: BorderRadius::all(px(3.0)),
                        ..default()
                    },
                    BackgroundColor(accent_ice()),
                ));
                spawn_text(left, &fonts.medium, "正在播放", 11.5, accent_ice());
            });

            row.spawn((
                Node {
                    padding: UiRect::axes(px(9.0), px(4.0)),
                    border_radius: BorderRadius::all(px(9.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.08)),
            ))
            .with_children(|pill| {
                pill.spawn((
                    DynamicLabel::NowQuality,
                    Text::new("320kbps · MP3"),
                    TextFont {
                        font: fonts.medium.clone().into(),
                        font_size: FontSize::Px(11.0),
                        ..default()
                    },
                    TextColor(text_secondary()),
                    TextLayout::no_wrap(),
                    Pickable::IGNORE,
                ));
            });
        });

        spacer(p, 14.0);

        // 封面缩略图 + 歌曲信息
        p.spawn(Node {
            width: percent(100.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(14.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Node {
                    width: px(64.0),
                    height: px(64.0),
                    border_radius: BorderRadius::all(px(18.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
                MaterialNode(glass.dock_cover.clone()),
            ));

            row.spawn(Node {
                flex_grow: 1.0,
                min_width: px(0.0),
                flex_direction: FlexDirection::Column,
                row_gap: px(3.0),
                ..default()
            })
            .with_children(|col| {
                col.spawn((
                    DynamicLabel::NowTitle,
                    Text::new("等待第一首歌"),
                    TextFont {
                        font: fonts.bold.clone().into(),
                        font_size: FontSize::Px(25.0),
                        ..default()
                    },
                    TextColor(text_primary()),
                    TextLayout::no_wrap(),
                    Pickable::IGNORE,
                ));
                col.spawn((
                    DynamicLabel::NowArtist,
                    Text::new("BOB · 网易云音乐"),
                    TextFont {
                        font: fonts.medium.clone().into(),
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextColor(text_secondary()),
                    TextLayout::no_wrap(),
                    Pickable::IGNORE,
                ));
                col.spawn((
                    DynamicLabel::NowMeta,
                    Text::new("声波星云 · Sonic Nebula"),
                    TextFont {
                        font: fonts.regular.clone().into(),
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(text_tertiary()),
                    TextLayout::no_wrap(),
                    Pickable::IGNORE,
                ));
            });
        });

        spacer(p, 16.0);
        p.spawn((
            Node {
                width: percent(100.0),
                height: px(1.0),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(hairline()),
        ));
        spacer(p, 14.0);

        // 7 行歌词槽位：当前句固定在中间（slot 3）
        for (slot, default_line) in DEFAULT_LINES.iter().enumerate() {
            let is_active = slot == 3;
            let is_near = slot == 2 || slot == 4;
            let size = if is_active {
                20.0
            } else if is_near {
                15.0
            } else {
                13.5
            };
            let color = if is_active {
                text_primary()
            } else if is_near {
                text_secondary()
            } else {
                text_hint()
            };

            p.spawn(Node {
                min_height: px(if is_active { 34.0 } else { 26.0 }),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(10.0),
                flex_shrink: 0.0,
                ..default()
            })
            .with_children(|row| {
                row.spawn((
                    super::LyricBar(slot),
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
                    super::LyricText(slot),
                    Text::new(*default_line),
                    TextFont {
                        font: if is_active {
                            fonts.bold.clone().into()
                        } else if is_near {
                            fonts.medium.clone().into()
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
            spacer(p, 7.0);
        }

        p.spawn(Node {
            flex_grow: 1.0,
            ..default()
        });

        // 完整歌词入口
        p.spawn(Node {
            width: percent(100.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            flex_shrink: 0.0,
            margin: UiRect::bottom(px(8.0)),
            ..default()
        })
        .with_children(|row| {
            spawn_text(row, &fonts.regular, "LRC · 网易云音乐", 10.5, text_hint());
            row.spawn((
                Node {
                    padding: UiRect::axes(px(8.0), px(4.0)),
                    border_radius: BorderRadius::all(px(9.0)),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(4.0),
                    ..default()
                },
                BackgroundColor(Color::NONE),
            ))
            .hover_background(Color::NONE, Color::srgba(1.0, 1.0, 1.0, 0.06))
            .observe(|_: On<PointerClick>, mut state: ResMut<AppState>| {
                go_to_now_playing(&mut state);
            })
            .with_children(|button| {
                spawn_text(button, &fonts.medium, "完整歌词", 11.0, accent_ice());
                button.spawn(icon(icons, Icon::ChevronRight, accent_ice(), 11.0));
            });
        });

        // 舞台模式分段控件
        p.spawn(Node {
            width: percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: px(8.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            for mode in StageMode::ALL {
                mode_pill(row, fonts, mode, mode == StageMode::Nebula);
            }
        });
    });
}

/// 右侧面板中的舞台模式按钮（固定实体，由 `sync_mode_buttons` 更新激活态）。
fn mode_pill(parent: &mut ChildSpawnerCommands, fonts: &UiFonts, mode: StageMode, active: bool) {
    let idle_background = if active {
        Color::srgba(0.545, 0.914, 1.0, 0.18)
    } else {
        Color::srgba(1.0, 1.0, 1.0, 0.05)
    };
    let hover_background_color = if active {
        Color::srgba(0.545, 0.914, 1.0, 0.24)
    } else {
        Color::srgba(1.0, 1.0, 1.0, 0.09)
    };
    let color = if active {
        accent_ice()
    } else {
        text_secondary()
    };

    parent
        .spawn((
            ModeButton(mode),
            Node {
                flex_grow: 1.0,
                height: px(32.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(px(11.0)),
                ..default()
            },
            BackgroundColor(idle_background),
        ))
        .hover_background(idle_background, hover_background_color)
        .observe(move |_: On<PointerClick>, mut state: ResMut<AppState>| {
            set_stage_mode(&mut state, mode);
        })
        .with_children(|pill| {
            pill.spawn((
                ModeButtonLabel(mode),
                Text::new(mode.label()),
                TextFont {
                    font: if active {
                        fonts.bold.clone().into()
                    } else {
                        fonts.medium.clone().into()
                    },
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(color),
                TextLayout::no_wrap(),
                Pickable::IGNORE,
            ));
        });
}

fn spawn_content_roots(root: &mut ChildSpawnerCommands, glass: &GlassLibrary) {
    // 发现页底部三张卡片
    root.spawn((
        DiscoverCardsRoot,
        Panels::DiscoverCards,
        LayoutSlot::DiscoverCards,
        Node {
            position_type: PositionType::Absolute,
            left: px(288.0),
            top: px(636.0),
            width: px(1124.0),
            height: px(124.0),
            flex_direction: FlexDirection::Row,
            column_gap: px(16.0),
            ..default()
        },
    ));

    // 搜索 / 歌单详情浮层（默认隐藏）
    root.spawn((
        ContentPanel,
        Panels::Content,
        LayoutSlot::Content,
        Node {
            position_type: PositionType::Absolute,
            left: px(288.0),
            top: px(96.0),
            width: px(752.0),
            height: px(664.0),
            border_radius: BorderRadius::all(px(30.0)),
            padding: UiRect::all(px(24.0)),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            display: Display::None,
            overflow: Overflow::clip(),
            ..default()
        },
        MaterialNode(glass.content.clone()),
    ));

    // 右侧播放队列抽屉（覆盖在「正在播放」面板之上，默认隐藏）
    root.spawn((
        QueuePanel,
        Panels::Queue,
        LayoutSlot::Queue,
        Node {
            position_type: PositionType::Absolute,
            left: px(1072.0),
            top: px(104.0),
            width: px(340.0),
            height: px(492.0),
            border_radius: BorderRadius::all(px(30.0)),
            padding: UiRect::all(px(24.0)),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            display: Display::None,
            overflow: Overflow::clip(),
            ..default()
        },
        MaterialNode(glass.content.clone()),
    ));
}

// ---------------------------------------------------------------------------
// 底部播放坞
// ---------------------------------------------------------------------------

fn spawn_dock(
    root: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    glass: &GlassLibrary,
    icons: &IconLibrary,
) {
    root.spawn((
        LayoutSlot::PlayerDock,
        Node {
            position_type: PositionType::Absolute,
            left: px(288.0),
            top: px(778.0),
            width: px(1124.0),
            height: px(94.0),
            border_radius: BorderRadius::all(px(30.0)),
            padding: UiRect::axes(px(18.0), px(10.0)),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(16.0),
            ..default()
        },
        MaterialNode(glass.dock.clone()),
    ))
    .with_children(|p| {
        // 圆角封面缩略图
        p.spawn((
            Node {
                width: px(56.0),
                height: px(56.0),
                border_radius: BorderRadius::all(px(16.0)),
                flex_shrink: 0.0,
                ..default()
            },
            MaterialNode(glass.dock_cover.clone()),
        ));

        // 歌曲信息
        p.spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(3.0),
            width: px(148.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|col| {
            col.spawn((
                DynamicLabel::DockTitle,
                Text::new("尚未播放"),
                TextFont {
                    font: fonts.bold.clone().into(),
                    font_size: FontSize::Px(15.0),
                    ..default()
                },
                TextColor(text_primary()),
                TextLayout::no_wrap(),
                Pickable::IGNORE,
            ));
            col.spawn((
                DynamicLabel::DockArtist,
                Text::new("搜索一首歌开始"),
                TextFont {
                    font: fonts.regular.clone().into(),
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(text_secondary()),
                TextLayout::no_wrap(),
                Pickable::IGNORE,
            ));
        });

        // 红心
        p.spawn((
            Node {
                width: px(34.0),
                height: px(34.0),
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
            } else {
                state.show_toast("先播放一首歌，再点亮红心", ToastTone::Info, 2.5);
            }
        })
        .with_children(|heart| {
            heart.spawn((
                DynamicIcon::Heart,
                icon(icons, Icon::Heart, text_tertiary(), 16.0),
            ));
        });

        // 中间：控制 + 进度
        p.spawn(Node {
            flex_grow: 1.0,
            min_width: px(0.0),
            flex_direction: FlexDirection::Column,
            row_gap: px(6.0),
            ..default()
        })
        .with_children(|center| {
            center
                .spawn(Node {
                    width: percent(100.0),
                    height: px(40.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    column_gap: px(10.0),
                    ..default()
                })
                .with_children(|controls| {
                    // 循环模式（图标 + 当前模式文字）
                    controls
                        .spawn((
                            Node {
                                padding: UiRect::axes(px(10.0), px(6.0)),
                                border_radius: BorderRadius::all(px(10.0)),
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                column_gap: px(6.0),
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                        ))
                        .hover_background(Color::NONE, Color::srgba(1.0, 1.0, 1.0, 0.065))
                        .observe(
                            |_: On<PointerClick>,
                             mut state: ResMut<AppState>,
                             _source: Res<crate::source::SourceService>| {
                                toggle_repeat(&mut state);
                            },
                        )
                        .with_children(|button| {
                            button.spawn((
                                DynamicIcon::Repeat,
                                icon(icons, Icon::Repeat, text_secondary(), 15.0),
                            ));
                            button.spawn((
                                DynamicLabel::Repeat,
                                Text::new("列表循环"),
                                TextFont {
                                    font: fonts.medium.clone().into(),
                                    font_size: FontSize::Px(11.0),
                                    ..default()
                                },
                                TextColor(text_secondary()),
                                TextLayout::no_wrap(),
                                Pickable::IGNORE,
                            ));
                        });

                    // 上一首
                    controls
                        .spawn((
                            Node {
                                width: px(34.0),
                                height: px(34.0),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                border_radius: BorderRadius::all(px(11.0)),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                        ))
                        .hover_background(Color::NONE, Color::srgba(1.0, 1.0, 1.0, 0.07))
                        .observe(
                            |_: On<PointerClick>,
                             mut state: ResMut<AppState>,
                             source: Res<crate::source::SourceService>,
                             audio: Res<crate::audio::AudioService>| {
                                prev_track(&mut state, &source, &audio);
                            },
                        )
                        .with_children(|button| {
                            button.spawn(icon(icons, Icon::Previous, text_secondary(), 18.0));
                        });

                    // 播放 / 暂停
                    controls
                        .spawn((
                            Node {
                                width: px(42.0),
                                height: px(42.0),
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
                             source: Res<crate::source::SourceService>,
                             audio: Res<crate::audio::AudioService>| {
                                toggle_play(&mut state, &source, &audio);
                            },
                        )
                        .with_children(|play| {
                            play.spawn((
                                DynamicIcon::PlayGlyph,
                                icon(icons, Icon::Play, ink_deep(), 17.0),
                            ));
                        });

                    // 下一首
                    controls
                        .spawn((
                            Node {
                                width: px(34.0),
                                height: px(34.0),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                border_radius: BorderRadius::all(px(11.0)),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                        ))
                        .hover_background(Color::NONE, Color::srgba(1.0, 1.0, 1.0, 0.07))
                        .observe(
                            |_: On<PointerClick>,
                             mut state: ResMut<AppState>,
                             source: Res<crate::source::SourceService>| {
                                next_track(&mut state, &source);
                            },
                        )
                        .with_children(|button| {
                            button.spawn(icon(icons, Icon::Next, text_secondary(), 18.0));
                        });
                });

            // 进度条行
            center
                .spawn(Node {
                    width: percent(100.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(10.0),
                    ..default()
                })
                .with_children(|progress| {
                    progress.spawn((
                        DynamicLabel::CurrentTime,
                        Text::new("00:00"),
                        TextFont {
                            font: fonts.regular.clone().into(),
                            font_size: FontSize::Px(11.5),
                            ..default()
                        },
                        TextColor(text_tertiary()),
                        TextLayout::no_wrap(),
                        Pickable::IGNORE,
                    ));

                    // 可点击的进度条命中区（高度 20px，视觉轨道 4px）
                    progress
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
                                seek_to(&mut state, &audio, target);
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
                                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.14)),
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
                                        top: px(-3.5),
                                        width: px(11.0),
                                        height: px(11.0),
                                        border_radius: BorderRadius::all(px(6.0)),
                                        ..default()
                                    },
                                    BackgroundColor(Color::WHITE),
                                    Pickable::IGNORE,
                                ));
                            });
                        });

                    progress.spawn((
                        DynamicLabel::TotalTime,
                        Text::new("00:00"),
                        TextFont {
                            font: fonts.regular.clone().into(),
                            font_size: FontSize::Px(11.5),
                            ..default()
                        },
                        TextColor(text_tertiary()),
                        TextLayout::no_wrap(),
                        Pickable::IGNORE,
                    ));
                });
        });

        // 右侧：歌词 / 音量 / 队列
        p.spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(8.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|right| {
            // 打开正在播放（完整歌词）
            right
                .spawn((
                    Node {
                        width: px(34.0),
                        height: px(34.0),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        border_radius: BorderRadius::all(px(11.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(fill_chip()),
                ))
                .hover_background(fill_chip(), Color::srgba(1.0, 1.0, 1.0, 0.12))
                .observe(|_: On<PointerClick>, mut state: ResMut<AppState>| {
                    go_to_now_playing(&mut state);
                })
                .with_children(|button| {
                    button.spawn(icon(icons, Icon::Lyrics, text_secondary(), 17.0));
                });

            right.spawn(icon(icons, Icon::Volume, text_tertiary(), 16.0));

            // 音量（可点击设置）
            right
                .spawn((
                    VolumeTrack,
                    Node {
                        width: px(66.0),
                        height: px(20.0),
                        align_items: AlignItems::Center,
                        flex_shrink: 0.0,
                        ..default()
                    },
                ))
                .observe(
                    |click: On<PointerClick>,
                     mut state: ResMut<AppState>,
                     audio: Res<crate::audio::AudioService>| {
                        let fraction = click
                            .hit
                            .position
                            .map(|p| (p.x + 0.5).clamp(0.0, 1.0))
                            .unwrap_or(0.85);
                        set_volume(&mut state, &audio, fraction);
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
                        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.14)),
                        Pickable::IGNORE,
                    ))
                    .with_children(|track| {
                        track.spawn((
                            BarTarget::VolumeFill,
                            Node {
                                position_type: PositionType::Absolute,
                                left: px(0.0),
                                top: px(0.0),
                                width: percent(85.0),
                                height: px(4.0),
                                border_radius: BorderRadius::all(px(2.0)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.66)),
                            Pickable::IGNORE,
                        ));
                    });
                });

            // 播放队列
            right
                .spawn((
                    Node {
                        width: px(34.0),
                        height: px(34.0),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        border_radius: BorderRadius::all(px(11.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(fill_chip()),
                ))
                .hover_background(fill_chip(), Color::srgba(1.0, 1.0, 1.0, 0.12))
                .observe(|_: On<PointerClick>, mut state: ResMut<AppState>| {
                    toggle_queue_drawer(&mut state);
                })
                .with_children(|button| {
                    button.spawn(icon(icons, Icon::Queue, text_secondary(), 17.0));
                });
        });
    });
}

fn spawn_toast(root: &mut ChildSpawnerCommands, fonts: &UiFonts) {
    root.spawn((
        LayoutSlot::ToastRow,
        Node {
            position_type: PositionType::Absolute,
            left: px(0.0),
            top: px(704.0),
            width: percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
    ))
    .with_children(|center| {
        center
            .spawn((
                ToastRoot,
                Node {
                    padding: UiRect::axes(px(22.0), px(12.0)),
                    border_radius: BorderRadius::all(px(22.0)),
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.025, 0.04, 0.09, 0.95)),
            ))
            .with_children(|pill| {
                pill.spawn((
                    ToastText,
                    Text::new(""),
                    TextFont {
                        font: fonts.regular.clone().into(),
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextColor(text_primary()),
                    TextLayout::no_wrap(),
                    Pickable::IGNORE,
                ));
            });
    });
}

// ---------------------------------------------------------------------------
// 登录弹窗遮罩（具体内容由 `dynamic.rs` 根据登录状态重建）
// ---------------------------------------------------------------------------

fn spawn_login_overlay(root: &mut ChildSpawnerCommands) {
    root.spawn((
        LoginModalRoot,
        Panels::Login,
        Node {
            position_type: PositionType::Absolute,
            left: px(0.0),
            top: px(0.0),
            width: percent(100.0),
            height: percent(100.0),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::srgba(0.01, 0.015, 0.035, 0.58)),
    ));
}

// ---------------------------------------------------------------------------
// 自定义客户端标题栏（窗口关闭系统装饰后使用）
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum TitleBarAction {
    Minimize,
    Maximize,
    Close,
}

fn spawn_title_bar(
    root: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    glass: &GlassLibrary,
    icons: &IconLibrary,
) {
    root.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(0.0),
            top: px(0.0),
            width: percent(100.0),
            height: px(40.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            ..default()
        },
        MaterialNode(glass.titlebar.clone()),
    ))
    .with_children(|bar| {
        // 左侧 + 中间：可拖拽区域（双击切换最大化）
        bar.spawn(Node {
            flex_grow: 1.0,
            height: percent(100.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(8.0),
            padding: UiRect::left(px(18.0)),
            ..default()
        })
        .observe(
            |press: On<PointerPress>,
             mut window: Query<&mut Window, With<PrimaryWindow>>,
             mut maximized: ResMut<super::MaximizedState>| {
                if press.button != PointerButton::Primary {
                    return;
                }
                let Ok(mut window) = window.single_mut() else {
                    return;
                };
                if press.count >= 2 {
                    maximized.0 = !maximized.0;
                    window.set_maximized(maximized.0);
                } else {
                    window.start_drag_move();
                }
            },
        )
        .with_children(|drag| {
            drag.spawn((
                Node {
                    width: px(22.0),
                    height: px(22.0),
                    border_radius: BorderRadius::all(px(7.0)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.545, 0.914, 1.0, 0.95)),
                Pickable::IGNORE,
            ))
            .with_children(|mark| {
                spawn_text(mark, &fonts.bold, "B", 12.0, ink_deep());
            });
            spawn_text(drag, &fonts.bold, "BOB", 14.0, text_primary());
            spawn_text(drag, &fonts.medium, "网易云音乐", 11.0, text_tertiary());

            drag.spawn((
                Node {
                    flex_grow: 1.0,
                    ..default()
                },
                Pickable::IGNORE,
            ));
            spawn_text(
                drag,
                &fonts.regular,
                "声波星云 · Sonic Nebula",
                10.5,
                text_hint(),
            );
        });

        // 右侧：最小化 / 最大化 / 关闭
        bar.spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(6.0),
            padding: UiRect::right(px(14.0)),
            height: percent(100.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|controls| {
            titlebar_button(
                controls,
                icons,
                Icon::Minimize,
                TitleBarAction::Minimize,
                false,
            );
            titlebar_button(
                controls,
                icons,
                Icon::Maximize,
                TitleBarAction::Maximize,
                false,
            );
            titlebar_button(controls, icons, Icon::Close, TitleBarAction::Close, true);
        });
    });
}

fn titlebar_button(
    parent: &mut ChildSpawnerCommands,
    icons: &IconLibrary,
    icon_kind: Icon,
    action: TitleBarAction,
    danger: bool,
) {
    let idle_background = if danger {
        Color::srgba(1.0, 0.557, 0.478, 0.14)
    } else {
        Color::srgba(1.0, 1.0, 1.0, 0.06)
    };
    let hover_background_color = if danger {
        Color::srgba(1.0, 0.557, 0.478, 0.30)
    } else {
        Color::srgba(1.0, 1.0, 1.0, 0.14)
    };
    let foreground = if danger {
        accent_coral()
    } else {
        text_secondary()
    };

    parent
        .spawn((
            Node {
                width: px(34.0),
                height: px(26.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(px(9.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(idle_background),
        ))
        .hover_background(idle_background, hover_background_color)
        .observe(
            move |_: On<PointerPress>,
                  mut window: Query<&mut Window, With<PrimaryWindow>>,
                  mut maximized: ResMut<super::MaximizedState>,
                  mut exit: MessageWriter<AppExit>| match action {
                TitleBarAction::Minimize => {
                    if let Ok(mut window) = window.single_mut() {
                        window.set_minimized(true);
                    }
                }
                TitleBarAction::Maximize => {
                    if let Ok(mut window) = window.single_mut() {
                        maximized.0 = !maximized.0;
                        window.set_maximized(maximized.0);
                    }
                }
                TitleBarAction::Close => {
                    exit.write(AppExit::Success);
                }
            },
        )
        .with_children(|button| {
            button.spawn(icon(icons, icon_kind, foreground, 13.0));
        });
}

// ---------------------------------------------------------------------------
// 无边框窗口的边缘缩放热区
// ---------------------------------------------------------------------------

fn spawn_resize_grips(root: &mut ChildSpawnerCommands) {
    let edge = 5.0;
    let corner = 12.0;

    let grips: [(Node, CompassOctant); 8] = [
        (
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                top: px(0.0),
                width: percent(100.0),
                height: px(edge),
                ..default()
            },
            CompassOctant::North,
        ),
        (
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                bottom: px(0.0),
                width: percent(100.0),
                height: px(edge),
                ..default()
            },
            CompassOctant::South,
        ),
        (
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                top: px(0.0),
                width: px(edge),
                height: percent(100.0),
                ..default()
            },
            CompassOctant::West,
        ),
        (
            Node {
                position_type: PositionType::Absolute,
                right: px(0.0),
                top: px(0.0),
                width: px(edge),
                height: percent(100.0),
                ..default()
            },
            CompassOctant::East,
        ),
        (
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                top: px(0.0),
                width: px(corner),
                height: px(corner),
                ..default()
            },
            CompassOctant::NorthWest,
        ),
        (
            Node {
                position_type: PositionType::Absolute,
                right: px(0.0),
                top: px(0.0),
                width: px(corner),
                height: px(corner),
                ..default()
            },
            CompassOctant::NorthEast,
        ),
        (
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                bottom: px(0.0),
                width: px(corner),
                height: px(corner),
                ..default()
            },
            CompassOctant::SouthWest,
        ),
        (
            Node {
                position_type: PositionType::Absolute,
                right: px(0.0),
                bottom: px(0.0),
                width: px(corner),
                height: px(corner),
                ..default()
            },
            CompassOctant::SouthEast,
        ),
    ];

    for (node, direction) in grips {
        root.spawn(node).observe(
            move |press: On<PointerPress>, mut window: Query<&mut Window, With<PrimaryWindow>>| {
                if press.button != PointerButton::Primary {
                    return;
                }
                if let Ok(mut window) = window.single_mut() {
                    window.start_drag_resize(direction);
                }
            },
        );
    }
}
