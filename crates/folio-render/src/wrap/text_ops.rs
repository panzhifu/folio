//! 文本层的字符变换：`text-transform` 与 `font-variant: small-caps` 的 uppercase 近似。
//!
//! 两者都只在**字节长度与字符数都不变**时真的换字符 —— 锚点/选区/进度建立在源文本的
//! 字节偏移上，换长度会让它们漂。从 `wrap` 切出来只因为 wrap.rs 贴着行数上限。

use folio_format::css::computed::TextTransform;

/// `text-transform`：只返回**字节长度且字符数都不变**的结果，否则返回 `None`
/// （调用方保留原文）。`capitalize` 按空白切词，只大写首字符（标点打头的词算近似）。
pub(super) fn transform_text(src: &str, transform: TextTransform) -> Option<String> {
    let out = match transform {
        TextTransform::None => return None,
        TextTransform::Uppercase => src.to_uppercase(),
        TextTransform::Lowercase => src.to_lowercase(),
        TextTransform::Capitalize => {
            let mut out = String::with_capacity(src.len());
            let mut start_of_word = true;
            for ch in src.chars() {
                if ch.is_whitespace() {
                    start_of_word = true;
                    out.push(ch);
                } else if start_of_word {
                    out.extend(ch.to_uppercase());
                    start_of_word = false;
                } else {
                    out.push(ch);
                }
            }
            out
        }
    };
    (out.len() == src.len() && out.chars().count() == src.chars().count() && out != src)
        .then_some(out)
}

/// 把小写换成大写，**只做等字节长度的映射**。
///
/// 偏移（`norm` / `orig`）是按字节走的：`ß → SS`、`ﬁ → FI` 这种长度会变，换了之后
/// 选区与锚点全都会漂。那些字符原样留着，渲染上少一个字母的大写，比整段错位轻得多。
/// caps 档的文本映射：`all` 档把大写也降成小写再等长升回（近似小型大写），
/// 其余档只把小写升为大写。两种映射都只做等字节长度替换，锚点不漂。
pub(super) fn small_caps_map(src: &str, lowercase_uppercase: bool) -> Option<String> {
    let mut out = String::with_capacity(src.len());
    let mut changed = false;
    for ch in src.chars() {
        let target = if ch.is_lowercase() {
            Some(ch)
        } else if lowercase_uppercase && ch.is_uppercase() {
            ch.to_lowercase().next()
        } else {
            None
        };
        if let Some(base) = target {
            let mut upper = base.to_uppercase();
            if let (Some(first), None) = (upper.next(), upper.next())
                && first.len_utf8() == ch.len_utf8()
            {
                out.push(first);
                changed = true;
                continue;
            }
        }
        out.push(ch);
    }
    changed.then_some(out)
}

// ---- 标点挤压 ------------------------------------------------------------
// 从 `wrap.rs` 搬来：句读点的字墨在左半格，压掉右半空白让后字靠近；前置标点
// 字墨在右半格，压掉左半空白（字形左挪）。右闭合标点的墨迹越过半格
// （《藩屏》随书仿宋的 `》` 到 0.587em），压半格后字就压到墨上，所以不进这一层。
use super::super::collect::Piece;
use super::super::font::StyleArena;

const PUNCT_TRIM_EM: f32 = 0.5;

/// 行内可减半格的收尾标点：字墨确实在左半格。
fn compresses_after(ch: char) -> bool {
    matches!(ch, '，' | '。' | '、' | '；' | '：' | '！' | '？')
}

/// 前置标点：字墨在右半，左半是空白。
pub(super) fn is_opening_punct(ch: char) -> bool {
    matches!(ch, '「' | '『' | '（' | '《' | '【' | '〔' | '〈')
}

/// 只有后一个字是 CJK 时才压。拉丁词、数字、空白、另一个标点都保持原样。
fn trims_before_text(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF
            | 0x3040..=0x30FF | 0xAC00..=0xD7AF | 0x20000..=0x2FA1F
    )
}

/// 改写宽度表与前置标点的 `Piece::x_offset`。从 `wrap.rs` 搬来，两处读写同源：
/// 断行/绘制/命中都读宽度表，前置标点的字形落点由 `x_offset` 带进 `RowUnit.x`。
pub(super) fn trim_punctuation(
    text: &str,
    widths: &mut [f32],
    pieces: &mut [Piece],
    arena: &StyleArena,
) {
    let mut trims = Vec::new();
    for (piece_index, piece) in pieces.iter().enumerate() {
        let Some(run) = arena.get(piece.style) else {
            continue;
        };
        let mut at = piece.norm.start;
        for ch in text[piece.norm.clone()].chars() {
            let next = text[at + ch.len_utf8()..].chars().next();
            let opening = is_opening_punct(ch);
            if (compresses_after(ch) || opening) && next.is_some_and(trims_before_text) {
                trims.push((piece_index, at, run.font_size * PUNCT_TRIM_EM, opening));
            }
            at += ch.len_utf8();
        }
    }
    for (piece_index, at, trim, opening) in trims {
        if let Some(width) = widths.get_mut(at) {
            *width = (*width - trim).max(0.0);
        }
        if opening && let Some(piece) = pieces.get_mut(piece_index) {
            piece.x_offset -= trim;
        }
    }
}
