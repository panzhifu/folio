//! 把层叠期留下的 `Length::Ch` 按真实 `"0"` advance 折成 px。
//!
//! 层叠期拿不到字体度量，所以 `ch` 在那里只记下倍数与 0.5em 近似值。
//! 排版入口拿到 `Measure` 后走这一趟，把每份 `ComputedStyle` 里的 `Ch` 换成
//! `Px`，下游所有 `.resolve()`、分片、绘制就都读同一个真值，不必各自带度量。

use std::sync::Arc;

use crate::css::computed::{
    BackgroundAxis, BackgroundSize, ComputedStyle, GridTrack, Length, StyledDom, Transform,
};

fn len(length: &mut Length, zero_advance: f32) {
    if let Length::Ch(units, _) = *length {
        *length = Length::Px(units * zero_advance);
    }
}

fn opt(length: &mut Option<Length>, zero_advance: f32) {
    if let Some(l) = length {
        len(l, zero_advance);
    }
}

fn axis(axis: &mut BackgroundAxis, zero_advance: f32) {
    match axis {
        BackgroundAxis::Edge(_, offset) => opt(offset, zero_advance),
        BackgroundAxis::Length(l) => len(l, zero_advance),
        BackgroundAxis::Fraction(_) => {}
    }
}

fn track(track: &mut GridTrack, zero_advance: f32) {
    match track {
        GridTrack::Length(l) => len(l, zero_advance),
        GridTrack::MinMax(a, b) => {
            len(a, zero_advance);
            len(b, zero_advance);
        }
        GridTrack::MinMaxFr(a, _) => len(a, zero_advance),
        GridTrack::Fr(_) | GridTrack::Auto => {}
    }
}

/// 递归折一份样式及其伪元素样式里的所有 `ch`。
pub fn style(s: &mut ComputedStyle, zero_advance: f32) {
    if !zero_advance.is_finite() || zero_advance <= 0.0 {
        return;
    }
    len(&mut s.text_indent, zero_advance);
    len(&mut s.margin_top, zero_advance);
    len(&mut s.margin_bottom, zero_advance);
    len(&mut s.margin_left, zero_advance);
    len(&mut s.margin_right, zero_advance);
    len(&mut s.padding_top, zero_advance);
    len(&mut s.padding_bottom, zero_advance);
    len(&mut s.padding_left, zero_advance);
    len(&mut s.padding_right, zero_advance);
    opt(&mut s.row_gap, zero_advance);
    opt(&mut s.column_gap, zero_advance);
    opt(&mut s.column_width, zero_advance);
    opt(&mut s.flex_basis, zero_advance);
    opt(&mut s.width, zero_advance);
    opt(&mut s.min_width, zero_advance);
    opt(&mut s.max_width, zero_advance);
    opt(&mut s.height, zero_advance);
    opt(&mut s.min_height, zero_advance);
    opt(&mut s.max_height, zero_advance);
    opt(&mut s.left, zero_advance);
    opt(&mut s.right, zero_advance);
    opt(&mut s.top, zero_advance);
    opt(&mut s.bottom, zero_advance);
    for radius in &mut s.border_radius {
        len(radius, zero_advance);
    }
    if let Some(Transform::Translate(x, y)) = &mut s.transform {
        len(x, zero_advance);
        len(y, zero_advance);
    }
    for tracks in [&mut s.grid_template_columns, &mut s.grid_template_rows] {
        if let Some(tracks) = Arc::get_mut(tracks) {
            for t in tracks.iter_mut() {
                track(t, zero_advance);
            }
        }
    }
    axis(&mut s.object_position.x, zero_advance);
    axis(&mut s.object_position.y, zero_advance);
    for layer in &mut s.background_layers {
        if let BackgroundSize::Explicit { width, height } = &mut layer.size {
            opt(width, zero_advance);
            opt(height, zero_advance);
        }
        axis(&mut layer.position.x, zero_advance);
        axis(&mut layer.position.y, zero_advance);
    }
    if let Some(first) = s.first_letter.as_deref_mut() {
        style(first, zero_advance);
    }
    if let Some(before) = s.before.as_deref_mut() {
        style(before, zero_advance);
    }
    if let Some(after) = s.after.as_deref_mut() {
        style(after, zero_advance);
    }
}

/// 排版前对整张样式表跑一遍。`advance` 按节点给出该节点字体的 `"0"` advance。
pub fn styled_dom(dom: &mut StyledDom, advance: impl Fn(&ComputedStyle) -> f32) {
    for s in &mut dom.styles {
        let zero = advance(s);
        style(s, zero);
    }
}
