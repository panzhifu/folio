//! 逐字形绘制的旋转分派：竖排 `text-orientation: sideways` 只转墨迹。
//!
//! 从 `paint.rs` 切出来守行数基线。fork 的 `paint_glyph_with_stroke` 没有
//! rotated 版，所以有描边且要旋转时退成旋转字身（明确降级，不画描边）。

use gpui_kit::{Hsla, Pixels, Point, Radians, Result, TextRenderingMode, Window};

/// 画一个字形：有旋转角走 `paint_glyph_rotated`，否则按描边/普通两路。
pub(super) fn paint_glyph_at(
    window: &mut Window,
    at: Point<Pixels>,
    font_id: gpui_kit::FontId,
    glyph_id: gpui_kit::GlyphId,
    font_size: Pixels,
    color: Hsla,
    mode: TextRenderingMode,
    rot: Option<Radians>,
    stroke: Option<(Hsla, Pixels)>,
) -> Result<()> {
    match (stroke, rot) {
        (Some((stroke_color, stroke_width)), None) => window.paint_glyph_with_stroke(
            at,
            font_id,
            glyph_id,
            font_size,
            color,
            mode,
            stroke_color,
            stroke_width,
        ),
        (_, Some(angle)) => {
            window.paint_glyph_rotated(at, font_id, glyph_id, font_size, color, mode, angle)
        }
        (None, None) => window.paint_glyph_with_mode(at, font_id, glyph_id, font_size, color, mode),
    }
}
