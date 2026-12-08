//! 纸面上的绘制原语：实心块、圆角块、背景图、边框（含虚线/3D）、折面填充。

use std::sync::Arc;

use crate::ui::features::reader::motion::turn_animation;
use crate::ui::features::reader::view::body::paper::CaptureRole;
use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;

use super::images::painted;
use crate::ui::features::reader::model::image_atlas::ImageAtlas;
use crate::ui::features::reader::view::scene::decor_pipeline::VisibleAudio;
use crate::ui::features::reader::view::scene::{
    BlockDecor, BlockGradient, BlockOutline, BlockPicture, BlockShadow,
};
use folio_core::content::format::css::computed::BorderStyle;
use gpui_kit::{
    AnyElement, App, Background, BoxShadow, Corners, Div, Entity, EntityId, Hsla, IntoElement,
    ParentElement as _, PathBuilder, Pixels, Point, RenderImage, Styled, Window, div, img,
    linear_color_stop, linear_gradient, linear_gradient_stops, point, px, relative, svg,
};

/// 把要盖在纸上的那一个多边形填进场景。顶点已经带在元素坐标里（与字形的 `run.x` /
/// `run.baseline` 同一套），所以这里只加一个 `origin` 就完事，不必再补页边距 —— 补了就是
/// 旧版那一处「影子按 `margin + at` 摆、裁剪按 `at` 判」，两处差着一个页边距。
///
/// 为什么不用 `paint_quad`：quad 只能轴对齐，而这一档要的全部就是那条**斜的**折线（以及
/// 层叠那条跟着纸一起沉的上缘）；用 quad 画出来的就是旧版那一根竖棍。`build()` 失败只可能
/// 是退化到零面积的那一片，画不出东西不该让整帧失败 —— 与 `paint.rs` 里单个字形画不出去时
/// 同一个取舍。
pub(super) fn paint_fold(
    window: &mut Window,
    poly: &turn_animation::Poly,
    origin: Point<Pixels>,
    color: impl Into<Background>,
) {
    let mut path = PathBuilder::fill();
    let mut first = true;
    poly.each(|x, y| {
        let at = point(origin.x + px(x), origin.y + px(y));
        if first {
            path.move_to(at);
            first = false;
        } else {
            path.line_to(at);
        }
    });
    path.close();
    if let Ok(built) = path.build() {
        window.paint_path(built, color);
    }
}

/// 一块背景图：外壳是**裁剪盒**、带矩形裁剪，里面按 `scene` 算好的格子摆图。
///
/// 为什么要外壳那一层 `overflow_hidden`：`cover` 折出来的格子**本来就比盒大**
/// （缩到盖满，多出来的一截要裁掉），而 `repeat` 那一格会从定位那一点向两头溢出。
/// gpui 的 `ContentMask` 只有矩形 —— 这里要的正好是矩形，够用。
///
/// 坐标：外壳落在 `decor.background_rect`（章内量，平移已由 `place_decorations` 加过），
/// 里面的格子相对**定位盒**左上角（[`BlockPicture::tiles`] 的定义），按两个盒的原点差
/// 平移进来 —— 裁剪盒裁、定位盒量，两盒各管各的。
pub(super) fn background_child(
    decor: &BlockDecor,
    picture: &BlockPicture,
    rendered: Arc<RenderImage>,
) -> AnyElement {
    let (bg_x, bg_top, bg_w, bg_h) = decor.background_rect;
    let (ox, oy, _, _) = decor.origin_rect;
    let (dx, dy) = (ox - bg_x, oy - bg_top);
    div()
        .absolute()
        .left(px(bg_x))
        .top(px(bg_top))
        .w(px(bg_w))
        .h(px(bg_h))
        .overflow_hidden()
        .opacity(decor.opacity)
        .children(picture.tiles.iter().map(|(left, top, width, height)| {
            div()
                .absolute()
                .left(px(*left + dx))
                .top(px(*top + dy))
                .w(px(*width))
                .h(px(*height))
                // 格子已经是「按比例算好的那一个矩形」，所以这里要的是铺满而不是再保比例：
                // 再套一层 `object_fit` 会在格子与比例对不上时**悄悄改小**，露出底色。
                .child(img(rendered.clone()).size_full())
        }))
        .into_any_element()
}

