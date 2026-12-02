//! 属性值的解析辅助：简写展开、边框、背景、变换等。从 `apply.rs` 切出来守行数基线。

use std::sync::Arc;

use super::super::grid_names::{is_line_name, parse_line_names};
use super::super::{
    BackgroundAttachment, BackgroundClip, BackgroundLayer, BackgroundPosition, BackgroundRepeat,
    BackgroundSize, BackgroundTile, BorderStyle, Color, ComputedStyle, EmphasisPosition,
    EmphasisStyle, GeneratedContent, GradientStop, GridTrack, Length, LinearGradient, QuotePair,
    ShadowLayer, Transform,
};
use crate::css::Declaration;
use crate::css::value::{
    edge_length, parse_background_image_layer, parse_background_position, parse_background_repeat,
    parse_background_size, parse_border_style, parse_color, parse_font_family_list,
    parse_font_size, parse_font_weight, parse_line_height, parse_url_token, split_value_tokens,
};

/// `font` 简写：`[[style] [weight] size [/ line-height] family]`。有意不重置没写到的
/// 子属性（行距/字重走读者偏好继承）；字号必需、支持 `/行距`、字族取整条链。
pub(super) fn apply_font_shorthand(
    style: &mut ComputedStyle,
    parent: &ComputedStyle,
    root_px: f32,
    value: &str,
) -> bool {
    if value.eq_ignore_ascii_case("initial") || value.eq_ignore_ascii_case("unset") {
        return false;
    }
    let parts: Vec<&str> = value.split_whitespace().collect();
    // 字号是这条声明里唯一的必需项，也是「前面是 style/weight、后面是 family」的分界。
    let Some(at) = parts.iter().position(|part| {
        let head = part.split('/').next().unwrap_or(part);
        parse_font_size(head, parent.font_size, root_px).is_some()
    }) else {
        return false;
    };
    for part in &parts[..at] {
        let token = part.to_ascii_lowercase();
        match token.as_str() {
            "normal" => {}
            "italic" | "oblique" => style.font_italic = true,
            _ => {
                let Some(weight) = parse_font_weight(&token) else {
                    return false;
                };
                style.font_weight = weight;
            }
        }
    }
    let size_token = parts[at];
    let (size_part, leading) = match size_token.split_once('/') {
        Some((size, leading)) => (size, Some(leading)),
        None => (size_token, None),
    };
    let Some(px) = parse_font_size(size_part, parent.font_size, root_px) else {
        return false;
    };
    style.font_size = px;
    if let Some(leading) = leading {
        let Some(lh) = parse_line_height(leading, px, root_px) else {
            return false;
        };
        style.line_height = lh;
    }
    // family 可能带空格（`"Times New Roman", serif`），所以把剩下的 token 重新拼回去。
    let family = parts[at + 1..].join(" ");
    let list = parse_font_family_list(&family);
    let Some(first) = list.first().cloned() else {
        return false;
    };
    style.font_family = first;
    style.font_families = list;
    true
}

/// `flex: <grow> <shrink> <basis>` 简写：单长度当 basis（grow=shrink=1）、
/// 单数字当 grow（shrink=1、basis=auto）、`auto` 当 1 1 auto、
/// 三值形态 `grow shrink basis`（basis 可长度或 auto）。任一段失败整条作废。
pub(super) fn apply_flex_shorthand(
    style: &mut ComputedStyle,
    own: f32,
    root_px: f32,
    value: &str,
) -> bool {
    let parts: Vec<&str> = value.split_whitespace().collect();
    if parts.is_empty() || parts.len() > 3 {
        return false;
    }
    let num = |p: &str| -> Option<f32> {
        let n = p.parse::<f32>().ok()?;
        (n >= 0.0).then_some(n)
    };
    let basis = |p: &str| -> Option<Option<Length>> {
        if p.eq_ignore_ascii_case("auto") {
            Some(None)
        } else {
            edge_length(p, own, root_px, false).map(Some)
        }
    };
    // 单值：纯数字是 grow（`flex: 2`），带单位/`auto` 才是 basis（`flex: 34%`）。
    // 必须先判数字 —— `edge_length` 会把裸数字当 px 收下，反过来会把 `flex: 2` 误读成 basis。
    if parts.len() == 1 {
        if let Some(g) = num(parts[0]) {
            style.flex_grow = g;
            style.flex_shrink = 1.0;
            style.flex_basis = None;
            return true;
        }
        if let Some(b) = basis(parts[0]) {
            style.flex_grow = 1.0;
            style.flex_shrink = 1.0;
            style.flex_basis = b;
            return true;
        }
        return false;
    }
    // 两/三值：第一段 grow，第二段 shrink，第三段 basis（缺省 auto）。
    let grow = match num(parts[0]) {
        Some(v) => v,
        None => return false,
    };
    let shrink = match num(parts[1]) {
        Some(v) => v,
        None => return false,
    };
    let basis_val = if parts.len() == 3 {
        match basis(parts[2]) {
            Some(v) => v,
            None => return false,
        }
    } else {
        None
    };
    style.flex_grow = grow;
    style.flex_shrink = shrink;
    style.flex_basis = basis_val;
    true
}

