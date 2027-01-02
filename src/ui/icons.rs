//! 统一的矢量图标库。
//!
//! 图标资源位于 `assets/icons/*.png`：64×64 白色透明底，由 `ImageNode.color`
//! 着色。所有界面都通过 [`IconLibrary`] 和 [`icon`] / [`icon_node`] 使用同一套
//! 图标，避免再用文字字符（如 `发`、`|◀`、`≡`）充当图标。

use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Discover,
    Search,
    NowPlaying,
    Library,
    Heart,
    HeartFilled,
    History,
    ReducedMotion,
    ChevronRight,
    ChevronLeft,
    Play,
    Pause,
    Previous,
    Next,
    Repeat,
    RepeatOne,
    Volume,
    Lyrics,
    Queue,
    Minimize,
    Maximize,
    Restore,
    Close,
    Refresh,
    ArrowUpRight,
    User,
    Cloud,
    Shuffle,
}

impl Icon {
    fn file(self) -> &'static str {
        match self {
            Icon::Discover => "compass",
            Icon::Search => "search",
            Icon::NowPlaying => "disc",
            Icon::Library => "library",
            Icon::Heart => "heart",
            Icon::HeartFilled => "heart-filled",
            Icon::History => "history",
            Icon::ReducedMotion => "wind",
            Icon::ChevronRight => "chevron-right",
            Icon::ChevronLeft => "chevron-left",
            Icon::Play => "play",
            Icon::Pause => "pause",
            Icon::Previous => "skip-back",
            Icon::Next => "skip-forward",
            Icon::Repeat => "repeat",
            Icon::RepeatOne => "repeat-one",
            Icon::Volume => "volume",
            Icon::Lyrics => "lyrics",
            Icon::Queue => "queue",
            Icon::Minimize => "minimize",
            Icon::Maximize => "maximize",
            Icon::Restore => "restore",
            Icon::Close => "close",
            Icon::Refresh => "refresh",
            Icon::ArrowUpRight => "arrow-up-right",
            Icon::User => "user",
            Icon::Cloud => "cloud",
            Icon::Shuffle => "shuffle",
        }
    }
}

#[derive(Resource, Clone, Debug)]
pub struct IconLibrary {
    pub discover: Handle<Image>,
    pub search: Handle<Image>,
    pub now_playing: Handle<Image>,
    pub library: Handle<Image>,
    pub heart: Handle<Image>,
    pub heart_filled: Handle<Image>,
    pub history: Handle<Image>,
    pub reduced_motion: Handle<Image>,
    pub chevron_right: Handle<Image>,
    pub chevron_left: Handle<Image>,
    pub play: Handle<Image>,
    pub pause: Handle<Image>,
    pub previous: Handle<Image>,
    pub next: Handle<Image>,
    pub repeat: Handle<Image>,
    pub repeat_one: Handle<Image>,
    pub volume: Handle<Image>,
    pub lyrics: Handle<Image>,
    pub queue: Handle<Image>,
    pub minimize: Handle<Image>,
    pub maximize: Handle<Image>,
    pub restore: Handle<Image>,
    pub close: Handle<Image>,
    pub refresh: Handle<Image>,
    pub arrow_up_right: Handle<Image>,
    pub user: Handle<Image>,
    pub cloud: Handle<Image>,
    pub shuffle: Handle<Image>,
}

