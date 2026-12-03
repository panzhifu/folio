//! 字体标识与 run 样式：`FontKey`、`RunStyle`、按值去重的 `StyleArena`。
//!
//! 从 `layout` 主模块切出来只为了一个文件能一次读完；跨文件的条目用
//! `pub(super)`，即**只对 `layout` 内部开放**，不属于对外公开面。

use std::sync::Arc;

use super::ports::Measure;
use folio_format::css::computed::{
    Color, ComputedStyle, DecorationStyle, EmphasisPosition, EmphasisStyle, FontSmoothing,
    FontStretch, FontVariantCaps, TextCombine, TextShadow, TextStroke, TextTransform, Transform,
    Visibility, WritingMode,
};

fn hash_length<H: std::hash::Hasher>(length: folio_format::css::computed::Length, state: &mut H) {
    use std::hash::Hash;
    match length {
        folio_format::css::computed::Length::Px(v) => {
            0u8.hash(state);
            v.to_bits().hash(state);
        }
        folio_format::css::computed::Length::Percent(v) => {
            1u8.hash(state);
            v.to_bits().hash(state);
        }
        folio_format::css::computed::Length::Ch(units, fallback) => {
            3u8.hash(state);
            units.to_bits().hash(state);
            fallback.to_bits().hash(state);
        }
        folio_format::css::computed::Length::Auto => 2u8.hash(state),
    }
}

/// 一次度量需要的最小字体描述。`family == "monospace"` 是泛族名，
/// 由 `Measure` 的实现决定它对应哪个真实 family。
///
/// `Hash` 是为了绘制路径那份 [`FontKey`] → `Font` 缓存：正文里同一条 run 样式
/// 一帧会被问到几百次，而 `gpui_font` 每次都要拿候选链去设备字体表里线性扫。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct FontKey {
    pub family: String,
    /// 作者的完整候选链，按他的优先级排。空 = 只有 `family` 那一个
    /// （UA 表那些直接写 `style.font_family` 的地方因此不用跟着改）。
    /// 逐个试「这台设备到底装了哪一个」只能由平台层做，它才看得见注册表。
    pub families: Vec<String>,
    pub weight: u16,
    pub italic: bool,
    /// `font-stretch` 字面宽度档；进键保证量宽与绘制同源。
    pub stretch: FontStretch,
    /// `font-stretch` 的原始百分比（f32 bits）；可变字体按此坐标 shaping/光栅。
    pub width: Option<u32>,
    /// `font-kerning` / `font-feature-settings` / `text-rendering` 折成的 OpenType
    /// 特性表。进键是因为它会改 shaping 的**前进量**：量宽与绘制必须拿同一份，
    /// 否则断行按 A 算、屏上按 B 画。
    pub features: Arc<[(String, u32)]>,
}

impl FontKey {
    pub fn of(style: &ComputedStyle) -> Self {
        Self {
            family: style.font_family.clone(),
            families: style.font_families.clone(),
            weight: style.font_weight,
            italic: style.font_italic,
            stretch: style.font_stretch,
            width: style.font_width,
            features: style.shaping_features().into(),
        }
    }

    /// 候选链，至少含 `family` 本身。
    pub fn candidates(&self) -> &[String] {
        if self.families.is_empty() {
            std::slice::from_ref(&self.family)
        } else {
            &self.families
        }
    }
}

