//! 装饰线、文字阴影与着重号的绘制原语。
//!
//! 从 `paint.rs` 拆出来只为一件事：那一份已经贴着行数上限，而这些函数只吃
//! [`GlyphRun`] 与 shaping 结果，不碰元素树，也不改绘制顺序。

use folio_core::content::format::css::computed::{
    DecorationStyle, EmphasisPosition, EmphasisStyle, FontSmoothing, TextShadow, Transform,
    WritingMode,
};
use gpui_kit::{
    Bounds, Hsla, LineLayout, PathBuilder, Pixels, Point, StrikethroughStyle, TextRenderingMode,
    UnderlineStyle, Window, fill, point, px, size,
};

use super::{GlyphRun, for_each_glyph, shape};

/// `transform: translate(...)` 的绘制位移：只挪墨迹，不改断行与命中。
/// 百分比按 run 自身的宽 / inline box 高折；`scale` 仍只建立层叠上下文，不缩放字形。
pub(super) fn transformed_origin(
    mut origin: Point<Pixels>,
    run: &GlyphRun,
    shaped: &LineLayout,
) -> Point<Pixels> {
    if let Some(Transform::Translate(dx, dy)) = run.transform {
        origin.x += px(dx.resolve(f32::from(shaped.width)));
        origin.y += px(dy.resolve(run.box_height));
    }
    origin
}

/// CSS 的字体平滑档 → gpui 的逐字形渲染模式。`Auto` 保留窗口级默认。
pub(super) fn rendering_mode(smoothing: FontSmoothing) -> TextRenderingMode {
    match smoothing {
        FontSmoothing::Auto => TextRenderingMode::PlatformDefault,
        FontSmoothing::Antialiased => TextRenderingMode::Grayscale,
        FontSmoothing::SubpixelAntialiased => TextRenderingMode::Subpixel,
        FontSmoothing::None => TextRenderingMode::Aliased,
    }
}

/// 两条装饰线的 y，全按 gpui `paint_line` 的式子来，不自定比例。
///
/// 输入是「这一 run 的基线 y、inline box 高、shaping 报的 ascent/descent」。gpui 里
/// 盒顶在 `origin.y`、基线落在 `盒顶 + padding_top + ascent`，其中
/// `padding_top = (line_height − ascent − descent) / 2`；下划线再往下一条
/// `descent × 0.618`（gpui 的 `UNDERLINE_DESCENT_OFFSET_FACTOR`，它把那个数包在公开函数
/// [`gpui::underline_y_offset`] 里），删除线落在 `盒顶 + (ascent/2 + padding_top + ascent) / 2`。
/// 自己猜一个「基线下 2px」那种数，换字号就会露出：线与字之间的缝会跟着字号涨缩，
/// 而 gpui 自己画的那条不会 —— 两条线就会在不同字号的段落里对不齐。
pub(super) fn decoration_y(
    baseline: Pixels,
    box_height: Pixels,
    ascent: Pixels,
    descent: Pixels,
) -> (Pixels, Pixels) {
    let padding_top = (box_height - ascent - descent) / 2.;
    let baseline_offset = padding_top + ascent;
    let top = baseline - baseline_offset;
    let underline = top + baseline_offset + descent * 0.618;
    let strikethrough = top + (ascent * 0.5 + baseline_offset) * 0.5;
    (underline, strikethrough)
}

/// `text-decoration: overline` 的落点：从字形盒顶往基线方向走一个 ascent 的 0.382。
///
/// gpui 只对下划线公开了 `underline_y_offset`（盒底再吃 descent 的 0.618），上划线
/// 没有对应函数。取同一条对称系数（`1 − 0.618`）让两线相对各自那一端等距；
/// 仍然从**盒顶**量，字号变化时与下划线一起涨缩，不会在某一档字号贴到字上。
pub(super) fn overline_y(
    baseline: Pixels,
    box_height: Pixels,
    ascent: Pixels,
    _descent: Pixels,
) -> Pixels {
    let padding_top = (box_height - ascent - _descent) / 2.;
    let baseline_offset = padding_top + ascent;
    let top = baseline - baseline_offset;
    top + ascent * 0.382
}