/// `transform`：只收绘制侧能兑现的 2D 基本型（`none` / `translate` / `scale`）；
/// rotate / matrix / 3D 整条判不认识。
pub(super) fn apply_transform(
    style: &mut ComputedStyle,
    own: f32,
    root_px: f32,
    value: &str,
) -> bool {
    let v = value.trim();
    if v.eq_ignore_ascii_case("none") {
        style.transform = None;
        return true;
    }
    let lower = v.to_ascii_lowercase();
    // CSS 允许逗号或空白分隔函数参数（`translate(2px, 3px)` / `translate(2px 3px)`），
    // 逗号统一成空白再切，两种写法都收。
    let args = |inner: &str| -> Vec<String> {
        inner
            .replace(',', " ")
            .split_whitespace()
            .map(str::to_string)
            .collect()
    };
    if let Some(inner) = lower
        .strip_prefix("translate(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let parts = args(inner);
        if parts.is_empty() || parts.len() > 2 {
            return false;
        }
        let x = match edge_length(&parts[0], own, root_px, false) {
            Some(v) => v,
            None => return false,
        };
        let y = if parts.len() == 2 {
            match edge_length(&parts[1], own, root_px, false) {
                Some(v) => v,
                None => return false,
            }
        } else {
            Length::ZERO
        };
        style.transform = Some(Transform::Translate(x, y));
        return true;
    }
    if let Some(inner) = lower
        .strip_prefix("scale(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let parts = args(inner);
        if parts.is_empty() || parts.len() > 2 {
            return false;
        }
        let sx = match parts[0].parse::<f32>() {
            Ok(v) => v,
            Err(_) => return false,
        };
        let sy = if parts.len() == 2 {
            match parts[1].parse::<f32>() {
                Ok(v) => v,
                Err(_) => return false,
            }
        } else {
            sx
        };
        style.transform = Some(Transform::Scale(sx, sy));
        return true;
    }
    false
}

/// `text-emphasis-position`：主轴 `over`/`under`、次轴 `left`/`right`，单值默认 right。
pub(super) fn parse_text_emphasis_position(value: &str) -> Option<EmphasisPosition> {
    EmphasisPosition::parse(value)
}

/// `text-emphasis` 简写：`<style> [color] [position]`。
pub(super) fn apply_text_emphasis(style: &mut ComputedStyle, value: &str) -> bool {
    let parts: Vec<&str> = value.split_whitespace().collect();
    if parts.is_empty() {
        return false;
    }
    // 形状可能是 `filled dot` 这类双词；先找出最长的一个合法形状前缀。
    let mut style_len = parts.len().min(2);
    while style_len > 0 && !apply_text_emphasis_style(style, &parts[..style_len].join(" ")) {
        style_len -= 1;
    }
    if style_len == 0 {
        return false;
    }
    let mut i = style_len;
    // `filled dot` 这类双词形状已被 `apply_text_emphasis_style` 收下，剩余是颜色与位置。
    while i < parts.len() {
        if let Some(color) = parse_color(parts[i]) {
            style.text_emphasis_color = Some(color);
            i += 1;
            continue;
        }
        if let Some(position) = parse_text_emphasis_position(&parts[i..].join(" ")) {
            style.text_emphasis_position = position;
            i = parts.len();
            continue;
        }
        return false;
    }
    true
}

pub(super) fn apply_text_emphasis_style(style: &mut ComputedStyle, value: &str) -> bool {
    let words = split_value_tokens(value);
    let shape = if words.len() == 2 {
        // `filled dot` / `open dot` / `filled circle` 等两词写法先合成一个形状。
        [words[0].as_str(), words[1].as_str()].join(" ")
    } else {
        value.to_ascii_lowercase()
    };
    let low = shape.to_ascii_lowercase();
    let emphasis = match low.as_str() {
        "none" => EmphasisStyle::None,
        "filled" | "filled dot" | "dot" => EmphasisStyle::FilledDot,
        "open" | "open dot" => EmphasisStyle::OpenDot,
        "filled circle" | "circle" => EmphasisStyle::FilledCircle,
        "double-circle" | "double circle" => EmphasisStyle::DoubleCircle,
        "triangle" | "filled triangle" => EmphasisStyle::Triangle,
        "sesame" | "filled sesame" => EmphasisStyle::Sesame,
        _ => return false,
    };
    style.text_emphasis = emphasis;
    true
}