/// 一个行内 run 的绘制属性。从 `ComputedStyle` 里挑出排版层真正要用的那几项，
/// 这样 `LineRun` 不必背着整份样式表。
///
/// 实现了 `Hash` + `Eq` 供 [`StyleArena`] 去重：同一章里成百上千个 run 的样式
/// 其实只有几种（正文、粗体、斜体、标题…），按值去重后每个 piece 只存一个
/// `StyleRef`，不再是每个 piece 一份 `Rc<RunStyle>`。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunStyle {
    /// 字体描述，**用 `Arc` 包着**。
    ///
    /// 这是 `RunStyle` 里唯一带分配的两个字段（`String` + `Vec<String>`）的所在，
    /// 而每行每个 run 都要 clone 一份 `RunStyle` 进 `LineRun`（一章一万多次）。
    /// 包一层 `Arc` 之后 clone 只是一次引用计数，不再每次都深拷贝字体家族链。
    pub font: Arc<FontKey>,
    pub font_size: f32,
    /// 倍数，不是像素。
    pub line_height: f32,
    /// `font-variant` 的 caps 档。文本在收集阶段已经换成 uppercase、字号按档位缩放；
    /// 这一格留着是给绘制与命中的旁路读。原文仍在 DOM 里，选区与复制不受影响。
    pub font_variant_caps: FontVariantCaps,
    pub color: Option<Color>,
    /// 每个空格之后额外加的宽度（px），来自 CSS 的 `word-spacing`。
    pub word_spacing: f32,
    /// 每个字符之后额外加的宽度（px），来自 CSS 的 `letter-spacing`。形状与 `word_spacing`
    /// 一样（都叠在两个字符之间），差别只在**叠在每个字符**还是只叠在空格上。
    /// 宽度表（`wrap::Collector::push_widths`）与这里的 `advance` 必须同源。
    pub letter_spacing: f32,
    /// 基线偏移，px，正数往上。来自 `vertical-align`，绘制层把它从行的基线里减掉。
    pub baseline_shift: f32,
    /// `text-decoration` 的三条线。装饰线**不计入行盒高**（CSS 也是这样），
    /// 所以排版层只负责把它带到 run 上。
    pub underline: bool,
    pub line_through: bool,
    pub overline: bool,
    /// `text-decoration-style`：实线、双线、点线、虚线、波浪线。只作用在两条装饰线上。
    pub decoration_style: DecorationStyle,
    /// `text-decoration-color`。`None` = 跟字色（CSS 的 `currentColor`）。
    pub decoration_color: Option<Color>,
    /// `text-decoration-thickness`：线宽（px）。`None` = 绘制层默认 1px。
    pub decoration_thickness: Option<f32>,
    /// `text-underline-offset`：下划线相对默认落点的偏移（px，正数向下）。
    pub decoration_underline_offset: Option<f32>,
    /// 这一段在不在一条链接里（[`ComputedStyle::link`]）。作者没写 `color` 时，绘制层拿它
    /// 换**当前主题**的链接色；作者写了就照作者的走。
    pub link: bool,
    /// `text-shadow` 的图层表，按 CSS 书写顺序。空表是常态。
    ///
    /// 共享一份 `Arc<[TextShadow]>` 而不是 `Vec`：`RunStyle` 每行每个 run 都要 clone 进
    /// `LineRun`（一章一万多次），有影子的 run 是极少数，空表克隆只加一次引用计数。
    pub text_shadows: Arc<[TextShadow]>,
    /// `-webkit-text-stroke` 的描边宽度与颜色。`None` = 不画描边。
    pub text_stroke: Option<TextStroke>,
    /// `text-emphasis` 着重号形状、颜色与位置（2026-11-23）。`None` 形状 = 不画。
    /// 绘制层在每个非空白字形旁画一个小圆点（实心/空心），位置由 `emphasis_position` 定。
    pub emphasis: EmphasisStyle,
    pub emphasis_color: Option<Color>,
    pub emphasis_position: EmphasisPosition,
    /// `visibility: hidden|collapse`：继续占位（进不了排版那一刀），但绘制时整片跳过。
    /// 继承下来的值已在 `ComputedStyle` 里折好，所以子级显式 `visible` 能盖掉祖先的 hidden。
    pub hidden: bool,
    /// `text-transform`：收集文本时按它换字符（只换字节长度不变的）。
    pub text_transform: TextTransform,
    /// `-webkit-font-smoothing`：逐 run 的字形抗锯齿档。
    pub font_smoothing: FontSmoothing,
    /// `opacity`：逐 run 的字色 alpha 系数（组透明度按 run 近似）。
    pub opacity: f32,
    /// `transform`：只改绘制几何，不改断行与命中。
    pub transform: Option<Transform>,
    /// 竖排数字并格（横排折成 `None`）。
    pub text_combine: TextCombine,
    pub vertical_lr: bool,
    /// 竖排 `text-orientation: sideways` 的逐字形旋转角（弧度）；其余为 None。
    /// 只转墨迹，不改 advance / 命中；角度口径与 `WritingMode::project_delta` 同源。
    pub rotate_glyph: Option<f32>,
}

