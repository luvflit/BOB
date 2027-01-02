//! LRC 歌词解析与当前行定位。

/// 一行歌词（带可选翻译）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
    pub translation: Option<String>,
}

/// 解析 `[mm:ss.xxx]` 时间标签。
///
/// 支持 `[mm:ss]`、`[mm:ss.xx]`、`[mm:ss.xxx]`，一行可以有多个时间标签；
/// 非时间标签（`[ti:]`、`[ar:]`、`[by:]` 等）会被忽略。
fn parse_time_tag(tag: &str) -> Option<u64> {
    let (minutes, rest) = tag.split_once(':')?;
    let minutes: u64 = minutes.trim().parse().ok()?;
    let (seconds, fraction) = match rest.split_once('.') {
        Some((seconds, fraction)) => (seconds, Some(fraction)),
        None => (rest, None),
    };
    let seconds: u64 = seconds.trim().parse().ok()?;
    if seconds >= 60 {
        return None;
    }
    let millis = match fraction {
        None => 0,
        Some(raw) => {
            let digits: String = raw.chars().take(3).filter(char::is_ascii_digit).collect();
            if digits.is_empty() {
                return None;
            }
            match digits.len() {
                1 => digits.parse::<u64>().ok()? * 100,
                2 => digits.parse::<u64>().ok()? * 10,
                _ => digits.parse::<u64>().ok()?,
            }
        }
    };
    Some(minutes * 60_000 + seconds * 1000 + millis)
}

/// 解析一行 LRC，返回 (时间标签列表, 文本)。
fn parse_line(line: &str) -> (Vec<u64>, String) {
    let mut times = Vec::new();
    let mut rest = line.trim_start();
    loop {
        if !rest.starts_with('[') {
            break;
        }
        let Some(end) = rest.find(']') else {
            break;
        };
        let inside = &rest[1..end];
        match parse_time_tag(inside) {
            Some(ms) => {
                times.push(ms);
                rest = rest[end + 1..].trim_start();
            }
            None => {
                // 非时间标签（例如 [ti:xxx]）：整段丢弃。
                if inside.contains(':') && inside.chars().next().is_some_and(|c| c.is_alphabetic())
                {
                    return (Vec::new(), String::new());
                }
                break;
            }
        }
    }
    (times, rest.trim().to_string())
}

/// 判断一行是否为歌词元数据（作词 / 作曲 / 编曲 / 制作人等），
/// 这类行不应混在歌词滚动区里。
///
/// 规则：以常见制作人员前缀开头，且前缀后紧跟冒号（`:` 或 `：`，允许空格）。
pub fn is_credit_line(text: &str) -> bool {
    const PREFIXES: [&str; 31] = [
        "作词",
        "作曲",
        "编曲",
        "制作人",
        "制作",
        "监制",
        "出品",
        "企划",
        "统筹",
        "发行",
        "混音",
        "母带",
        "和声",
        "录音",
        "音频编辑",
        "人声编辑",
        "吉他",
        "贝斯",
        "鼓",
        "弦乐",
        "键盘",
        "钢琴",
        "小提琴",
        "大提琴",
        "配唱",
        "编写",
        "OP",
        "SP",
        "ISRC",
        "词",
        "曲",
    ];
    let trimmed = text.trim_start();
    for prefix in PREFIXES {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let rest = rest.trim_start();
            if rest.starts_with(':') || rest.starts_with('：') {
                return true;
            }
        }
    }
    false
}

fn parse_raw(text: &str) -> Vec<(u64, String)> {
    let mut entries: Vec<(u64, String)> = Vec::new();
    for line in text.lines() {
        let (times, content) = parse_line(line);
        if times.is_empty() || content.is_empty() || is_credit_line(&content) {
            continue;
        }
        for time in times {
            entries.push((time, content.clone()));
        }
    }
    entries.sort_by_key(|(time, _)| *time);
    entries
}

/// 把原文歌词和翻译歌词合并为按时间排序的歌词行。
pub fn parse_lrc(lrc: &str, translation: &str) -> Vec<LyricLine> {
    let originals = parse_raw(lrc);
    if originals.is_empty() {
        return Vec::new();
    }
    let translations = parse_raw(translation);

    let mut lines: Vec<LyricLine> = Vec::with_capacity(originals.len());
    for (time, text) in originals {
        // 翻译按时间戳对齐，允许 ±30ms 误差。
        let mut best: Option<(u64, &str)> = None;
        for (t_time, t_text) in &translations {
            let diff = t_time.abs_diff(time);
            if diff <= 30 && best.is_none_or(|(best_diff, _)| diff < best_diff) {
                best = Some((diff, t_text.as_str()));
            }
        }
        lines.push(LyricLine {
            time_ms: time,
            text,
            translation: best.map(|(_, text)| text.to_string()),
        });
    }
    lines
}

