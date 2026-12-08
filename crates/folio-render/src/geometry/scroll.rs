//! `position: sticky` 的锚点与绘制期位移，以及 `overflow: scroll|auto` 的容器短表。
//!
//! 从 `geometry.rs` 切出来只因为那份文件贴着 900 行硬上限；这些都是"排完折一次、
//! 绘制与命中各读一遍"的表，与块/行表的形状同源，放一起更好读。

use folio_format::css::computed::{Positioning, StyledDom};

use super::Layout;

/// `position: sticky` 的绘制期锚点。排版期只记静态位置与包含块范围；
/// 真正的位移由阅读视图按当前滚动量算，保证绘制与命中读同一个数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StickyAnchor {
    /// 挂着 sticky 的块下标（`blocks`）。
    pub block: usize,
    /// 静态时的章内 y（未粘住时的位置）。
    pub static_y: f32,
    /// 包含块沿块轴的起点与高度（章内坐标）：sticky 只能在其中移动。
    pub container_y: f32,
    pub container_height: f32,
    /// `top` / `bottom` 阈值（px，边框盒内）。两者都可能是 `None`。
    pub top: Option<f32>,
    pub bottom: Option<f32>,
}

impl Layout {
    /// 排完、样式仍在手边时折一次 sticky 锚点表。绘制与命中按当前滚动量算同一份
    /// shift，不用各自遍历块表。`top` / `bottom` 的百分比按包含块高折算。
    pub fn fold_sticky(&mut self, styles: &StyledDom) {
        self.sticky = (0..self.blocks.len())
            .filter_map(|i| {
                let style = styles.get(self.blocks[i].node)?;
                if style.position != Positioning::Sticky {
                    return None;
                }
                let parent = self
                    .block_parent
                    .get(i)
                    .copied()
                    .flatten()
                    .map(|p| p as usize);
                let (container_y, container_height) = match parent {
                    Some(p) => (self.blocks[p].y, self.blocks[p].height),
                    None => (0.0, self.height),
                };
                let basis = container_height.max(1.0);
                Some(StickyAnchor {
                    block: i,
                    static_y: self.blocks[i].y,
                    container_y,
                    container_height,
                    top: style.top.map(|l| l.resolve(basis)),
                    bottom: style.bottom.map(|l| l.resolve(basis)),
                })
            })
            .collect();
    }

    /// 给定章内滚动偏移，算某个 sticky 块该挪多少（px，沿块轴）。
    /// 与绘制、命中同源：包含块范围内把盒粘到 `top` 或 `bottom` 阈值，越界回到静态位。
    pub fn sticky_shift(&self, anchor: &StickyAnchor, scroll_y: f32) -> f32 {
        let height = self.blocks[anchor.block].height;
        let static_offset = anchor.static_y - anchor.container_y;
        let viewport_top = scroll_y - anchor.container_y;
        let max_offset = (anchor.container_height - height).max(0.0);
        let mut offset = static_offset;
        if let Some(top) = anchor.top {
            offset = offset.max(viewport_top + top);
        }
        if let Some(bottom) = anchor.bottom {
            offset = offset.min(viewport_top + anchor.container_height - height - bottom);
        }
        offset.clamp(0.0, max_offset) - static_offset
    }

    /// 某一行在当前滚动量下的 sticky 位移。绘制与命中都加这一个数：
    /// 行不属于 sticky 块时为 0，属于时按锚点算。一次查询扫锚点表（很短）。
    pub fn sticky_shift_for_line(&self, line: usize, scroll_y: f32) -> f32 {
        let Some(owner) = self.line_owner(line) else {
            return 0.0;
        };
        self.sticky
            .iter()
            .find(|anchor| anchor.block == owner)
            .map_or(0.0, |anchor| self.sticky_shift(anchor, scroll_y))
    }
}
