//! 行内/块子树的内禀宽测量辅助（float 的保守 shrink-to-fit）。
//!
//! 从 `collect.rs` 切出来只因为那份文件贴着行数基线；这里只做「量最长不可断段」，
//! 不碰摆放、不产行盒，也不写缓存。

use super::Ctx;
use crate::ports::Measure;
use crate::wrap::{Sizes, collect};
use folio_format::css::computed::ComputedStyle;
use folio_format::dom::{Dom, NodeId};
use unicode_linebreak::linebreaks;

/// 一段文本的 min-content：所有「不可断段」里最宽的那一段。
///
/// 断点取自 UAX #14（与真正折行那一趟同源），字宽走调用方的 `Measure`，
/// 所以 mock 度量下的断言与真字体下同一条式子，只是数值不同。
pub(crate) fn text_min_content(
    nodes: &[NodeId],
    dom: &Dom,
    styles: &folio_format::css::computed::StyledDom,
    measure: &dyn Measure,
    style: &ComputedStyle,
    available: f32,
) -> f32 {
    let collected = collect(
        nodes,
        dom,
        styles,
        style.white_space,
        &crate::ports::NoImages,
        measure,
        Sizes {
            width: available,
            screen_width: None,
            page_height: None,
            screen_height: None,
        },
    );
    let widths = &collected.widths;
    if widths.is_empty() {
        return 0.0;
    }
    let sum = |r: std::ops::Range<usize>| -> f32 { widths[r].iter().copied().sum() };
    let mut max = 0.0f32;
    let mut start = 0usize;
    for (at, _) in linebreaks(&collected.text) {
        if at > start && at <= widths.len() {
            max = max.max(sum(start..at));
        }
        start = at;
    }
    if start < widths.len() {
        max = max.max(sum(start..widths.len()));
    }
    // 整段不断时也要拿得到宽：单词浮动盒的文字就是一整段。
    max.max(sum(0..widths.len()).min(available))
}

/// 文字型浮动盒的保守 shrink-to-fit：按 min-content 收缩后夹到可用宽。
/// 比「整块不浮动」更接近浏览器，又不会像 max-content 那样把正文挤成窄柱。
pub(crate) fn text_float_width(
    ctx: &Ctx<'_>,
    node: NodeId,
    style: &ComputedStyle,
    basis: f32,
    chrome: f32,
) -> Option<f32> {
    let measured = text_min_content(
        &[node],
        ctx.dom,
        ctx.styles,
        ctx.measure,
        style,
        (basis - chrome).max(1.0),
    );
    (measured > 0.0).then(|| (measured + chrome).min(basis).max(1.0))
}