/// 一块实心矩形（背景或一条边框）。
fn fill_quad(x: f32, top: f32, width: f32, height: f32, color: Hsla) -> AnyElement {
    fill_rounded_quad(x, top, width, height, color, [0.0; 4])
}

/// 同 [`fill_quad`]，多给四个圆角半径（`[左上, 右上, 右下, 左下]`，px）。
///
/// 圆角走 gpui 自己那条通道（`corner_radii`），不是自己拼路径：四边形是唯一轴对齐的图元，
/// 而 `paint_quad` 的圆角与它同一份几何，自己拼一条圆角路径只会多一套对不齐的边。
pub(super) fn fill_rounded_quad(
    x: f32,
    top: f32,
    width: f32,
    height: f32,
    color: Hsla,
    radius: [f32; 4],
) -> AnyElement {
    div()
        .absolute()
        .left(px(x))
        .top(px(top))
        .w(px(width))
        .h(px(height))
        .bg(color)
        .corner_radii(Corners {
            top_left: px(radius[0]),
            top_right: px(radius[1]),
            bottom_right: px(radius[2]),
            bottom_left: px(radius[3]),
        })
        .into_any_element()
}

/// 一层二到四色标 `linear-gradient`：裁剪盒就是它的背景定位与绘制区域，圆角与底色同源。
///
/// 角度已是 gpui 口径（0 = 朝上，顺时针，与 CSS 的 `<angle>` 一致）；`background-origin`
/// 的相位不作用于渐变（CSS 里渐变的尺寸基准就是定位盒），所以这里按裁剪盒铺满。
fn gradient_child(decor: &BlockDecor, gradient: &BlockGradient) -> AnyElement {
    let (bg_x, bg_top, bg_w, bg_h) = decor.background_rect;
    let radius = if decor.background_rect == (decor.x, decor.top, decor.width, decor.height) {
        decor.radius
    } else {
        [0.0; 4]
    };
    // fork 的 Background 有四个色标槽，按色标数分派构造；`opacity` 逐色标折。
    let stops: Vec<_> = gradient
        .stops
        .iter()
        .map(|(c, at)| linear_color_stop(c.opacity(decor.opacity), *at))
        .collect();
    let background = match stops.as_slice() {
        [a, b, c, d] => linear_gradient_stops(gradient.angle_deg, [*a, *b, *c, *d]),
        [a, b, c] => linear_gradient_stops(gradient.angle_deg, [*a, *b, *c]),
        [a, b] => linear_gradient(gradient.angle_deg, *a, *b),
        _ => linear_gradient(gradient.angle_deg, stops[0], stops[0]),
    };
    div()
        .absolute()
        .left(px(bg_x))
        .top(px(bg_top))
        .w(px(bg_w))
        .h(px(bg_h))
        .bg(background)
        .corner_radii(Corners {
            top_left: px(radius[0]),
            top_right: px(radius[1]),
            bottom_right: px(radius[2]),
            bottom_left: px(radius[3]),
        })
        .into_any_element()
}

/// 把作者写的阴影层折成 gpui 的 [`BoxShadow`]。
///
/// CSS 的第四个数是 `spread`，gpui 的同名字段语义一致（外阴影外扩、内阴影内缩），
/// 原样带过去。负模糊在 CSS 里非法，`blur` 已是解析期的既成数，这里只把非有限值挡掉。
fn box_shadows(layers: &[BlockShadow], opacity: f32) -> Vec<BoxShadow> {
    layers
        .iter()
        .filter(|layer| {
            layer.blur.is_finite()
                && layer.spread.is_finite()
                && layer.dx.is_finite()
                && layer.dy.is_finite()
        })
        .map(|layer| {
            let shadow = BoxShadow::new(px(layer.dx), px(layer.dy), layer.color.opacity(opacity))
                .blur_radius(px(layer.blur.max(0.0)))
                .spread_radius(px(layer.spread));
            if layer.inset { shadow.inset() } else { shadow }
        })
        .collect()
}

