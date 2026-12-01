//! 落在绘制/界面层的开关：OpenType 特性、毛玻璃、指针形状、分栏配平。
//!
//! 从 `value.rs` / `apply.rs` 切出来只因为那两个文件贴着行数上限；它们既不是排版期
//! 的几何，也不是层叠本身，单放一间更好读。

use super::computed::{
    ColumnFill, ComputedStyle, Cursor, FontKerning, FontSmoothing, FontStretch, TextCombine,
    TextRendering,
};
use super::value::edge_px;

/// 把「解析出来的一档」写进字段；`None` = 这条声明不认识。
///
/// 六个开关的写法都是同一句，抽出来是为了让 `apply.rs` 的 match 各占一行。
pub(super) fn set<T: Copy>(slot: &mut T, value: Option<T>) -> bool {
    match value {
        Some(value) => {
            *slot = value;
            true
        }
        None => false,
    }
}

/// 这一组属性统一在这里分发；`apply.rs` 的 match 因此只留一条兜底臂。
pub(super) fn apply(
    style: &mut ComputedStyle,
    name: &str,
    value: &str,
    own: f32,
    root_px: f32,
) -> Option<bool> {
    Some(match name {
        "font-kerning" => set(&mut style.font_kerning, parse_font_kerning(value)),
        "font-stretch" => set(&mut style.font_stretch, parse_font_stretch(value)),
        "text-combine-upright" | "-webkit-text-combine" => {
            set(&mut style.text_combine, parse_text_combine(value))
        }
        "font-feature-settings" => {
            set_features(&mut style.font_features, parse_font_features(value))
        }
        "font-variant-numeric" => {
            merge_features(&mut style.font_features, parse_font_variant_numeric(value))
        }
        "font-variant-ligatures" => merge_features(
            &mut style.font_features,
            parse_font_variant_ligatures(value),
        ),
        "font-variant-east-asian" => merge_features(
            &mut style.font_features,
            parse_font_variant_east_asian(value),
        ),
        "text-rendering" => set(&mut style.text_rendering, parse_text_rendering(value)),
        "-webkit-font-smoothing" => set(&mut style.font_smoothing, parse_font_smoothing(value)),
        "column-fill" => set(&mut style.column_fill, parse_column_fill(value)),
        "cursor" => set(&mut style.cursor, parse_cursor(value)),
        // 栏间分隔线：与边框三要素同构，解析在 `computed::apply::boxes`。
        name if name.starts_with("column-rule") => {
            super::computed::apply_column_rule_parts(style, name, value, own, root_px)
        }
        "column-span" => super::computed::apply_column_span(style, value),
        "backdrop-filter" | "-webkit-backdrop-filter" => set(
            &mut style.backdrop_blur,
            parse_backdrop_blur(value, own, root_px),
        ),
        _ => return None,
    })
}

/// 特性表是 `Arc<[(String, u32)]>`：这里替调用方做那一步转换。
pub(super) fn set_features(
    slot: &mut std::sync::Arc<[(String, u32)]>,
    value: Option<Vec<(String, u32)>>,
) -> bool {
    match value {
        Some(list) => {
            *slot = list.into();
            true
        }
        None => false,
    }
}

/// `font-variant-*` 长写并进特性表：同标签后写覆盖，原表其余项保留。
fn merge_features(
    slot: &mut std::sync::Arc<[(String, u32)]>,
    list: Option<Vec<(String, u32)>>,
) -> bool {
    let Some(list) = list else {
        return false;
    };
    let mut merged = slot.to_vec();
    for (tag, value) in list {
        if let Some(existing) = merged
            .iter_mut()
            .find(|(old, _)| old.eq_ignore_ascii_case(&tag))
        {
            existing.1 = value;
        } else {
            merged.push((tag, value));
        }
    }
    *slot = merged.into();
    true
}

