//! CFI 交换的 core 层桥接：把 ExchangeRecord 的 CFI 与 Folio 的 TextAnchor 互转。
//!
//! 这里只做纯逻辑（输入是已读好的 OPF / 章节 XHTML 字节），从 `Document` 取字节的
//! 胶水在调用方：`resource_bytes("META-INF/container.xml")` → OPF → `chapter_source`。
//! 不读真实用户书库；测试用合成 EPUB 碎片。
//!
//! 关键口径：Folio 的 chapter 是过滤后的章序，CFI 的 spine step 是过滤前的原 OPF
//! 序号；两者必须按 `spine_href` 对齐，不能用章下标直接拼 CFI。

use folio_format::cfi::{self, Cfi};
use folio_format::dom::Dom;
use folio_format::text_map::TextMap;
use folio_model::anchor::TextAnchor;

/// 章节 XHTML → (Dom, body, TextMap)。body 是第一个 `<body>` 元素。
fn chapter_dom(xml: &str) -> Option<(Dom, u32, TextMap)> {
    let dom = Dom::parse(xml.as_bytes());
    let body = (0..dom.nodes.len()).find(|id| {
        dom.get(*id as u32)
            .tag
            .as_ref()
            .is_some_and(|t| t.local.as_str() == "body")
    })? as u32;
    let map = TextMap::build(&dom, body);
    Some((dom, body, map))
}

/// OPF 里某个 spine href 对应的原 spine step 与 idref（CFI 的 `[assertion]`）。
pub fn spine_step_for_href(
    opf_xml: &str,
    opf_path: &str,
    spine_href: &str,
) -> Option<(u32, String)> {
    let base = folio_format::dir_of(opf_path);
    let entries = folio_format::epub::cfi_spine_from_opf(opf_xml, &base);
    entries
        .into_iter()
        .find(|e| e.href == spine_href)
        .map(|e| (e.step, e.idref))
}

/// TextAnchor → CFI。chapter 的可见偏移经章节 XHTML 的 Dom 折成节点步 + UTF-16 偏移。
pub fn anchor_to_cfi(
    chapter_xml: &str,
    spine_step: u32,
    idref: &str,
    anchor: &TextAnchor,
) -> Option<String> {
    let (dom, body, map) = chapter_dom(chapter_xml)?;
    cfi::anchor_to_cfi(&dom, &map, body, spine_step, idref, anchor.start).map(|c| c.raw)
}

/// CFI → TextAnchor。引文必须在目标位置附近逐字匹配，否则不落锚（不猜、不降章首）。
pub fn cfi_to_anchor(chapter_xml: &str, chapter: u32, cfi_text: &str, quote: &str) -> Option<TextAnchor> {
    let parsed = cfi::parse(cfi_text)?;
    let (dom, body, map) = chapter_dom(chapter_xml)?;
    let start = cfi::cfi_to_anchor(&dom, &map, body, &parsed)?;
    if quote.is_empty() {
        return Some(TextAnchor {
            chapter,
            start,
            end: start,
            ..TextAnchor::default()
        });
    }
    let text = map.text();
    let end = start + quote.chars().count();
    if text.chars().skip(start).take(quote.chars().count()).collect::<String>() != quote {
        return None;
    }
    let (prefix, suffix) = map.context(start, end);
    Some(TextAnchor {
        chapter,
        start,
        end,
        exact: quote.into(),
        prefix,
        suffix,
        path: map.node_path(map.node_at(start)?).unwrap_or("").into(),
    })
}

/// 从已打开的文档生成某个章内偏移的 CFI。读 OPF 的定位元数据要现取容器字节，
/// 不落库、不驻留；任一环节读不到就给 `None`（不猜、不伪造 CFI）。
pub fn cfi_for_document(
    doc: &dyn folio_format::document::Document,
    chapter: usize,
    offset: usize,
) -> Option<String> {
    let flow = doc.flow()?;
    let chapters = flow.chapters.get(chapter)?;
    let spine_href = chapters.spine_href.as_str();
    if spine_href.is_empty() {
        return None;
    }
    let container = String::from_utf8(doc.resource_bytes("META-INF/container.xml")?).ok()?;
    let opf_path = container_path(&container)?;
    let opf_xml = String::from_utf8(doc.resource_bytes(&opf_path)?).ok()?;
    let (step, idref) = spine_step_for_href(&opf_xml, &opf_path, spine_href)?;
    let chapter_xml = doc.chapter_source(chapter).ok()?;
    anchor_to_cfi(&chapter_xml, step, &idref, &folio_model::anchor::TextAnchor {
        chapter: chapter as u32,
        start: offset,
        end: offset,
        ..Default::default()
    })
}

/// `META-INF/container.xml` 里第一个 `full-path="..."`（OPF 在容器里的位置）。
fn container_path(xml: &str) -> Option<String> {
    let at = xml.find("full-path")?;
    let rest = &xml[at + "full-path".len()..];
    let quote = rest.find(|c| c == '"' || c == '\'')?;
    let rest = &rest[quote + 1..];
    let end = rest.find(|c| c == '"' || c == '\'')?;
    Some(rest[..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::{anchor_to_cfi, cfi_to_anchor, spine_step_for_href};

    const OPF: &str = r#"<?xml version="1.0"?>
    <package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
      <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:isbn:1</dc:identifier></metadata>
      <manifest>
        <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
        <item id="chap01" href="Text/chap01.xhtml" media-type="application/xhtml+xml"/>
      </manifest>
      <spine><itemref idref="nav"/><itemref idref="chap01"/></spine>
    </package>"#;
    const XHTML: &str = "<html xmlns='http://www.w3.org/1999/xhtml'><body><p id='p1'>a🦀b中文</p></body></html>";

    #[test]
    fn container_xml_full_path_is_read_from_either_quote_style() {
        let xml = r#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#;
        assert_eq!(super::container_path(xml).as_deref(), Some("OEBPS/content.opf"));
        let xml = "<container><rootfile full-path='EPUB/x.opf'/></container>";
        assert_eq!(super::container_path(xml).as_deref(), Some("EPUB/x.opf"));
    }

    #[test]
    fn spine_step_skips_filtered_nav_and_keeps_original_index() {
        let (step, idref) = spine_step_for_href(OPF, "OEBPS/content.opf", "OEBPS/Text/chap01.xhtml").unwrap();
        assert_eq!(step, 4, "原 spine 第 2 项 = 偶数步 4（nav 虽被 Folio 过滤，CFI 序号不变）");
        assert_eq!(idref, "chap01");
    }

    #[test]
    fn cfi_roundtrip_with_quote_verification() {
        let anchor = folio_model::anchor::TextAnchor {
            chapter: 0,
            start: 1,
            end: 3,
            exact: "🦀b".into(),
            prefix: "a".into(),
            suffix: "中文".into(),
            path: "/html[1]/body[1]/p[1]".into(),
        };
        let cfi = anchor_to_cfi(XHTML, 4, "chap01", &anchor).unwrap();
        let back = cfi_to_anchor(XHTML, 0, &cfi, "🦀b").unwrap();
        assert_eq!((back.chapter, back.start, back.end), (0, 1, 3));
        assert_eq!(back.exact, "🦀b");
        assert!(cfi_to_anchor(XHTML, 0, &cfi, "别的引文").is_none(), "引文不符不落锚");
    }
}