/// 一层 `text-shadow` 要画几份、各偏移多少、各用多少不透明度（相对文字色的 alpha）。
///
/// 模糊半径没有对应的绘制原语（gpui 只有纯色四边形与字形），所以按半径摊成对角副本：
/// `blur = 1px` 时是中心一份加四份 0.5px 的淡边，这个尺寸下与真高斯在屏上分不出来。
/// 副本数封顶 5 份、半径封顶 3px —— 真书里这个值普遍是 1，作者写大了也只是多画几遍，
/// 不会把一帧画成几十份。
pub(super) fn shadow_copies(shadow: TextShadow) -> Vec<(f32, f32, f32)> {
    if shadow.blur < 0.5 {
        return vec![(shadow.dx, shadow.dy, 1.0)];
    }
    let r = (shadow.blur / 2.0).min(3.0);
    let alpha = 0.6;
    vec![
        (shadow.dx, shadow.dy, alpha),
        (shadow.dx + r, shadow.dy + r, alpha),
        (shadow.dx + r, shadow.dy - r, alpha),
        (shadow.dx - r, shadow.dy + r, alpha),
        (shadow.dx - r, shadow.dy - r, alpha),
    ]
}

/// 把一条 run 的 `text-shadow` 铺到当前的绘制位置（通常是**字形那一层之前**）。
///
/// 逐字「先影子后字」的写法不行：后一个字的影子会压住前一个字的笔画 —— 偏移只有一两 px，
/// 而字形本来就互相压边。所以整条 run 的影子先铺完，字再统一画一遍。
///
/// 调用点必须在 `paint_layer` **外面**，原因见 [`super::GlyphsElement::paint`] 里那段注释：
/// 层里所有精灵共用一个 `order`，场景会按图集 tile 号再排一次，白影可能排到字后面去。
pub(super) fn paint_shadows(window: &mut Window, origin: Point<Pixels>, run: &GlyphRun) {
    if run.text.is_empty() || run.text_shadows.is_empty() {
        return;
    }
    let font_size = px(run.font_size);
    let shaped = match &run.shaped {
        Some(layout) => layout.clone(),
        None => shape(window, run),
    };
    let origin = transformed_origin(origin, run, &shaped);
    let rot = run.rotate_glyph.map(gpui_kit::Radians);
    for shadow in run.text_shadows.iter() {
        let base =
            crate::ui::foundation::style::run_color(shadow.color, run.color).opacity(run.opacity);
        for (dx, dy, alpha) in shadow_copies(*shadow) {
            let shade = Hsla {
                a: base.a * alpha,
                ..base
            };
            for_each_glyph(run, &shaped, |x, y, shaped_run, glyph| {
                let at = point(origin.x + px(x + dx), origin.y + px(y + dy));
                let mode = rendering_mode(run.font_smoothing);
                let _ = match (rot, run.font.width_value()) {
                    (Some(angle), Some(w)) => window.paint_glyph_rotated_with_width(
                        at,
                        shaped_run.font_id,
                        glyph.id,
                        font_size,
                        shade,
                        mode,
                        angle,
                        w,
                    ),
                    (Some(angle), None) => window.paint_glyph_rotated(
                        at,
                        shaped_run.font_id,
                        glyph.id,
                        font_size,
                        shade,
                        mode,
                        angle,
                    ),
                    (None, Some(w)) => window.paint_glyph_with_width(
                        at,
                        shaped_run.font_id,
                        glyph.id,
                        font_size,
                        shade,
                        mode,
                        w,
                    ),
                    (None, None) => window.paint_glyph_with_mode(
                        at,
                        shaped_run.font_id,
                        glyph.id,
                        font_size,
                        shade,
                        mode,
                    ),
                };
            });
        }
    }
}

