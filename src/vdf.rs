//! Steam 的 KeyValues：文本格式（`.vdf`、`.acf`）和二进制格式（`appcache/stats/*.bin`）读成同一种树。
//!
//! 格式是 Valve 的、没有公开的规范，读法照这些文件的样子和 NxLibrary（MIT，`Sources/NXLibraryCore/Steam/
//! SteamKeyValues.swift`、`SteamBinaryKeyValues.swift`）的做法：
//!
//! - 条目保留顺序和重复；按键找时不分大小写（`Apps` / `apps`、`Timestamp` / `timestamp` 都见过），取第一个；
//! - 二进制里的数字读成十进制的字（和文本格式一样，用的时候再解析）；
//! - 每一层（最外层也是）都要读到结束标记：文件读到一半断了（Steam 正在写）当坏了，不当成“少一点的文件”——
//!   宁可没有，也不给错的数字；
//! - 有大小、层数、条目数的上限，不认识的东西报错，不猜。

use std::fmt;

/// 一个值：字或者一层。
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    Obj(Obj),
}

/// 一层：按顺序的键和值。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Obj(pub Vec<(String, Value)>);

impl Obj {
    /// 第一个叫这个名字的（不分大小写），不管是什么类型。
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
    }

    /// 第一个叫这个名字的字（跳过同名的层）。
    pub fn str(&self, key: &str) -> Option<&str> {
        self.0.iter().find_map(|(k, v)| match v {
            Value::Str(s) if k.eq_ignore_ascii_case(key) => Some(s.as_str()),
            _ => None,
        })
    }

    /// 第一个叫这个名字的层（跳过同名的字）。
    pub fn obj(&self, key: &str) -> Option<&Obj> {
        self.0.iter().find_map(|(k, v)| match v {
            Value::Obj(o) if k.eq_ignore_ascii_case(key) => Some(o),
            _ => None,
        })
    }

    /// 一路往下找层：`path(&["Software", "Valve", "Steam"])`。
    pub fn path(&self, keys: &[&str]) -> Option<&Obj> {
        keys.iter().try_fold(self, |node, key| node.obj(key))
    }

    /// 字解析成数字（不是数字、没有 = None）。
    pub fn num<T: std::str::FromStr>(&self, key: &str) -> Option<T> {
        self.str(key).and_then(|s| s.trim().parse().ok())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// 只要层（跳过字）。
    pub fn objects(&self) -> impl Iterator<Item = (&str, &Obj)> {
        self.0.iter().filter_map(|(k, v)| match v {
            Value::Obj(o) => Some((k.as_str(), o)),
            Value::Str(_) => None,
        })
    }
}

/// 读不了的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// 格式不对（或者读到一半断了）。
    Malformed(&'static str),
    /// 超了大小、层数或条目数的上限。
    TooBig,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Malformed(what) => write!(f, "格式不对（{what}）"),
            Error::TooBig => f.write_str("文件太大或层数太多"),
        }
    }
}

impl std::error::Error for Error {}

/// 最多几层。Steam 自己的文件不到 10 层。
const MAX_DEPTH: usize = 32;
/// 最多多少个条目。`localconfig.vdf` 记的东西多（几十万条见过），给宽一点。
const MAX_ENTRIES: usize = 2_000_000;
/// 文件最大多少字节：`localconfig.vdf` 有到几十 MB 的。
pub const MAX_BYTES: usize = 64 * 1024 * 1024;

// ---------------------------------------------------------------- 文本格式

/// 读文本格式。开头的 BOM 跳过；`//` 是注释；字可以带引号（`\"`、`\\`、`\n`、`\t`、`\r` 转义）或不带；
/// 值后面的条件（`[$WIN32]`）跳过。不认识的转义原样留下（`\x` → `\x`），不因为一个字读不了整份文件。
pub fn parse_text(text: &str) -> Result<Obj, Error> {
    if text.len() > MAX_BYTES {
        return Err(Error::TooBig);
    }
    let bytes = text.strip_prefix('\u{feff}').unwrap_or(text).as_bytes();
    let mut reader = TextReader {
        bytes,
        at: 0,
        entries: 0,
    };
    reader.object(0)
}

enum Token {
    Str(String),
    Open,
    Close,
}

