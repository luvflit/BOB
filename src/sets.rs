//! 主循环系统集合（SystemSet），用于明确每帧的执行顺序。

use bevy::prelude::*;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum BobSet {
    /// 读取键盘/文本输入、启动自动化参数
    Input,
    /// 消费数据源事件（会向 CoverInbox 投递封面字节）
    SourceEvents,
    /// 消费音频事件、同步播放快照
    AudioEvents,
    /// 解码封面、更新星球/播放坞/调色板
    Cover,
    /// 重建动态 UI、同步播放坞/歌词/Toast
    UiSync,
    /// 更新舞台着色器时间与频谱
    Visual,
}
