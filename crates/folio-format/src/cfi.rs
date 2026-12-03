//! EPUB CFI 的最小语法层：只做与笔记定位有关的子集，不做完整 EPUB CFI 规范。
//!
//! 格式层只认语法与 UTF-16 边界；书修订核验、引文验证、与 `TextAnchor` 的互转在
//! folio-core。这里刻意不碰 Folio 私有 DOM path（`/tag[n]`）—— 它与 CFI 的
//! `/节点序号[n]` 不是一回事，机械改写会把笔记挂到别的章节/节点上。
//!
//! 一个 CFI 的笔记定位形状：`epubcfi(/6/4[chap01ref]!/4[body01]/2/1:10)`
//! - `/6/4[chap01ref]!` = OPF spine 步（偶数=spine item，assertion 是 idref/id）
//! - `/4[body01]/2/1:10` = 章节文档的节点步（偶数=元素，末段 `offset:utf16` 是文本位置）
//! 文本偏移按 UTF-16 计（CFI 约定），Folio 内部按 Unicode 标量计，必须显式转换。

/// OPF spine 的一项，按 CFI 的 spine step 组织。`step` 是 1-based 序号的 2 倍。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfiSpineEntry {
    pub step: u32,
    /// `<itemref idref>`，用作 CFI 的 `[idref]` assertion。
    pub idref: String,
    /// manifest 项的 id。
    pub manifest_id: String,
    /// 章节在容器里的绝对路径（去 fragment）。
    pub href: String,
    pub linear: bool,
}

/// 一条 CFI 路径步：节点序号 + 可选 id assertion。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// 路径里的整数（CFI 里元素/ spine item 用偶数）。
    pub index: u32,
    /// `[id]` 断言，解析时保留，用于校验节点仍存在。
    pub assertion: Option<String>,
}

/// 一条笔记定位 CFI 的结构化形状。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cfi {
    pub spine: Vec<Step>,
    pub node: Vec<Step>,
    /// 末段文本位置，UTF-16 码元偏移（没有就是指向节点起点）。
    pub text_offset: Option<u32>,
    pub raw: String,
}

/// 解析 `epubcfi(...)`；不是这个外壳、路径步非法时给 `None`。
pub fn parse(input: &str) -> Option<Cfi> {
    let inner = input.trim().strip_prefix("epubcfi(")?.strip_suffix(')')?;
    let (spine_part, node_part) = inner.split_once('!')?;
    let spine = parse_steps(spine_part)?;
    let (node_path, offset) = match node_part.rsplit_once('/') {
        Some((head, tail)) if tail.contains(':') => {
            let (step, off) = tail.split_once(':')?;
            let off = off.parse::<u32>().ok()?;
            (format!("{head}/{step}"), Some(off))
        }
        _ => (node_part.to_string(), None),
    };
    let node = parse_steps(&node_path)?;
    Some(Cfi {
        spine,
        node,
        text_offset: offset,
        raw: input.trim().to_string(),
    })
}

/// 解析一串 `/n[assertion]` 步；空串不是合法路径。
fn parse_steps(path: &str) -> Option<Vec<Step>> {
    let mut out = Vec::new();
    for raw in path.split('/').filter(|s| !s.is_empty()) {
        let (num, assertion) = match raw.split_once('[') {
            Some((num, rest)) => {
                let id = rest.strip_suffix(']')?;
                (num, Some(id.to_string()))
            }
            None => (raw, None),
        };
        out.push(Step {
            index: num.parse::<u32>().ok()?,
            assertion,
        });
    }
    (!out.is_empty()).then_some(out)
}

/// Unicode 标量偏移 → UTF-16 码元偏移。Folio 内部按标量计，CFI 按码元计；
/// 非 BMP 字符（emoji、扩展汉字）占两个码元，必须逐字符累加而不是按字节猜。
pub fn chars_to_utf16(text: &str, chars: usize) -> Option<u32> {
    if chars > text.chars().count() {
        return None;
    }
    Some(
        text.chars()
            .take(chars)
            .map(|ch| ch.len_utf16() as u32)
            .sum(),
    )
}

/// UTF-16 码元偏移 → Unicode 标量偏移；落在代理对中间时给 `None`（不能猜半个字）。
pub fn utf16_to_chars(text: &str, units: u32) -> Option<usize> {
    let mut used = 0u32;
    for (index, ch) in text.chars().enumerate() {
        let width = ch.len_utf16() as u32;
        if used == units {
            return Some(index);
        }
        if used + width > units {
            return None;
        }
        used += width;
    }
    (used == units).then_some(text.chars().count())
}

#[cfg(test)]
mod tests {
    use super::{chars_to_utf16, parse, utf16_to_chars};

    #[test]
    fn parses_a_note_cfi_with_assertions_and_text_offset() {
        let cfi = parse("epubcfi(/6/4[chap01ref]!/4[body01]/2/1:10)").unwrap();
        assert_eq!(cfi.spine.len(), 2);
        assert_eq!(cfi.spine[1].assertion.as_deref(), Some("chap01ref"));
        assert_eq!(cfi.node.len(), 3);
        assert_eq!(cfi.node[0].assertion.as_deref(), Some("body01"));
        assert_eq!(cfi.text_offset, Some(10));
    }

    #[test]
    fn spine_steps_from_opf_build_a_parseable_cfi() {
        use super::CfiSpineEntry;
        let spine = CfiSpineEntry {
            step: 8,
            idref: "chap01ref".into(),
            manifest_id: "chap01".into(),
            href: "OEBPS/chap01.xhtml".into(),
            linear: true,
        };
        let cfi_text = format!("epubcfi(/{}[{}]!/4[body]/2/1:10)", spine.step, spine.idref);
        let cfi = parse(&cfi_text).unwrap();
        assert_eq!(cfi.spine[0].index, 8);
        assert_eq!(cfi.spine[0].assertion.as_deref(), Some("chap01ref"));
        assert_eq!(cfi.text_offset, Some(10));
    }

    #[test]
    fn utf16_roundtrip_keeps_non_bmp_characters_in_sync() {
        let text = "a🦀b中";
        // a=1, 🦀=2, b=1, 中=1 （UTF-16 码元）
        assert_eq!(chars_to_utf16(text, 2), Some(3));
        assert_eq!(utf16_to_chars(text, 3), Some(2));
        assert_eq!(utf16_to_chars(text, 2), None, "代理对中间不给半个字");
        assert_eq!(utf16_to_chars(text, 5), Some(4));
    }
}
