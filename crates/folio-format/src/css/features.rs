//! 落在绘制/界面层的开关：OpenType 特性、毛玻璃、指针形状、分栏配平。
//!
//! 从 `value.rs` / `apply.rs` 切出来只因为那两个文件贴着行数上限；它们既不是排版期
//! 的几何，也不是层叠本身，单放一间更好读。

use super::computed::{
    ColumnFill, ComputedStyle, Cursor, FontKerning, FontSmoothing, FontStretch, FontVariantCaps,
    TextCombine, TextRendering,
};
use super::value::edge_px;

/// 三族字体变体的初值；简写与长写的 `normal` 都回到这一组。
const NUMERIC_INITIAL: &[(&str, u32)] = &[
    ("lnum", 0),
    ("onum", 0),
    ("pnum", 0),
    ("tnum", 0),
    ("frac", 0),
    ("afrc", 0),
    ("ordn", 0),
    ("zero", 0),
];
const LIGATURES_INITIAL: &[(&str, u32)] = &[("liga", 1), ("calt", 1), ("dlig", 0), ("hlig", 0)];
const EAST_ASIAN_INITIAL: &[(&str, u32)] = &[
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

/// 简写里每个关键字所属的族与互斥组；同族同组写两个关键字即整条作废。
///
/// 族编号 0=caps、1=ligatures、2=numeric、3=east-asian。只列这里的关键字；
/// caps 一族五档全部落地（小大写走近似），同族同组写两个关键字即整条作废。
const SHORTHAND_TOKENS: &[(&str, u8, u8)] = &[
    ("small-caps", 0, 0),
    ("all-small-caps", 0, 0),
    ("petite-caps", 0, 0),
    ("all-petite-caps", 0, 0),
    ("unicase", 0, 0),
    ("titling-caps", 0, 0),
    ("common-ligatures", 1, 0),
    ("no-common-ligatures", 1, 0),
    ("discretionary-ligatures", 1, 1),
    ("no-discretionary-ligatures", 1, 1),
    ("historical-ligatures", 1, 2),
    ("no-historical-ligatures", 1, 2),
    ("contextual", 1, 3),
    ("no-contextual", 1, 3),
    ("lining-nums", 2, 0),
    ("oldstyle-nums", 2, 0),
    ("proportional-nums", 2, 1),
    ("tabular-nums", 2, 1),
    ("diagonal-fractions", 2, 2),
    ("stacked-fractions", 2, 2),
    ("ordinal", 2, 3),
    ("slashed-zero", 2, 4),
    ("jis78", 3, 0),
    ("jis83", 3, 0),
    ("jis90", 3, 0),
    ("jis04", 3, 0),
    ("simplified", 3, 0),
    ("traditional", 3, 0),
    ("full-width", 3, 1),
    ("proportional-width", 3, 1),
    ("ruby", 3, 2),
];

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
        "font-stretch" => apply_font_stretch(style, value),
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

/// `font-variant-caps` 长写的七档。`None` = 不认识。
pub(super) fn parse_font_variant_caps(value: &str) -> Option<FontVariantCaps> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "normal" => FontVariantCaps::Normal,
        "small-caps" => FontVariantCaps::SmallCaps,
        "all-small-caps" => FontVariantCaps::AllSmallCaps,
        "petite-caps" => FontVariantCaps::PetiteCaps,
        "all-petite-caps" => FontVariantCaps::AllPetiteCaps,
        "unicase" => FontVariantCaps::Unicase,
        "titling-caps" => FontVariantCaps::TitlingCaps,
        _ => return None,
    })
}

/// `font-variant-caps` 长写：`None` = 不认识；否则写入并返回 true。
pub(super) fn apply_font_variant_caps(style: &mut ComputedStyle, value: &str) -> bool {
    match parse_font_variant_caps(value) {
        Some(caps) => {
            style.font_variant_caps = caps;
            true
        }
        None => false,
    }
}