/// `box-shadow`：逗号分隔多层，每层 `[inset] <dx> <dy> [blur] [spread] [color]`。
pub(super) fn apply_box_shadow(
    style: &mut ComputedStyle,
    value: &str,
    own: f32,
    root_px: f32,
) -> bool {
    if value.trim().eq_ignore_ascii_case("none") {
        style.box_shadows = Arc::from(Vec::new());
        return true;
    }
    // 与 `edge_length` 同式，但这里额外允许 `box-shadow` 合法的负长度（spread、offset）。
    let shadow_length = |token: &str| -> Option<f32> {
        crate::css::value::length_px(&token.to_ascii_lowercase(), own, root_px)
    };
    let layers = crate::css::selector::split_top_level(value, ',');
    if layers.is_empty() {
        return false;
    }
    let mut out = Vec::with_capacity(layers.len());
    for layer in layers {
        let tokens = split_value_tokens(layer.trim());
        if tokens.len() < 2 {
            return false;
        }
        let mut inset = false;
        let mut nums = Vec::new();
        let mut color = None;
        for token in &tokens {
            if token.eq_ignore_ascii_case("inset") {
                inset = true;
                continue;
            }
            if let Some(px) = shadow_length(token) {
                nums.push(px); // em 按本元素字号折
                continue;
            }
            if let Some(c) = parse_color(token) {
                color = Some(c);
                continue;
            }
            return false;
        }
        if nums.len() < 2 || nums.len() > 4 {
            return false;
        }
        out.push(ShadowLayer {
            dx: nums[0],
            dy: nums[1],
            blur: nums.get(2).copied().unwrap_or(0.0),
            spread: nums.get(3).copied().unwrap_or(0.0),
            inset,
            color,
        });
    }
    style.box_shadows = Arc::from(out);
    true
}

/// `outline: <width> <style> <color>`。宽度不占几何，绘制时画在边框盒外。
pub(super) fn apply_outline(
    style: &mut ComputedStyle,
    value: &str,
    own: f32,
    root_px: f32,
) -> bool {
    if value.trim().eq_ignore_ascii_case("none") {
        style.outline = None;
        return true;
    }
    let tokens = split_value_tokens(value.trim());
    let mut width = 0.0f32;
    let mut border_style = BorderStyle::Solid;
    let mut color = None;
    let mut got_width = false;
    let mut got_style = false;
    for token in &tokens {
        let low = token.to_ascii_lowercase();
        // style 与 width 各自独立判（`1px solid red` 里 solid 在 1px 之后）。
        if !got_style && parse_border_style(&low).is_some_and(|s| s != BorderStyle::None) {
            border_style = parse_border_style(&low).unwrap();
            got_style = true;
            continue;
        }
        if !got_width && matches!(low.as_str(), "thin" | "medium" | "thick") {
            width = match low.as_str() {
                "thin" => 1.0,
                "thick" => 3.0,
                _ => 2.0,
            };
            got_width = true;
            continue;
        }
        if !got_width && let Some(l) = edge_length(&low, own, root_px, false) {
            width = l.resolve(own);
            got_width = true;
            continue;
        }
        if let Some(c) = parse_color(token) {
            color = Some(c);
            continue;
        }
        return false;
    }
    if !got_width {
        width = 2.0; // medium
    }
    match &mut style.outline {
        Some((_, _, _, offset)) => {
            let offset = *offset;
            style.outline = Some((width, color, border_style, offset));
        }
        None => style.outline = Some((width, color, border_style, 0.0)),
    }
    true
}

/// `quotes: "「" "」" "『" "』"` —— 1 或 2 对开合字符。
pub(super) fn apply_quotes(style: &mut ComputedStyle, value: &str) -> bool {
    if value.trim().eq_ignore_ascii_case("none") {
        style.quotes = None;
        return true;
    }
    let parts = crate::css::selector::split_top_level(value, ' ');
    let chars: Vec<char> = parts
        .iter()
        .filter_map(|p| {
            let t = p.trim().trim_matches('"').trim_matches('\'');
            t.chars().next()
        })
        .collect();
    if chars.len() < 2 {
        return false;
    }
    let pair = QuotePair {
        open: chars[0],
        close: chars[1],
    };
    let outer = if chars.len() >= 4 {
        QuotePair {
            open: chars[2],
            close: chars[3],
        }
    } else {
        pair
    };
    style.quotes = Some([outer, pair]);
    true
}