impl std::hash::Hash for RunStyle {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        // f32 字段按位 hash：`to_bits` 保证 NaN/±0 的语义稳定，
        // 而样式值来自层叠结果、不会是 NaN（分母已在计算处兜底）。
        self.font.hash(state);
        self.font_size.to_bits().hash(state);
        self.font_variant_caps.hash(state);
        self.line_height.to_bits().hash(state);
        self.color.hash(state);
        self.word_spacing.to_bits().hash(state);
        self.letter_spacing.to_bits().hash(state);
        self.baseline_shift.to_bits().hash(state);
        self.underline.hash(state);
        self.line_through.hash(state);
        self.overline.hash(state);
        (self.decoration_style as u8).hash(state);
        self.decoration_color.hash(state);
        self.decoration_thickness.map(f32::to_bits).hash(state);
        self.decoration_underline_offset
            .map(f32::to_bits)
            .hash(state);
        self.link.hash(state);
        // 影子表：条数 + 逐条按值（`TextShadow` 自己实现了 Hash，f32 走 `to_bits`）。
        self.text_shadows.len().hash(state);
        for shadow in self.text_shadows.iter() {
            shadow.hash(state);
        }
        self.text_stroke.hash(state);
        (self.emphasis as u8).hash(state);
        self.emphasis_color.hash(state);
        (self.emphasis_position as u8).hash(state);
        self.hidden.hash(state);
        (self.text_transform as u8).hash(state);
        (self.font_smoothing as u8).hash(state);
        self.opacity.to_bits().hash(state);
        // Transform 只有两个变体，逐项按位 hash。
        match self.transform {
            Some(Transform::Translate(x, y)) => {
                0u8.hash(state);
                hash_length(x, state);
                hash_length(y, state);
            }
            Some(Transform::Scale(x, y)) => {
                1u8.hash(state);
                x.to_bits().hash(state);
                y.to_bits().hash(state);
            }
            None => 2u8.hash(state),
        }
        self.text_combine.hash(state);
        self.vertical_lr.hash(state);
        self.rotate_glyph.map(f32::to_bits).hash(state);
    }
}

impl Eq for RunStyle {}

/// 样式在 [`StyleArena`] 里的下标。
///
/// 用 `u32` 而不是 `usize`：一个段落里的样式种类是个位数，`usize` 省下的几个字节
/// 换不来什么，而 `Piece` 是热路径上的结构。`u32::MAX` 留给「没有样式」。
pub type StyleRef = u32;

/// 一章里所有用到的 run 样式，按值去重。
///
/// 对应 KOReader 的 CSS 样式索引（`lvtinydom.cpp` 里样式按 ref 存，不复制）。
/// 为什么值得做：一章几千个文本片段，每个都带一份 `Rc<RunStyle>`（内含候选字体链
/// `Vec<String>`）时，堆分配与 `Rc` 计数操作是排版的热点之一；去重之后一份样式只
/// 建一次，片段只存 4 字节下标。
#[derive(Default)]
pub struct StyleArena {
    styles: Vec<RunStyle>,
    /// 值 → 下标。`RunStyle` 实现了 `Hash` + `Eq`（f32 按位比）。
    index: std::collections::HashMap<RunStyle, StyleRef>,
}

impl StyleArena {
    pub fn new() -> Self {
        Self::default()
    }

    /// 把一份样式收进表里，返回它的下标。同一份样式重复 intern 只占一格。
    pub fn intern(&mut self, style: RunStyle) -> StyleRef {
        if let Some(&existing) = self.index.get(&style) {
            return existing;
        }
        let id = self.styles.len() as StyleRef;
        self.styles.push(style.clone());
        self.index.insert(style, id);
        id
    }

    /// 按下标取样式。
    pub fn get(&self, id: StyleRef) -> Option<&RunStyle> {
        self.styles.get(id as usize)
    }

    /// 表里一共几种样式。测试与日志用。
    pub fn len(&self) -> usize {
        self.styles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.styles.is_empty()
    }

    /// 全部样式，按 intern 顺序。
    pub fn iter(&self) -> impl Iterator<Item = (StyleRef, &RunStyle)> {
        self.styles
            .iter()
            .enumerate()
            .map(|(id, style)| (id as StyleRef, style))
    }
}

