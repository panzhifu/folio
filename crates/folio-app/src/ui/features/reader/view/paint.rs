//! 字形级绘制元素：一条背景矩形 + 若干条「已定好基线」的 run。
//!
//! 正文需要字形级控制（选择高亮、ruby、竖排），而这份 GPUI 快照没有 `paint_text`，
//! 所以正文自己写 `Element`，逐字形 `paint_glyph`；桌面与移动共用同一份，
//! 同一本书不会在两台上各排各的行。
//!
//! 落点算法照抄 gpui 的 `paint_line`（`text_system/line.rs:452` 起）：
//! 行框原点 + (0, padding_top + ascent) + glyph.position，前两项合起来就是基线。
//! 基线由排版层直接给出（`LineBox::y + LineBox::baseline`），于是偏移量与度量层
//! 量到的 ascent/descent 同源，不会出现「按 A 算行高、按 B 画字形」。

use std::collections::HashMap;
use std::sync::Arc;

use folio_core::content::format::css::computed::{
    DecorationStyle, EmphasisPosition, EmphasisStyle, FontSmoothing, TextShadow, TextStroke,
    Transform, WritingMode,
};
use folio_core::infra::metrics::Metric;
use folio_core::layout::{Justify, JustifyMode, cjk_latin_gap};
use gpui_kit::{
    App, Bounds, ContentMask, Element, ElementId, Font, GlobalElementId, Hsla, InspectorElementId,
    LayoutId, Length, LineLayout, Pixels, Point, SharedString, StrikethroughStyle, Style, TextRun,
    UnderlineStyle, WeakEntity, Window, black, fill, point, px, relative, size,
};

use crate::ui::features::reader::components::selection::{self, SelectionVisual};
use crate::ui::features::reader::model::session::ReaderSession;

mod bold;
mod decorations;
pub(in crate::ui::features::reader) mod marks;
use decorations::{
    decoration_y, overline_y, paint_emphasis, paint_rule, paint_shadows, rendering_mode,
    transformed_origin,
};
pub(in crate::ui::features::reader) use marks::{Mark, WAVE_HEIGHT, paint_mark};

/// 一条已经定好位置的 run，等于 `folio_core::layout::LineRun` 的绘制侧投影。
/// `x` / `baseline` 相对本元素原点（行框左上角，未滚动时就是版心左上角）。
///
/// `Clone` 是给捕获层那一份副本用的（见 [`GlyphsElement::capture_copy`]）：`shaped` 是
/// `Arc<LineLayout>`，克隆一条 run 只是几个标量加一次引用计数，不重跑 shaping。
#[derive(Clone)]
pub struct GlyphRun {
    pub text: SharedString,
    pub font: Font,
    pub font_size: f32,
    pub color: Hsla,
    /// 这条 run 沿**内联轴**的起点（屏幕坐标）。横排就是 x，`vertical-rl` 是 y。
    pub x: f32,
    /// 基线在**侧轴**上的位置（屏幕坐标）。横排就是基线那条横线的 y，竖排是那条竖线的 x。
    pub baseline: f32,
    /// 这一份排版用的推进轴。整个场景同一份，逐 run 带着是因为绘制这一趟只有 run 在手。
    /// 有了它，`x` / `baseline` 这两个纯量才知道自己落在哪根轴上 —— 对调与符号都只在
    /// `WritingMode::project` / `project_delta` 那一处写，界面不许各折一遍。
    pub flow: WritingMode,
    /// `text-decoration` 的三条线。下划线与删除线由 gpui 的 shaping 直接支持；
    /// 上划线没有对应的 shaping 字段，绘制层自己补一段横线。线宽 1px、颜色跟字，
    /// 与桌面端 `.underline()` 那条样式方法的默认值一致 —— 两端各定一个数的话，
    /// 同一本书在两处会画得不一样。
    pub underline: bool,
    pub line_through: bool,
    pub overline: bool,
    /// 装饰线形状与颜色（`text-decoration-style` / `-color`）。颜色 `None` = 跟字色。
    pub decoration_style: DecorationStyle,
    pub decoration_color: Option<Hsla>,
    /// `text-shadow` 的图层表（CSS 可继承、可多值）。空表是常态，克隆只加一次引用计数。
    /// 影子必须在整条 run 的字**之前**铺完：逐字「先影后字」会让后一个字的影子压住前一个
    /// 字的笔画，所以 [`paint_shadows`] 单独走一趟，且走在字形那一层之外。
    pub text_shadows: Arc<[TextShadow]>,
    /// `-webkit-text-stroke` 的描边宽度与颜色；`None` 不画。
    pub text_stroke: Option<TextStroke>,
    /// 这个 run 的 inline box 高（`font_size × line-height`），只用来定装饰线落点。
    /// gpui 的 `paint_line` 算基线与删除线都要它（[`decoration_y`]），`ShapedLine` 里没有。
    pub box_height: f32,
    /// 这一条 run 在章内的身份 `(行号, 行内片段槽位)`，由 `Scene::build` 按
    /// enumerate 盖上。`None` = 兜底那一行或测试里手搓的 run，不参与 shaping 表。
    pub key: Option<(u32, u32)>,
    /// 已 shape 好的几何。视图层按 [`Self::key`] 查 shaping 表填进来；
    /// `None` 时 [`paint_run`] 当场 shape（走 gpui 那两帧缓存）。
    ///
    /// 存 `Arc<LineLayout>` 而不是 `ShapedLine`：后者带主题色的装饰段，而我们从不读它。
    /// `LineLayout` 里只有 `font_id`、字形与落点，结构上不可能把颜色烘进表。
    pub shaped: Option<Arc<LineLayout>>,
    /// 字距（px）。绘制按字形所在字符序号右推 `letter_spacing × 序号`。
    pub letter_spacing: f32,
    /// 两端对齐的摊法 + 这一段起点已累计的右推量（px）。绘制在 run 内按局部隙序号再推一笔。
    /// 与 `hit`/选区同一句规则（见 `folio_core::layout::Justify`）。
    pub justify: Option<Justify>,
    pub justify_shift: f32,
    /// `text-emphasis` 着重号：形状、颜色（`None` = 跟字色）、位置。绘制层在每个非空白
    /// 字形旁画一个小圆点/空心圈，位置由 `emphasis_position` 决定（横排 over 在字上方）。
    pub emphasis: EmphasisStyle,
    pub emphasis_color: Option<Hsla>,
    pub emphasis_position: EmphasisPosition,
    pub font_smoothing: FontSmoothing,
    pub opacity: f32,
    pub transform: Option<Transform>,
    /// 折页那一档给这条 run 的裁剪：按字的**平面位置**判它在不在这一张纸上。两张纸
    /// 各带一个，判据严格互补（[`turn_animation::Cut::keeps`]），所以折线上的字只归一张画
    /// —— 两边都留会画两遍，两边都丢会留一道缝。斜线按点裁，竖棍式判据表达不了它。
    pub cut: Option<crate::ui::features::reader::motion::turn_animation::Cut>,
    /// CSS `overflow: hidden|clip` 对这一行内容的裁剪框（**屏幕坐标**）。
    ///
    /// 框住的是所有祖先的交集；只裁画出来的墨迹，源文本锚点与选区坐标不动。
    /// 与折页 `cut` 并存：前者裁矩形，后者裁折线，`paint` 里两道都过。
    pub clip: Option<Bounds<Pixels>>,
}

