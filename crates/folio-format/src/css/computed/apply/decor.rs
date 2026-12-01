//! `text-decoration-thickness` 与 `text-underline-offset` 的取值。
//!
//! 从 `apply.rs` 切出来只因为那个文件贴着行数上限；两条都只往 `ComputedStyle`
//! 写一个可选的 px 数，绘制层再决定默认线宽与落点。

use super::ComputedStyle;
use crate::css::value::{decoration_length, parse_background_position};

/// `text-decoration-thickness: auto | from-font | thin | medium | thick | <length-percentage>`。
pub(super) fn thickness(
    style: &mut ComputedStyle,
    value: &str,
    font_size: f32,
    root_px: f32,
) -> bool {
    match value.trim().to_ascii_lowercase().as_str() {
        "auto" | "from-font" => {
            style.decoration_thickness = None;
            true
        }
        "thin" => {
            style.decoration_thickness = Some(1.0);
            true
        }
        "medium" => {
            style.decoration_thickness = Some(2.0);
            true
        }
        "thick" => {
            style.decoration_thickness = Some(3.0);
            true
        }
        other => match decoration_length(other, font_size, root_px) {
            Some(px) => {
                style.decoration_thickness = Some(px);
                true
            }
            None => false,
        },
    }
}

/// `object-position`：与 `background-position` 同一套两值语法，落到替换元素的盒内对齐。
pub(super) fn object_position(style: &mut ComputedStyle, value: &str) -> bool {
    match parse_background_position(value) {
        Some(position) => {
            style.object_position = position;
            true
        }
        None => false,
    }
}

/// `text-underline-offset: auto | <length-percentage>`；正数把下划线往基线下方推。
pub(super) fn offset(style: &mut ComputedStyle, value: &str, font_size: f32, root_px: f32) -> bool {
    if value.trim().eq_ignore_ascii_case("auto") {
        style.decoration_underline_offset = None;
        return true;
    }
    match decoration_length(value, font_size, root_px) {
        Some(px) => {
            style.decoration_underline_offset = Some(px);
            true
        }
        None => false,
    }
}