struct TextReader<'a> {
    bytes: &'a [u8],
    at: usize,
    entries: usize,
}

impl TextReader<'_> {
    fn object(&mut self, depth: usize) -> Result<Obj, Error> {
        let mut out = Vec::new();
        loop {
            let Some(token) = self.token()? else {
                return if depth == 0 {
                    Ok(Obj(out))
                } else {
                    Err(Error::Malformed("少了 }"))
                };
            };
            let key = match token {
                Token::Close if depth > 0 => return Ok(Obj(out)),
                Token::Close => return Err(Error::Malformed("多了 }")),
                Token::Open => return Err(Error::Malformed("{ 前面没有名字")),
                Token::Str(key) => key,
            };
            self.entries += 1;
            if self.entries > MAX_ENTRIES {
                return Err(Error::TooBig);
            }
            let value = match self.token()? {
                Some(Token::Str(s)) => Value::Str(s),
                Some(Token::Open) => {
                    if depth + 1 > MAX_DEPTH {
                        return Err(Error::TooBig);
                    }
                    Value::Obj(self.object(depth + 1)?)
                }
                _ => return Err(Error::Malformed("名字后面没有值")),
            };
            out.push((key, value));
            self.skip_condition();
        }
    }

    fn skip_trivia(&mut self) {
        while self.at < self.bytes.len() {
            let b = self.bytes[self.at];
            if b.is_ascii_whitespace() {
                self.at += 1;
            } else if self.bytes[self.at..].starts_with(b"//") {
                while self.at < self.bytes.len() && self.bytes[self.at] != b'\n' {
                    self.at += 1;
                }
            } else {
                return;
            }
        }
    }

    /// 值后面的 `[$WIN32]` 这类条件：跳过（这些文件里只是数据，不按条件取舍）。
    fn skip_condition(&mut self) {
        let save = self.at;
        self.skip_trivia();
        if self.bytes.get(self.at) == Some(&b'[') {
            if let Some(end) = self.bytes[self.at..].iter().position(|&b| b == b']') {
                self.at += end + 1;
                return;
            }
        }
        self.at = save;
    }

    fn token(&mut self) -> Result<Option<Token>, Error> {
        self.skip_trivia();
        let Some(&first) = self.bytes.get(self.at) else {
            return Ok(None);
        };
        self.at += 1;
        match first {
            b'{' => Ok(Some(Token::Open)),
            b'}' => Ok(Some(Token::Close)),
            b'"' => self.quoted().map(|s| Some(Token::Str(s))),
            0 => Err(Error::Malformed("有 0 字节")),
            _ => {
                let start = self.at - 1;
                while let Some(&b) = self.bytes.get(self.at) {
                    if b.is_ascii_whitespace() || b == b'{' || b == b'}' || b == b'"' || b == 0 {
                        break;
                    }
                    if self.bytes[self.at..].starts_with(b"//") {
                        break;
                    }
                    self.at += 1;
                }
                Ok(Some(Token::Str(
                    String::from_utf8_lossy(&self.bytes[start..self.at]).into_owned(),
                )))
            }
        }
    }

    fn quoted(&mut self) -> Result<String, Error> {
        let mut out = Vec::new();
        while let Some(&b) = self.bytes.get(self.at) {
            self.at += 1;
            match b {
                b'"' => return Ok(String::from_utf8_lossy(&out).into_owned()),
                0 => return Err(Error::Malformed("有 0 字节")),
                b'\\' => {
                    let Some(&next) = self.bytes.get(self.at) else {
                        break;
                    };
                    self.at += 1;
                    match next {
                        b'"' | b'\\' => out.push(next),
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        other => out.extend_from_slice(&[b'\\', other]),
                    }
                }
                _ => out.push(b),
            }
        }
        Err(Error::Malformed("引号没有合上"))
    }
}

// ---------------------------------------------------------------- 二进制格式

/// 读二进制格式。每个条目：一个类型字节、以 0 结尾的名字、值。类型：0 一层（到 8 为止）、1 以 0 结尾的字（UTF-8）、
/// 2 / 4 / 6 int32、3 float32、7 uint64、10 int64（都是小端）；8 是这一层结束。别的类型当坏了。
pub fn parse_binary(bytes: &[u8]) -> Result<Obj, Error> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::TooBig);
    }
    let mut reader = BinReader {
        bytes,
        at: 0,
        entries: 0,
    };
    reader.object(0)
}