impl GlyphRun {
    /// 这条 run 里一个字（元素局部坐标）这一帧还画不画。
    fn keeps(&self, x: f32, y: f32) -> bool {
        match self.cut {
            Some(cut) => cut.keeps(x, y),
            None => true,
        }
    }

    /// 文本收 `SharedString`：`From<&str>` 只覆盖 `'static`，而行文本活不过一帧。
    pub fn new(text: SharedString, font: Font, font_size: f32) -> Self {
        Self {
            text,
            font,
            font_size,
            color: black(),
            x: 0.0,
            baseline: font_size,
            flow: WritingMode::HorizontalTb,
            underline: false,
            line_through: false,
            overline: false,
            decoration_style: DecorationStyle::Solid,
            decoration_color: None,
            text_shadows: Arc::default(),
            text_stroke: None,
            // 默认按字号一档（UA 的 `line-height: normal` 近似）。真排版会用
            // `RunStyle::box_height()` 覆盖它，见 [`GlyphRun::in_box`]。
            box_height: font_size,
            key: None,
            shaped: None,
            letter_spacing: 0.0,
            justify: None,
            justify_shift: 0.0,
            emphasis: EmphasisStyle::None,
            emphasis_color: None,
            emphasis_position: EmphasisPosition::default(),
            font_smoothing: FontSmoothing::Auto,
            opacity: 1.0,
            transform: None,
            cut: None,
            clip: None,
        }
    }