/// `grid-template-columns/rows`：空格分隔轨道（px/%/fr/minmax/auto），`[name]` 记命名线。
pub(super) fn apply_grid_tracks(
    style: &mut ComputedStyle,
    value: &str,
    own: f32,
    root_px: f32,
    rows: bool,
) -> bool {
    if value.trim().eq_ignore_ascii_case("none") {
        if rows {
            style.grid_template_rows = Arc::from(Vec::new());
            style.grid_names.row_lines = Arc::from(Vec::new());
        } else {
            style.grid_template_columns = Arc::from(Vec::new());
            style.grid_names.column_lines = Arc::from(Vec::new());
        }
        return true;
    }
    let tokens = split_value_tokens(value.trim());
    // 命名线 `[name]` 只记名字、不产生尺寸轨道；非法块整条作废。
    let Some(names) = parse_line_names(&tokens) else {
        return false;
    };
    let mut tracks = Vec::with_capacity(tokens.len());
    for token in &tokens {
        let low = token.to_ascii_lowercase();
        if low.starts_with('[') {
            continue;
        }
        if low == "auto" {
            tracks.push(GridTrack::Auto);
            continue;
        }
        if let Some(fr) = low
            .strip_suffix("fr")
            .and_then(|s| s.trim().parse::<f32>().ok())
        {
            tracks.push(GridTrack::Fr(fr));
            continue;
        }
        if low.starts_with("minmax(") && low.ends_with(')') {
            let inner = &low[7..low.len() - 1];
            let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
            if parts.len() != 2 {
                return false;
            }
            let min = edge_length(parts[0], own, root_px, false).unwrap_or(Length::Px(0.0));
            // max 一侧可能是 `1fr` / `max-content` / 普通长度。
            if let Some(fr) = parts[1]
                .strip_suffix("fr")
                .and_then(|s| s.trim().parse::<f32>().ok())
            {
                tracks.push(GridTrack::MinMaxFr(min, fr));
                continue;
            }
            let max = if parts[1] == "max-content" {
                Length::Px(1e6)
            } else {
                match edge_length(parts[1], own, root_px, false) {
                    Some(b) => b,
                    None => return false,
                }
            };
            tracks.push(GridTrack::MinMax(min, max));
            continue;
        }
        match edge_length(&low, own, root_px, false) {
            Some(l) => tracks.push(GridTrack::Length(l)),
            None => return false,
        }
    }
    if rows {
        style.grid_template_rows = Arc::from(tracks);
        style.grid_names.row_lines = Arc::from(names);
    } else {
        style.grid_template_columns = Arc::from(tracks);
        style.grid_names.column_lines = Arc::from(names);
    }
    true
}

/// `grid-column/row`：`N`、`N / M`、`span N`、单端命名线；负线号等判不认识。
pub(super) fn apply_grid_line(style: &mut ComputedStyle, column: bool, value: &str) -> bool {
    let parts: Vec<&str> = value.split('/').map(str::trim).collect();
    if parts.is_empty() || parts.len() > 2 {
        return false;
    }
    let mut start: Option<u16> = None;
    let mut start_name: Option<String> = None;
    let mut span: u16 = 1;
    let first = parts[0].to_ascii_lowercase();
    if let Some(n) = first.strip_prefix("span ") {
        match n.trim().parse::<u16>() {
            Ok(v) if v > 0 => span = v,
            _ => return false,
        }
    } else if first.parse::<u16>().ok().filter(|&v| v > 0).is_some() {
        start = first.parse().ok();
    } else if parts.len() == 1 && is_line_name(&first) {
        // 单端命名线（双端 name/name 与 area 字符串暂不做）。
        start_name = Some(first);
    } else {
        return false;
    }
    if let Some(second) = parts.get(1) {
        let low = second.to_ascii_lowercase();
        if let Some(n) = low.strip_prefix("span ") {
            match n.trim().parse::<u16>() {
                Ok(v) if v > 0 => span = v,
                _ => return false,
            }
        } else {
            match low.parse::<u16>() {
                Ok(end) if end > start.unwrap_or(1) => span = end - start.unwrap_or(1),
                _ => return false,
            }
        }
    }
    if column {
        style.grid_column_start = start;
        style.grid_column_span = span;
        style.grid_names.column_start_name = start_name;
    } else {
        style.grid_row_start = start;
        style.grid_row_span = span;
        style.grid_names.row_start_name = start_name;
    }
    true
}

