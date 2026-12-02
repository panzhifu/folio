//! 行内原子盒（inline-block/table/flex/grid）的收集期处理。
//!
//! 子树照常摊成文本 pieces —— `Piece::orig/norm` 与绘制/命中的 shaping 通道不变，
//! 所以字节范围、选区、锚点一字不差。这一层只做两件排版几何：
//! 1. 把整个盒占的段登记为不可断点（同 ruby），一个原子盒不拆到两行；
//! 2. 把盒自身的边框与左右内边距补进首字前进量 —— 与 ruby 把容器差值补给末字同一招，
//!    宽度表、绘制 run 宽、命中 run 宽三处同源，不引入新片段变体。
//!
//! 不做块内换行与字距缩放：真书这一族只用作风格标记与脚注图标（单行），
//! 完整嵌套 Layout 要另立行片段变体并贯通绘制/命中/选区，成本与风险另计。

use super::Collector;
use folio_format::css::computed::{ComputedStyle, Display};
use folio_format::dom::NodeId;

/// 这一节点是不是行内原子盒。
pub(super) fn is_atomic(style: &ComputedStyle) -> bool {
    matches!(
        style.display,
        Display::InlineBlock | Display::InlineTable | Display::InlineFlex | Display::InlineGrid
    )
}

/// 子树收完之后调用：`start` 是递归前的文本字节长。把盒的横向留白补进首字前进量，
/// 并把整段登记为不可断。
pub(super) fn finish(collector: &mut Collector<'_>, node: NodeId, start: usize, basis: f32) {
    let end = collector.text.len();
    if end <= start {
        return;
    }
    collector.atoms.push(start..end);
    let Some(style) = collector.styles.get(node) else {
        return;
    };
    let [_, br, _, bl] = style.border_drawn();
    let chrome = bl + br + style.padding_left.resolve(basis).max(0.0)
        + style.padding_right.resolve(basis).max(0.0);
    if chrome <= 0.0 {
        return;
    }
    // 首字前沿补上左侧留白，末字尾部补上右侧：与 ruby 把容器差值补给基字末字同一口径。
    if let Some(w) = collector.widths.get_mut(start) {
        *w += chrome;
    }
}