    /// 逐 run 的字体平滑档，场景层从 `RowUnit` 递过来。
    pub fn smoothing(mut self, smoothing: FontSmoothing) -> Self {
        self.font_smoothing = smoothing;
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn transform(mut self, transform: Option<Transform>) -> Self {
        self.transform = transform;
        self
    }

    /// 这一条 run 的屏幕裁剪框（所有 overflow 祖先取交）。
    pub fn clipped_to(mut self, clip: Option<Bounds<Pixels>>) -> Self {
        self.clip = clip;
        self
    }

    /// 字距 + 两端对齐：`paint_run` 摊字形时要的那两笔偏移。场景层从 `RowUnit` 递过来。
    pub fn spacing(
        mut self,
        letter_spacing: f32,
        justify: Option<Justify>,
        justify_shift: f32,
    ) -> Self {
        self.letter_spacing = letter_spacing;
        self.justify = justify;
        self.justify_shift = justify_shift;
        self
    }

    /// 这个 run 的 inline box 高。场景层从 `RunStyle::box_height()` 递过来。
    pub fn in_box(mut self, box_height: f32) -> Self {
        self.box_height = box_height;
        self
    }

    pub fn at(mut self, x: f32, baseline: f32) -> Self {
        self.x = x;
        self.baseline = baseline;
        self
    }

    /// 这一条 run 用哪根推进轴。竖排那一档必须由场景层显式给，默认是横排。
    pub fn on_flow(mut self, flow: WritingMode) -> Self {
        self.flow = flow;
        self
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = color;
        self
    }

    /// 装饰线。两个布尔直接来自 `RunStyle`，不在这层做取舍。
    pub fn decorate(mut self, underline: bool, line_through: bool, overline: bool) -> Self {
        self.underline = underline;
        self.line_through = line_through;
        self.overline = overline;
        self
    }

    /// 装饰线的形状与颜色。颜色 `None` = 跟字色（CSS 的 `currentColor`）。
    pub fn decoration(mut self, style: DecorationStyle, color: Option<Hsla>) -> Self {
        self.decoration_style = style;
        self.decoration_color = color;
        self
    }

    /// `text-shadow` 的图层表，直接来自 `RunStyle`（场景层从 `RowUnit` 递过来）。
    pub fn shadowed(mut self, shadows: Arc<[TextShadow]>) -> Self {
        self.text_shadows = shadows;
        self
    }

    /// `-webkit-text-stroke`：宽度与颜色直接来自 `RunStyle`。
    pub fn stroked(mut self, stroke: Option<TextStroke>) -> Self {
        self.text_stroke = stroke;
        self
    }

    /// `text-emphasis` 着重号：形状、颜色（`None` 跟字色）、位置。
    pub fn emphasis(
        mut self,
        style: EmphasisStyle,
        color: Option<Hsla>,
        position: EmphasisPosition,
    ) -> Self {
        self.emphasis = style;
        self.emphasis_color = color;
        self.emphasis_position = position;
        self
    }

    /// 盖上章内身份，让 shaping 表认得它（见 [`GlyphRun::key`]）。
    pub fn keyed(mut self, key: (u32, u32)) -> Self {
        self.key = Some(key);
        self
    }

    /// 一个字形该右推多少（px）。`char_index` 是它在**阅读序**里之前有几个字符，
    /// `spaces_before` 是之前的空格数 —— 字距按前者，两端对齐按摊法取前者或后者。
    /// 这一句与 `folio_core` 的 `Justify`、以及 `hit`/选区逐字一致。
    fn glyph_shift(&self, char_index: u32, spaces_before: u32) -> f32 {
        let gap = match self.justify {
            Some(j) => match j.mode {
                JustifyMode::Chars => char_index,
                JustifyMode::Spaces => spaces_before,
            },
            None => 0,
        };
        self.justify_shift
            + self.justify.map_or(0.0, |j| j.extra * gap as f32)
            + self.letter_spacing * char_index as f32
    }
}

/// 背景矩形 + 一批 run。视口内的可见行由调用方挑好再传进来
/// （没有组件层的虚拟列表，裁剪就在这儿做）。
///
/// 不带页面背景：那层底色归视图的容器 `div` —— 字形元素铺满版心，若由它背底色，
/// 它相对图片晚入树就会被 gpui 抬到图片之上，把封面那类整章的图盖成白页
/// （见 `view.rs` 绘制层级的那段注释）。
pub struct GlyphsElement {
    runs: Vec<GlyphRun>,
    /// 批注（M7 划线）。一屏里同时可以有几十条，画在选中高亮**之下**、字形之下。
    ///
    /// 与选中高亮分开两份：前者是读者留在书上的东西，一屏里同时可以有几十条；
    /// 后者是这一次挑中的那一段，还要长出把手。
    marks: Vec<Mark>,
    /// 压在**字形之上**的那几枚（当前只有「这段带笔记」的便签图标）：它要压在字的上面
    /// 才不会被紧跟着的后一个字盖住，而划线那一批必须压在字下（见上）。
    notes: Vec<Mark>,
    /// 选中件（M6）。空的高亮 = 这一屏没有选中。画法与命中都在 [`selection`]。
    selection: SelectionVisual,
    /// 会话的弱引用：paint 时回写内容边界与把手命中区、注册手势监听。
    /// `None` = 兜底那一行没有书，不参与选中。
    reader: Option<WeakEntity<ReaderSession>>,
    /// 这一份是**捕获层里的副本**，不是上屏那一份：`paint` 的耗时并进本帧那一份账，不另发
    /// 一条 perf 记录（见 `perf::log_capture_paint`）。
    capture: bool,
    /// 逐字形 CSS `overflow` 裁剪框要跟着纸面一起挪的位移（窗口坐标）。
    ///
    /// `Scene::build` 把裁剪框算在**静止纸面**上；跟手翻页那几帧整张纸由外层 `div` 平移，
    /// 字形跟着走而 mask 不跟着走，字一离开静止框就被裁掉。捕获副本不带这个位移 ——
    /// 纹理按静止坐标烘，捕获层自己再按 `CaptureLayer.dx` 摆。
    clip_shift: Point<Pixels>,
}

impl Element for GlyphsElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        // 铺满父容器：阅读栏就是整个窗口，滚动偏移在 paint 里做，不参与布局。
        let style = Style {
            size: size(
                Length::Definite(relative(1.)),
                Length::Definite(relative(1.)),
            ),
            ..Default::default()
        };
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        // 捕获层里的副本只在层里画。它和上屏那一份共用一套坐标、字色也一样，只要有一帧
        // 落进主场景，画面上就是同一页逐字重合地印了两遍（不是两页错位，是笔画发胖、边缘
        // 发虚）。壳（`body::CaptureLayer`）已经保证「切层与画子树同一趟」，这里再挡一道：
        // 哪天有人把副本挂在壳外面，也不至于叠字。
        if self.capture && window.capture_layer() == 0 {
            return;
        }
        let __paint = crate::ui::features::reader::model::perf::Timer::start();
        // 绘制层级（自下而上）：块级装饰（更早入树的兄弟）→ 批注痕迹 → 选中高亮 →
        // 字形 → 把手。痕迹与高亮都在字形之前画，字形之后再补就把字盖住了。
        // 传进来的矩形是元素局部坐标，要加元素在窗口里的原点；波浪那条同理。
        for mark in &self.marks {
            paint_mark(mark, bounds.origin, window);
        }
        selection::paint_highlights(&self.selection, bounds.origin, window);
        if let Some(reader) = self.reader.clone() {
            selection::register(&self.selection, &reader, bounds, window, cx);
        }
        // 字形整屏共用一个 layer：没有活动 layer 时每个 primitive 都要往 BoundsTree
        // 插一次，一屏上千字形就是上千次 R 树插入。zed 的 `paint_line` 同样包一层。
        //
        // 层级不变：layer 只吃 order（入 scene 的顺序仍在），所以高亮仍压在字下、把手仍
        // 压在字上 —— 它们是在这个 layer 之外画的。
        let __shape_ns = std::cell::Cell::new(0u64);
        let mut __glyphs = 0u32;
        // 同一帧里同一种 `Font` 只问一次「有没有真粗体面」：`resolve_font` 是
        // fontdb 的一次查询，不能每个字形都付。
        let mut synthetic_bold = HashMap::new();
        // 影子铺在层外。层里所有 primitive 共用一个 `order`，场景按 `(order, 图集 tile 号)`
        // 排序 —— 同层里影子与字谁先画取决于 tile 号。影子换到别的子像素档位后只要
        // tile 号更大，就会排到字之后，把笔画内部冲淡（细笔画看上去像单独变了色）。
        // 层外的 primitive 各自递增 `order`，天然落在这一层之下，与入队顺序一致。
        //
        // `run.clip` 来自静止纸面，纸在动时先按 `clip_shift` 挪到当前位置，再交给
        // `with_content_mask` 与窗口自己的 mask 取交。不挪的后果就是纸走、字走、裁剪框
        // 不走，文字在平移中整段消失（div 那一层早就按 `reader-paper-clip` 放开过）。
        let shifted_clip = |clip: Bounds<Pixels>| self.shifted_clip(clip);
        // 只有带影子的 run 付这笔钱（真书里就是标题那几行），其余 run 一次都不多插。
        // `overflow` 的裁剪框对影子同样成立：文字投影到框外也是溢出，不能只裁字形。
        for run in &self.runs {
            if run.text_shadows.is_empty() {
                continue;
            }
            let __t = crate::ui::features::reader::model::perf::Timer::start();
            if let Some(mask) = run.clip {
                let mask = shifted_clip(mask);
                window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                    paint_shadows(window, bounds.origin, run);
                });
            } else {
                paint_shadows(window, bounds.origin, run);
            }
            __shape_ns.set(__shape_ns.get() + __t.ns());
        }
        window.paint_layer(|window| {
            for run in &self.runs {
                let __t = crate::ui::features::reader::model::perf::Timer::start();
                let mut paint = |window: &mut Window| {
                    __glyphs += paint_run(window, bounds.origin, run, &mut synthetic_bold);
                };
                if let Some(mask) = run.clip {
                    let mask = shifted_clip(mask);
                    window.with_content_mask(Some(ContentMask { bounds: mask }), paint);
                } else {
                    paint(window);
                }
                __shape_ns.set(__shape_ns.get() + __t.ns());
            }
        });
        // 笔记图标压在字形**之上**：它落在划线末尾，紧跟着的可能就是下一行的字或
        // 行内下一个字，压在字下会被笔画盖掉一半。
        for note in &self.notes {
            paint_mark(note, bounds.origin, window);
        }
        if self.capture {
            // 副本那一趟并进本帧那一份账，不另发一条 `render_ns = 0` 的记录。
            crate::ui::features::reader::model::perf::log_capture_paint(
                __paint.ns(),
                __shape_ns.get(),
                __glyphs,
            );
        } else {
            crate::ui::features::reader::model::perf::log_paint(
                __paint.ns(),
                __shape_ns.get(),
                __glyphs,
            );
        }
        selection::paint_handles(&self.selection, bounds.origin, window);
    }
}