impl RunStyle {
    pub fn new(style: &ComputedStyle) -> Self {
        Self {
            font: Arc::new(FontKey::of(style)),
            font_size: style.font_size,
            font_variant_caps: style.font_variant_caps,
            line_height: style.line_height,
            color: style.color,
            word_spacing: style.word_spacing.max(0.0),
            // 字距**不夹下限**：`letter-spacing` 允许负值（收紧），绘制与折行对负字距同样成立。
            letter_spacing: style.letter_spacing,
            baseline_shift: style.baseline_shift,
            underline: style.underline,
            line_through: style.line_through,
            overline: style.overline,
            decoration_style: style.decoration_style,
            decoration_color: style.decoration_color,
            decoration_thickness: style.decoration_thickness,
            decoration_underline_offset: style.decoration_underline_offset,
            link: style.link,
            text_shadows: style.text_shadows.clone(),
            text_stroke: style.text_stroke,
            emphasis: style.text_emphasis,
            emphasis_color: style.text_emphasis_color,
            emphasis_position: style.text_emphasis_position,
            hidden: matches!(style.visibility, Visibility::Hidden | Visibility::Collapse),
            text_transform: style.text_transform,
            font_smoothing: style.font_smoothing,
            opacity: style.paint_opacity,
            transform: style.transform,
            text_combine: if style.writing_mode.is_vertical() {
                style.text_combine
            } else {
                TextCombine::None
            },
            vertical_lr: style.writing_mode == WritingMode::VerticalLr,
            rotate_glyph: if style.writing_mode.is_vertical()
                && style.text_orientation == folio_format::css::computed::TextOrientation::Sideways
            {
                Some(if style.writing_mode == WritingMode::VerticalRl {
                    std::f32::consts::FRAC_PI_2
                } else {
                    -std::f32::consts::FRAC_PI_2
                })
            } else {
                None
            },
        }
    }

    /// 该 run 的 inline box 高度。
    pub fn box_height(&self) -> f32 {
        (self.font_size * self.line_height).max(1.0)
    }

    /// 一个字符的前进量。`letter-spacing` 叠在**每个**字符之后，`word-spacing` 叠在空格上
    /// —— CSS 里 `word-spacing` 加在 word separator 之后，而我们的折行就是按字符累加的，
    /// 所以两处（折行与重算已用宽）都走这一个函数，不会出现「折行算得下、画出来超出」的错位。
    /// 宽度表（`wrap::Collector::push_widths`）里那份累加必须与这里逐字一致。
    pub fn advance(&self, measure: &dyn Measure, ch: char) -> f32 {
        let base = measure.char_width(ch, &self.font, self.font_size);
        let mut w = base + self.letter_spacing;
        if ch == ' ' {
            w += self.word_spacing;
        }
        w
    }
}

/// 中西文自动间距：CJ（汉字/假名）与西文字母、数字**直接相邻**时，在两者之间插入
/// 0.25em 的间隙。量与相邻性规则照抄 Typst 的 `cjk-latin-spacing: auto`
/// （`reference/typst/crates/typst-layout/src/inline/prepare.rs::add_cjk_latin_spacing`），
/// 口径出处是 clreq §3.2.2（横排混排）。
///
/// 规则（与 Typst 逐条对齐）：
/// - CJ 侧只认汉字与假名（**不含谚文** —— 韩文有空格分词，不需要帮它隔开）；
/// - 西文侧认拉丁/希腊/西里尔字母、ASCII 数字与 `#$%&`；
/// - 中间隔着空白（折叠后的空格）就不插 —— 空白自己已经是分隔；
/// - CJ 标点不算 CJ —— `，` 紧挨西文时不插（标点字幅的处理归挤压那一刀）。
///
/// 间隙记在**边界前一个字符**的宽度表项上（`wrap::Collector::push_widths`）。两个方向
/// 的可见结果都是「西文与 CJ 之间多出一段」：CJ→西文时前一个恰是 CJ，与 Typst 把间隙
/// 记在 CJ 字形的 advance 上同位；西文→CJ 时前一个是西文，与 Typst 记在 CJ 字形的
/// advance+offset 视觉等价。下游四处同源：断行与行宽直接读宽度表；命中（`content::hit`
/// 两趟逐字累加）按同一句加回；绘制（app 侧 `paint.rs` 的字形右推）同句 —— 少一处就是
/// 「按宽度表断行、按 advance 命中、按 shaping 绘制」的三处漂。
pub fn cjk_latin_gap(prev: char, next: char, font_size: f32) -> f32 {
    let boundary = (is_cj_script(prev) && is_letter_or_number(next))
        || (is_letter_or_number(prev) && is_cj_script(next));
    if boundary {
        // 0.25em：clreq 的缺省值，Typst 同量。Typst 另给两端对齐留了 0.125em 的可收缩量；
        // 我们的两端对齐按隙摊、没有收缩机制，v1 先给死值。
        0.25 * font_size
    } else {
        0.0
    }
}