/// 横排的一条装饰线：实线/波浪下划线走 gpui 自带的线原语，波浪删除线复用批注的
/// 矢量波浪路径，双线与点/虚线切成四边形。
///
/// `underline` 用来分下划线与删除线两条：gpui 的 `paint_strikethrough` 没有波浪档，
/// 删除线配 `wavy` 时改画一条矢量波浪（浏览器也不承诺删除线能波浪，这里给形状近似）。
fn paint_decor_line(
    window: &mut Window,
    at: Point<Pixels>,
    width: Pixels,
    color: Hsla,
    style: DecorationStyle,
    underline: bool,
    thickness: Pixels,
) {
    let length = f32::from(width);
    if length <= 0.0 {
        return;
    }
    let t = f32::from(thickness).max(0.5);
    match style {
        DecorationStyle::Solid => {
            if underline {
                window.paint_underline(
                    at,
                    width,
                    &UnderlineStyle {
                        thickness,
                        color: Some(color),
                        wavy: false,
                    },
                );
            } else {
                window.paint_strikethrough(
                    at,
                    width,
                    &StrikethroughStyle {
                        thickness,
                        color: Some(color),
                    },
                );
            }
        }
        DecorationStyle::Wavy if underline => {
            window.paint_underline(
                at,
                width,
                &UnderlineStyle {
                    thickness,
                    color: Some(color),
                    wavy: true,
                },
            );
        }
        DecorationStyle::Wavy => {
            // gpui 的 paint_strikethrough 没有波浪档；复用批注波浪那条矢量路径，
            // 以这条删除线为中线画一条同样起伏的波浪（浏览器也不承诺删除线能波浪，
            // 这里给的是形状近似，不是逐像素等价）。
            let h = px(super::marks::WAVE_HEIGHT);
            super::marks::paint_wave(
                Bounds::new(point(at.x, at.y - h / 2.0), size(width, h)),
                color,
                window,
            );
        }
        DecorationStyle::Double => {
            for offset in [0.0, 2.0 * t] {
                window.paint_quad(fill(
                    Bounds::new(point(at.x, at.y + px(offset)), size(px(length), px(t))),
                    color,
                ));
            }
        }
        DecorationStyle::Dotted | DecorationStyle::Dashed => {
            let (dash, gap): (f32, f32) = if style == DecorationStyle::Dotted {
                (t, 2.0 * t)
            } else {
                (3.0 * t, 3.0 * t)
            };
            let mut x = 0.0f32;
            while x < length {
                let len = dash.min(length - x);
                window.paint_quad(fill(
                    Bounds::new(point(at.x + px(x), at.y), size(px(len), px(t))),
                    color,
                ));
                x += dash + gap;
            }
        }
    }
}

/// 一个着重号的物理量：沿字轴走到字心，再按横排主轴 / 竖排次轴走到该在的一侧。
///
/// 横排按 CSS 的主轴 `over`/`under`，竖排按 CSS 的次轴 `left`/`right`；单值默认 `right`。
/// 正负号仍只写在 [`WritingMode::project_delta`] 一处，这里只给「离基线多远」这个纯量。
pub(super) fn emphasis_depth(flow: WritingMode, position: EmphasisPosition, font_size: f32) -> f32 {
    if flow.is_vertical() {
        // `project_delta` 里 vertical-rl 的正 depth 往左、vertical-lr 往右；这里只按
        // 目标的物理左右给 depth，符号仍不在这里第二次翻转。
        let left = position.on_left();
        let sign = match (flow, left) {
            (WritingMode::VerticalRl, false) | (WritingMode::VerticalLr, true) => -1.0,
            (WritingMode::VerticalRl, true) | (WritingMode::VerticalLr, false) => 1.0,
            _ => unreachable!(),
        };
        sign * font_size * 0.85
    } else if position.is_over() {
        -font_size * 0.85
    } else {
        font_size * 0.15
    }
}