/// 一块没有内容的盒子，只用来让 gpui 画它自己的 `box-shadow`（外阴影或内阴影）。
///
/// 阴影的几何与圆角都取自这块装饰的边框盒；背景、边框由别的元素画。外阴影必须在
/// 底色**之前**入树、内阴影在底色之后，否则会盖错一层。
fn shadow_child(
    x: f32,
    top: f32,
    width: f32,
    height: f32,
    radius: [f32; 4],
    shadows: Vec<BoxShadow>,
) -> AnyElement {
    div()
        .absolute()
        .left(px(x))
        .top(px(top))
        .w(px(width))
        .h(px(height))
        .corner_radii(Corners {
            top_left: px(radius[0]),
            top_right: px(radius[1]),
            bottom_right: px(radius[2]),
            bottom_left: px(radius[3]),
        })
        .shadow(shadows)
        .into_any_element()
}

/// `outline`：画在边框盒外侧的一圈，`offset` 是它与边框之间的缝（可为负）。
///
/// 四边各一条，复用 [`push_border`] 的分档画法 —— 轮廓的 `dashed` / `dotted` 与边框
/// 是同一条规则，不该有两套。轮廓**不占几何**，所以这里只按作者给的宽和偏移往外扩。
fn push_outline(parts: &mut Vec<AnyElement>, decor: &BlockDecor, outline: BlockOutline) {
    let width = outline.width;
    if width <= 0.0 || !width.is_finite() {
        return;
    }
    let offset = if outline.offset.is_finite() {
        outline.offset
    } else {
        0.0
    };
    let x = decor.x - offset - width;
    let top = decor.top - offset - width;
    let outer_w = decor.width + 2.0 * (offset + width);
    let outer_h = decor.height + 2.0 * (offset + width);
    if outer_w <= 0.0 || outer_h <= 0.0 {
        return;
    }
    push_border(
        parts,
        x,
        top,
        outer_w,
        width,
        outline.color,
        outline.style,
        0,
    );
    push_border(
        parts,
        x,
        top + outer_h - width,
        outer_w,
        width,
        outline.color,
        outline.style,
        2,
    );
    push_border(
        parts,
        x,
        top,
        width,
        outer_h,
        outline.color,
        outline.style,
        3,
    );
    push_border(
        parts,
        x + outer_w - width,
        top,
        width,
        outer_h,
        outline.color,
        outline.style,
        1,
    );
}

/// 沿一条边框带子的长边切出「实、空、实…」，返回每段的 `(起点, 长度)`。
///
/// **不平分**：从起点按 `dash + gap` 一路铺，最后一段按剩余长度截短 —— CSS 的虚线本来
/// 就是从一端铺到另一端、尾巴可能是半段，浏览器同样这么做。`dash` 非正或 `gap` 为负时
/// 给空表，防止调用方给一个除零的线宽时把这一帧卡在这条循环里。
pub(super) fn dash_spans(length: f32, dash: f32, gap: f32) -> Vec<(f32, f32)> {
    // 三个数都得是有限正数（`gap` 可以是 0，那是实线）：NaN 落进下面这条 `while`
    // 会一直为真，所以先一次判完再进循环。
    let usable = length > 0.0 && dash > 0.0 && gap >= 0.0 && length.is_finite();
    if !usable {
        return Vec::new();
    }
    let mut spans = Vec::new();
    let mut at = 0.0f32;
    while at < length {
        let len = dash.min(length - at);
        spans.push((at, len));
        at += dash + gap;
    }
    spans
}

/// 3D 边框的亮/暗两档：从作者的边框色派生。
///
/// 浏览器在 HSL 空间里调明度；这里同一条思路，但两档都写成**朝目标补**而不是加减常数 ——
/// 加减会把纯黑压成纯黑（亮档看不见）、把纯白顶成纯白。纯黑因此只能变亮、纯白只能变暗，
/// 与浏览器观察到的行为一致。
pub(super) fn three_d_tone(color: Hsla, light: bool) -> Hsla {
    let l = if light {
        color.l + (1.0 - color.l) * 0.35
    } else {
        color.l * 0.7
    };
    Hsla { l, ..color }
}