/// 一条 `font-variant-*` 长写：空格分隔的关键字各映射成一组 OpenType 标签。
///
/// `normal` 只能单独出现，表示这一族全部回到初值；`normal_values` 就是那一组初值。
/// 词表外的写法整条判不认识，与 `font-feature-settings` 同一口径。
fn variant_tags(
    value: &str,
    normal_values: &[(&str, u32)],
    table: &[(&str, &[(&str, u32)])],
) -> Option<Vec<(String, u32)>> {
    let tokens: Vec<String> = value
        .split_whitespace()
        .map(|token| token.to_ascii_lowercase())
        .collect();
    if tokens.is_empty() {
        return None;
    }
    if tokens.len() == 1 && tokens[0] == "normal" {
        return Some(
            normal_values
                .iter()
                .map(|(tag, value)| (tag.to_string(), *value))
                .collect(),
        );
    }
    let mut out = Vec::new();
    for token in tokens {
        let (_, tags) = table.iter().find(|(keyword, _)| *keyword == token)?;
        out.extend(tags.iter().map(|(tag, value)| (tag.to_string(), *value)));
    }
    Some(out)
}

/// `font-variant-numeric`：`lnum/onum`、`pnum/tnum`、`frac/afrc` 各成一对，后者写时关前者。
fn parse_font_variant_numeric(value: &str) -> Option<Vec<(String, u32)>> {
    const NORMAL: &[(&str, u32)] = &[
        ("lnum", 0),
        ("onum", 0),
        ("pnum", 0),
        ("tnum", 0),
        ("frac", 0),
        ("afrc", 0),
        ("ordn", 0),
        ("zero", 0),
    ];
    const TABLE: &[(&str, &[(&str, u32)])] = &[
        ("lining-nums", &[("lnum", 1), ("onum", 0)]),
        ("oldstyle-nums", &[("onum", 1), ("lnum", 0)]),
        ("proportional-nums", &[("pnum", 1), ("tnum", 0)]),
        ("tabular-nums", &[("tnum", 1), ("pnum", 0)]),
        ("diagonal-fractions", &[("frac", 1), ("afrc", 0)]),
        ("stacked-fractions", &[("afrc", 1), ("frac", 0)]),
        ("ordinal", &[("ordn", 1)]),
        ("slashed-zero", &[("zero", 1)]),
    ];
    variant_tags(value, NORMAL, TABLE)
}

/// `font-variant-ligatures`：`normal` 回到 liga/calt 开、dlig/hlig 关；`none` 全关。
fn parse_font_variant_ligatures(value: &str) -> Option<Vec<(String, u32)>> {
    const NORMAL: &[(&str, u32)] = &[("liga", 1), ("calt", 1), ("dlig", 0), ("hlig", 0)];
    const TABLE: &[(&str, &[(&str, u32)])] = &[
        ("common-ligatures", &[("liga", 1)]),
        ("no-common-ligatures", &[("liga", 0)]),
        ("discretionary-ligatures", &[("dlig", 1)]),
        ("no-discretionary-ligatures", &[("dlig", 0)]),
        ("historical-ligatures", &[("hlig", 1)]),
        ("no-historical-ligatures", &[("hlig", 0)]),
        ("contextual", &[("calt", 1)]),
        ("no-contextual", &[("calt", 0)]),
    ];
    if value.trim().eq_ignore_ascii_case("none") {
        return Some(
            [("liga", 0), ("calt", 0), ("dlig", 0), ("hlig", 0)]
                .into_iter()
                .map(|(tag, value)| (tag.to_string(), value))
                .collect(),
        );
    }
    variant_tags(value, NORMAL, TABLE)
}

