//! 绝对定位盒的收口摆放：整章高定下来之后再按包含块算 left/top/bottom。
//!
//! 从 `collect.rs` 切出来只因为那份文件贴着行数基线；这里的坐标口径与调用方
//! `layout_inner` 那段注释同源。下一步接入「最近已定位祖先」时也只动这一份。

use super::Ctx;
use folio_format::css::computed::{ComputedStyle, Positioning};
use folio_format::dom::NodeId;

/// 绝对定位盒的包含块：最近已定位祖先的**内边距盒**在章坐标里的原点与尺寸。
/// 初始帧就是章盒；`page_h` 只在初始分页帧里有值（页脚 bottom 百分比的旧口径）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AbsFrame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub page_h: Option<f32>,
    pub initial: bool,
}

impl AbsFrame {
    pub(crate) fn initial(width: f32, content_h: f32, page_h: Option<f32>) -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: width,
            h: content_h,
            page_h,
            initial: true,
        }
    }
}

/// 初始包含块：章盒，分页档的 `page_h` 留给页脚 bottom 百分比那条旧口径。
pub(crate) fn abs_frame_initial(width: f32, page_h: Option<f32>) -> AbsFrame {
    AbsFrame::initial(width, page_h.unwrap_or(0.0), page_h)
}

/// 收起来的一个绝对盒：节点、静态起点、解析百分比时的包含块。
#[derive(Clone, Copy, Debug)]
pub(crate) struct AbsAnchor {
    pub node: NodeId,
    pub static_y: f32,
    pub frame: AbsFrame,
}

impl AbsAnchor {
    /// 归一化到块局部 / 从块局部搬回全局：与行盒/块盒的平移同一条规矩。
    pub(crate) fn shifted(&self, dy: f32) -> Self {
        Self {
            static_y: self.static_y + dy,
            ..*self
        }
    }
}

impl<'a> Ctx<'a> {
    /// 已定位祖先换帧：它自己的绝对后代以内边距盒为包含块，不是章盒。
    /// 返回旧帧供排完恢复；Static 块不换帧，返回 `None`。
    pub(super) fn push_positioned_frame(
        &mut self,
        positioned: bool,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> Option<AbsFrame> {
        if !positioned {
            return None;
        }
        let saved = self.abs_frame;
        self.abs_frame = AbsFrame {
            x,
            y,
            w,
            h,
            page_h: None,
            initial: false,
        };
        Some(saved)
    }

    /// 收一个绝对定位盒：记下静态起点与当前最近包含块。
    pub(super) fn collect_absolute(&mut self, node: NodeId, static_y: f32) {
        self.absolute.push(AbsAnchor {
            node,
            static_y,
            frame: self.abs_frame,
        });
    }

    /// 排完恢复换帧前的包含块。
    pub(super) fn pop_positioned_frame(&mut self, saved: Option<AbsFrame>) {
        if let Some(saved) = saved {
            self.abs_frame = saved;
        }
    }

    /// 把这些盒**不撑开**这一章的高 —— 与 CSS 一致（绝对定位不参与祖先的高度计算），
    /// 也让分页不会被封面那一块装饰改写。落点按外边距盒外缘算（margin 加在偏移上）。
    /// 返回所有盒的下缘（章内坐标）：不进祖先高，但进滚动溢出的封顶。
    pub(crate) fn place_absolutes(&mut self, content_h: f32) -> f32 {
        let mut placed_bottom = 0.0f32;
        // 嵌套的绝对定位盒会在这趟里被收进来，所以循环到收干净；上限防病态文档。
        let mut rounds = 0;
        while !self.absolute.is_empty() && rounds < 64 {
            rounds += 1;
            let nodes = std::mem::take(&mut self.absolute);
            for anchor in nodes {
                let AbsAnchor {
                    node,
                    static_y,
                    frame,
                } = anchor;
                // 每个盒按自己收集时记下的包含块解析百分比。初始分页帧的 bottom
                // 仍用页高（页脚那一档的旧口径），嵌套定位祖先用祖先自己的高。
                let cb_w = frame.w;
                let cb_h = if frame.initial {
                    frame.page_h.unwrap_or(content_h)
                } else {
                    frame.h
                };
                let style = self.style_of(node);
                let ml = style.margin_left.resolve(cb_w);
                let mr = style.margin_right.resolve(cb_w);
                let mt = style.margin_top.resolve(cb_w);
                let mb = style.margin_bottom.resolve(cb_w);
                let left = style.left.map(|l| l.resolve(cb_w));
                let right = style.right.map(|l| l.resolve(cb_w));
                let top = style.top.map(|l| l.resolve(cb_h));
                let bottom = style.bottom.map(|l| l.resolve(cb_h));
                let width = style
                    .width
                    .map(|l| l.resolve(cb_w))
                    .or_else(|| match (left, right) {
                        (Some(l), Some(r)) => Some((cb_w - l - r).max(1.0)),
                        _ => None,
                    })
                    .unwrap_or(cb_w);
                let local_x = match (left, right) {
                    (Some(l), _) => l + ml,
                    (None, Some(r)) => cb_w - r - mr - width,
                    _ => ml,
                };
                let x = frame.x + local_x;
                // 只写了 `bottom` 时还不知道盒有多高，先按 0 排、量出来再挪。
                let local_y0 = top.map_or(0.0, |t| t + mt);
                let y0 = frame.y + local_y0;
                let blocks_start = self.blocks.len();
                let lines_start = self.lines.len();
                let height = self.block(node, x, y0, width, cb_w, None);
                let local_y = match (top, bottom) {
                    (Some(t), _) => t + mt,
                    (None, Some(b)) => {
                        let target = (cb_h - b - mb - height).max(0.0);
                        // 页脚那条底锚定夹到静态起点的旧口径只对初始分页帧成立；
                        // 嵌套定位祖先用祖先自己的高，不许再吃页高。
                        if frame.initial && frame.page_h.is_some() {
                            target.max(static_y + mt)
                        } else {
                            target
                        }
                    }
                    _ => mt,
                };
                let y = frame.y + local_y;
                let dy = y - y0;
                if dy != 0.0 {
                    for line in &mut self.lines[lines_start..] {
                        line.y += dy;
                    }
                    for block in &mut self.blocks[blocks_start..] {
                        block.y += dy;
                    }
                }
                for block in &self.blocks[blocks_start..] {
                    placed_bottom = placed_bottom.max(block.y + block.height);
                }
                for line in &self.lines[lines_start..] {
                    placed_bottom = placed_bottom.max(line.y + line.height);
                }
            }
        }
        placed_bottom
    }
}