/// 背景图层列表：按顶层逗号切、每层各解一次；`url(a,b)` 的逗号被括号挡住；任一层失败整条不认。
fn background_layer_list<T>(value: &str, parse: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> {
    let parts = crate::css::selector::split_top_level(value, ',');
    if parts.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(parts.len());
    for part in parts {
        let part = part.trim();
        if part.is_empty() {
            return None;
        }
        out.push(parse(part)?);
    }
    Some(out)
}

pub(super) fn parse_background_image_list(
    value: &str,
) -> Option<Vec<(Option<String>, Option<LinearGradient>)>> {
    background_layer_list(value, |part| {
        // 一层只有一个图源 token；`url(a) url(b)` 那种多写是非法值。
        let tokens = split_value_tokens(part);
        if tokens.len() != 1 {
            return None;
        }
        match parse_linear_gradient(&tokens[0]) {
            Some(gradient) => Some((None, Some(gradient))),
            None => parse_background_image_layer(&tokens[0]).map(|image| (image, None)),
        }
    })
}

/// `linear-gradient([angle|to side], <color-stop>...)`：二到四色标（fork 有四个槽），
/// 五色标整条作废；没写位置的端点补 0/1、中间留空由绘制期均分。
/// 角度收 `<number>deg` 与 `to top|right|bottom|left`，色标收 `parse_color` 认得的颜色
/// 可跟 0–100% 位置；其余（颜色空间前缀、函数、长度色标）整条判不认识。
pub(super) fn parse_linear_gradient(token: &str) -> Option<LinearGradient> {
    let inner = token
        .strip_prefix("linear-gradient(")
        .and_then(|s| s.strip_suffix(')'))?;
    let parts: Vec<String> = crate::css::selector::split_top_level(inner, ',')
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    // 有无前置角度两种写法：色标 2..=4 个（加上角度最多 5 段）。
    if parts.len() < 2 || parts.len() > 5 {
        return None;
    }
    let (angle_deg, stops_start) =
        parse_gradient_angle(&parts[0]).map_or((None, 0), |a| (Some(a), 1));
    let stop_count = parts.len().saturating_sub(stops_start);
    if !(2..=4).contains(&stop_count) {
        return None;
    }
    let mut stops = Vec::with_capacity(stop_count);
    for part in &parts[stops_start..] {
        let (color_text, position) = split_color_stop(part)?;
        let color = parse_color(color_text)?;
        let position = match position {
            None => None,
            Some(text) => {
                let pct = text.strip_suffix('%')?.trim().parse::<f32>().ok()?;
                if !(0.0..=100.0).contains(&pct) || !pct.is_finite() {
                    return None;
                }
                Some(pct / 100.0)
            }
        };
        stops.push(GradientStop { color, position });
    }
    // 没写位置的端点补 0/1；中间色标留 None，绘制期按相邻位置均分（scene 层已有兜底）。
    let last = stops.len() - 1;
    if stops[0].position.is_none() {
        stops[0].position = Some(0.0);
    }
    if stops[last].position.is_none() {
        stops[last].position = Some(1.0);
    }
    Some(LinearGradient { angle_deg, stops })
}

fn parse_gradient_angle(token: &str) -> Option<f32> {
    let low = token.to_ascii_lowercase();
    if let Some(deg) = low.strip_suffix("deg") {
        let angle = deg.trim().parse::<f32>().ok()?;
        return angle.is_finite().then(|| angle.rem_euclid(360.0));
    }
    // `to right` / `to bottom left`：gpui 的角度 0 = 朝上、顺时针；CSS 的 `to top`
    // 就是 0，`to right` 是 90，`to bottom` 是 180，`to left` 是 270。
    let rest = low.strip_prefix("to ")?;
    let words: Vec<_> = rest.split_whitespace().collect();
    if words.is_empty() || words.len() > 2 {
        return None;
    }
    let axis = |word: &str| match word {
        "top" => Some(0.0),
        "right" => Some(90.0),
        "bottom" => Some(180.0),
        "left" => Some(270.0),
        _ => None,
    };
    match words.as_slice() {
        [one] => axis(one),
        [a, b] => {
            let (x, y) = (axis(a)?, axis(b)?);
            if x == y || (x % 180.0) == (y % 180.0) {
                return None;
            }
            // 对角线按两轴的和平均：右下 = 135、左下 = 225，以此类推。
            Some(((x + y) / 2.0).rem_euclid(360.0))
        }
        _ => None,
    }
}

/// 拆一个色标：末尾的百分比是位置，前面那一段交给 `parse_color`。
fn split_color_stop(token: &str) -> Option<(&str, Option<&str>)> {
    if let Some(at) = token.rfind(' ') {
        let (head, tail) = token.split_at(at);
        if tail[1..].trim_end().ends_with('%') {
            return Some((head.trim(), Some(tail[1..].trim())));
        }
    }
    Some((token.trim(), None))
}

/// `background-size` 长手的一层列表。em/rem 按本元素字号折（`own`），交给 [`edge_length`]。
pub(super) fn parse_background_size_list(
    value: &str,
    own: f32,
    root_px: f32,
) -> Option<Vec<BackgroundSize>> {
    background_layer_list(value, |part| {
        parse_background_size_fonted(part, own, root_px)
    })
}

/// 单层 `background-size`，em/rem 已按字号折。`auto` / `cover` / `contain` 与百分比/px 同旧语义。
pub(super) fn parse_background_size_fonted(
    value: &str,
    own: f32,
    root_px: f32,
) -> Option<BackgroundSize> {
    let parts = split_value_tokens(value);
    if parts.is_empty() || parts.len() > 2 {
        return None;
    }
    let axis = |t: &str| -> Option<Option<Length>> {
        let low = t.to_ascii_lowercase();
        if low == "auto" {
            return Some(None);
        }
        Some(Some(edge_length(&low, own, root_px, false)?))
    };
    if parts.len() == 1 {
        let low = parts[0].to_ascii_lowercase();
        return match low.as_str() {
            "cover" => Some(BackgroundSize::Cover),
            "contain" => Some(BackgroundSize::Contain),
            "auto" => Some(BackgroundSize::Auto),
            _ => Some(BackgroundSize::Explicit {
                width: Some(edge_length(&low, own, root_px, false)?),
                height: None,
            }),
        };
    }
    Some(BackgroundSize::Explicit {
        width: axis(&parts[0])?,
        height: axis(&parts[1])?,
    })
}

pub(super) fn parse_background_position_list(value: &str) -> Option<Vec<BackgroundPosition>> {
    background_layer_list(value, parse_background_position)
}

pub(super) fn parse_background_repeat_list(value: &str) -> Option<Vec<BackgroundRepeat>> {
    background_layer_list(value, parse_background_repeat)
}

pub(super) fn parse_background_attachment_list(value: &str) -> Option<Vec<BackgroundAttachment>> {
    background_layer_list(value, |part| match part.to_ascii_lowercase().as_str() {
        "scroll" => Some(BackgroundAttachment::Scroll),
        "fixed" => Some(BackgroundAttachment::Fixed),
        "local" => Some(BackgroundAttachment::Local),
        _ => None,
    })
}

/// 把一条**长手**列表铺到图层表上：图层数取历史值与这条列表长度的较大者，
/// 短的那一条从头循环。
///
/// 循环是规范定的，不是顺手写的：`background-image: url(a), url(b)` 配
/// `background-repeat: no-repeat`（只有一个值），CSS 要的是两层都不重复。
/// 只把值给第一层、第二层落回初值 `repeat`，症状是第二张图在扉页上铺成一片马赛克。
pub(super) fn for_each_layer(
    style: &mut ComputedStyle,
    count: usize,
    mut set: impl FnMut(&mut BackgroundLayer, usize),
) {
    while style.background_layers.len() < count {
        style.background_layers.push(BackgroundLayer::default());
    }
    for (index, layer) in style.background_layers.iter_mut().enumerate() {
        set(layer, index % count);
    }
}

/// `background` 简写切出来的**一层**：摆法三件 + 这一层里那条颜色（可无）。
pub(super) struct BackgroundLayerSpec {
    layer: BackgroundLayer,
    color: Option<Color>,
    /// 简写里出现的视觉盒关键字：一个值时 origin 与 clip 都取它，两个值时
    /// 前者是 origin、后者是 clip（CSS 简写规则）。
    origin: Option<BackgroundClip>,
    clip: Option<BackgroundClip>,
}

/// 解简写的一层。语法是 `<'bg-image'> || <'bg-position'> [/ <'bg-size'>] || <repeat-style>
/// || <'bg-clip'> || <'box'> || <'color'>`，各项次序随意。
///
/// 认不出的走法：**只把这一层判失败**，由调用方让整条声明作废。分类靠「这个 token
/// 是不是某种已知值」而不是靠位置，因为出版书里两种次序都见得到
/// （`background: #f4f7f1 url(p0.png) no-repeat bottom right` 色在前，
/// `background: url(x) repeat center` 色也在前，而 `background: center url(x)` 图在后）。
pub(super) fn parse_background_layer_spec(text: &str) -> Option<BackgroundLayerSpec> {
    if text.is_empty() || text.eq_ignore_ascii_case("initial") || text.eq_ignore_ascii_case("unset")
    {
        return None;
    }
    // 尺寸挂在第一个顶层 `/` 后面：`center / cover`、`0 0/50% auto`。
    // 「顶层」= 跳过引号与括号，所以路径里那一串斜杠（`OEBPS/Images/v1.jpg`）不会被当成分隔符。
    let (main, size_part) = split_first_top_level(text, '/');
    let mut layer = BackgroundLayer::default();
    let mut color = None;
    let mut boxes: Vec<BackgroundClip> = Vec::new();
    let mut position: Vec<String> = Vec::new();
    let mut image_seen = false;
    for token in split_value_tokens(main) {
        let low = token.to_ascii_lowercase();
        if low == "none" {
            // 作者明确「这一层不要图」：`image` 留在 `None`，但这一层算已经写过图。
            if image_seen {
                return None;
            }
            image_seen = true;
            continue;
        }
        if let Some(path) = parse_url_token(&token) {
            if image_seen {
                // 一层里两个图源（`url(a) url(b)`）是非法值。
                return None;
            }
            layer.image = Some(path);
            image_seen = true;
            continue;
        }
        if let Some(gradient) = parse_linear_gradient(&token) {
            if image_seen {
                return None;
            }
            layer.gradient = Some(gradient);
            image_seen = true;
            continue;
        }
        if let Some((x, y)) = repeat_keyword_pair(&low) {
            layer.repeat.x = x;
            layer.repeat.y = y;
            continue;
        }
        // attachment 与盒值（clip / origin）：都收下来，长手各自落地。这里负责
        // **吃掉那个 token**，不让它掉进「剩下的都是位置」那一桶里被解成一条非法坐标。
        if matches!(low.as_str(), "scroll" | "fixed" | "local") {
            layer.attachment = match low.as_str() {
                "fixed" => BackgroundAttachment::Fixed,
                "local" => BackgroundAttachment::Local,
                _ => BackgroundAttachment::Scroll,
            };
            continue;
        }
        if let Some(box_value) = BackgroundClip::from_keyword(&low) {
            boxes.push(box_value);
            continue;
        }
        if let Some(rgba) = parse_color(&low) {
            color = Some(rgba);
            continue;
        }
        position.push(low);
    }
    if !position.is_empty() {
        layer.position = parse_background_position(&position.join(" "))?;
    }
    layer.size = match size_part {
        Some(part) => parse_background_size(part)?,
        None => BackgroundSize::default(),
    };
    // 一个盒值同时管 origin 与 clip；两个值时前 origin 后 clip（CSS 简写规则）。
    let (origin, clip) = match boxes.as_slice() {
        [] => (None, None),
        [only] => (Some(*only), Some(*only)),
        [origin, clip, ..] => (Some(*origin), Some(*clip)),
    };
    Some(BackgroundLayerSpec {
        layer,
        color,
        origin,
        clip,
    })
}

/// 在第一个**顶层**分隔符处把值切成两半（尺寸那一截可能是空串，但存在）。
///
/// 不复用 `split_top_level` 再拼回去：那条只管切、不给字节位，靠「先切再拿 `find` 找回原串」
/// 定位，分隔符本身出现在值里（路径的斜杠、引号内的空格）就会指到错的那一处。
pub(super) fn split_first_top_level(text: &str, sep: char) -> (&str, Option<&str>) {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (index, ch) in text.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' => depth += 1,
            ')' => depth -= 1,
            c if c == sep && depth <= 0 => {
                let head = text[..index].trim();
                let tail = text[index + c.len_utf8()..].trim();
                return (head, Some(tail));
            }
            _ => {}
        }
    }
    (text.trim(), None)
}

