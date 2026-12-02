//! 绝对定位盒的收口摆放：整章高定下来之后再按包含块算 left/top/bottom。
//!
//! 从 `collect.rs` 切出来只因为那份文件贴着行数基线；这里的坐标口径与调用方
//! `layout_inner` 那段注释同源。下一步接入「最近已定位祖先」时也只动这一份。

use super::Ctx;

impl<'a> Ctx<'a> {
    /// 把这些盒**不撑开**这一章的高 —— 与 CSS 一致（绝对定位不参与祖先的高度计算），
    /// 也让分页不会被封面那一块装饰改写。落点按外边距盒外缘算（margin 加在偏移上）。
    /// 返回所有盒的下缘（章内坐标）：不进祖先高，但进滚动溢出的封顶。
    pub(crate) fn place_absolutes(&mut self, cb_w: f32, page: Option<f32>, content_h: f32) -> f32 {
        let cb_h = page.unwrap_or(content_h);
        let mut placed_bottom = 0.0f32;
        // 嵌套的绝对定位盒会在这趟里被收进来，所以循环到收干净；上限防病态文档。
        let mut rounds = 0;
        while !self.absolute.is_empty() && rounds < 64 {
            rounds += 1;
            let nodes = std::mem::take(&mut self.absolute);
            for (node, static_y) in nodes {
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
                let x = match (left, right) {
                    (Some(l), _) => l + ml,
                    (None, Some(r)) => cb_w - r - mr - width,
                    _ => ml,
                };
                // 只写了 `bottom` 时还不知道盒有多高，先按 0 排、量出来再挪。
                let y0 = top.map_or(0.0, |t| t + mt);
                let blocks_start = self.blocks.len();
                let lines_start = self.lines.len();
                let height = self.block(node, x, y0, width, cb_w, None);
                let y = match (top, bottom) {
                    (Some(t), _) => t + mt,
                    (None, Some(b)) => {
                        let target = (cb_h - b - mb - height).max(0.0);
                        // 有页盒时，底锚定的盒不许上移进正文（《未来简史》真机）；
                        // 没有页盒（滚动档旧口径 / 竖排）保持原样。
                        if page.is_some() {
                            target.max(static_y + mt)
                        } else {
                            target
                        }
                    }
                    _ => mt,
                };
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