impl GlyphsElement {
    pub fn new() -> Self {
        Self {
            runs: Vec::new(),
            marks: Vec::new(),
            notes: Vec::new(),
            selection: SelectionVisual::default(),
            reader: None,
            capture: false,
            clip_shift: point(px(0.0), px(0.0)),
        }
    }

    /// 设置纸面相对静止坐标的位移。只有上屏那一份要挪：CSS `overflow` 的 mask 在
    /// `Scene::build` 里按静止页算，而这一帧整张纸由外层 `div` 平移。捕获副本留在
    /// 静止坐标里烘纹理，捕获层自己的位移由 `CaptureLayer.dx` 负责。
    pub(in crate::ui::features::reader) fn with_clip_shift(mut self, offset: (f32, f32)) -> Self {
        if !self.capture {
            self.clip_shift = point(px(offset.0), px(offset.1));
        }
        self
    }

    /// 添一条留在书上的痕迹。那块矩形已是它本身（实线与高亮带差的是高与透明度，
    /// 波浪差的是形状），坐标与 `runs` 同一套：元素局部，paint 里统一加元素原点。
    pub fn mark(&mut self, mark: Mark) {
        self.marks.push(mark);
    }

    /// 添一枚压在字形**之上**的痕迹（笔记图标）。与 [`Self::mark`] 同一套局部坐标。
    pub fn note(&mut self, mark: Mark) {
        self.notes.push(mark);
    }

    /// 这一屏的选中件。没有选中时传默认值即可（空高亮、无把手）。
    pub fn selection(mut self, selection: SelectionVisual) -> Self {
        self.selection = selection;
        self
    }

    /// 挂上会话：paint 时回写几何、注册手势。没有书（兜底那一行）不挂。
    pub fn reader(mut self, reader: Option<WeakEntity<ReaderSession>>) -> Self {
        self.reader = reader;
        self
    }

    pub fn extend(&mut self, runs: impl IntoIterator<Item = GlyphRun>) {
        self.runs.extend(runs);
    }

    /// 捕获层要的那一份副本：同一批 run 与痕迹，但**不带**选中件与会话句柄。
    ///
    /// 选中高亮与把手是这一次交互的临时物，烘进页纹理就跟着纸一起卷走了；`reader` 更不能带 ——
    /// `paint` 里那一句 `selection::register` 会给同一屏注册第二份手势监听。run 的克隆只是
    /// 几个标量加一次 `Arc<LineLayout>` 引用计数（见 [`GlyphRun`]），不重跑 shaping。
    pub(in crate::ui::features::reader) fn capture_copy(&self) -> Self {
        Self {
            runs: self.runs.clone(),
            marks: self.marks.clone(),
            notes: self.notes.clone(),
            selection: SelectionVisual::default(),
            reader: None,
            capture: true,
            clip_shift: point(px(0.0), px(0.0)),
        }
    }

    /// 绘制时逐字形 `overflow` mask 该用的那块矩形：把静止框按这一份的
    /// `clip_shift` 挪到纸面当前位置。测试钉这条式子（绘制场景 TestWindow 看不到），
    /// 生产路径里影子与字形都经它取 mask。
    pub(in crate::ui::features::reader) fn shifted_clip(
        &self,
        clip: Bounds<Pixels>,
    ) -> Bounds<Pixels> {
        Bounds::new(clip.origin + self.clip_shift, clip.size)
    }