/// 把一条边框带子沿**厚度**方向切成外、内两半 → `(外, 内)` 两个盒子。
///
/// 「外」= 离盒子外缘更近的那一半：上边与左边是前一半，下边与右边是后一半。
fn split_outer_inner(x: f32, y: f32, width: f32, height: f32, side: usize) -> ([f32; 4], [f32; 4]) {
    match side {
        0 => (
            [x, y, width, height / 2.0],
            [x, y + height / 2.0, width, height / 2.0],
        ),
        2 => (
            [x, y + height / 2.0, width, height / 2.0],
            [x, y, width, height / 2.0],
        ),
        1 => (
            [x + width / 2.0, y, width / 2.0, height],
            [x, y, width / 2.0, height],
        ),
        _ => (
            [x, y, width / 2.0, height],
            [x + width / 2.0, y, width / 2.0, height],
        ),
    }
}

/// 一条边框带子。`side` 是 `[上, 右, 下, 左]` 的下标 —— 3D 那四档要靠它分「哪条边暗」，
/// `dotted` / `dashed` 靠它分切段方向。
///
/// 各档画法：`solid` 一整条；`dotted` / `dashed` 按 [`dash_spans`] 切段；`double` 三段等分
/// （外线 1/3、缝 1/3、内线 1/3）；`inset` / `outset` 上/左与下/右各一档明暗；
/// `groove` / `ridge` 每条边再拆成外、内两半。
#[allow(clippy::too_many_arguments)]
pub(super) fn push_border(
    parts: &mut Vec<AnyElement>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    color: Hsla,
    style: BorderStyle,
    side: usize,
) {
    // 上/下边是横带子（沿纵向拆厚度），左/右边是竖带子。
    let split_y = matches!(side, 0 | 2);
    match style {
        BorderStyle::Inset | BorderStyle::Outset => {
            // `inset`：上/左暗、下/右亮；`outset` 相反。
            let dark = (style == BorderStyle::Inset) == matches!(side, 0 | 3);
            parts.push(fill_quad(x, y, width, height, three_d_tone(color, !dark)));
            return;
        }
        BorderStyle::Groove | BorderStyle::Ridge => {
            // `groove` 外暗内亮；`ridge` 相反。
            let outer_light = style == BorderStyle::Ridge;
            let (outer, inner) = split_outer_inner(x, y, width, height, side);
            for (rect, light) in [(outer, outer_light), (inner, !outer_light)] {
                parts.push(fill_quad(
                    rect[0],
                    rect[1],
                    rect[2],
                    rect[3],
                    three_d_tone(color, light),
                ));
            }
            return;
        }
        _ => {}
    }
    if matches!(style, BorderStyle::Dotted | BorderStyle::Dashed) {
        // 带子的**长边**按段切开：`dotted` 方点边长 = 线宽、隙 = 线宽；
        // `dashed` 段 = 3×线宽、隙 = 3×线宽（浏览器那套比例，CSS 本身没规定）。
        // 点是方的不是圆的：绘制原语只有轴对齐四边形，1px 的点在屏上分不出圆方。
        let (long, thickness) = if split_y {
            (width, height)
        } else {
            (height, width)
        };
        let (dash, gap) = if style == BorderStyle::Dotted {
            (thickness, thickness)
        } else {
            (thickness * 3.0, thickness * 3.0)
        };
        for (at, len) in dash_spans(long, dash, gap) {
            parts.push(if split_y {
                fill_quad(x + at, y, len, thickness, color)
            } else {
                fill_quad(x, y + at, thickness, len, color)
            });
        }
        return;
    }
    if style != BorderStyle::Double {
        parts.push(fill_quad(x, y, width, height, color));
        return;
    }
    let seg = if split_y { height } else { width } / 3.0;
    if split_y {
        // 上/下边：两条横线落在这条带子的两端（3px 带 = 1px 线 / 1px 缝 / 1px 线）。
        parts.push(fill_quad(x, y, width, seg, color));
        parts.push(fill_quad(x, y + 2.0 * seg, width, seg, color));
    } else {
        // 左/右边：两条竖线同理。
        parts.push(fill_quad(x, y, seg, height, color));
        parts.push(fill_quad(x + 2.0 * seg, y, seg, height, color));
    }
}