/// `background` 简写：一层一条，全表重建。
pub(super) fn apply_background_shorthand(style: &mut ComputedStyle, value: &str) -> bool {
    let parts = crate::css::selector::split_top_level(value, ',');
    if parts.is_empty() {
        return false;
    }
    // 先把每一层解完，**全解得开才动手改表**。反过来的后果是这条声明明明被 judged
    // 不认识、计进了 ignored，却已经顺手把上一轮的底色与图层抹了个干净 ——
    // 「作废的声明不许有副作用」是层叠的一条硬规矩，`apply_font_shorthand` 也是这么写的。
    let mut parsed = Vec::with_capacity(parts.len());
    for part in &parts {
        let Some(spec) = parse_background_layer_spec(part.trim()) else {
            return false;
        };
        parsed.push(spec);
    }
    // 简写先把每一条长手拉回初值（CSS 明文）。不重置的后果很具体：
    // 转换器常写的 `.a{background:url(x) center/cover}` 后面再跟一条 `.a{background:#fff}`，
    // 不重置就是白底**叠在图上**、扉页那张底图变成灰蒙蒙一片。
    style.background_color = None;
    style.background_layers.clear();
    style.background_clip = BackgroundClip::BorderBox;
    style.background_origin = BackgroundClip::PaddingBox;
    // 颜色归最底那一层（= 书写顺序的最后一条）。写在中间层上的色在浏览器里就是这个下场。
    let mut color = None;
    for BackgroundLayerSpec {
        layer,
        color: c,
        origin,
        clip,
    } in parsed
    {
        if c.is_some() {
            color = c;
        }
        if origin.is_some() {
            style.background_origin = origin.unwrap_or_default();
        }
        if clip.is_some() {
            style.background_clip = clip.unwrap_or_default();
        }
        style.background_layers.push(layer);
    }
    style.background_color = color;
    true
}