/// 这一段文本里有没有中西文边界。`content::hit` 的 shaping 快路判据用：shaping 的
/// 字位里没有这些间隙，有边界的 run 必须走逐字累加的退路，否则命中与绘制漂。
pub fn has_cjk_latin_boundary(text: &str) -> bool {
    let mut prev: Option<char> = None;
    for ch in text.chars() {
        if let Some(p) = prev
            && cjk_latin_gap(p, ch, 1.0) > 0.0
        {
            return true;
        }
        prev = Some(ch);
    }
    false
}

/// CJ 侧：汉字与假名。Typst 特意不含谚文（韩文分词靠空格），照抄 —— 见
/// `reference/typst/.../inline/shaping.rs::is_cj_script` 的注释。
fn is_cj_script(c: char) -> bool {
    use unicode_script::UnicodeScript;
    matches!(
        c.script(),
        unicode_script::Script::Han
            | unicode_script::Script::Hiragana
            | unicode_script::Script::Katakana
    ) || c == '\u{30FC}'
}

/// 西文侧：拉丁/希腊/西里尔字母、ASCII 数字与 `#$%&`。同上，照抄 Typst 的
/// `is_letter_or_number`。
fn is_letter_or_number(c: char) -> bool {
    use unicode_script::UnicodeScript;
    matches!(
        c.script(),
        unicode_script::Script::Latin
            | unicode_script::Script::Greek
            | unicode_script::Script::Cyrillic
    ) || matches!(c, '#' | '$' | '%' | '&')
        || c.is_ascii_digit()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::RunStyle;
    use crate::StyleArena;
    use folio_format::css::computed::{
        Color, ComputedStyle, DecorationStyle, EmphasisPosition, EmphasisStyle, FontSmoothing,
        TextShadow, TextStroke,
    };

    fn shadow(dy: f32) -> TextShadow {
        TextShadow {
            dx: 0.0,
            dy,
            blur: 1.0,
            color: None,
        }
    }

    /// 影子列表进 `RunStyle` 之后仍要能去重：同值并成一格、不同值各占一格。
    #[test]
    fn the_run_style_carries_text_shadows_and_the_arena_tells_them_apart() {
        let one = ComputedStyle {
            text_shadows: Arc::from([shadow(1.0)]),
            ..Default::default()
        };
        let two = ComputedStyle {
            text_shadows: Arc::from([shadow(2.0)]),
            ..Default::default()
        };

        let a = RunStyle::new(&one);
        let a_again = RunStyle::new(&one);
        let b = RunStyle::new(&two);
        assert_eq!(a.text_shadows.len(), 1);
        assert_eq!(a, a_again, "同值要能并成一格（Hash + Eq 覆盖了新字段）");
        assert_ne!(a, b, "位移不同就是不同样式");
        let plain = RunStyle::new(&ComputedStyle::default());
        assert!(plain.text_shadows.is_empty());
        assert_ne!(a, plain);
    }

    /// `-webkit-text-stroke` 进 run 样式并参与去重：不同宽度/颜色不能共用样式格。
    #[test]
    fn the_run_style_carries_text_stroke() {
        let wide = ComputedStyle {
            text_stroke: Some(TextStroke {
                width: 1.0,
                color: Some(Color(0, 0, 0, 255)),
            }),
            ..Default::default()
        };
        let wide_again = RunStyle::new(&wide);
        let narrow = ComputedStyle {
            text_stroke: Some(TextStroke {
                width: 2.0,
                color: Some(Color(0, 0, 0, 255)),
            }),
            ..Default::default()
        };
        assert_eq!(wide_again, RunStyle::new(&wide));
        assert_ne!(wide_again, RunStyle::new(&narrow));
        let mut arena = StyleArena::new();
        let wide_id = arena.intern(wide_again.clone());
        assert_eq!(wide_id, arena.intern(wide_again));
        assert_ne!(wide_id, arena.intern(RunStyle::new(&narrow)));
        assert_eq!(RunStyle::new(&ComputedStyle::default()).text_stroke, None);
    }

    /// 着重号的形状与左右次轴进 run 样式并参与去重：不同写法不能共用样式格。
    #[test]
    fn the_run_style_carries_emphasis_shape_and_position() {
        let right = ComputedStyle {
            text_emphasis: EmphasisStyle::Sesame,
            text_emphasis_position: EmphasisPosition::UnderRight,
            ..Default::default()
        };
        let left = ComputedStyle {
            text_emphasis: EmphasisStyle::Sesame,
            text_emphasis_position: EmphasisPosition::UnderLeft,
            ..Default::default()
        };
        let circle = ComputedStyle {
            text_emphasis: EmphasisStyle::DoubleCircle,
            text_emphasis_position: EmphasisPosition::UnderRight,
            ..Default::default()
        };
        let right_style = RunStyle::new(&right);
        assert_eq!(right_style, RunStyle::new(&right));
        assert_ne!(right_style, RunStyle::new(&left));
        assert_ne!(right_style, RunStyle::new(&circle));
        let mut arena = StyleArena::new();
        let id = arena.intern(right_style);
        assert_eq!(id, arena.intern(RunStyle::new(&right)));
        assert_ne!(id, arena.intern(RunStyle::new(&left)));
        let plain = RunStyle::new(&ComputedStyle::default());
        assert_eq!(plain.emphasis, EmphasisStyle::None);
        assert_eq!(plain.emphasis_position, EmphasisPosition::default());
    }

    /// 平滑档进 run 样式并参与去重：绘制每一档拿不同的渲染模式。
    #[test]
    fn the_run_style_carries_font_smoothing() {
        let antialiased = ComputedStyle {
            font_smoothing: FontSmoothing::Antialiased,
            ..Default::default()
        };
        let subpixel = ComputedStyle {
            font_smoothing: FontSmoothing::SubpixelAntialiased,
            ..Default::default()
        };
        assert_ne!(
            RunStyle::new(&antialiased),
            RunStyle::new(&subpixel),
            "平滑档不同必须去重成两格"
        );
        assert_eq!(
            RunStyle::new(&ComputedStyle::default()).font_smoothing,
            FontSmoothing::Auto
        );
    }

    /// 绘制 alpha 与平移变换都进 run 样式，并参与去重。
    #[test]
    fn the_run_style_carries_opacity_and_transform() {
        let style = ComputedStyle {
            paint_opacity: 0.5,
            transform: Some(folio_format::css::computed::Transform::Translate(
                folio_format::css::computed::Length::Px(2.0),
                folio_format::css::computed::Length::Percent(0.5),
            )),
            ..Default::default()
        };
        let run = RunStyle::new(&style);
        assert_eq!(run.opacity, 0.5);
        assert_ne!(
            run,
            RunStyle::new(&ComputedStyle {
                paint_opacity: 0.5,
                ..Default::default()
            }),
            "有变换与无变换必须两格"
        );
    }

    /// `text-decoration-style` / `-color` 与上划线都要进 run 样式：只带两个布尔的话，
    /// 波浪线与红线下划线到绘制层就退化成同一条实线、跟字色，上划线则整条消失。
    #[test]
    fn the_run_style_carries_decoration_style_and_color() {
        let wavy = ComputedStyle {
            underline: true,
            overline: true,
            decoration_style: DecorationStyle::Wavy,
            decoration_color: Some(Color(255, 0, 0, 255)),
            ..Default::default()
        };
        let run = RunStyle::new(&wavy);
        assert!(run.underline);
        assert!(run.overline);
        assert_eq!(run.decoration_style, DecorationStyle::Wavy);
        assert_eq!(run.decoration_color, Some(Color(255, 0, 0, 255)));
        assert_ne!(
            run,
            RunStyle::new(&ComputedStyle {
                underline: true,
                ..Default::default()
            }),
            "形状不同必须去重成两格"
        );
    }

    /// 竖排 sideways 才给旋转角；横排 / upright / mixed 都不转墨迹。
    #[test]
    fn sideways_vertical_rotates_only_in_vertical_mode() {
        use folio_format::css::computed::{TextOrientation, WritingMode};
        let base = ComputedStyle {
            text_orientation: TextOrientation::Sideways,
            ..Default::default()
        };
        assert!(RunStyle::new(&base).rotate_glyph.is_none(), "横排不转");
        let rl = ComputedStyle {
            writing_mode: WritingMode::VerticalRl,
            ..base.clone()
        };
        let angle = RunStyle::new(&rl)
            .rotate_glyph
            .expect("竖排 sideways 给角度");
        assert!((angle - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        let lr = ComputedStyle {
            writing_mode: WritingMode::VerticalLr,
            ..base.clone()
        };
        let angle = RunStyle::new(&lr)
            .rotate_glyph
            .expect("竖排 sideways 给角度");
        assert!((angle + std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        let upright = ComputedStyle {
            writing_mode: WritingMode::VerticalRl,
            text_orientation: TextOrientation::Upright,
            ..Default::default()
        };
        assert!(
            RunStyle::new(&upright).rotate_glyph.is_none(),
            "upright 字直立"
        );
    }
}