impl IconLibrary {
    pub fn load(assets: &AssetServer) -> Self {
        let load = |icon: Icon| assets.load(format!("icons/{}.png", icon.file()));
        Self {
            discover: load(Icon::Discover),
            search: load(Icon::Search),
            now_playing: load(Icon::NowPlaying),
            library: load(Icon::Library),
            heart: load(Icon::Heart),
            heart_filled: load(Icon::HeartFilled),
            history: load(Icon::History),
            reduced_motion: load(Icon::ReducedMotion),
            chevron_right: load(Icon::ChevronRight),
            chevron_left: load(Icon::ChevronLeft),
            play: load(Icon::Play),
            pause: load(Icon::Pause),
            previous: load(Icon::Previous),
            next: load(Icon::Next),
            repeat: load(Icon::Repeat),
            repeat_one: load(Icon::RepeatOne),
            volume: load(Icon::Volume),
            lyrics: load(Icon::Lyrics),
            queue: load(Icon::Queue),
            minimize: load(Icon::Minimize),
            maximize: load(Icon::Maximize),
            restore: load(Icon::Restore),
            close: load(Icon::Close),
            refresh: load(Icon::Refresh),
            arrow_up_right: load(Icon::ArrowUpRight),
            user: load(Icon::User),
            cloud: load(Icon::Cloud),
            shuffle: load(Icon::Shuffle),
        }
    }

    pub fn get(&self, icon: Icon) -> Handle<Image> {
        match icon {
            Icon::Discover => self.discover.clone(),
            Icon::Search => self.search.clone(),
            Icon::NowPlaying => self.now_playing.clone(),
            Icon::Library => self.library.clone(),
            Icon::Heart => self.heart.clone(),
            Icon::HeartFilled => self.heart_filled.clone(),
            Icon::History => self.history.clone(),
            Icon::ReducedMotion => self.reduced_motion.clone(),
            Icon::ChevronRight => self.chevron_right.clone(),
            Icon::ChevronLeft => self.chevron_left.clone(),
            Icon::Play => self.play.clone(),
            Icon::Pause => self.pause.clone(),
            Icon::Previous => self.previous.clone(),
            Icon::Next => self.next.clone(),
            Icon::Repeat => self.repeat.clone(),
            Icon::RepeatOne => self.repeat_one.clone(),
            Icon::Volume => self.volume.clone(),
            Icon::Lyrics => self.lyrics.clone(),
            Icon::Queue => self.queue.clone(),
            Icon::Minimize => self.minimize.clone(),
            Icon::Maximize => self.maximize.clone(),
            Icon::Restore => self.restore.clone(),
            Icon::Close => self.close.clone(),
            Icon::Refresh => self.refresh.clone(),
            Icon::ArrowUpRight => self.arrow_up_right.clone(),
            Icon::User => self.user.clone(),
            Icon::Cloud => self.cloud.clone(),
            Icon::Shuffle => self.shuffle.clone(),
        }
    }
}

/// 生成一个图标 Bundle：`ImageNode` + 固定尺寸 `Node` + `Pickable::IGNORE`。
pub fn icon(icons: &IconLibrary, kind: Icon, color: Color, size: f32) -> impl Bundle {
    (
        ImageNode {
            image: icons.get(kind),
            color,
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
        Node {
            width: px(size),
            height: px(size),
            flex_shrink: 0.0,
            ..default()
        },
        Pickable::IGNORE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_a_unique_file_name() {
        let all = [
            Icon::Discover,
            Icon::Search,
            Icon::NowPlaying,
            Icon::Library,
            Icon::Heart,
            Icon::HeartFilled,
            Icon::History,
            Icon::ReducedMotion,
            Icon::ChevronRight,
            Icon::ChevronLeft,
            Icon::Play,
            Icon::Pause,
            Icon::Previous,
            Icon::Next,
            Icon::Repeat,
            Icon::RepeatOne,
            Icon::Volume,
            Icon::Lyrics,
            Icon::Queue,
            Icon::Minimize,
            Icon::Maximize,
            Icon::Restore,
            Icon::Close,
            Icon::Refresh,
            Icon::ArrowUpRight,
            Icon::User,
            Icon::Cloud,
            Icon::Shuffle,
        ];
        let mut names: Vec<&str> = all.iter().map(|icon| icon.file()).collect();
        let total = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), total);

        // 每个图标都必须在 assets/icons 下存在。
        for name in names {
            let path = format!("{}/assets/icons/{name}.png", env!("CARGO_MANIFEST_DIR"));
            assert!(
                std::path::Path::new(&path).is_file(),
                "missing icon: {path}"
            );
        }
    }
}