/// 返回 `position_ms` 对应的当前歌词行（最后一条时间 ≤ position 的行）。
pub fn active_line(lines: &[LyricLine], position_ms: u64) -> Option<usize> {
    if lines.is_empty() {
        return None;
    }
    let mut active: Option<usize> = None;
    for (index, line) in lines.iter().enumerate() {
        if line.time_ms <= position_ms {
            active = Some(index);
        } else {
            break;
        }
    }
    active
}

#[cfg(test)]
mod tests {
    use super::*;

    const LRC: &str = "[ti:测试]\n[ar:歌手]\n[00:00.000] 作词 : 某人\n[00:01.00]第一句\n[00:02.5]第二句\n[00:03.250][00:05.000]重复句\n[00:04]第四句\n";

    #[test]
    fn parses_time_tags_in_various_precisions() {
        assert_eq!(parse_time_tag("00:01"), Some(1_000));
        assert_eq!(parse_time_tag("00:01.5"), Some(1_500));
        assert_eq!(parse_time_tag("00:01.50"), Some(1_500));
        assert_eq!(parse_time_tag("00:01.500"), Some(1_500));
        assert_eq!(parse_time_tag("01:02.345"), Some(62_345));
        assert_eq!(parse_time_tag("ti:测试"), None);
        assert_eq!(parse_time_tag("00:75.000"), None);
    }

    #[test]
    fn parses_sorted_lines_with_multiple_tags_and_filters_credits() {
        let lines = parse_lrc(LRC, "");
        let times: Vec<u64> = lines.iter().map(|line| line.time_ms).collect();
        // [00:00.000] 作词 : 某人 被当作元数据过滤。
        assert_eq!(times, vec![1_000, 2_500, 3_250, 4_000, 5_000]);
        assert_eq!(lines[0].text, "第一句");
        assert_eq!(lines[1].text, "第二句");
        assert_eq!(lines[2].text, "重复句");
        assert_eq!(lines[3].text, "第四句");
        assert_eq!(lines[4].text, "重复句");
    }

    #[test]
    fn credits_are_recognized_with_halfwidth_and_fullwidth_colons() {
        for text in [
            "作词 : 米果",
            "作曲: 高橋優",
            "编曲：池窪浩一",
            "制作人 : 许嵩",
            "混音 : 张三",
            "母带：李四",
            "OP：某某公司",
            "ISRC：CN-XXX",
        ] {
            assert!(is_credit_line(text), "should be credit: {text}");
        }
        for text in [
            "这一路上走走停停",
            "作词的人",
            "作曲家的夜晚",
            "词不达意",
            "今天天气不错",
        ] {
            assert!(!is_credit_line(text), "should be lyric: {text}");
        }
    }

    #[test]
    fn ignores_metadata_and_empty_lines() {
        let lines = parse_lrc("[ti:标题]\n[00:01.000]\n[00:02.000]正文\n", "");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "正文");
    }

    #[test]
    fn merges_translation_by_timestamp() {
        let lines = parse_lrc(
            "[00:01.000]Hello\n[00:03.000]World\n",
            "[00:01.010]你好\n[00:03.000]世界\n",
        );
        assert_eq!(lines[0].translation.as_deref(), Some("你好"));
        assert_eq!(lines[1].translation.as_deref(), Some("世界"));
    }

    #[test]
    fn translation_outside_tolerance_is_not_merged() {
        let lines = parse_lrc("[00:01.000]Hello\n", "[00:01.500]你好\n");
        assert_eq!(lines[0].translation, None);
    }

    #[test]
    fn empty_lrc_yields_empty_vec() {
        assert!(parse_lrc("", "").is_empty());
        assert!(parse_lrc("[ti:only metadata]", "").is_empty());
        assert!(parse_lrc("[00:01.000]作词 : 某人\n[00:02.000]作曲：某人\n", "").is_empty());
    }

    #[test]
    fn active_line_tracks_position() {
        let lines = parse_lrc(LRC, "");
        assert_eq!(active_line(&lines, 0), None);
        assert_eq!(active_line(&lines, 999), None);
        assert_eq!(active_line(&lines, 1_000), Some(0));
        assert_eq!(active_line(&lines, 2_500), Some(1));
        assert_eq!(active_line(&lines, 4_999), Some(3));
        assert_eq!(active_line(&lines, 99_000), Some(4));
        assert_eq!(active_line(&[], 1000), None);
    }
}