/// `font-variant-east-asian`：字形变体六选一，`full-width` / `proportional-width` / `ruby` 另计。
fn parse_font_variant_east_asian(value: &str) -> Option<Vec<(String, u32)>> {
    const NORMAL: &[(&str, u32)] = &[
        ("jp78", 0),
        ("jp83", 0),
        ("jp90", 0),
        ("jp04", 0),
        ("smpl", 0),
        ("trad", 0),
        ("fwid", 0),
        ("pwid", 0),
        ("ruby", 0),
    ];
    const TABLE: &[(&str, &[(&str, u32)])] = &[
        (
            "jis78",
            &[
                ("jp78", 1),
                ("jp83", 0),
                ("jp90", 0),
                ("jp04", 0),
                ("smpl", 0),
                ("trad", 0),
            ],
        ),
        (
            "jis83",
            &[
                ("jp78", 0),
                ("jp83", 1),
                ("jp90", 0),
                ("jp04", 0),
                ("smpl", 0),
                ("trad", 0),
            ],
        ),
        (
            "jis90",
            &[
                ("jp78", 0),
                ("jp83", 0),
                ("jp90", 1),
                ("jp04", 0),
                ("smpl", 0),
                ("trad", 0),
            ],
        ),
        (
            "jis04",
            &[
                ("jp78", 0),
                ("jp83", 0),
                ("jp90", 0),
                ("jp04", 1),
                ("smpl", 0),
                ("trad", 0),
            ],
        ),
        (
            "simplified",
            &[
                ("jp78", 0),
                ("jp83", 0),
                ("jp90", 0),
                ("jp04", 0),
                ("smpl", 1),
                ("trad", 0),
            ],
        ),
        (
            "traditional",
            &[
                ("jp78", 0),
                ("jp83", 0),
                ("jp90", 0),
                ("jp04", 0),
                ("smpl", 0),
                ("trad", 1),
            ],
        ),
        ("full-width", &[("fwid", 1), ("pwid", 0)]),
        ("proportional-width", &[("pwid", 1), ("fwid", 0)]),
        ("ruby", &[("ruby", 1)]),
    ];
    variant_tags(value, NORMAL, TABLE)
}

/// `font-stretch`：关键字按档收，百分比按 CSS 的关键字边界就近折档。
///
/// 连续 `wdth` 轴不在这一层表达；折档记在 [`FontStretch`] 的文档上。
pub(super) fn parse_font_stretch(value: &str) -> Option<FontStretch> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "ultra-condensed" => FontStretch::UltraCondensed,
        "extra-condensed" => FontStretch::ExtraCondensed,
        "condensed" => FontStretch::Condensed,
        "semi-condensed" => FontStretch::SemiCondensed,
        "normal" => FontStretch::Normal,
        "semi-expanded" => FontStretch::SemiExpanded,
        "expanded" => FontStretch::Expanded,
        "extra-expanded" => FontStretch::ExtraExpanded,
        "ultra-expanded" => FontStretch::UltraExpanded,
        other => {
            let percent = other.strip_suffix('%')?.parse::<f32>().ok()?;
            if !(0.0..=200.0).contains(&percent) {
                return None;
            }
            match percent {
                p if p < 62.5 => FontStretch::UltraCondensed,
                p if p < 75.0 => FontStretch::ExtraCondensed,
                p if p < 87.5 => FontStretch::Condensed,
                p if p < 100.0 => FontStretch::SemiCondensed,
                p if p < 112.5 => FontStretch::Normal,
                p if p <= 125.0 => FontStretch::SemiExpanded,
                p if p <= 150.0 => FontStretch::Expanded,
                p if p < 200.0 => FontStretch::ExtraExpanded,
                _ => FontStretch::UltraExpanded,
            }
        }
    })
}

/// `text-combine-upright` / `-webkit-text-combine`：`none | all | horizontal | digits <n>`。
///
/// `digits <n>` 按 n 位成组（2–4）；`all`/`horizontal` 沿用两位并格的兼容口径。
pub(super) fn parse_text_combine(value: &str) -> Option<TextCombine> {
    let value = value.trim().to_ascii_lowercase();
    if value == "none" {
        return Some(TextCombine::None);
    }
    if value == "all" || value == "horizontal" {
        return Some(TextCombine::All);
    }
    let mut parts = value.split_whitespace();
    if parts.next() != Some("digits") {
        return None;
    }
    match parts.next() {
        None => Some(TextCombine::Digits(2)),
        Some(n) => {
            let n = n.parse::<u8>().ok()?;
            (2..=4).contains(&n).then_some(TextCombine::Digits(n))
        }
    }
}

/// `font-kerning: auto | normal | none`。
pub(super) fn parse_font_kerning(value: &str) -> Option<FontKerning> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "auto" => FontKerning::Auto,
        "normal" => FontKerning::Normal,
        "none" => FontKerning::None,
        _ => return None,
    })
}

