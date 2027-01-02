//! 数据源错误分类与用户提示。

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceErrorKind {
    /// 连接失败、超时、下载失败
    Network,
    /// 网易云返回非成功状态 / 业务错误码
    Upstream,
    /// 歌曲无播放地址 / 版权受限
    Unavailable,
    /// 响应结构不符合预期
    Parse,
    /// 登录失效 / 未登录
    Auth,
    /// 网易云登录风控（-462 / -460 / 8810 / 8821 等）
    RiskControl,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceError {
    pub kind: SourceErrorKind,
    /// 技术细节，用于日志与调试
    pub message: String,
}

impl SourceError {
    pub fn new(kind: SourceErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn network(message: impl Into<String>) -> Self {
        Self::new(SourceErrorKind::Network, message)
    }

    pub fn upstream(message: impl Into<String>) -> Self {
        Self::new(SourceErrorKind::Upstream, message)
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new(SourceErrorKind::Unavailable, message)
    }

    pub fn parse(message: impl Into<String>) -> Self {
        Self::new(SourceErrorKind::Parse, message)
    }

    pub fn auth(message: impl Into<String>) -> Self {
        Self::new(SourceErrorKind::Auth, message)
    }

    pub fn risk_control(message: impl Into<String>) -> Self {
        Self::new(SourceErrorKind::RiskControl, message)
    }

    /// 面向用户的简体中文提示。
    pub fn user_message(&self) -> String {
        match self.kind {
            SourceErrorKind::Network => "网络连接失败，请检查网络后重试".to_string(),
            SourceErrorKind::Upstream => "网易云音乐服务暂时不可用，请稍后重试".to_string(),
            SourceErrorKind::Unavailable => {
                if self.message.trim().is_empty() {
                    "版权受限，暂时无法播放".to_string()
                } else {
                    self.message.clone()
                }
            }
            SourceErrorKind::Parse => "数据解析失败，请稍后重试".to_string(),
            SourceErrorKind::Auth => "登录已失效，请重新扫码登录".to_string(),
            SourceErrorKind::RiskControl => {
                "登录触发安全风控，请稍后重试或手动导入 Cookie".to_string()
            }
        }
    }

    /// 机器可读的短代码（用于日志与测试）。
    pub fn code(&self) -> &'static str {
        match self.kind {
            SourceErrorKind::Network => "network",
            SourceErrorKind::Upstream => "upstream",
            SourceErrorKind::Unavailable => "unavailable",
            SourceErrorKind::Parse => "parse",
            SourceErrorKind::Auth => "auth",
            SourceErrorKind::RiskControl => "risk_control",
        }
    }
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code(), self.message)
    }
}

impl std::error::Error for SourceError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_messages_are_stable() {
        assert_eq!(
            SourceError::network("x").user_message(),
            "网络连接失败，请检查网络后重试"
        );
        assert_eq!(
            SourceError::upstream("x").user_message(),
            "网易云音乐服务暂时不可用，请稍后重试"
        );
        assert_eq!(
            SourceError::parse("x").user_message(),
            "数据解析失败，请稍后重试"
        );
        assert_eq!(
            SourceError::auth("x").user_message(),
            "登录已失效，请重新扫码登录"
        );
        assert!(
            SourceError::risk_control("x")
                .user_message()
                .contains("安全风控")
        );
        assert_eq!(SourceError::risk_control("x").code(), "risk_control");
    }

    #[test]
    fn unavailable_uses_custom_message_or_default() {
        assert_eq!(
            SourceError::unavailable("").user_message(),
            "版权受限，暂时无法播放"
        );
        assert_eq!(
            SourceError::unavailable("该歌曲需要购买专辑").user_message(),
            "该歌曲需要购买专辑"
        );
    }

    #[test]
    fn codes_and_display() {
        let error = SourceError::network("timed out");
        assert_eq!(error.code(), "network");
        assert_eq!(error.to_string(), "[network] timed out");
    }
}