struct BinReader<'a> {
    bytes: &'a [u8],
    at: usize,
    entries: usize,
}

impl BinReader<'_> {
    fn object(&mut self, depth: usize) -> Result<Obj, Error> {
        let mut out = Vec::new();
        loop {
            let Some(&kind) = self.bytes.get(self.at) else {
                return Err(Error::Malformed("没读到这一层的结尾"));
            };
            self.at += 1;
            if kind == 8 {
                return Ok(Obj(out));
            }
            self.entries += 1;
            if self.entries > MAX_ENTRIES {
                return Err(Error::TooBig);
            }
            let key = self.cstr()?;
            let value = match kind {
                0 => {
                    if depth + 1 > MAX_DEPTH {
                        return Err(Error::TooBig);
                    }
                    Value::Obj(self.object(depth + 1)?)
                }
                1 => Value::Str(self.cstr()?),
                2 | 4 | 6 => Value::Str(i32::from_le_bytes(self.take::<4>()?).to_string()),
                3 => Value::Str(f32::from_le_bytes(self.take::<4>()?).to_string()),
                7 => Value::Str(u64::from_le_bytes(self.take::<8>()?).to_string()),
                10 => Value::Str(i64::from_le_bytes(self.take::<8>()?).to_string()),
                _ => return Err(Error::Malformed("不认识的类型")),
            };
            out.push((key, value));
        }
    }

    fn cstr(&mut self) -> Result<String, Error> {
        let rest = &self.bytes[self.at..];
        let end = rest
            .iter()
            .position(|&b| b == 0)
            .ok_or(Error::Malformed("字没有结尾"))?;
        self.at += end + 1;
        Ok(String::from_utf8_lossy(&rest[..end]).into_owned())
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let slice = self
            .bytes
            .get(self.at..self.at + N)
            .ok_or(Error::Malformed("数字读到一半断了"))?;
        self.at += N;
        Ok(slice.try_into().expect("长度刚好"))
    }
}

/// 写二进制格式（测试用：合成假的 `appcache/stats/*.bin`）。
pub mod write {
    /// 带类型的值（读的时候数字都变成字，写的时候要知道类型）。
    #[derive(Debug, Clone)]
    pub enum Bin {
        Obj(Vec<(String, Bin)>),
        Str(String),
        Int(i32),
        Float(f32),
        U64(u64),
    }

    /// 一整份文件：条目 + 最外层的结束标记。
    pub fn file(entries: &[(String, Bin)]) -> Vec<u8> {
        let mut out = Vec::new();
        object(&mut out, entries);
        out
    }

    fn object(out: &mut Vec<u8>, entries: &[(String, Bin)]) {
        for (key, value) in entries {
            let kind = match value {
                Bin::Obj(_) => 0,
                Bin::Str(_) => 1,
                Bin::Int(_) => 2,
                Bin::Float(_) => 3,
                Bin::U64(_) => 7,
            };
            out.push(kind);
            out.extend_from_slice(key.as_bytes());
            out.push(0);
            match value {
                Bin::Obj(children) => object(out, children),
                Bin::Str(s) => {
                    out.extend_from_slice(s.as_bytes());
                    out.push(0);
                }
                Bin::Int(n) => out.extend_from_slice(&n.to_le_bytes()),
                Bin::Float(n) => out.extend_from_slice(&n.to_le_bytes()),
                Bin::U64(n) => out.extend_from_slice(&n.to_le_bytes()),
            }
        }
        out.push(8);
    }