/// 一个铺法关键字当成「两轴一起写」的那一档；`repeat-x` / `repeat-y` 只能这么出现。
pub(super) fn repeat_keyword_pair(low: &str) -> Option<(BackgroundTile, BackgroundTile)> {
    match low {
        "repeat" => Some((BackgroundTile::Repeat, BackgroundTile::Repeat)),
        "no-repeat" => Some((BackgroundTile::NoRepeat, BackgroundTile::NoRepeat)),
        "repeat-x" => Some((BackgroundTile::Repeat, BackgroundTile::NoRepeat)),
        "repeat-y" => Some((BackgroundTile::NoRepeat, BackgroundTile::Repeat)),
        "space" => Some((BackgroundTile::Space, BackgroundTile::Space)),
        "round" => Some((BackgroundTile::Round, BackgroundTile::Round)),
        _ => None,
    }
}

/// \`content\`：生成盒的文字。open-quote/close-quote 由 cascade 按继承的 quotes 折成字面；
/// \`attr(名字)\` 取所属元素的属性；其余带引号的按字面量收。
pub(super) fn apply_content(style: &mut ComputedStyle, value: &str) -> bool {
    let low = value.trim().to_ascii_lowercase();
    let content = match low.as_str() {
        "none" | "normal" | "no-open-quote" | "no-close-quote" => GeneratedContent::None,
        "open-quote" => GeneratedContent::OpenQuote,
        "close-quote" => GeneratedContent::CloseQuote,
        _ if low.starts_with("attr(") && low.ends_with(')') => {
            let name = low[5..low.len() - 1].trim();
            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return false;
            }
            GeneratedContent::Attr(name.to_string())
        }
        _ => {
            let t = value.trim();
            if t.len() >= 2
                && ((t.starts_with('"') && t.ends_with('"'))
                    || (t.starts_with('\'') && t.ends_with('\'')))
            {
                GeneratedContent::Literal(t[1..t.len() - 1].to_string())
            } else {
                return false;
            }
        }
    };
    style.content = content;
    true
}