/// `font-variant` 简写：按初值重置四族后，把这次列出的关键字并进特性表。
///
/// `normal` 单独出现表示四族全回初值；`none` 单独出现只关连字。其余关键字按
/// [`SHORTHAND_TOKENS`] 分族分组，同族同组写两个（如 `common-ligatures
/// no-common-ligatures`）整条作废；不认识的 caps 档也整条作废，不做部分生效。
pub(super) fn apply_font_variant(style: &mut ComputedStyle, value: &str) -> bool {
    let mut tokens = value
        .split_whitespace()
        .map(|token| token.to_ascii_lowercase());
    let Some(first) = tokens.next() else {
        return false;
    };
    let rest: Vec<String> = tokens.collect();
    if rest.is_empty() && (first == "normal" || first == "none") {
        let mut features = variant_initial();
        if first == "none" {
            features.extend(parse_font_variant_ligatures("none").expect("none 一定有初值"));
        }
        style.font_variant_caps = FontVariantCaps::Normal;
        merge_features(&mut style.font_features, Some(features));
        return true;
    }

    let mut seen = [0u8; 4];
    let mut caps = FontVariantCaps::Normal;
    let mut features = variant_initial();
    for token in std::iter::once(first).chain(rest) {
        let Some((family, group)) = SHORTHAND_TOKENS
            .iter()
            .find(|(name, _, _)| *name == token)
            .map(|(_, family, group)| (*family, *group))
        else {
            return false;
        };
        let bit = 1u8 << group;
        if seen[family as usize] & bit != 0 {
            return false;
        }
        seen[family as usize] |= bit;
        let parsed = match family {
            0 => {
                caps = match token.as_str() {
                    "small-caps" => FontVariantCaps::SmallCaps,
                    "all-small-caps" => FontVariantCaps::AllSmallCaps,
                    "petite-caps" => FontVariantCaps::PetiteCaps,
                    "all-petite-caps" => FontVariantCaps::AllPetiteCaps,
                    "unicase" => FontVariantCaps::Unicase,
                    "titling-caps" => FontVariantCaps::TitlingCaps,
                    _ => return false,
                };
                continue;
            }
            1 => parse_font_variant_ligatures(&token),
            2 => parse_font_variant_numeric(&token),
            3 => parse_font_variant_east_asian(&token),
            _ => unreachable!("族编号只来自 SHORTHAND_TOKENS"),
        };
        match parsed {
            Some(list) => features.extend(list),
            None => return false,
        }
    }
    style.font_variant_caps = caps;
    merge_features(&mut style.font_features, Some(features));
    true
}

/// 四族初值拼成一条特性表：简写先铺它，再由这次写到的关键字覆盖。
fn variant_initial() -> Vec<(String, u32)> {
    let mut out = Vec::new();
    for group in [NUMERIC_INITIAL, LIGATURES_INITIAL, EAST_ASIAN_INITIAL] {
        out.extend(
            group
                .iter()
                .map(|(tag, value)| ((*tag).to_string(), *value)),
        );
    }
    out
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
    variant_tags(value, NUMERIC_INITIAL, TABLE)
}

/// `font-variant-ligatures`：`normal` 回到 liga/calt 开、dlig/hlig 关；`none` 全关。
fn parse_font_variant_ligatures(value: &str) -> Option<Vec<(String, u32)>> {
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
    variant_tags(value, LIGATURES_INITIAL, TABLE)
}

/// `font-variant-east-asian`：字形变体六选一，`full-width` / `proportional-width` / `ruby` 另计。
fn parse_font_variant_east_asian(value: &str) -> Option<Vec<(String, u32)>> {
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
    variant_tags(value, EAST_ASIAN_INITIAL, TABLE)
}

/// `font-stretch`：关键字按档收，百分比同时留原始值供可变 wdth 轴使用。
/// 关键字清掉连续值，非法值整条作废。
pub(super) fn apply_font_stretch(style: &mut ComputedStyle, value: &str) -> bool {
    let Some(stretch) = parse_font_stretch(value) else {
        return false;
    };
    let percent = value
        .trim()
        .strip_suffix('%')
        .and_then(|p| p.parse::<f32>().ok())
        .filter(|p| (0.0..=200.0).contains(p));
    style.font_stretch = stretch;
    style.font_width = percent.map(f32::to_bits);
    true
}

/// `font-stretch`：关键字按档收，百分比按 CSS 的关键字边界就近折档。
///
/// 连续 `wdth` 轴另由 [`apply_font_stretch`] 记在 `font_width`。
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

/// `text-combine-upright` / `-webkit-text-combine`：`none | all | horizontal | digits <n>`，
/// 后可跟 `rotated`（CSS 旋转变体：竖排里并格数字转成直立）。
///
/// `digits <n>` 按 n 位成组（2–4）；`all`/`horizontal` 沿用两位并格的兼容口径。
pub(super) fn parse_text_combine(value: &str) -> Option<TextCombine> {
    let value = value.trim().to_ascii_lowercase();
    let (base, rotated) = match value.strip_suffix(" rotated") {
        Some(base) => (base.trim(), true),
        None => (value.as_str(), false),
    };
    let variant = if base == "all" || base == "horizontal" {
        Some(TextCombine::All)
    } else if base == "none" {
        Some(TextCombine::None)
    } else {
        let mut parts = base.split_whitespace();
        if parts.next() != Some("digits") {
            None
        } else {
            match parts.next() {
                None => Some(TextCombine::Digits(2)),
                Some(n) => {
                    let n = n.parse::<u8>().ok()?;
                    (2..=4).contains(&n).then_some(TextCombine::Digits(n))
                }
            }
        }
    }?;
    Some(match (variant, rotated) {
        (TextCombine::None, _) => TextCombine::None,
        (TextCombine::All, false) | (TextCombine::AllRotated, false) => TextCombine::All,
        (TextCombine::All, true) | (TextCombine::AllRotated, true) => TextCombine::AllRotated,
        (TextCombine::Digits(n) | TextCombine::DigitsRotated(n), false) => TextCombine::Digits(n),
        (TextCombine::Digits(n) | TextCombine::DigitsRotated(n), true) => {
            TextCombine::DigitsRotated(n)
        }
    })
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
