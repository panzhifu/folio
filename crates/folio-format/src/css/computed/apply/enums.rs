//! 枚举类短属性的解析辅助：flex-wrap / word-break / white-space。
//!
//! 从 `css::computed::apply` 切出来只因为 apply.rs 贴着行数基线；这些属性
//! 都是「一个关键字→一个枚举档」的短 match，放进这里不掺杂布局语义。

use super::super::{ComputedStyle, FlexWrap, GridAutoFlow, WhiteSpace, WordBreak};

/// `grid-auto-flow`：行/列主序 × 是否 dense 回填洞。
pub(super) fn apply_grid_auto_flow(style: &mut ComputedStyle, value: &str) -> bool {
    let mut column = false;
    let mut dense = false;
    let mut direction_seen = false;
    for word in value.split_whitespace() {
        match word.to_ascii_lowercase().as_str() {
            "row" if !direction_seen => direction_seen = true,
            "column" if !direction_seen => {
                column = true;
                direction_seen = true;
            }
            "dense" if !dense => dense = true,
            _ => return false,
        }
    }
    style.grid_auto_flow = match (column, dense) {
        (false, false) => GridAutoFlow::Row,
        (true, false) => GridAutoFlow::Column,
        (false, true) => GridAutoFlow::RowDense,
        (true, true) => GridAutoFlow::ColumnDense,
    };
    true
}

/// `list-style-position`：可继承，默认 `outside`（标记挂行盒外侧）。
pub(super) fn apply_list_style_position(style: &mut ComputedStyle, value: &str) -> bool {
    match value.to_ascii_lowercase().as_str() {
        "inside" => {
            style.list_style_position_inside = true;
            true
        }
        "outside" => {
            style.list_style_position_inside = false;
            true
        }
        _ => false,
    }
}

/// `flex-wrap`：`wrap-reverse` 与 `wrap` 共用装箱，差别在交叉轴反序，留给排版层。
pub(super) fn apply_flex_wrap(style: &mut ComputedStyle, value: &str) -> bool {
    match value.to_ascii_lowercase().as_str() {
        "nowrap" => {
            style.flex_wrap = FlexWrap::NoWrap;
            true
        }
        "wrap" => {
            style.flex_wrap = FlexWrap::Wrap;
            true
        }
        "wrap-reverse" => {
            style.flex_wrap = FlexWrap::WrapReverse;
            true
        }
        _ => false,
    }
}

/// `word-break`：`break-word` 是 WebKit 旧写法，折成最接近的既有断档；
/// `keep-all` 告诉排版层摘掉 CJK 之间的软断机会（见 `is_cjk_break`）。
pub(super) fn apply_word_break(style: &mut ComputedStyle, value: &str) -> bool {
    match value.to_ascii_lowercase().as_str() {
        "normal" => {
            style.word_break = WordBreak::Normal;
            true
        }
        "break-all" | "break-word" => {
            style.word_break = WordBreak::BreakAll;
            true
        }
        "keep-all" => {
            style.word_break = WordBreak::KeepAll;
            true
        }
        _ => false,
    }
}

/// `white-space` 六档；`pre-line` / `break-spaces` 的近似口径见 `WhiteSpace` 文档。
pub(super) fn apply_white_space(style: &mut ComputedStyle, value: &str) -> bool {
    match value.to_ascii_lowercase().as_str() {
        "normal" => {
            style.white_space = WhiteSpace::Normal;
            true
        }
        "pre" => {
            style.white_space = WhiteSpace::Pre;
            true
        }
        "pre-wrap" => {
            style.white_space = WhiteSpace::PreWrap;
            true
        }
        "nowrap" => {
            style.white_space = WhiteSpace::Nowrap;
            true
        }
        "pre-line" => {
            style.white_space = WhiteSpace::PreLine;
            true
        }
        "break-spaces" => {
            style.white_space = WhiteSpace::BreakSpaces;
            true
        }
        _ => false,
    }
}

/// `list-style-image`：`none` 清掉图源，`url()` 存容器绝对路径，其余判不认识。
pub(super) fn apply_list_style_image(
    style: &mut ComputedStyle,
    value: &str,
    parse_url: impl FnOnce(&str) -> Option<String>,
) -> bool {
    let word = value.trim();
    if word.eq_ignore_ascii_case("none") {
        style.list_style_image = None;
        true
    } else if let Some(href) = parse_url(word) {
        style.list_style_image = Some(href);
        true
    } else {
        false
    }
}
