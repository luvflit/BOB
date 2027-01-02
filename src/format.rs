//! 小型格式化工具（纯函数，带单测）。

/// 毫秒 → `mm:ss`（超过 1 小时显示 `h:mm:ss`）。
pub fn format_duration(ms: u64) -> String {
    let total_seconds = ms / 1000;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// 播放量：1.2万 / 3.4亿。
pub fn format_play_count(count: u64) -> String {
    if count >= 100_000_000 {
        format!("{:.1}亿", count as f64 / 100_000_000.0)
    } else if count >= 10_000 {
        format!("{:.1}万", count as f64 / 10_000.0)
    } else {
        count.to_string()
    }
}

/// 按字符数截断，超出时追加省略号。
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_formatting() {
        assert_eq!(format_duration(0), "00:00");
        assert_eq!(format_duration(999), "00:00");
        assert_eq!(format_duration(1000), "00:01");
        assert_eq!(format_duration(83_000), "01:23");
        assert_eq!(format_duration(225_000), "03:45");
        assert_eq!(format_duration(3_661_000), "1:01:01");
    }

    #[test]
    fn play_count_formatting() {
        assert_eq!(format_play_count(0), "0");
        assert_eq!(format_play_count(9_999), "9999");
        assert_eq!(format_play_count(12_000), "1.2万");
        assert_eq!(format_play_count(25_308_794), "2530.9万");
        assert_eq!(format_play_count(340_000_000), "3.4亿");
    }

    #[test]
    fn truncation_is_char_based() {
        assert_eq!(truncate_chars("起风了", 10), "起风了");
        assert_eq!(truncate_chars("起风了", 3), "起风了");
        assert_eq!(truncate_chars("起风了", 2), "起…");
        assert_eq!(truncate_chars("声波星云SonicNebula", 5), "声波星云…");
        assert_eq!(truncate_chars("abc", 0), "");
        assert_eq!(truncate_chars("", 5), "");
    }
}
