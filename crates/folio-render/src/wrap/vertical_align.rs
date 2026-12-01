//! `vertical-align` 的行内档位：把 `text-top/text-bottom/top/bottom/middle`
//! 折成相对基线的像素位移。
//!
//! 从 `wrap.rs` 切出来只因为那个文件贴着行数上限；`Collector` 的字段在父模块里，
//! 这里按子模块的私有访问写同一个 `impl`。

use super::super::font::FontKey;
use super::Collector;
use folio_format::css::computed::{ComputedStyle, InlineVAlign};
use folio_format::dom::{NodeId, NodeKind};

impl<'a> Collector<'a> {
    /// 这一节点落在行里时相对基线的总位移（px，正数往上）。
    ///
    /// 文本节点的 `style` 是它所在元素的整份克隆：`baseline_shift` 那一格已经等于元素
    /// 自己的位移，所以往上只加到元素的**祖先**；元素节点则从父级开始加。
    /// `text-top` / `text-bottom` 先按父盒的字体上下沿折出一个自己的位移，再叠祖先。
    pub(super) fn effective_baseline_shift(&self, node: NodeId, style: &ComputedStyle) -> f32 {
        let is_text = self.dom.get(node).kind != NodeKind::Element;
        let mut shift = match style.inline_valign {
            InlineVAlign::Baseline => style.baseline_shift,
            InlineVAlign::TextTop | InlineVAlign::TextBottom => {
                let (ascent, descent) =
                    self.measure
                        .font_extents("x", &FontKey::of(style), style.font_size);
                self.inline_valign_shift(node, style, is_text, ascent, descent)
            }
            // 整行档位按父盒的行内盒（strut，即父盒字体 extent + 半 leading）折算；
            // 与 `text-top/text-bottom` 同一个入口，只是参照的是父盒行高盒而非字体上下沿。
            InlineVAlign::Top | InlineVAlign::Middle | InlineVAlign::Bottom => {
                let (ascent, descent) =
                    self.measure
                        .font_extents("x", &FontKey::of(style), style.font_size);
                self.inline_valign_shift(node, style, is_text, ascent, descent)
            }
        };
        if is_text {
            // 祖先链的第一个就是文本所在元素 —— 它的位移已经在 `style.baseline_shift` 里。
            for ancestor in self.dom.ancestors(node).skip(1) {
                shift += self
                    .styles
                    .get(ancestor)
                    .map_or(0.0, |style| style.baseline_shift);
            }
        } else {
            for ancestor in self.dom.ancestors(node) {
                shift += self
                    .styles
                    .get(ancestor)
                    .map_or(0.0, |style| style.baseline_shift);
            }
        }
        shift
    }

    /// `vertical-align: text-top / text-bottom` 折成 px。
    ///
    /// 对齐的参照是**声明所在行内盒的父盒**：盒顶（`text-top`）贴父盒字体的顶，
    /// 盒底（`text-bottom`）贴父盒字体的底。度量必须按真实字体量（中英混排时父盒声明的
    /// 拉丁字体不等于汉字实际用的那张脸，同 `Measure::font_extents`）。
    /// `own_ascent`/`own_descent` 由调用方给：文字是这段字的字体度量，图片是 `(高度, 0)`
    /// （图片占满基线以上，与 CSS 替换盒同口径）。
    pub(super) fn inline_valign_shift(
        &self,
        node: NodeId,
        style: &ComputedStyle,
        is_text: bool,
        own_ascent: f32,
        own_descent: f32,
    ) -> f32 {
        let owner = if is_text {
            self.dom.get(node).parent
        } else {
            Some(node)
        };
        let Some(owner) = owner else {
            return 0.0;
        };
        let Some(reference) = self
            .dom
            .get(owner)
            .parent
            .and_then(|parent| self.styles.get(parent))
        else {
            return 0.0;
        };
        let parent = self
            .measure
            .font_extents("x", &FontKey::of(reference), reference.font_size);
        let (p_ascent, p_descent) = parent;
        // `top`/`bottom`/`middle` 参照父盒的**行内盒**（strut）：CSS 里父块没有单独声明
        // 行高时就是 font-size 那一份；这里按父盒 line-height 折出上下半 leading，
        // 于是紧行距与松行距给出不同的落点。`middle` 再按父盒字体的 x 高度中线对齐。
        let strut_box = (reference.font_size * reference.line_height).max(1.0);
        let half_leading = (strut_box - (p_ascent + p_descent)) / 2.0;
        let parent_top = p_ascent + half_leading;
        let parent_bottom = p_descent + half_leading;
        match style.inline_valign {
            InlineVAlign::TextTop => p_ascent - own_ascent,
            InlineVAlign::TextBottom => own_descent - p_descent,
            InlineVAlign::Top => parent_top - own_ascent,
            InlineVAlign::Bottom => own_descent - parent_bottom,
            // `middle` 按父盒字体的上下沿中点估 x 高度中线；父盒没写字号时
            // 就是继承下来的默认字号，`font_extents` 仍给得出数。
            InlineVAlign::Middle => (p_ascent - p_descent) * 0.5 - own_ascent,
            InlineVAlign::Baseline => 0.0,
        }
    }
}
