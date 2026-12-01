//! `background-position` / `object-position` 的位置解析。
//!
//! 从 `value.rs` 切出来只因为那个文件贴着行数上限；三值/四值边缘语法要一套小状态机，
//! 单独一间更好读。

use super::{size_axis, split_value_tokens};
use crate::css::computed::{BackgroundAxis, BackgroundEdge, BackgroundPosition, Length};

/// 位置一轴上的长度或百分比。
fn position_axis(token: &str) -> Option<BackgroundAxis> {
    if let Some(percent) = token.strip_suffix('%') {
        let n: f32 = percent.trim().parse().ok()?;
        return Some(BackgroundAxis::Fraction(n / 100.0));
    }
    let length = size_axis(token)?;
    Some(BackgroundAxis::Length(length))
}

/// `background-position`：一到四个值，关键字、长度、百分比可以混着写。
///
/// 两值以内按「先横后纵」直接归位；三值/四值走 CSS 的边缘语法
/// （`right 10px bottom 20px`），每个边缘关键字后面紧跟的长度是从那一边往里推的偏移。
pub(crate) fn parse_background_position(value: &str) -> Option<BackgroundPosition> {
    let parts = split_value_tokens(&value.to_ascii_lowercase());
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    if parts.len() >= 3 {
        return edge_position(&parts);
    }
    let center = || BackgroundAxis::Edge(BackgroundEdge::Center, None);
    let mut x: Option<BackgroundAxis> = None;
    let mut y: Option<BackgroundAxis> = None;
    for token in &parts {
        // 逐个归位。规则就三条：`left`/`right` 只说横轴，`top`/`bottom` 只说纵轴，
        // 剩下的（数字与 `center`）先填横轴、横轴有了就填纵轴 —— 所以 `0 0` 是合法的
        // 「横 0、纵 0」，而 `left right` 因为横轴被占了两次而判非法。
        let axis = match position_keyword(token) {
            Some((edge, PositionAxis::Horizontal)) => {
                if x.is_some() {
                    return None;
                }
                x = Some(BackgroundAxis::Edge(edge, None));
                continue;
            }
            Some((edge, PositionAxis::Vertical)) => {
                if y.is_some() {
                    return None;
                }
                y = Some(BackgroundAxis::Edge(edge, None));
                continue;
            }
            Some((edge, PositionAxis::Either)) => {
                if x.is_none() {
                    x = Some(BackgroundAxis::Edge(edge, None));
                } else if y.is_none() {
                    y = Some(BackgroundAxis::Edge(edge, None));
                } else {
                    return None;
                }
                continue;
            }
            None => position_axis(token)?,
        };
        if x.is_none() {
            x = Some(axis);
        } else if y.is_none() {
            y = Some(axis);
        } else {
            return None;
        }
    }
    // 只给了横轴时纵轴取 `center`（CSS 明文），只写了 `top`/`bottom` 时横轴取 `center`。
    Some(BackgroundPosition {
        x: x.unwrap_or_else(center),
        y: y.unwrap_or_else(center),
    })
}

/// 三值/四值：边缘关键字可带一条内推偏移，两个轴各占一次。
///
/// `center` 只单独成一对，不吞后面的长度 —— `center 10px` 是两值语法里的
/// 「横居中、纵 10px」，不是「居中再往里推 10px」。
fn edge_position(parts: &[String]) -> Option<BackgroundPosition> {
    let center = || BackgroundAxis::Edge(BackgroundEdge::Center, None);
    let mut x: Option<BackgroundAxis> = None;
    let mut y: Option<BackgroundAxis> = None;
    let mut i = 0;
    while i < parts.len() {
        let (edge, axis) = position_keyword(&parts[i])?;
        let (offset, next) = if matches!(axis, PositionAxis::Either) {
            (None, i + 1)
        } else {
            edge_offset(parts, i)
        };
        let slot = match axis {
            PositionAxis::Horizontal => &mut x,
            PositionAxis::Vertical => &mut y,
            PositionAxis::Either if x.is_none() => &mut x,
            PositionAxis::Either if y.is_none() => &mut y,
            PositionAxis::Either => return None,
        };
        if slot.is_some() {
            return None;
        }
        *slot = Some(BackgroundAxis::Edge(edge, offset));
        i = next;
    }
    Some(BackgroundPosition {
        x: x.unwrap_or_else(center),
        y: y.unwrap_or_else(center),
    })
}

/// 边缘关键字后面紧跟的长度/百分比是这一边的内推量；关键字或别的词不算。
fn edge_offset(parts: &[String], i: usize) -> (Option<Length>, usize) {
    if let Some(offset) = parts.get(i + 1).and_then(|token| size_axis(token)) {
        (Some(offset), i + 2)
    } else {
        (None, i + 1)
    }
}

/// 一个位置关键字能说哪根轴。`center` 两根都能说，所以单独一档。
enum PositionAxis {
    Horizontal,
    Vertical,
    Either,
}

/// 一个位置关键字落在哪一边、说的是哪根轴。
fn position_keyword(token: &str) -> Option<(BackgroundEdge, PositionAxis)> {
    Some(match token {
        "left" => (BackgroundEdge::Start, PositionAxis::Horizontal),
        "right" => (BackgroundEdge::End, PositionAxis::Horizontal),
        "top" => (BackgroundEdge::Start, PositionAxis::Vertical),
        "bottom" => (BackgroundEdge::End, PositionAxis::Vertical),
        "center" => (BackgroundEdge::Center, PositionAxis::Either),
        _ => return None,
    })
}
