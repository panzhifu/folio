//! Flex 容器（`display: flex` / `inline-flex`）的排版：主轴分行、grow/shrink、
//! justify 与交叉轴对齐。
//!
//! 从 `collect` 切出来只因为 collect.rs 贴着行数上限；`impl Ctx` 的方法仍是同一个
//! `Ctx` 的方法。纯数学在 `crate::flex`，这一份只做「量、摆、收口」。

use super::{Ctx, Display, NodeId, Positioning, definite};
use crate::flex::{align_content_offset, order_modified_len};
use folio_format::css::computed::AlignItems;

impl<'a> Ctx<'a> {
    /// 摆一个 Flex 容器（`display: flex` / `inline-flex`），返回边框盒高。
    ///
    /// 算法分两趟、全程在**逻辑坐标**里：主轴 `row` 走 x、`column` 走 y，竖排由外层
    /// `Layout::assemble` 统一转置，所以横竖共用这一份。第一趟量每个子项的假设主尺寸
    /// （flex-basis / 固有宽），按 [`crate::flex`] 分行、分配 grow/shrink、算 justify；
    /// 第二趟把每个子项当块排到 **(最终主位置, 临时 y=0)**，记下它产出的行/块区间与
    /// 交叉尺寸，再按 align-items 平移到位。`column` 方向在流式排版里高度是 auto，
    /// 主轴没有可分配的自由空间，于是子项按固有高依次堆、gap 插在中间。
    pub(super) fn flex(
        &mut self,
        node: NodeId,
        x: f32,
        y: f32,
        width: f32,
        basis: f32,
        cb_h: Option<f32>,
    ) -> f32 {
        let style = self.style_of(node);
        let [bt, br, bb, bl] = style.border_drawn();
        let pl = bl + style.padding_left.resolve(basis).max(0.0);
        let pr = br + style.padding_right.resolve(basis).max(0.0);
        let pt = bt + style.padding_top.resolve(basis).max(0.0);
        let pb = bb + style.padding_bottom.resolve(basis).max(0.0);
        let content_w = (width - pl - pr).max(1.0);
        let is_row = style.flex_direction.is_row();

        // 子项：跳过 display:none 与绝对定位（后者收起来等整章排完再摆，与 children 同口径）。
        let mut items: Vec<NodeId> = self.children_of(node).to_vec();
        items.retain(|&child| {
            let s = self.style_of(child);
            if s.display == Display::None {
                return false;
            }
            if matches!(s.position, Positioning::Absolute | Positioning::Fixed) {
                self.collect_absolute(child, y);
                return false;
            }
            true
        });
        let index = self.push_block(node, x, y, width, String::new(), true);
        if items.is_empty() {
            return self.close_block(index, pt + pb);
        }

        // 轻量档：只量高、不产行盒。主轴分行/分配照常算（纯数），每个子项用 block_light
        // 量交叉尺寸，取一行的最大值累加。与完整档同源，章高不会因模式不同而跳。
        if self.light {
            let row_gap = style
                .row_gap
                .map(|l| l.resolve(content_w))
                .unwrap_or(0.0)
                .max(0.0);
            let col_gap = style
                .column_gap
                .map(|l| l.resolve(content_w))
                .unwrap_or(0.0)
                .max(0.0);
            let content_h = if is_row {
                let mut infos: Vec<crate::flex::Item> = Vec::with_capacity(items.len());
                for &child in &items {
                    let s = self.style_of(child);
                    let intrinsic = self.flex_intrinsic_width(child, content_w);
                    let basis = s
                        .flex_basis
                        .map(|l| l.resolve(content_w))
                        .unwrap_or(intrinsic);
                    infos.push(crate::flex::Item {
                        basis,
                        grow: s.flex_grow,
                        shrink: s.flex_shrink,
                        min: 0.0,
                        max: f32::MAX,
                    });
                }
                let lines = crate::flex::wrap_lines(&infos, content_w, col_gap, style.flex_wrap);
                let mut total = 0.0f32;
                for line in &lines {
                    let sizes = crate::flex::resolve_line(&infos, line, content_w, col_gap);
                    let mut cross = 0.0f32;
                    for (k, &idx) in line.iter().enumerate() {
                        let w = sizes[k].max(1.0);
                        cross = cross.max(self.block_light(items[idx], w, w, None));
                    }
                    total += cross + row_gap;
                }
                (total - row_gap).max(0.0)
            } else {
                let mut total = 0.0f32;
                for &child in &items {
                    total += self.block_light(child, content_w, content_w, None) + row_gap;
                }
                (total - row_gap).max(0.0)
            };
            return self.close_block(
                index,
                pt + Self::used_content_height(style, content_h, pt + pb, cb_h) + pb,
            );
        }

        // gap 的主/交叉分量：CSS `gap: <row> <column>`。row 方向主轴是 column-gap，
        // column 方向主轴是 row-gap。
        let row_gap = style
            .row_gap
            .map(|l| l.resolve(content_w))
            .unwrap_or(0.0)
            .max(0.0);
        let col_gap = style
            .column_gap
            .map(|l| l.resolve(content_w))
            .unwrap_or(0.0)
            .max(0.0);
        let main_gap = if is_row { col_gap } else { row_gap };
        let cross_gap = if is_row { row_gap } else { col_gap };

        if is_row {
            // ---- 主轴 = x ----
            // `order` 只改视觉顺序，DOM/文本表仍按源序，命中与选区不受影响。
            let orders: Vec<i32> = items
                .iter()
                .map(|&child| self.style_of(child).order)
                .collect();
            let visual = order_modified_len(items.len(), &orders);
            let mut infos_by_id: Vec<crate::flex::Item> = Vec::with_capacity(items.len());
            for &child in &items {
                let s = self.style_of(child);
                let (_, box_w) = self.solve_block_width(s, content_w, x + pl);
                let intrinsic = self.flex_intrinsic_width(child, content_w);
                let (basis_px, grow, shrink) = match s.flex_basis {
                    Some(l) => (l.resolve(content_w), s.flex_grow, s.flex_shrink),
                    None => (intrinsic.min(box_w), s.flex_grow, s.flex_shrink),
                };
                let min = s.min_width.map(|l| l.resolve(content_w)).unwrap_or(0.0);
                let max = s
                    .max_width
                    .map(|l| l.resolve(content_w))
                    .unwrap_or(f32::MAX);
                infos_by_id.push(crate::flex::Item {
                    basis: basis_px,
                    grow,
                    shrink,
                    min,
                    max: max.max(min),
                });
            }
            // `wrap_lines` 要按 order 排后的视觉序装箱；返回的下标是视觉序，摆的时候折回源序。
            let visual_infos: Vec<crate::flex::Item> =
                visual.iter().map(|&i| infos_by_id[i]).collect();
            let visual_lines =
                crate::flex::wrap_lines(&visual_infos, content_w, main_gap, style.flex_wrap);
            let lines: Vec<Vec<usize>> = visual_lines
                .iter()
                .map(|line| {
                    let mut source: Vec<usize> = line.iter().map(|&i| visual[i]).collect();
                    if style.flex_direction.is_reverse() {
                        source.reverse();
                    }
                    source
                })
                .collect();
            let line_heights: Vec<f32> = lines
                .iter()
                .map(|line| {
                    crate::flex::resolve_line(&infos_by_id, line, content_w, main_gap)
                        .iter()
                        .fold(0.0f32, |acc, _| acc.max(1.0))
                })
                .collect();
            let line_cross_max = line_heights.iter().copied().fold(0.0f32, f32::max);
            let align_available = definite(style.height, cb_h)
                .map(|h| style.content_size(h, pt + pb))
                .unwrap_or(content_w);
            let (lead_cross, extra_cross, stretch_lines) = if lines.len() > 1 {
                align_content_offset(
                    style.align_content,
                    align_available,
                    line_heights.iter().sum(),
                    lines.len(),
                    cross_gap,
                )
            } else {
                // 单行 Flex 容器不受 align-content 影响。
                (0.0, 0.0, false)
            };
            let mut cross_cursor = lead_cross;
            for line in &lines {
                let sizes = crate::flex::resolve_line(&infos_by_id, line, content_w, main_gap);
                let items_sum: f32 = sizes.iter().sum();
                let gap_total = main_gap * (line.len().saturating_sub(1)) as f32;
                let free = content_w - items_sum - gap_total;
                let (lead, extra) =
                    crate::flex::justify_offset(free, line.len(), style.justify_content);
                // 先把这一行每个子项排到临时 y=0，记下交叉尺寸与行/块区间。
                struct Placed {
                    block_start: usize,
                    block_end: usize,
                    line_start: usize,
                    line_end: usize,
                    cross: f32,
                    align: AlignItems,
                    baseline: f32,
                }
                let mut placed: Vec<Placed> = Vec::with_capacity(line.len());
                let mut item_x = if style.flex_direction.is_reverse() {
                    x + pl + content_w
                        - lead
                        - sizes.iter().sum::<f32>()
                        - main_gap * (line.len().saturating_sub(1)) as f32
                        - extra * (line.len().saturating_sub(1)) as f32
                } else {
                    x + pl + lead
                };
                for (k, &idx) in line.iter().enumerate() {
                    let child = items[idx];
                    let item_w = sizes[k].max(1.0);
                    let align = self.style_of(child).align_self.unwrap_or(style.align_items);
                    let line_start = self.lines.len();
                    let block_start = self.blocks.len();
                    let cross = self.block(child, item_x, 0.0, item_w, item_w, None);
                    let line_end = self.lines.len();
                    let baseline = self.lines[line_start..line_end]
                        .first()
                        .map_or(0.0, |line| line.baseline);
                    placed.push(Placed {
                        block_start,
                        block_end: self.blocks.len(),
                        line_start,
                        line_end,
                        cross,
                        align,
                        baseline,
                    });
                    item_x += item_w + main_gap + extra;
                }
                let line_cross = placed
                    .iter()
                    .map(|p| p.cross)
                    .fold(0.0f32, f32::max)
                    .max(if stretch_lines { line_cross_max } else { 0.0 });
                let line_baseline = placed
                    .iter()
                    .filter(|p| p.align == AlignItems::Baseline)
                    .fold(0.0f32, |acc, p| acc.max(p.baseline));
                // align-self 逐项盖 align-items：stretch 拉满整行交叉尺寸，其余平移。
                for p in placed {
                    let align_dy = match p.align {
                        AlignItems::Start | AlignItems::Stretch => 0.0,
                        AlignItems::End => line_cross - p.cross,
                        AlignItems::Center => (line_cross - p.cross) / 2.0,
                        AlignItems::Baseline => line_baseline - p.baseline,
                    };
                    let dy = y + pt + cross_cursor + align_dy;
                    for line_box in &mut self.lines[p.line_start..p.line_end] {
                        line_box.y += dy;
                    }
                    for block in &mut self.blocks[p.block_start..p.block_end] {
                        block.y += dy;
                    }
                    if p.align == AlignItems::Stretch
                        && let Some(block) = self.blocks.get_mut(p.block_start)
                    {
                        block.height = line_cross;
                    }
                }
                cross_cursor += line_cross + cross_gap + extra_cross;
            }
            let total_cross = (cross_cursor - cross_gap - extra_cross).max(0.0);
            let used_cross = if stretch_lines {
                align_available
            } else {
                total_cross + lead_cross
            };
            self.close_block(
                index,
                pt + Self::used_content_height(style, used_cross, pt + pb, cb_h) + pb,
            )
        } else {
            // ---- 主轴 = y（高度 auto，按固有高依次堆；交叉轴 = x 走 align-items）----
            let orders: Vec<i32> = items
                .iter()
                .map(|&child| self.style_of(child).order)
                .collect();
            let ordered = order_modified_len(items.len(), &orders);
            let reverse = style.flex_direction.is_reverse();
            let mut cursor = if reverse {
                let total: f32 = ordered
                    .iter()
                    .map(|&idx| {
                        let child = items[idx];
                        let align = self.style_of(child).align_self.unwrap_or(style.align_items);
                        let w = if align == AlignItems::Stretch {
                            content_w
                        } else {
                            self.flex_intrinsic_width(child, content_w).min(content_w)
                        };
                        self.block_light(child, w, w, None)
                    })
                    .sum();
                (total + main_gap * (ordered.len().saturating_sub(1)) as f32).max(0.0)
            } else {
                0.0
            };
            for &idx in &ordered {
                let child = items[idx];
                let align = self.style_of(child).align_self.unwrap_or(style.align_items);
                // 交叉尺寸：stretch 铺满内容宽；否则量固有宽。
                let item_w = match align {
                    AlignItems::Stretch => content_w,
                    _ => self.flex_intrinsic_width(child, content_w).min(content_w),
                };
                let cross_free = content_w - item_w;
                let dx = match align {
                    AlignItems::Start | AlignItems::Stretch => 0.0,
                    AlignItems::End => cross_free,
                    AlignItems::Center => cross_free / 2.0,
                    AlignItems::Baseline => 0.0,
                };
                let item_x = x + pl + dx;
                if reverse {
                    let h = self.block_light(child, item_w, item_w, None);
                    cursor -= h;
                    let _ = self.block(child, item_x, y + pt + cursor, item_w, item_w, None);
                    cursor -= main_gap;
                } else {
                    let _ = self.block(child, item_x, y + pt + cursor, item_w, content_w, None);
                    let h = self.blocks.last().map_or(0.0, |b| b.height);
                    cursor += h + main_gap;
                }
            }
            let content_h = (cursor + if reverse { main_gap } else { -main_gap }).max(0.0);
            self.close_block(
                index,
                pt + Self::used_content_height(style, content_h, pt + pb, cb_h) + pb,
            )
        }
    }
}