/// 按「font-size → line-height → 其余」三批算完一组已排好序的声明，返回没接住的条数。
///
/// 分批而不是照书写顺序：`em` / `%` 都按**元素自己的**字号折算，
/// 若照书写顺序，`text-indent: 2em; font-size: 20px` 会按继承字号算错一档。
/// 同一批内部仍严格按传进来的层叠顺序。
pub(crate) fn apply_in_cascade_order(
    style: &mut ComputedStyle,
    parent: &ComputedStyle,
    root_px: f32,
    decls: &[&Declaration],
) -> usize {
    let mut ignored = 0usize;
    // 四批：font-size → line-height → `color` → 其余。
    // `color` 单独一批是因为 `currentColor` 要拿它：`background-color: currentcolor` 写在
    // `color` **前面**也得折对 —— 照书写顺序的话，先算的两句拿到的是上一轮的色。
    for group in 0..4 {
        for decl in decls {
            let is_font_size = decl.property == "font-size";
            let is_line_height = decl.property == "line-height";
            let is_color = decl.property == "color";
            let mine = match group {
                0 => is_font_size,
                1 => is_line_height,
                2 => is_color,
                _ => !is_font_size && !is_line_height && !is_color,
            };
            if mine && !super::apply(style, parent, root_px, decl) {
                ignored += 1;
            }
        }
    }
    ignored
}

/// 元素的 `style="…"` 属性 → 声明列表，按书写顺序（同一属性后面那条盖前面那条）。
/// 分隔符与声明解析复用样式表入口，容量超限时整份忽略。
///
/// `base_dir` 是这一章文档在容器里的目录；进来先按它把 `url(...)` 折成容器内路径，
/// 与样式表那一份同形，否则同一张图在两处是两个形状、图片索引按容器路径查不到。
pub(crate) fn parse_inline_style(text: &str, base_dir: &str) -> Vec<Declaration> {
    if !crate::css::budget::allows(text) {
        tracing::warn!("行内 CSS 超过读取预算，忽略此属性");
        return Vec::new();
    }
    let text = crate::href::absolutize_css_urls(text, base_dir);
    crate::css::selector::split_top_level(&text, ';')
        .into_iter()
        .filter_map(|decl| crate::css::parse_declaration(&decl))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::parse_linear_gradient;
    use crate::css::computed::Color;

    /// 角度与色标位置的解析口径：CSS 关键字角按 gpui 的「0 = 朝上、顺时针」折，
    /// 显式百分比原样入 0–1；端点没写位置时按 0 / 1 补。
    #[test]
    fn gradient_angle_and_stop_positions_are_parsed() {
        let g = parse_linear_gradient("linear-gradient(to right, red 20%, blue 80%)")
            .expect("方向关键字 + 位置应接住");
        assert_eq!(g.angle_deg, Some(90.0));
        assert_eq!(g.stops[0].color, Color(255, 0, 0, 255));
        assert_eq!(g.stops[0].position, Some(0.2));
        assert_eq!(g.stops[1].color, Color(0, 0, 255, 255));
        assert_eq!(g.stops[1].position, Some(0.8));

        let g = parse_linear_gradient("linear-gradient(-90deg, white, black)")
            .expect("负角按 360 取模");
        assert_eq!(g.angle_deg, Some(270.0));
        assert_eq!(g.stops[0].position, Some(0.0));
        assert_eq!(g.stops[1].position, Some(1.0));

        let g = parse_linear_gradient("linear-gradient(to bottom left, red, blue)")
            .expect("对角关键字也接住");
        assert_eq!(g.angle_deg, Some(225.0));
        assert!(parse_linear_gradient("linear-gradient(to top top, red, blue)").is_none());
        assert!(
            parse_linear_gradient("linear-gradient(red, blue, green, yellow, purple)").is_none()
        );
        assert!(parse_linear_gradient("linear-gradient(red 120%, blue)").is_none());
        assert!(parse_linear_gradient("radial-gradient(red, blue)").is_none());
    }
}