    /// 这一份收了几条字形 run。给「捕获副本里到底有没有字」那一条门用：
    /// 纹理被记成「已烘」而里面只有纸色，屏上就是滑动时的白屏，元素在不在树里查不出来。
    pub(in crate::ui::features::reader) fn run_count(&self) -> usize {
        self.runs.len()
    }

    /// 标成「捕获层里的副本」。手写一份进层的内容时用（背面那一页不是从主场景克隆的，
    /// 它是另一页的字）。
    pub(in crate::ui::features::reader) fn capture(mut self) -> Self {
        self.capture = true;
        self
    }
}

impl Default for GlyphsElement {
    fn default() -> Self {
        Self::new()
    }
}

/// shaping 的唯一入口：一条 run → 一份几何。
///
/// 表未命中时才走这里，因此这一趟的开销与「屏幕上新出现的 run」成正比。
/// 走 `layout_line` 而不是 `shape_line`：后者要多造一份 `decoration_runs`（颜色、
/// 下划线、删除线各一格），而我们从不读它 —— 装饰线是 [`paint_run`] 自己画的。
/// `layout_line` 直接给回 `Arc<LineLayout>`，也正是 shaping 表要存的值。
///
/// `Metric::ShapeLineCalls` 数的是「shaping 表未命中一次」；表接上之后，
/// 滚回走过的地方这一格增量应当是 0。
pub(in crate::ui::features::reader) fn shape(window: &Window, run: &GlyphRun) -> Arc<LineLayout> {
    // gpui 的 `LineLayoutCache` 命中时确实不重 shaping，但它的键含整段文本 ——
    // **命中也要把文本哈希一遍**，而且只保两帧。这一格数的是走到 gpui 那层的次数。
    Metric::ShapeLineCalls.count();
    let __t_shape = crate::ui::features::reader::model::perf::Timer::start();
    let text_run = TextRun {
        len: run.text.len(),
        font: run.font.clone(),
        color: run.color,
        background_color: None,
        // 1px、按字色，与桌面端 gpui 的 `.underline()` / `.line_through()` 默认值同源。
        // 单条 run 进 `layout_line` 时这两格只参与「要不要切 font run」的判断，而只有一条
        // 就无从切起 —— 它们不影响回来的几何，留着是为了哪天传多条 run 时口径不漂。
        underline: run.underline.then_some(UnderlineStyle {
            thickness: px(1.),
            color: Some(run.decoration_color.unwrap_or(run.color)),
            wavy: run.decoration_style == DecorationStyle::Wavy,
        }),
        strikethrough: run.line_through.then_some(StrikethroughStyle {
            thickness: px(1.),
            color: Some(run.decoration_color.unwrap_or(run.color)),
        }),
    };
    let layout =
        window
            .text_system()
            .layout_line(run.text.as_ref(), px(run.font_size), &[text_run], None);
    crate::ui::features::reader::model::perf::add(|frame| frame.shape_only_ns += __t_shape.ns());
    layout
}

/// 把一条 run 画出来：几何取自 shaping 表（没有就当场 shape 一次），再逐字形
/// `paint_glyph`。
///
/// 走一遍这一条 run 的字形，按阅读序算好每个字的**物理位置**（相对元素原点），
/// 对每个「折页之后还留着」的字调用 `emit`，返回画了几个字。
///
/// 抽成函数的唯一理由：`text-shadow` 要在正文字之前把**整条 run** 铺一遍影子，而两趟
/// 必须用同一句逐字位移 —— 字距、两端对齐、RTL 的字符计数都在这句里。抄两遍迟早漂，
/// 而漂的表现是影子与字错开一两像素，比没有影子更难查。
fn for_each_glyph(
    run: &GlyphRun,
    shaped: &LineLayout,
    mut emit: impl FnMut(f32, f32, &gpui_kit::ShapedRun, &gpui_kit::ShapedGlyph),
) -> u32 {
    let flow = run.flow;
    let (run_inline, run_cross) = flow.project(run.x, run.baseline);
    // 字距 / 两端对齐的右推：按字形在**阅读序**里的字符序号逐字累加。LTR 下字形的
    // `index` 在视觉序里递增，走一遍即可；RTL 下它在视觉序里递减（一期不做字距/对齐的
    // RTL 精确分布），跳过右推即可 —— 与 `hit`/选区的口径一致。
    let first_two: Vec<usize> = shaped
        .runs
        .iter()
        .flat_map(|r| r.glyphs.iter())
        .take(2)
        .map(|g| g.index)
        .collect();
    let rtl = first_two.len() == 2 && first_two[1] < first_two[0];
    let mut char_index = 0u32;
    let mut spaces_before = 0u32;
    let mut prev_index = 0usize;
    let mut kept = 0u32;
    // 中西文边界间隙的累计（px）：shaping 的字形位置里没有这些间隙，与字距同一套
    // 右推补回（宽度表把它们记在边界前一个字符上，`gap_px` 是「当前字形左缘之前
    // 已累计的那部分」，每跨过一个边界加一份）。
    let mut gap_px = 0.0f32;
    let mut prev_ch: Option<char> = None;
    for shaped_run in &shaped.runs {
        for glyph in &shaped_run.glyphs {
            let shift = if rtl {
                0.0
            } else {
                if glyph.index >= prev_index
                    && let Some(between) = run.text.get(prev_index..glyph.index)
                {
                    for ch in between.chars() {
                        char_index += 1;
                        if ch == ' ' {
                            spaces_before += 1;
                        }
                        if let Some(pc) = prev_ch {
                            gap_px += cjk_latin_gap(pc, ch, run.font_size);
                        }
                        prev_ch = Some(ch);
                    }
                    prev_index = glyph.index;
                }
                // 这个字形自己的字符：它与前一字符之间的间隙右推的正是**这个**字形。
                if let Some(gch) = run.text.get(glyph.index..).and_then(|s| s.chars().next()) {
                    if let Some(pc) = prev_ch {
                        gap_px += cjk_latin_gap(pc, gch, run.font_size);
                    }
                    prev_ch = Some(gch);
                }
                run.glyph_shift(char_index, spaces_before) + gap_px
            };
            // 折页：按这个字的**平面位置**判它还在不在这一张纸上。用的是元素局部坐标
            // （`run.x` / `run.baseline` 那一套），与 `view.rs` 摆折面同一条折线、同一把尺。
            // shaping 报的两个数永远是「沿字走了多少」与「离基线多远」—— 竖排不重做
            // shaping，所以这里只是把它们经同一处投影折成物理位移。
            let (dx, dy) = flow.project_delta(
                f32::from(glyph.position.x) + shift,
                f32::from(glyph.position.y),
            );
            let x = run_inline + dx;
            let y = run_cross + dy;
            if !run.keeps(x, y) {
                continue;
            }
            kept += 1;
            emit(x, y, shaped_run, glyph);
        }
    }
    kept
}