/// 逐字形把一 run 的着重号汇成一条路径：一个 run 一次 `paint_path`，不为每个字建路径。
///
/// `ShapedGlyph` 不带 advance，字心仍按字符类别估（CJK ~1em、拉丁 ~0.5em），空白不点。
/// 五种形状共用这一条路径，但各有自己的轮廓：dot 是圆、circle 是大圆、double-circle 是
/// 同心环、triangle 是三角、sesame 是上下尖的柳叶；open dot 是空心环。形状只影响墨迹，
/// 不改 shaping、字宽与命中。
pub(super) fn paint_emphasis(
    window: &mut Window,
    origin: Point<Pixels>,
    run: &GlyphRun,
    shaped: &LineLayout,
) {
    let fs = run.font_size;
    let color = run.emphasis_color.unwrap_or(run.color).opacity(run.opacity);
    let radius = (fs * 0.16).max(1.0) / 2.0;
    let depth = emphasis_depth(run.flow, run.emphasis_position, fs);
    let mut path = PathBuilder::fill();
    let mut painted = false;
    for_each_glyph(run, shaped, |x, y, _run, glyph| {
        let Some(ch) = run.text.get(glyph.index..).and_then(|s| s.chars().next()) else {
            return;
        };
        if ch.is_whitespace() {
            return;
        }
        let advance = if (ch as u32) >= 0x2e80 { fs } else { fs * 0.5 };
        let (ddx, ddy) = run.flow.project_delta(advance * 0.5, depth);
        let cx = origin.x + px(x + ddx);
        let cy = origin.y + px(y + ddy);
        painted = true;
        match run.emphasis {
            EmphasisStyle::FilledDot | EmphasisStyle::OpenDot | EmphasisStyle::FilledCircle => {
                let r = if run.emphasis == EmphasisStyle::FilledCircle {
                    radius * 1.7
                } else {
                    radius
                };
                if run.emphasis == EmphasisStyle::OpenDot {
                    let outline = (r * 0.35).max(0.5);
                    add_circle(&mut path, cx, cy, r);
                    add_circle(&mut path, cx, cy, r - outline);
                } else {
                    add_circle(&mut path, cx, cy, r);
                }
            }
            EmphasisStyle::DoubleCircle => {
                let r = radius * 1.7;
                let outline = (r * 0.25).max(0.5);
                add_circle(&mut path, cx, cy, r);
                add_circle(&mut path, cx, cy, r - outline);
            }
            EmphasisStyle::Triangle => {
                let r = radius * 1.5;
                path.move_to(point(cx, cy - px(r)));
                path.line_to(point(cx + px(r), cy + px(r * 0.75)));
                path.line_to(point(cx - px(r), cy + px(r * 0.75)));
                path.close();
            }
            EmphasisStyle::Sesame => {
                let rx = radius * 0.85;
                let ry = radius * 1.7;
                path.move_to(point(cx, cy - px(ry)));
                path.cubic_bezier_to(
                    point(cx, cy + px(ry)),
                    point(cx + px(rx * 2.0), cy - px(ry * 0.45)),
                    point(cx + px(rx * 2.0), cy + px(ry * 0.45)),
                );
                path.cubic_bezier_to(
                    point(cx, cy - px(ry)),
                    point(cx - px(rx * 2.0), cy + px(ry * 0.45)),
                    point(cx - px(rx * 2.0), cy - px(ry * 0.45)),
                );
                path.close();
            }
            EmphasisStyle::None => {}
        }
    });
    if painted && let Ok(built) = path.build() {
        window.paint_path(built, color);
    }
}

/// 用两段三次贝塞尔画圆；`0.5523` 是四分之一圆切线控制点比例的近似值。
fn add_circle(path: &mut PathBuilder, cx: Pixels, cy: Pixels, r: f32) {
    let x = f32::from(cx);
    let y = f32::from(cy);
    let k = r * 0.5523;
    path.move_to(point(px(x + r), px(y)));
    path.cubic_bezier_to(
        point(px(x), px(y + r)),
        point(px(x + r), px(y + k)),
        point(px(x + k), px(y + r)),
    );
    path.cubic_bezier_to(
        point(px(x - r), px(y)),
        point(px(x - k), px(y + r)),
        point(px(x - r), px(y + k)),
    );
    path.cubic_bezier_to(
        point(px(x), px(y - r)),
        point(px(x - r), px(y - k)),
        point(px(x - k), px(y - r)),
    );
    path.cubic_bezier_to(
        point(px(x + r), px(y)),
        point(px(x + k), px(y - r)),
        point(px(x + r), px(y - k)),
    );
    path.close();
}