/// 一块盒子的块级装饰：背景一整块 + 背景图 + 四边边框各一条实心条。
/// 几何与 [`image_child`] 同一坐标系；边条在角上互相压边，与 CSS 的 45° 拼角
/// 差一个斜切，肉眼分不出来。
///
/// **三段的先后就是 CSS 的层次**：底色在最下、图盖在底色上、边框再盖在图上
/// 底色与图都按 `background_rect` 那个裁剪盒铺，默认与边框盒重合。
/// 图层倒着摆：`background-image` 列表里最后写的那一层垫底，而 gpui 的子元素是
/// 「后入树的压在上面」，两个次序正好反。
/// 这一块背景图是否都能画出来：每张都拿到了像素，或图集已判它失败。
///
/// 捕获副本要等它 —— 缺一张就烘出来的纹理永远缺那一张，而纹理一旦记成「已烘」
/// 不会再自己重来。失败算落地：那种图在实时页上也不会出现，纹理里空着才是实情。
pub(super) fn decoration_ready(
    decor: &BlockDecor,
    atlas: &Entity<ImageAtlas>,
    view: EntityId,
    cx: &mut App,
) -> bool {
    decor
        .background_images
        .iter()
        .filter_map(|layer| layer.picture.as_ref())
        .all(|picture| {
            painted(atlas, picture.image.clone(), view, cx).is_some()
                || atlas.read_with(cx, |atlas, _| atlas.failed(&picture.image.key))
        })
}

