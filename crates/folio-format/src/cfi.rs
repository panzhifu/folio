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

/// 章内可见字符偏移 → CFI 的节点步 + UTF-16 文本偏移。
/// 节点步走 Folio DOM 的子节点序号（CFI 元素步为偶数 = 2×1-based 序号），
/// 并从路径上的元素 id 属性取 assertion。body 是章节根，不计入节点步。
pub fn anchor_to_cfi(
    dom: &crate::dom::Dom,
    map: &crate::text_map::TextMap,
    body: crate::dom::NodeId,
    spine_step: u32,
    spine_idref: &str,
    offset: usize,
) -> Option<Cfi> {
    let node = map.node_at(offset)?;
    let node_range = map.node_chars(node)?;
    let in_node = offset - node_range.start;
    // 从文本节点往上走到 body，逐层记它在父节点 children 里的 1-based 序号。
    let mut steps_rev: Vec<Step> = Vec::new();
    let mut current = node;
    while current != body {
        let parent = dom.get(current).parent?;
        let index = dom.get(parent).children.iter().position(|id| *id == current)?;
        let node = dom.get(current);
        let assertion = node
            .attrs
            .iter()
            .find(|(k, _)| k == "id")
            .map(|(_, v)| v.clone());
        steps_rev.push(Step {
            index: ((index + 1) * 2) as u32,
            assertion,
        });
        current = parent;
    }
    let node_steps: Vec<Step> = steps_rev.into_iter().rev().collect();
    let text_offset = chars_to_utf16(&dom.get(node).text, in_node)?;
    let raw = format!(
        "epubcfi(/{}[{}]!/{}:{})",
        spine_step,
        spine_idref,
        node_steps
            .iter()
            .map(|s| match &s.assertion {
                Some(id) => format!("{}[{}]", s.index, id),
                None => s.index.to_string(),
            })
            .collect::<Vec<_>>()
            .join("/"),
        text_offset
    );
    Some(Cfi {
        spine: vec![Step {
            index: spine_step,
            assertion: Some(spine_idref.into()),
        }],
        node: node_steps,
        text_offset: Some(text_offset),
        raw,
    })
}

/// CFI → 章内可见字符偏移。节点步按 children 序号走，id assertion 用来校验
/// 节点仍是作者当时指的那一个；assertion 不符或对不上给 `None`（不猜、不降章首）。
pub fn cfi_to_anchor(
    dom: &crate::dom::Dom,
    map: &crate::text_map::TextMap,
    body: crate::dom::NodeId,
    cfi: &Cfi,
) -> Option<usize> {
    let mut current = body;
    for step in &cfi.node {
        let child_index = step.index.checked_div(2)?.checked_sub(1)? as usize;
        let child = *dom.get(current).children.get(child_index)?;
        if let Some(id) = &step.assertion {
            let actual = dom.get(child).attrs.iter().find(|(k, _)| k == "id").map(|(_, v)| v);
            if actual != Some(id) {
                return None;
            }
        }
        current = child;
    }
    let range = map.node_chars(current)?;
    let units = cfi.text_offset.unwrap_or(0);
    let in_node = utf16_to_chars(&dom.get(current).text, units)?;
    Some(range.start + in_node)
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
    fn anchor_cfi_roundtrip_through_a_synthetic_dom() {
        use crate::dom::{Dom, NodeKind};
        use crate::text_map::TextMap;
        let dom = Dom::parse("<html><body><p id=\"p1\">a🦀b中文</p></body></html>".as_bytes());
        let body = (0..dom.nodes.len())
            .find(|id| dom.get(*id as u32).tag.as_ref().is_some_and(|t| t.local.as_str() == "body"))
            .unwrap() as crate::dom::NodeId;
        let map = TextMap::build(&dom, body);
        // offset 3 = 第 3 个可见字符（🦀 算 1 个标量，UTF-16 里算 2）
        let cfi = super::anchor_to_cfi(&dom, &map, body, 8, "chap01", 3).unwrap();
        assert!(cfi.text_offset.is_some());
        let back = super::cfi_to_anchor(&dom, &map, body, &cfi).unwrap();
        assert_eq!(back, 3, "CFI 往返应回到同一字符偏移");
        assert!(parse(&cfi.raw).is_some(), "生成的 CFI 应能被自己解析");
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