/// 一条 run 的装饰线：竖排自己画竖矩形，横排交给 [`paint_rule`]。
///
/// 宽度用 `shaped.width`（画出来的那份），不用布局给的 run 宽：后者含 `word-spacing`
/// 一类的富余，线会伸到字后面去。被折线裁到的这一张这一帧整条不画 —— 字按逐点判据
/// 收了，线的起止却没有对应的收法（它是一整条 run 一个矩形，而折线是斜的）。
pub(super) fn paint_run_decorations(
    window: &mut Window,
    run: &GlyphRun,
    shaped: &LineLayout,
    origin: Point<Pixels>,
    ink: Hsla,
) {
    if !(run.underline || run.line_through || run.overline) || run.cut.is_some() {
        return;
    }
    let flow = run.flow;
    let color = run
        .decoration_color
        .map_or(ink, |color| color.opacity(run.opacity));
    let thickness = run.decoration_thickness.unwrap_or(1.0);
    if flow.is_vertical() {
        // 竖排：线是**竖**的，而 `paint_underline` / `paint_strikethrough` 只会画
        // `size(width, thickness)` 的横矩形（`gpui-pre/window.rs:4846-4892`），
        // 所以这里自己走 `paint_quad`。把基线喂 0，拿回来的就是纯深度；
        // 深度与长度都经同一处投影换成物理的 x / y —— `vertical-rl` 的正深度往**左**。
        // 竖排只画实线：波浪/点/虚线的切段依赖横排推进轴，这里不另立斜向几何。
        let (u, s) = decoration_y(px(0.0), px(run.box_height), shaped.ascent, shaped.descent);
        let o = overline_y(px(0.0), px(run.box_height), shaped.ascent, shaped.descent);
        let u = f32::from(u) + run.decoration_underline_offset.unwrap_or(0.0);
        let (run_inline, run_cross) = flow.project(run.x, run.baseline);
        for (on, depth) in [
            (run.underline, u),
            (run.line_through, f32::from(s)),
            (run.overline, f32::from(o)),
        ] {
            if !on {
                continue;
            }
            let (dx, dy) = flow.project_delta(0.0, depth);
            let (lx, lt) = flow.project(f32::from(shaped.width), thickness);
            window.paint_quad(fill(
                Bounds::new(
                    point(
                        origin.x + px(run_inline + dx),
                        origin.y + px(run_cross + dy),
                    ),
                    size(px(lx), px(lt)),
                ),
                color,
            ));
        }
        return;
    }
    let baseline_x = origin.x + px(run.x);
    let baseline_y = origin.y + px(run.baseline);
    let (underline_y, strikethrough_y) = decoration_y(
        baseline_y,
        px(run.box_height),
        shaped.ascent,
        shaped.descent,
    );
    let overline_y = overline_y(
        baseline_y,
        px(run.box_height),
        shaped.ascent,
        shaped.descent,
    );
    let underline_y = underline_y + px(run.decoration_underline_offset.unwrap_or(0.0));
    let thickness = px(thickness);
    for (on, y, underline) in [
        (run.underline, underline_y, true),
        (run.line_through, strikethrough_y, false),
        (run.overline, overline_y, false),
    ] {
        if on {
            paint_rule(
                window,
                point(baseline_x, y),
                shaped.width,
                color,
                run.decoration_style,
                underline,
                thickness,
            );
        }
    }
}

/// 横排那一支调用的装饰线入口：名字单独一层，`paint_run` 不必知道实线/波浪的分支。
pub(super) fn paint_rule(
    window: &mut Window,
    at: Point<Pixels>,
    width: Pixels,
    color: Hsla,
    style: DecorationStyle,
    underline: bool,
    thickness: Pixels,
) {
    paint_decor_line(window, at, width, color, style, underline, thickness);
}

#[cfg(test)]
mod tests {
    use super::{emphasis_depth, rendering_mode};
    use folio_core::content::format::css::computed::{
        EmphasisPosition, FontSmoothing, WritingMode,
    };
    use gpui_kit::TextRenderingMode;

    #[test]
    fn css_font_smoothing_maps_to_glyph_rendering_mode() {
        assert_eq!(
            rendering_mode(FontSmoothing::Auto),
            TextRenderingMode::PlatformDefault
        );
        assert_eq!(
            rendering_mode(FontSmoothing::Antialiased),
            TextRenderingMode::Grayscale
        );
        assert_eq!(
            rendering_mode(FontSmoothing::SubpixelAntialiased),
            TextRenderingMode::Subpixel
        );
        assert_eq!(
            rendering_mode(FontSmoothing::None),
            TextRenderingMode::Aliased
        );
    }

    #[test]
    fn emphasis_position_uses_over_under_in_horizontal_and_left_right_in_vertical() {
        let fs = 16.0;
        assert_eq!(
            emphasis_depth(WritingMode::HorizontalTb, EmphasisPosition::OverRight, fs),
            -13.6
        );
        assert_eq!(
            emphasis_depth(WritingMode::HorizontalTb, EmphasisPosition::UnderRight, fs),
            2.4
        );
        assert_eq!(
            emphasis_depth(WritingMode::VerticalRl, EmphasisPosition::UnderRight, fs),
            -13.6
        );
        assert_eq!(
            emphasis_depth(WritingMode::VerticalRl, EmphasisPosition::OverLeft, fs),
            13.6
        );
        assert_eq!(
            emphasis_depth(WritingMode::VerticalLr, EmphasisPosition::UnderRight, fs),
            13.6
        );
        assert_eq!(
            emphasis_depth(WritingMode::VerticalLr, EmphasisPosition::UnderLeft, fs),
            -13.6
        );
    }
}
