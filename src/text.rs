//! 给人看的那几个字：时长、多久以前、多大。时间只说“多久以前”，不写日期（不用管时区）。

/// 分钟 → “45 分钟” / “12.5 小时”。
pub fn minutes(m: u64) -> String {
    if m < 60 {
        return format!("{m} 分钟");
    }
    let hours = m as f64 / 60.0;
    let s = format!("{hours:.1}");
    format!("{} 小时", s.strip_suffix(".0").unwrap_or(&s))
}

/// Unix 秒 → “3 天前”。0 = “没玩过”。
pub fn ago(ts: u64, now: u64) -> String {
    if ts == 0 {
        return "没玩过".to_string();
    }
    let d = now.saturating_sub(ts);
    match d {
        0..60 => "刚刚".to_string(),
        60..3600 => format!("{} 分钟前", d / 60),
        3600..86_400 => format!("{} 小时前", d / 3600),
        86_400..172_800 => "昨天".to_string(),
        172_800..5_184_000 => format!("{} 天前", d / 86_400),
        5_184_000..63_072_000 => format!("{} 个月前", d / 2_592_000),
        _ => format!("{} 年前", d / 31_536_000),
    }
}

/// 字节 → “12.3 GB” / “512 MB”。
pub fn size(bytes: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else {
        format!("{:.0} MB", b / MB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(minutes(45), "45 分钟");
        assert_eq!(minutes(120), "2 小时");
        assert_eq!(minutes(1234), "20.6 小时");
        let now = 1_700_000_000;
        assert_eq!(ago(0, now), "没玩过");
        assert_eq!(ago(now + 5, now), "刚刚");
        assert_eq!(ago(now - 120, now), "2 分钟前");
        assert_eq!(ago(now - 7200, now), "2 小时前");
        assert_eq!(ago(now - 100_000, now), "昨天");
        assert_eq!(ago(now - 3 * 86_400, now), "3 天前");
        assert_eq!(ago(now - 90 * 86_400, now), "3 个月前");
        assert_eq!(ago(now - 800 * 86_400, now), "2 年前");
        assert_eq!(size(512 * 1024 * 1024), "512 MB");
        assert_eq!(size(13_207_024_435), "12.3 GB");
    }
}