pub(super) fn decoration_child(
    decor: BlockDecor,
    atlas: &Entity<ImageAtlas>,
    view: EntityId,
    cx: &mut App,
) -> Vec<AnyElement> {
    let mut parts = Vec::new();
    let alpha = decor.opacity;
    // 毛玻璃必须**先于**底色：它糊的是刻下这一笔时底下已经画过的东西，若排在底色之后，
    // 自己的 tint 也会被糊进去。圆角与底色同一份，否则方角处会露出一圈没裁掉的糊边。
    if let Some(blur) = decor.backdrop_blur {
        parts.push(
            div()
                .absolute()
                .left(px(decor.x))
                .top(px(decor.top))
                .w(px(decor.width))
                .h(px(decor.height))
                .corner_radii(Corners {
                    top_left: px(decor.radius[0]),
                    top_right: px(decor.radius[1]),
                    bottom_right: px(decor.radius[2]),
                    bottom_left: px(decor.radius[3]),
                })
                .backdrop_blur(px(blur))
                .into_any_element(),
        );
    }
    // 外阴影在底色之前：CSS 的 `box-shadow` 画在盒子后面；内阴影在底色之后、边框之前。
    let drop: Vec<BlockShadow> = decor
        .box_shadows
        .iter()
        .copied()
        .filter(|shadow| !shadow.inset)
        .collect();
    if !drop.is_empty() {
        parts.push(shadow_child(
            decor.x,
            decor.top,
            decor.width,
            decor.height,
            decor.radius,
            box_shadows(&drop, alpha),
        ));
    }
    // 作者声明的底色**照画**，水墨那一档也一样：那一档是「正常版式、全黑白」，不是
    // 「把书里的颜色撤掉」。墨水下这块颜色已经在 `Scene` 里去过饱和，这里不另判一档。
    if let Some(background) = decor.background {
        // 裁剪盒与边框盒重合时沿边框盒的圆角；向内缩的裁剪盒圆角要按边框宽递减，
        // CSS 有一套折算式，这里取整档近似为直角。
        let radius = if decor.background_rect == (decor.x, decor.top, decor.width, decor.height) {
            decor.radius
        } else {
            [0.0; 4]
        };
        let (bg_x, bg_top, bg_w, bg_h) = decor.background_rect;
        parts.push(fill_rounded_quad(
            bg_x,
            bg_top,
            bg_w,
            bg_h,
            background.opacity(alpha),
            radius,
        ));
    }
    // 背景层按 CSS 书写顺序逆序摆进 GPUI：先写的在屏幕上更靠上。`url()` 与渐变
    // 共用一张表，谁先写谁在上 —— 分开两张表会把「渐变盖图」与「图盖渐变」画成同一张。
    for layer in decor.background_images.iter().rev() {
        if let Some(gradient) = &layer.gradient {
            // 只有两色标能进 GPUI 的两个槽（解析期已挡掉更多），色标位置照传。
            parts.push(gradient_child(&decor, gradient));
        }
        if let Some(picture) = &layer.picture {
            // 问一次 `painted` 就是替这一格记一笔「这一帧在场」，帧末的回收按这个数放人 ——
            // 与正文插图同一本账，扉页那张底图不会被单独饿掉。
            let Some(rendered) = painted(atlas, picture.image.clone(), view, cx) else {
                continue;
            };
            parts.push(background_child(&decor, picture, rendered));
        }
    }
    let inset: Vec<BlockShadow> = decor
        .box_shadows
        .iter()
        .copied()
        .filter(|shadow| shadow.inset)
        .collect();
    if !inset.is_empty() {
        parts.push(shadow_child(
            decor.x,
            decor.top,
            decor.width,
            decor.height,
            decor.radius,
            box_shadows(&inset, alpha),
        ));
    }
    let [mut top, mut right, mut bottom, mut left] = decor.border;
    for edge in [&mut top, &mut right, &mut bottom, &mut left] {
        edge.1 = edge.1.opacity(alpha);
    }
    if top.0 > 0.0 {
        push_border(
            &mut parts,
            decor.x,
            decor.top,
            decor.width,
            top.0,
            top.1,
            top.2,
            0,
        );
    }
    if bottom.0 > 0.0 {
        push_border(
            &mut parts,
            decor.x,
            decor.top + decor.height - bottom.0,
            decor.width,
            bottom.0,
            bottom.1,
            bottom.2,
            2,
        );
    }
    if left.0 > 0.0 {
        push_border(
            &mut parts,
            decor.x,
            decor.top,
            left.0,
            decor.height,
            left.1,
            left.2,
            3,
        );
    }
    if right.0 > 0.0 {
        push_border(
            &mut parts,
            decor.x + decor.width - right.0,
            decor.top,
            right.0,
            decor.height,
            right.1,
            right.2,
            1,
        );
    }
    if let Some(mut outline) = decor.outline {
        outline.color = outline.color.opacity(alpha);
        push_outline(&mut parts, &decor, outline);
    }
    if let Some(clip) = decor.clip {
        parts = vec![
            div()
                .absolute()
                .left(clip.origin.x)
                .top(clip.origin.y)
                .w(clip.size.width)
                .h(clip.size.height)
                .overflow_hidden()
                .children(std::mem::take(&mut parts))
                .into_any_element(),
        ];
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::{BlockShadow, box_shadows};
    use gpui_kit::{hsla, px};

    /// 阴影层原样进 gpui：顺序、偏移、模糊、扩张、`inset` 都对；非有限数挡掉，负模糊归 0。
    #[test]
    fn box_shadows_keep_order_and_inset() {
        let out = box_shadows(
            &[
                BlockShadow {
                    dx: 1.0,
                    dy: 2.0,
                    blur: 3.0,
                    spread: 4.0,
                    inset: false,
                    color: hsla(0.0, 0.0, 0.0, 0.5),
                },
                BlockShadow {
                    dx: 0.0,
                    dy: 0.0,
                    blur: -1.0,
                    spread: -2.0,
                    inset: true,
                    color: hsla(0.0, 0.0, 0.0, 0.2),
                },
                BlockShadow {
                    dx: f32::NAN,
                    dy: 0.0,
                    blur: 0.0,
                    spread: 0.0,
                    inset: false,
                    color: hsla(0.0, 0.0, 0.0, 0.1),
                },
            ],
            1.0,
        );
        assert_eq!(out.len(), 2, "非有限偏移那一层不画");
        assert_eq!((out[0].offset.x, out[0].offset.y), (px(1.0), px(2.0)));
        assert_eq!(out[0].blur_radius, px(3.0));
        assert_eq!(out[0].spread_radius, px(4.0));
        assert!(!out[0].inset);
        assert_eq!(out[1].blur_radius, px(0.0), "负模糊归 0");
        assert_eq!(out[1].spread_radius, px(-2.0), "负扩张照传");
        assert!(out[1].inset);
    }
}

/// 一栏的音频播放行：实时层与三份捕获副本同装饰那条路 —— 翻页烘焙时行也要在纹理里，
/// 否则折走的纸上有字没按钮。播放状态由调用方从会话本体现取一份快照递进来（渲染期间
/// 不能再 read 同一实体，回归门抓过那一次双重租借）。
/// 一栏的装饰这一帧归谁、按哪条折线裁。字段对音频绘制开放（音频行与装饰同走
/// 捕获管线）；原来在 `reflowable.rs`，随音频绘制一起搬到这一间。
pub(crate) struct SceneDecorFacts {
    pub(crate) cut: Option<turn_animation::Cut>,
    pub(crate) role: CaptureRole,
    pub(crate) capture_front: bool,
    pub(crate) back_copy: bool,
    pub(crate) incoming_copy: bool,
}

/// 装饰要写的那几格捕获副本。字段同上。
pub(crate) struct SceneDecorCapture<'a> {
    pub(crate) front_decor: &'a mut Vec<AnyElement>,
    pub(crate) back_children: &'a mut Vec<AnyElement>,
    pub(crate) incoming_children: &'a mut Vec<AnyElement>,
    pub(crate) front_missing: &'a mut bool,
    pub(crate) back_missing: &'a mut bool,
    pub(crate) incoming_missing: &'a mut bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_scene_audios(
    audios: Vec<VisibleAudio>,
    state: &crate::ui::features::reader::model::audio::AudioState,
    facts: &SceneDecorFacts,
    capture: &mut SceneDecorCapture<'_>,
    column: &mut Div,
) {
    for row in audios {
        let child = || audio_row_child(&row, state);
        if facts.capture_front {
            capture.front_decor.push(child());
        }
        if facts.back_copy {
            capture.back_children.push(child());
        }
        if facts.incoming_copy {
            capture.incoming_children.push(child());
        }
        if !facts.role.draws_main() {
            continue;
        }
        if facts
            .cut
            .is_some_and(|cut| !cut.keeps(row.x + row.width * 0.5, row.top + row.height * 0.5))
        {
            continue;
        }
        column.extend(Some(child()));
    }
}