fn paint_run(
    window: &mut Window,
    origin: Point<Pixels>,
    run: &GlyphRun,
    synthetic_bold: &mut HashMap<Font, bool>,
) -> u32 {
    if run.text.is_empty() {
        return 0;
    }
    let font_size = px(run.font_size);
    let shaped = match &run.shaped {
        Some(layout) => layout.clone(),
        None => shape(window, run),
    };
    let origin = transformed_origin(origin, run, &shaped);
    let ink = run.color.opacity(run.opacity);

    let baseline_x = origin.x + px(run.x);
    let baseline_y = origin.y + px(run.baseline);
    // 上面那一对是**横排那一档**的读法，只有画装饰线那条老路还在用。
    // 竖排走下面这一对：`run.x` / `run.baseline` 是两个轴中性的纯量（沿字的起点、
    // 基线在侧轴上的位置），经 `project` 才知道各落在物理的哪根轴上。
    let flow = run.flow;
    let (run_inline, run_cross) = flow.project(run.x, run.baseline);
    let embolden = bold::needs_synthetic_bold(window, &run.font, synthetic_bold);
    let mode = rendering_mode(run.font_smoothing);
    let stroke = run.text_stroke.map(|s| {
        (
            crate::ui::foundation::style::run_color(s.color, run.color).opacity(run.opacity),
            px(s.width),
        )
    });
    let __t_glyph = crate::ui::features::reader::model::perf::Timer::start();
    let glyphs = for_each_glyph(run, &shaped, |x, y, shaped_run, glyph| {
        let at = point(origin.x + px(x), origin.y + px(y));
        // 单个字形画不出去（缺字形、图集满）不该让整帧失败：与 gpui 自己的
        // `paint_line` 一致，忽略即可。
        let _ = match stroke {
            Some((stroke_color, stroke_width)) => window.paint_glyph_with_stroke(
                at,
                shaped_run.font_id,
                glyph.id,
                font_size,
                ink,
                mode,
                stroke_color,
                stroke_width,
            ),
            None => {
                window.paint_glyph_with_mode(at, shaped_run.font_id, glyph.id, font_size, ink, mode)
            }
        };
        if embolden {
            // 没有粗体面时的假粗：同一字形再压一遍，水平错开 0.5px。
            // 只动绘制，不动 shaping / 行宽，所以不会因为「加粗」触发重排。
            let _ = window.paint_glyph_with_mode(
                point(at.x + px(0.5), at.y),
                shaped_run.font_id,
                glyph.id,
                font_size,
                ink,
                mode,
            );
        }
    });
    crate::ui::features::reader::model::perf::add(|frame| frame.glyph_ns += __t_glyph.ns());
    // 装饰线自己画：glyph 循环只读字形，少这一段就是「解析了却没人画」。
    // 整条 run 一种样式，宽度用 `shaped.width`（画出来的那份），不用布局给的 run 宽：
    // 后者含 `word-spacing` 一类的富余，线会伸到字后面去。
    //
    // 被折线裁到的这一张这一帧不画装饰线：字按逐点判据收了，线的起止却没有对应的收法
    // （它是一整条 run 一个矩形，而折线是斜的），伸到折线外面会比缺一根线更难看。
    // 280ms 之内的事，且只影响带装饰线的那些 run。
    if (run.underline || run.line_through || run.overline)
        && run.cut.is_none()
        && flow.is_vertical()
    {
        // 竖排：线是**竖**的，而 `paint_underline` / `paint_strikethrough` 只会画
        // `size(width, thickness)` 的横矩形（`gpui-pre/window.rs:4846-4892`），
        // 所以这里自己走 `paint_quad`。
        // 「离基线多远」仍按横排那一份式子算：把基线喂 0，拿回来的就是纯深度；
        // 深度与长度都经同一处投影换成物理的 x / y —— `vertical-rl` 的正深度往**左**。
        //
        // 竖排只画实线：波浪/点/虚线的切段依赖横排推进轴，这里不另立斜向几何。
        let (u, s) = decoration_y(px(0.0), px(run.box_height), shaped.ascent, shaped.descent);
        let o = overline_y(px(0.0), px(run.box_height), shaped.ascent, shaped.descent);
        let width = shaped.width;
        let color = run
            .decoration_color
            .map_or(ink, |color| color.opacity(run.opacity));
        for (on, depth) in [
            (run.underline, f32::from(u)),
            (run.line_through, f32::from(s)),
            (run.overline, f32::from(o)),
        ] {
            if !on {
                continue;
            }
            let (dx, dy) = flow.project_delta(0.0, depth);
            let (lx, lt) = flow.project(f32::from(width), 1.0);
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
    } else if (run.underline || run.line_through || run.overline) && run.cut.is_none() {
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
        let width = shaped.width;
        let color = run
            .decoration_color
            .map_or(ink, |color| color.opacity(run.opacity));
        if run.underline {
            paint_rule(
                window,
                point(baseline_x, underline_y),
                width,
                color,
                run.decoration_style,
                true,
            );
        }
        if run.line_through {
            paint_rule(
                window,
                point(baseline_x, strikethrough_y),
                width,
                color,
                run.decoration_style,
                false,
            );
        }
        if run.overline {
            paint_rule(
                window,
                point(baseline_x, overline_y),
                width,
                color,
                run.decoration_style,
                false,
            );
        }
    }
    // 着重号：画完字之后逐字点/圈。
    if run.emphasis != EmphasisStyle::None && run.cut.is_none() {
        paint_emphasis(window, origin, run, &shaped);
    }
    glyphs
}

#[cfg(test)]
mod tests {
    //! 装饰线的纵向落点。gpui 的 `TestWindow` 不暴露绘制场景（M5 重构时就
    //! 因此把「下划线该画出来」退成真机冒烟），所以这里钉的是**那条式子**；
    //! 「`paint_run` 真的调了它」仍然只有真机能证。
    //!
    //! 点名导入而不是 `use super::*`：`gpui_kit` 转出整个 `gpui`，里面有个叫 `test` 的属性宏，
    //! glob 会让 `#[test]` 递归展开成它。
    use super::bold::wants_synthetic_bold_when;
    use super::decorations::shadow_copies;
    use super::{
        GlyphRun, GlyphsElement, decoration_y,
        marks::{WAVE_LENGTH, wave_half_waves},
        overline_y,
    };
    use folio_core::content::format::css::computed::TextShadow;
    use gpui_kit::{Bounds, Font, FontWeight, Pixels, SharedString, point, px, size};

    /// 跟手平移时逐字形 `overflow` 裁剪框要跟着纸走。`Scene::build` 算的是静止页坐标，
    /// 纸由外层 `div` 平移；mask 留在原地就会把移出去的字整段裁掉。
    #[test]
    fn the_overflow_mask_follows_the_moving_paper() {
        let clip = Bounds::new(point(px(30.0), px(40.0)), size(px(120.0), px(18.0)));
        let moved = GlyphsElement::new().with_clip_shift((-48.5, 12.0));
        assert_eq!(
            moved.shifted_clip(clip).origin,
            point(px(-18.5), px(52.0)),
            "mask 得和纸一起走，不然平移时文字消失"
        );
        assert_eq!(moved.shifted_clip(clip).size, clip.size, "只挪框，不改大小");

        let still = GlyphsElement::new();
        assert_eq!(still.shifted_clip(clip).origin, clip.origin, "静止页不能挪");
    }

    /// 捕获副本按静止坐标烘进纹理，平移由 `CaptureLayer.dx` 负责，不能把这一帧
    /// 的位移再烘一次，否则翻页纹理里的字会偏。
    #[test]
    fn a_capture_copy_keeps_its_masks_still() {
        let clip = Bounds::new(point(px(30.0), px(40.0)), size(px(120.0), px(18.0)));
        let run =
            GlyphRun::new(SharedString::from("字"), Font::default(), 16.0).clipped_to(Some(clip));
        let source = {
            let mut element = GlyphsElement::new().with_clip_shift((40.0, -8.0));
            element.extend([run]);
            element
        };
        let copy = source.capture_copy().with_clip_shift((40.0, -8.0));
        assert_eq!(
            copy.shifted_clip(clip).origin,
            clip.origin,
            "捕获副本的 mask 不能跟着纸走"
        );
        assert_eq!(
            source.shifted_clip(clip).origin,
            point(px(70.0), px(32.0)),
            "上屏那一份仍要跟着纸走"
        );
    }

    /// 波浪线的分段：永远是**偶数个半波**（整波），于是每条划线都起于中线、终于中线。
    ///
    /// 把 `* 2` 那一步去掉（改成按半波数取整）这条红在「奇数」那一格 —— 症状是屏上一排
    /// 划线的右端一半收在上、一半收在下，那是锯齿不齐最容易被看见的一种。
    #[test]
    fn the_wave_always_lands_on_a_whole_wave() {
        assert_eq!(wave_half_waves(0.0), 0, "没有宽就没有线");
        assert_eq!(wave_half_waves(0.5), 0, "窄到一像素以下不值得画");
        assert_eq!(wave_half_waves(1.0), 2, "短到一个字也给一整波，不给半个");
        assert_eq!(wave_half_waves(WAVE_LENGTH), 2, "刚好一个波长 = 两个半波");
        assert_eq!(wave_half_waves(WAVE_LENGTH * 3.0), 6);
        for width in [8.0, 23.0, 77.0, 340.0, 1200.0] {
            let halves = wave_half_waves(width);
            assert!(
                halves.is_multiple_of(2) && halves >= 2,
                "{width} 排了 {halves} 个半波，收口不在中线上"
            );
            // 每一段等长 ⇒ 实际波长与标准档的偏离不超过半波一半（`round` 的最大误差）。
            let stretched = width / (halves / 2) as f32;
            assert!(
                (stretched - WAVE_LENGTH).abs() <= WAVE_LENGTH * 0.5,
                "{width} 被拉成波长 {stretched}，离标准 {WAVE_LENGTH} 太远"
            );
        }
    }

    fn y(box_height: f32, ascent: f32, descent: f32) -> (Pixels, Pixels) {
        // 基线摆在 100 处即可：两条线都是相对它算的，绝对值不影响比对。
        decoration_y(px(100.), px(box_height), px(ascent), px(descent))
    }

    /// 下划线用 gpui **自己那个公开函数**比一遍，而不是抄一个「基线下 2px」。
    /// 系数（`UNDERLINE_DESCENT_OFFSET_FACTOR`）哪天变了，这条会红——真机上它的症状是
    /// 「线与字之间的缝跟着字号涨缩」，而那要跑很久才看得出来。
    ///
    /// 比的是**差**而不是 `==`：两边都是 f32 的加减乘，只是次序不同（实测同一组数差
    /// `0.000004px`），而 1/100 px 远在任何设备的像素网格之下——拿精确相等当门，
    /// 钉住的会是编译器的折叠顺序，不是几何。
    #[test]
    fn the_underline_follows_gpui_own_offset() {
        for (height, ascent, descent) in [
            (24.0f32, 16.0f32, 4.0f32),
            (40.0, 16.0, 4.0),
            (17.0, 14.0, 3.0),
        ] {
            let padding_top = (height - ascent - descent) / 2.;
            let top = px(100.) - (px(padding_top) + px(ascent));
            let expected = top + gpui_kit::underline_y_offset(px(height), px(ascent), px(descent));
            let got = y(height, ascent, descent).0;
            assert!(
                (f32::from(got) - f32::from(expected)).abs() < 0.01,
                "盒高 {height} / ascent {ascent} / descent {descent}：{got:?} vs {expected:?}"
            );
        }
    }

    /// 上划线落在盒顶与基线之间，字号涨缩时跟着走；与下划线相对各自那一端等距。
    #[test]
    fn the_overline_sits_inside_the_glyph_body() {
        for (height, ascent, descent) in [(24.0, 16.0, 4.0), (40.0, 16.0, 4.0), (18.0, 12.0, 3.0)] {
            let padding_top = (height - ascent - descent) / 2.0;
            let top = px(100.0 - padding_top - ascent);
            let over = overline_y(px(100.0), px(height), px(ascent), px(descent));
            let (under, _) = decoration_y(px(100.0), px(height), px(ascent), px(descent));
            assert!(over > top, "上划线不该跑到字形盒顶之外");
            assert!(over < px(100.0), "上划线不该退到基线之下");
            assert!(
                ((f32::from(over) - f32::from(top)) - ascent * 0.382).abs() < 0.01,
                "上划线应按 ascent 的对称系数走：over={over:?} top={top:?} ascent={ascent}"
            );
            assert!(under > over, "下划线仍该在上划线之下");
        }
    }

    /// 删除线落在**字形身体里**：基线之上、盒顶之下。两条都从 gpui 的式子抄，
    /// 所以这个区间是无条件的 —— 一旦哪天自己改了数，它就先出界。
    #[test]
    fn synthetic_bold_only_when_bold_is_requested_and_the_face_is_the_same() {
        let normal = Font::default();
        let bold = Font {
            weight: FontWeight::from(700.0),
            ..Font::default()
        };
        assert!(!wants_synthetic_bold_when(&normal, true));
        assert!(
            !wants_synthetic_bold_when(&bold, false),
            "有真粗体面时不叠印"
        );
        assert!(wants_synthetic_bold_when(&bold, true));
        let semibold = Font {
            weight: FontWeight::from(600.0),
            ..Font::default()
        };
        assert!(wants_synthetic_bold_when(&semibold, true));
    }

    #[test]
    fn the_strikethrough_sits_inside_the_glyph_body() {
        let (underline, strikethrough) = y(24.0, 16.0, 4.0);
        assert!(
            strikethrough < px(100.) && strikethrough > px(100.) - px(16.0),
            "删除线该压在基线之上、字形上半身里，实际 {strikethrough:?}"
        );
        assert!(
            underline > px(100.),
            "下划线该在基线之下，实际 {underline:?}"
        );
    }

    /// 硬边影子只画一份；模糊半径摊成「中心 + 四份对角」，半径封顶 3px。
    ///
    /// 这不是真的高斯：gpui 只有纯色四边形与字形两条绘制原语，没有模糊。真书里这个值
    /// 普遍是 1px（《哈利·波特》13 条规则全是 1），对角副本在这个尺寸下看不出区别；
    /// 封顶是给「作者写了 20px」兜底 —— 不封会变成一份画几十遍的帧。
    #[test]
    fn shadow_copies_are_one_hard_copy_or_a_capped_diagonal_ring() {
        let hard = TextShadow {
            dx: 1.0,
            dy: 2.0,
            blur: 0.0,
            color: None,
        };
        assert_eq!(shadow_copies(hard), vec![(1.0, 2.0, 1.0)]);

        let soft = TextShadow {
            dx: 0.0,
            dy: 1.0,
            blur: 2.0,
            color: None,
        };
        let copies = shadow_copies(soft);
        assert_eq!(copies.len(), 5, "中心一份 + 四份对角，封顶 5 份");
        assert_eq!(copies[0], (0.0, 1.0, 0.6), "中心那份按 0.6 的不透明度叠");
        let mut diag: Vec<(f32, f32)> = copies[1..].iter().map(|(x, y, _)| (*x, *y)).collect();
        diag.sort_by(|a, b| a.partial_cmp(b).unwrap());
        // blur = 2 → r = 1px，四份落在 (0,1) 的四个对角上。
        assert_eq!(
            diag,
            vec![(-1.0, 0.0), (-1.0, 2.0), (1.0, 0.0), (1.0, 2.0)],
            "四份对角副本"
        );

        let huge = TextShadow {
            dx: 0.0,
            dy: 0.0,
            blur: 40.0,
            color: None,
        };
        let capped = shadow_copies(huge);
        assert_eq!(capped.len(), 5);
        assert!(
            capped[1..]
                .iter()
                .all(|(x, y, _)| x.abs() == 3.0 && y.abs() == 3.0),
            "半径封顶 3px，实际 {capped:?}"
        );
    }
}