/// `text-rendering`：只有 `optimizeSpeed` 改变塑造行为，其余三档都按默认。
pub(super) fn parse_text_rendering(value: &str) -> Option<TextRendering> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "auto" => TextRendering::Auto,
        "optimizespeed" => TextRendering::OptimizeSpeed,
        "optimizelegibility" => TextRendering::OptimizeLegibility,
        "geometricprecision" => TextRendering::GeometricPrecision,
        _ => return None,
    })
}

/// `column-fill: auto | balance`。
/// `-webkit-font-smoothing`：四个 WebKit 关键字，大小写不敏感。
pub(super) fn parse_font_smoothing(value: &str) -> Option<FontSmoothing> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "auto" => FontSmoothing::Auto,
        "antialiased" => FontSmoothing::Antialiased,
        "subpixel-antialiased" => FontSmoothing::SubpixelAntialiased,
        "none" => FontSmoothing::None,
        _ => return None,
    })
}

pub(super) fn parse_column_fill(value: &str) -> Option<ColumnFill> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "auto" => ColumnFill::Auto,
        "balance" => ColumnFill::Balance,
        _ => return None,
    })
}

/// `cursor`：只收 gpui 的 `CursorStyle` 真能兑现的关键字。
pub(super) fn parse_cursor(value: &str) -> Option<Cursor> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "auto" => Cursor::Auto,
        "default" => Cursor::Default,
        "pointer" => Cursor::Pointer,
        "text" => Cursor::Text,
        "crosshair" => Cursor::Crosshair,
        "grab" => Cursor::Grab,
        "grabbing" => Cursor::Grabbing,
        "not-allowed" => Cursor::NotAllowed,
        "context-menu" => Cursor::ContextMenu,
        "copy" => Cursor::Copy,
        "alias" => Cursor::Alias,
        "col-resize" => Cursor::ColResize,
        "row-resize" => Cursor::RowResize,
        "vertical-text" => Cursor::VerticalText,
        "e-resize" => Cursor::EResize,
        "w-resize" => Cursor::WResize,
        "n-resize" => Cursor::NResize,
        "s-resize" => Cursor::SResize,
        "ew-resize" => Cursor::EwResize,
        "ns-resize" => Cursor::NsResize,
        "nesw-resize" => Cursor::NeswResize,
        "nwse-resize" => Cursor::NwseResize,
        _ => return None,
    })
}

/// `font-feature-settings`：逗号分隔的 `<string|ident> [<integer>]`，`normal` → 空表。
///
/// 标签必须正好四个 ASCII 字符（OpenType 的 tag）；省略数值按 1（CSS 的默认）。
/// 任一子项解不出就整条作废 —— 悄悄丢掉其中一项，作者会以为它生效了。
pub(super) fn parse_font_features(value: &str) -> Option<Vec<(String, u32)>> {
    let v = value.trim();
    if v.eq_ignore_ascii_case("normal") {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for part in v.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return None;
        }
        let quote = match part.as_bytes()[0] {
            b'"' => Some('"'),
            b'\'' => Some('\''),
            _ => None,
        };
        let (tag, rest) = if let Some(quote) = quote {
            let end = part[1..].find(quote)? + 1;
            (&part[1..end], part[end + 1..].trim())
        } else {
            let mut it = part.splitn(2, char::is_whitespace);
            let tag = it.next()?.trim();
            (tag, it.next().unwrap_or("").trim())
        };
        if tag.len() != 4 || !tag.is_ascii() {
            return None;
        }
        let value = if rest.is_empty() {
            1
        } else {
            rest.parse::<u32>().ok()?
        };
        out.push((tag.to_string(), value));
    }
    Some(out)
}

/// `backdrop-filter`：`none` 或**单个** `blur(<长度>)`。
///
/// 外层 `None` = 整条不认识；内层 `None` = 明确的 `none`（清掉已有值）。
/// 百分比与其它滤镜都不接。
pub(super) fn parse_backdrop_blur(
    value: &str,
    font_size: f32,
    root_font_size: f32,
) -> Option<Option<f32>> {
    let v = value.trim();
    if v.eq_ignore_ascii_case("none") {
        return Some(None);
    }
    let low = v.to_ascii_lowercase();
    let inner = low.strip_prefix("blur(")?.strip_suffix(')')?;
    let width = edge_px(inner.trim(), font_size, root_font_size)?;
    Some(Some(width.max(0.0)))
}