/// 一条音频播放行的样子：左侧播放/暂停按钮，右侧一条进度。
///
/// 点击不挂在这里 —— 点行走正文的 `on_body_tap`（块盒命中，[`ReaderSession::toggle_audio_at`]），
/// 这一层只画；元素不带监听，击打穿透给正文那层。颜色全部落主题前景：音频行是 app 的
/// 控件，不认作者颜色。播放状态与这条行对不上（没播过这条）时画静止的按钮、零进度。
fn audio_row_child(
    row: &VisibleAudio,
    state: &crate::ui::features::reader::model::audio::AudioState,
) -> AnyElement {
    let is_current = state.current.as_deref() == Some(row.href.as_str());
    let playing = is_current && state.playing;
    let fraction = if is_current {
        state
            .duration
            .filter(|duration| duration.as_secs_f32() > 0.0)
            .map(|duration| (state.position.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0))
            .unwrap_or(0.0)
    } else {
        0.0
    };
    let fg = row.foreground;
    // 两档浅色都从前景落：底盒与按钮一档、进度槽一档，水墨模式随主题已经去过饱和。
    let plate = fg.opacity(0.10);
    let soft = fg.opacity(0.18);
    div()
        .absolute()
        .left(px(row.x))
        .top(px(row.top))
        .w(px(row.width))
        .h(px(row.height))
        .bg(plate)
        .corner_radii(Corners::all(px(10.0)))
        .flex()
        .items_center()
        .px(px(12.0))
        .gap(px(10.0))
        .child(
            div()
                .size(px(28.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(soft)
                .child(
                    svg()
                        .path(if playing {
                            IconName::Pause.path()
                        } else {
                            IconName::Play.path()
                        })
                        .size(px(14.0))
                        .text_color(fg),
                ),
        )
        .child(
            div()
                .flex_1()
                .h(px(3.0))
                .rounded_full()
                .bg(soft)
                .overflow_hidden()
                .child(div().h_full().w(relative(fraction)).bg(fg).rounded_full()),
        )
        .into_any_element()
}