    /// 少写几个字：`obj([("a", int(1))])`。
    pub fn obj<const N: usize>(entries: [(&str, Bin); N]) -> Bin {
        Bin::Obj(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }

    pub fn str(s: &str) -> Bin {
        Bin::Str(s.to_string())
    }

    pub fn int(n: i32) -> Bin {
        Bin::Int(n)
    }

    /// 最外层的条目（`file(&top([...]))`）。
    pub fn top<const N: usize>(entries: [(&str, Bin); N]) -> Vec<(String, Bin)> {
        entries
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::write::{self, Bin};
    use super::*;

    #[test]
    fn text_reads_nested_quoted_and_bare() {
        let text = "\u{feff}// 注释\n\"AppState\"\n{\n\t\"appid\"\t\t\"620\"\n\tname \"Portal 2\" // 行尾注释\n\t\"Sub\" { \"k\" \"v\" }\n}\n";
        let root = parse_text(text).unwrap();
        let app = root.obj("appstate").unwrap();
        assert_eq!(app.str("APPID"), Some("620"));
        assert_eq!(app.num::<u32>("appid"), Some(620));
        assert_eq!(app.str("name"), Some("Portal 2"));
        assert_eq!(app.path(&["sub"]).unwrap().str("k"), Some("v"));
    }

    #[test]
    fn text_escapes_and_conditions() {
        let text = r#""a" { "path" "C:\\Program Files (x86)\\Steam" "q" "say \"hi\"\n" "odd" "\x" "w" "1" [$WIN32] "z" "2" }"#;
        let root = parse_text(text).unwrap();
        let a = root.obj("a").unwrap();
        assert_eq!(a.str("path"), Some(r"C:\Program Files (x86)\Steam"));
        assert_eq!(a.str("q"), Some("say \"hi\"\n"));
        assert_eq!(a.str("odd"), Some(r"\x"));
        assert_eq!(a.str("w"), Some("1"));
        assert_eq!(a.str("z"), Some("2"));
    }

    #[test]
    fn text_keeps_duplicates_and_first_wins() {
        let root = parse_text(r#""k" "1" "K" "2" "k" { "x" "y" }"#).unwrap();
        assert_eq!(root.0.len(), 3);
        assert_eq!(root.str("k"), Some("1"));
        assert_eq!(root.obj("k").unwrap().str("x"), Some("y"));
    }

    #[test]
    fn text_rejects_broken_files() {
        assert!(parse_text(r#""a" { "b" "c" "#).is_err(), "少了 }}");
        assert!(parse_text(r#""a" "b" }"#).is_err(), "多了 }}");
        assert!(parse_text(r#""a" "unterminated"#).is_err(), "引号没合上");
        assert!(parse_text(r#""a""#).is_err(), "没有值");
        assert_eq!(parse_text("").unwrap(), Obj::default());
    }

    #[test]
    fn text_depth_limit() {
        let deep = "\"a\" {".repeat(MAX_DEPTH + 2) + &"}".repeat(MAX_DEPTH + 2);
        assert_eq!(parse_text(&deep), Err(Error::TooBig));
    }

    #[test]
    fn binary_round_trip() {
        let bytes = write::file(&write::top([
            (
                "cache",
                write::obj([
                    ("crc", write::int(-5)),
                    ("name", write::str("成就")),
                    ("f", Bin::Float(1.5)),
                    ("big", Bin::U64(76561198000000001)),
                ]),
            ),
            ("tail", write::str("x")),
        ]));
        let root = parse_binary(&bytes).unwrap();
        let cache = root.obj("CACHE").unwrap();
        assert_eq!(cache.num::<i32>("crc"), Some(-5));
        assert_eq!(cache.str("name"), Some("成就"));
        assert_eq!(cache.str("f"), Some("1.5"));
        assert_eq!(cache.num::<u64>("big"), Some(76561198000000001));
        assert_eq!(root.str("tail"), Some("x"));
    }

    #[test]
    fn binary_truncated_or_unknown_is_an_error() {
        let bytes = write::file(&write::top([("cache", write::obj([("t", write::int(1))]))]));
        for cut in 0..bytes.len() {
            assert!(
                parse_binary(&bytes[..cut]).is_err(),
                "截到 {cut} 字节应当读不了"
            );
        }
        assert!(parse_binary(&[9, b'k', 0, 8]).is_err(), "类型 9 不认识");
        assert_eq!(parse_binary(&[8]).unwrap(), Obj::default());
    }

    #[test]
    fn binary_int64() {
        let mut bytes = vec![10];
        bytes.extend_from_slice(b"n\0");
        bytes.extend_from_slice(&(-2i64).to_le_bytes());
        bytes.push(8);
        assert_eq!(parse_binary(&bytes).unwrap().num::<i64>("n"), Some(-2));
    }
}
