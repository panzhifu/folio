//! `grid-template-areas` 的二维表格解析：字符串行 → 区域矩形。
//!
//! 从 `grid_names.rs` 再切一层：命名线是一维线表，areas 是二维区域表，
//! 两者都挂在 `GridNames` 上但解析规则不同，分开守住各文件行数基线。

use std::sync::Arc;

/// 解析 `grid-template-areas` 的 token 流（引号字符串行）。
///
/// 规则：每个 token 是带引号的一行，空格分格；`.` 是空格；所有行列数相等；
/// 同名格必须连成矩形。返回 `(name, (row_start, row_end, col_start, col_end))`，
/// 线号 1-based、end 是后一条线（与 `GridNames.line_names` 同口径）。
/// 非法形状整条作废（返回 `None`）。
pub(crate) fn parse_area_rects(tokens: &[String]) -> Option<Arc<[(String, (u16, u16, u16, u16))]>> {
    if tokens.is_empty() {
        return Some(Arc::from(Vec::new()));
    }
    let mut grid: Vec<Vec<&str>> = Vec::with_capacity(tokens.len());
    for token in tokens {
        let t = token.trim();
        let inner = strip_quotes(t)?;
        grid.push(inner.split_whitespace().collect());
    }
    let cols = grid[0].len();
    if cols == 0 || grid.iter().any(|row| row.len() != cols) {
        return None;
    }
    // 逐名字收集所有格子坐标，校验矩形。
    let mut names: Vec<&str> = Vec::new();
    for row in &grid {
        for &cell in row {
            if cell != "." && !names.contains(&cell) {
                names.push(cell);
            }
        }
    }
    let mut rects = Vec::with_capacity(names.len());
    for name in names {
        let mut min_r = usize::MAX;
        let mut max_r = 0usize;
        let mut min_c = usize::MAX;
        let mut max_c = 0usize;
        let mut count = 0usize;
        for (r, row) in grid.iter().enumerate() {
            for (c, &cell) in row.iter().enumerate() {
                if cell == name {
                    min_r = min_r.min(r);
                    max_r = max_r.max(r);
                    min_c = min_c.min(c);
                    max_c = max_c.max(c);
                    count += 1;
                }
            }
        }
        // 矩形内每格都得是这个名字，否则非矩形。
        if count != (max_r - min_r + 1) * (max_c - min_c + 1) {
            return None;
        }
        rects.push((
            name.to_string(),
            (
                (min_r + 1) as u16,
                (max_r + 2) as u16,
                (min_c + 1) as u16,
                (max_c + 2) as u16,
            ),
        ));
    }
    Some(Arc::from(rects))
}

/// 剥掉 token 外层的成对引号（单/双），失败返回 `None`。
fn strip_quotes(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let first = bytes[0];
    let last = *bytes.last().unwrap();
    if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
        Some(&s[1..s.len() - 1])
    } else {
        None
    }
}

/// 查区域名对应的矩形。
pub(crate) fn area_rect(
    rects: &[(String, (u16, u16, u16, u16))],
    name: &str,
) -> Option<(u16, u16, u16, u16)> {
    rects.iter().find(|(n, _)| n == name).map(|(_, r)| *r)
}

use super::ComputedStyle;
use crate::css::value::split_value_tokens;

/// `grid-template-areas` 声明：解析二维表格写入 `GridNames.area_rects`；`none` 清空。
pub(crate) fn apply_grid_areas(style: &mut ComputedStyle, value: &str) -> bool {
    if value.trim().eq_ignore_ascii_case("none") {
        style.grid_names.area_rects = Arc::from(Vec::new());
        return true;
    }
    let tokens = split_value_tokens(value.trim());
    let Some(rects) = parse_area_rects(&tokens) else {
        return false;
    };
    style.grid_names.area_rects = rects;
    true
}

/// `grid-area: name`：用父容器的 area_rects 直接折成四条已有 grid_* 字段。
/// 这样排版层零改动，span 消费点自动拿到跨格数。未找到区域时按 CSS 隐式 1×1。
pub(crate) fn apply_grid_area(
    style: &mut ComputedStyle,
    parent: &ComputedStyle,
    value: &str,
) -> bool {
    let name = value.trim();
    if name.is_empty()
        || name.contains('/')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphabetic() || b == b'-' || b == b'_')
    {
        return false;
    }
    match area_rect(&parent.grid_names.area_rects, name) {
        Some((r0, r1, c0, c1)) => {
            style.grid_row_start = Some(r0);
            style.grid_row_span = r1 - r0;
            style.grid_column_start = Some(c0);
            style.grid_column_span = c1 - c0;
        }
        None => {
            // 未声明的区域：CSS 生成隐式 1×1，按自动放置更稳（不硬塞 1,1 覆盖别人）。
            style.grid_row_start = None;
            style.grid_column_start = None;
        }
    }
    true
}
