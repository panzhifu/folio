//! 值类型：分片/连字符意图、颜色、SVG 呈现属性的小枚举。
//!
//! 从 `css::computed` 切出来只因为 computed.rs 贴着行数上限；对外路径经 `pub use` 保持不变。

/// 连字符相关的折行意图，来自 `hyphens`（含 EPUB 的 `-epub-` / `-webkit-` 前缀写法）。
///
/// 一期没有连字词典，所以 `Auto` 与 `Manual` 的**行为**相同：都只在已有的连字符处断，
/// 不会把 `sais` 拆成 `sa-is`。差别留在「作者的意图有没有被记下来」——词典接上时不用
/// 回头改书的样式表。这条边界记在 CSS 的忽略清单里。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hyphens {
    /// CSS 初值：已有连字符可断，不主动造连字符。
    #[default]
    Manual,
    /// 连字符**不是**断点：`je-ne-sais-quoi` 整个留着。
    None,
    /// 请求词典连字；一期按 `Manual` 执行。
    Auto,
}

/// `font-stretch`：在一族里选更宽/更窄的字面（可继承）。
///
/// CSS 关键字与百分比都按字面宽度档收；百分比按 CSS 的关键字边界就近折档。
/// 这一层只记作者要哪一类字面，真正选面发生在测量/绘制共用的 gpui `Font`。
/// 可变字体上的连续 `wdth` 轴不在这一档里，写百分比不表示精确可变轴坐标。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontStretch {
    UltraCondensed,
    ExtraCondensed,
    Condensed,
    SemiCondensed,
    #[default]
    Normal,
    SemiExpanded,
    Expanded,
    ExtraExpanded,
    UltraExpanded,
}

/// `-webkit-text-combine` / `text-combine-upright`：竖排里把数字并进一格。
///
/// 竖排里把连续数字并进一格：`all` 按两位，`digits 2/3/4` 按声明位数；
/// 不足一组的尾部留在原格。Unicode 数字按字符边界成组，横排整条不生效。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextCombine {
    #[default]
    None,
    /// `all` / 旧 WebKit 的 `horizontal`：数字成对并格。
    All,
    /// `digits <2-4>`：按声明位数成组。
    Digits(u8),
    /// `all rotated` / `digits <n> rotated`：并格数字在竖排里转成直立（CSS 旋转变体）。
    /// 组大小仍按 `all`=2、`digits n`=n，字形只转墨迹，命中仍按一格。
    AllRotated,
    DigitsRotated(u8),
}

impl TextCombine {
    /// 这一档每组几个字；`None` 为 0。
    pub fn group_size(self) -> u8 {
        match self {
            Self::None => 0,
            Self::All | Self::AllRotated => 2,
            Self::Digits(n) | Self::DigitsRotated(n) => n,
        }
    }
    /// 并格数字是否要走旋转变体。
    pub fn rotated(self) -> bool {
        matches!(self, Self::AllRotated | Self::DigitsRotated(_))
    }
}

/// `font-kerning`：OpenType `kern` 特性的三档。
///
/// `Auto` 是初值，交给塑造器与字体的默认（通常开）；`Normal` 明确要求开、`None` 明确关。
/// 三档都只改特性表，不改字形内容；`font-feature-settings` 里的 `kern` 后写覆盖它。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontKerning {
    #[default]
    Auto,
    Normal,
    None,
}

/// `text-rendering`：塑造器的质量/速度提示。
///
/// 只有 `OptimizeSpeed` 会改行为（关掉 `kern` / `liga` / `calt`），其余三档按塑造器默认。
/// 断行宽度仍取自同一份 shaping，所以它不会让「量出来的宽」与「画出来的宽」分叉。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextRendering {
    #[default]
    Auto,
    OptimizeSpeed,
    OptimizeLegibility,
    GeometricPrecision,
}

/// `-webkit-font-smoothing`：每个元素自己的字形抗锯齿方式（可继承）。
///
/// 它不是 CSS 标准属性，但出版书里写得很多。四档分别落到平台默认、灰阶、
/// 次像素与关闭抗锯齿；`Auto` 不覆盖窗口级设置，其余三档逐字形生效。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontSmoothing {
    #[default]
    Auto,
    Antialiased,
    SubpixelAntialiased,
    None,
}

/// `cursor`：指针移到元素上时的形状（可继承）。
///
/// 只收 gpui 的 `CursorStyle` 真能兑现的那批关键字。`wait` / `help` / `zoom-in` 这类
/// 没有对应物，判不认识而不是悄悄当 `auto` —— 后者会让作者以为那条声明生效了。
/// 阅读器里看得见它的地方主要是链接与图片页；命中不到文字的空白区仍走平台默认。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cursor {
    /// CSS 初值：交给平台（链接由引擎补手形）。
    #[default]
    Auto,
    Default,
    Pointer,
    Text,
    Crosshair,
    Grab,
    Grabbing,
    NotAllowed,
    ContextMenu,
    Copy,
    Alias,
    ColResize,
    RowResize,
    VerticalText,
    EResize,
    WResize,
    NResize,
    SResize,
    EwResize,
    NsResize,
    NeswResize,
    NwseResize,
}

/// `column-fill`：多栏容器怎么把内容分到各栏。
///
/// `balance`（初值）让各栏尽量等高；`auto` 只按文档序装满一栏再换。两者都
/// 不跨栏拆单元 —— 那一条比「哪一种配平」影响大得多，记在 `columns::balance` 上。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColumnFill {
    #[default]
    Balance,
    Auto,
}

/// `column-span`：子元素是否跨过所有栏。
///
/// 只有 `all`（跨整容器宽，把前后内容分成两段各自配平）与 `none`（初值，留在栏里）
/// 两个值。多栏外的元素写 `all` 无对应物，按初值处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColumnSpan {
    #[default]
    None,
    All,
}

/// 分片（分页 / 分栏）时的断点意图。
///
/// `Left` / `Right` 会补出空片占位，「双页对开」的左右页才不会错位；
/// `Always` 是 CSS2.1 的旧写法，与 `Page` 同义 —— 老 EPUB 里满地都是，
/// 认不出它就等于把这些书的作者意图丢掉。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BreakWhen {
    /// 没有声明：由剩余可用高度决定。
    #[default]
    Auto,
    Page,
    Left,
    Right,
    Always,
    /// `page-break-*: avoid` / `break-*: avoid`：尽量别在这断。不是强制断，
    /// 所以 `is_forced()` 为假；分片器在「块能整块放下」时尊重它（见 fragment.rs）。
    Avoid,
}

impl BreakWhen {
    /// 是不是「强制断在这里」的意图。`Auto` 与 `Avoid` 都不是。
    pub fn is_forced(self) -> bool {
        matches!(self, Self::Page | Self::Left | Self::Right | Self::Always)
    }

    /// 是不是「尽量别在这断」的意图。分片器据此在放得下时避免切开。
    pub fn is_avoid(self) -> bool {
        matches!(self, Self::Avoid)
    }

    /// 强制断之后应当落在哪一侧。`None` = 不关心奇偶。
    pub fn parity(self) -> Option<bool> {
        match self {
            Self::Left => Some(false),
            Self::Right => Some(true),
            _ => None,
        }
    }
}

/// 一个 CSS 颜色：RGBA 四通道。
///
/// 第四格是 alpha（0 = 全透明，255 = 不透明）。出版书里 `rgba(80, 70, 86, .7)`
/// 这类半透明底色很常见（多看系的「人物志」框就是），丢掉 alpha 会把底图完全盖死。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color(pub u8, pub u8, pub u8, pub u8);

/// `background-clip` / `background-origin` 共用的那一个 `<box>` 值。
///
/// 两条属性取值面相同、初值不同：clip（裁剪盒）初值 `border-box`，就是派生的
/// `Default`；origin（定位盒）初值 `padding-box`，由 `ComputedStyle::default`
/// 显式给，不靠派生。只收一档值（CSS 允许每层各写一个，这里统一处理）；
/// `text` 等非盒值判不认识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BackgroundClip {
    #[default]
    BorderBox,
    PaddingBox,
    ContentBox,
}

impl BackgroundClip {
    /// 盒值关键字 → 枚举。`background-clip` / `background-origin` 两条长手
    /// 与简写里那截盒值走同一个解析，不许各写各的表。
    pub(crate) fn from_keyword(low: &str) -> Option<Self> {
        match low {
            "border-box" => Some(Self::BorderBox),
            "padding-box" => Some(Self::PaddingBox),
            "content-box" => Some(Self::ContentBox),
            _ => None,
        }
    }
}

/// `text-transform`：只收不改**字节长度**的三档。`ß → SS` 那类会改长度，保留原文。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextTransform {
    #[default]
    None,
    Uppercase,
    Lowercase,
    Capitalize,
}

/// SVG 呈现属性 `fill` / `stroke` 的取值：`none` 或一格颜色。
///
/// `fill` 的 CSS 初值是黑色、`stroke` 是 `none`；这两个初值在
/// `ComputedStyle::default` 里分别写死，不靠 [`Default`] 的派生值 ——
/// 派生的 `None` 只是占位，用来给「还没算到这个属性」的临时样式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SvgPaint {
    #[default]
    None,
    Color(Color),
}

/// SVG `stroke-linecap`：线端的形状。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SvgLineCap {
    #[default]
    Butt,
    Round,
    Square,
}

/// SVG `stroke-linejoin`：折角的形状。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SvgLineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}
/// **落地范围**：绝对定位的盒脱流、按 `left` / `right` / `top` / `bottom`（`%` 折自
/// **这一章的盒**）摆，`margin` 加在偏移上（封面那套 `left:50%; margin-left:-9.5em` 的居中
/// 写法就是靠它）。**只认章级包含块**：CSS 的「最近的定位祖先」没做，所以嵌在别的定位盒
/// （包括 `relative` 盒）里的绝对定位元素仍然按这一章摆。
///
/// [`Self::Relative`] 那一档见 [`Positioning::Relative`]：流内整体位移，不脱流。
/// [`Self::Sticky`] 那一档见 [`Positioning::Sticky`]：流内正常排，绘制期按滚动偏移粘住。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Positioning {
    #[default]
    Static,
    Absolute,
    Fixed,
    /// `position: relative`：**留在常规流里**，只把自己已经排好的那一坨整体挪一下。
    ///
    /// 与 [`Self::Absolute`] 的分界就在游标：排完这一块的兄弟仍按它**没挪**时的位置接，
    /// 所以挪出去的那一截会压在邻居身上（浏览器同样如此，那是作者要的效果）。
    /// 偏移的取用规则、百分比基准与不跟着挪的那几路，全写在 `layout::collect` 的
    /// `shift_relative`。
    Relative,
    /// `position: sticky`：流内照常占位，绘制期在包含块的可滚范围内按 `top` / `bottom`
    /// 把盒粘到视口边。排版层只记锚点，位移由阅读视图按真实滚动量算，保证命中同源。
    Sticky,
}

/// `vertical-align` 的**表格格**那一档：格里的内容在行高里贴哪一边。
///
/// CSS 的 `vertical-align` 有两副面孔：对行内盒是「相对行盒抬多少」（我们落成
/// [`ComputedStyle::baseline_shift`]），对表格格是「贴在行高的哪一边」（就是这一格）。
/// 这一格**不继承**（CSS 规定），所以整行的 `vertical-align: middle` 不会漏到格子上 ——
/// 浏览器同样如此（Calibre 转换的书要另写 `vertical-align: inherit` 才生效）。
///
/// 落地程度：`top`（初值，也就是我们一直以来的行为）、`middle`、`bottom` 三档；
/// 行内盒上的 `top` / `middle` / `bottom`（相对行盒）**还没做**，收下这个值但在行内不产生
/// 位移 —— 本机语料里这几种写法全落在 `display: table-row` 上，浏览器也不动。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CellVAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// `vertical-align` 落在**行内盒**上的五档对齐关键字。
///
/// `super` / `sub` / 长度 / 百分比在层叠期就能折成 px（[`ComputedStyle::baseline_shift`]），
/// 所以不在这里；这五档要等排版期拿到盒高与父盒字体度量才能折成位移。
/// `text-top`（《哈利·波特》`sup img` 482 个元素）与 `text-bottom` 贴父盒字体的上下沿；
/// `top` / `bottom` / `middle` 按父盒的行内盒（strut，含半 leading）归位，排版层用
/// 父盒字体度量与 `line-height` 折成位移，不另建一整行的全局对齐通道。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InlineVAlign {
    /// 贴基线，也就是初值。
    #[default]
    Baseline,
    /// 盒顶对齐父盒的字体顶（父盒的 ascent）。
    TextTop,
    /// 盒底对齐父盒的字体底（父盒的 descent，基线以下）。
    TextBottom,
    /// 盒顶贴整条行盒的顶。
    Top,
    /// 盒中线与父盒字体的 x 高度中线对齐。
    Middle,
    /// 盒底贴整条行盒的底。
    Bottom,
}

/// `ruby-align`：注音（`<rt>`）在它的基字上方横向摆在哪一段。
///
/// `auto` / `start` / `center` / `end` 只改注音整体在容器里的落点（[`Self::flow_offset`]）。
/// `auto` 是初值，浏览器对单字与等长一律居中，所以折成 `center` —— 《诡秘之主》552 处
/// 显式写的就是它。
///
/// 另四档要改的是注音**逐字之间**的字距（把注音摊到基字宽上）：`space-between`
/// 首字贴头、末字贴尾、缝均分；`space-around` 首尾半缝、其余整缝；`distribute`
/// 首尾整缝（`justify` 是旧别名，按 `space-between` 接）。这不是平移，排版层在
/// `push_ruby` 里按每档算出额外字距折进注音 run 的 `letter_spacing`，绘制/命中/断行同源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RubyAlign {
    #[default]
    Auto,
    Start,
    Center,
    End,
    /// 首字贴头、末字贴尾，剩余空间均摊到相邻字之间。
    SpaceBetween,
    /// 每字左右各半份余量：首尾半缝、中间整缝。
    SpaceAround,
    /// 每字左右各一份余量：首尾也留整缝。
    Distribute,
}

impl RubyAlign {
    /// 注音首字的起点相对**容器起点**的偏移 px。`Auto`/`Center` 居中；`auto` 同 `center`。
    /// 分散档位里 `space-between` 首字贴起点，`space-around` 留半份缝，`distribute` 留整份缝。
    pub fn flow_offset(self, container: f32, annotation: f32, gap_count: usize) -> f32 {
        let slack = (container - annotation).max(0.0);
        match self {
            Self::Start | Self::SpaceBetween => 0.0,
            Self::Auto | Self::Center => slack * 0.5,
            Self::End => slack,
            Self::SpaceAround => slack / (gap_count + 1) as f32 * 0.5,
            Self::Distribute => slack / (gap_count + 2) as f32,
        }
    }

    /// 注音相邻字之间每道缝额外加多少 px。`gap_count` 是注音符的相邻间隔数。
    /// `space-between` 摊进 `n−1` 道缝；`space-around` 首尾各半份、共 `n` 份；
    /// `distribute` 首尾各整份、共 `n+1` 份（首尾由 [`Self::flow_offset`] 让出）。
    pub fn inter_char_gap(self, container: f32, annotation: f32, gap_count: usize) -> f32 {
        if gap_count == 0 {
            return 0.0;
        }
        let slack = (container - annotation).max(0.0);
        match self {
            Self::SpaceBetween => slack / gap_count as f32,
            Self::SpaceAround => slack / (gap_count + 1) as f32,
            Self::Distribute => slack / (gap_count + 2) as f32,
            _ => 0.0,
        }
    }
}

/// `ruby-position`：注音排在基字的哪一侧。
///
/// `over`（初值，中文/日文书里的常态）排在字上方，`under` 排在字下方 —— 两侧的行盒都照
/// 同一式子长高，所以 `under` 的代价只是符号相反。
///
/// `inter-character`（竖排里排在基字右侧的字间格）现在也收：它要的是「沿字轴错开一格」
/// 的另一套几何，排版层在 `wrap::push_ruby` 里单独折。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RubyPosition {
    #[default]
    Over,
    Under,
    InterCharacter,
}

/// `font-variant-caps` 的五档（可继承）。
///
/// `small-caps` / `all-small-caps` 走排版层「等字节大写 + 0.8 字号」近似；
/// `petite-caps` / `all-petite-caps` 走同一套近似的更小档（0.65 字号），
/// `unicase` / `titling-caps` 暂按 `small-caps` 近似。字体带 `smcp`/`pcap` 特性时
/// 由 `font_features` 通道叠加，度量与绘制同源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontVariantCaps {
    #[default]
    Normal,
    SmallCaps,
    AllSmallCaps,
    PetiteCaps,
    AllPetiteCaps,
    Unicase,
    TitlingCaps,
}

impl FontVariantCaps {
    /// 是否需要把文本换成大写近似（原文不动，字符数不变）。
    pub fn uppercases(self) -> bool {
        !matches!(self, Self::Normal | Self::TitlingCaps)
    }
    /// 近似用的字号倍率；`petite` 档更小。
    pub fn scale(self) -> f32 {
        match self {
            Self::PetiteCaps | Self::AllPetiteCaps => 0.65,
            _ => 0.8,
        }
    }
    /// 是否把原本的大写也降成小型大写（`all-*` / `unicase`）。
    pub fn lowercases_uppercase(self) -> bool {
        matches!(
            self,
            Self::AllSmallCaps | Self::AllPetiteCaps | Self::Unicase
        )
    }
}

/// `white-space`：源码空白怎么折叠、保留，以及段内能不能软折行。
///
/// 接六档：`normal`（折叠空白、允许折行）、`nowrap`（折叠、不折）、`pre`（全保留、
/// 不折）、`pre-wrap`（全保留、仍软折）、`pre-line`（折叠空格但保留源码硬换行、
/// 仍软折）与 `break-spaces`（同 `pre-wrap`，行尾空白也占位）。
/// `pre-line` 的空格折叠与 `break-spaces` 的行尾空白占位目前按最接近的既有档近似：
/// 前者走 `normal` 的折叠、硬换行由 `hard_lines` 保留；后者走 `pre-wrap`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WhiteSpace {
    #[default]
    Normal,
    Nowrap,
    Pre,
    PreWrap,
    PreLine,
    BreakSpaces,
}

impl WhiteSpace {
    /// 是否逐字符保留空白（含连续空格与源码换行），不做折叠。
    pub fn preserves(self) -> bool {
        matches!(self, Self::Pre | Self::PreWrap | Self::BreakSpaces)
    }

    /// 是否禁止段内软折行。硬换行（`<br>` 与 `pre` 里的源码换行）照常生效。
    pub fn no_wrap(self) -> bool {
        matches!(self, Self::Pre | Self::Nowrap)
    }
}

/// `word-break`：拉丁词内部能不能断。
///
/// 三档：`normal`（初值，词在空格/连字符处断）、`break-all`（任意字符之间都能断）与
/// `keep-all`（CJK 之间不给软断点，韩文/混排的写法；词边界仍可断）。CJK 逐字断行
/// 仍由 UAX #14 提供，`keep-all` 只把 CJK 之间的那几处摘掉。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WordBreak {
    #[default]
    Normal,
    BreakAll,
    KeepAll,
}

/// `text-shadow` 的一层影子：位移 + 模糊半径 + 颜色。
///
/// 位移与模糊半径在这一层就已经折成 px（`em` 按**元素自己的**字号折，与其余长度属性同一条
/// 口径）。CSS 里 `text-shadow` **可继承**，并且可以写多值（逗号分隔的图层），所以
/// `ComputedStyle` 里存的是一整条列表。
///
/// 落地程度要说清：绘制层逐字形再画一遍偏移副本，**模糊半径不是高斯**，是按半径摊出来的
/// 几份偏移副本（见 `ui::reader::view::paint::shadow_copies`）。真书里这个值普遍是 1px，
/// 两者在屏上分不出来；写大了会被副本数封顶，不会把一帧画糊。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextShadow {
    pub dx: f32,
    pub dy: f32,
    /// 模糊半径，px。0 = 硬边影子。
    pub blur: f32,
    /// `None` = 没写颜色，绘制时取**本 run 的文字色**（CSS 的 `currentColor`）。
    pub color: Option<Color>,
}

impl std::hash::Hash for TextShadow {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.dx.to_bits().hash(h);
        self.dy.to_bits().hash(h);
        self.blur.to_bits().hash(h);
        self.color.hash(h);
    }
}

/// `-webkit-text-stroke` 的一层描边：线宽 + 颜色（可继承）。
///
/// 线宽在这一层折成 px（`em` 按元素自己的字号）。颜色 `None` = `currentColor`，
/// 绘制时取本 run 的文字色。gpui fork 用同一张字形图集在少量偏移上重复绘制来近似
/// CSS 描边；不改 shaping、字宽和命中，因此 1px 的出版书标题描边与真描边接近，
/// 大宽度仍只是近似（见 `window::paint_glyph_with_stroke`）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStroke {
    pub width: f32,
    pub color: Option<Color>,
}

impl std::hash::Hash for TextStroke {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.width.to_bits().hash(h);
        self.color.hash(h);
    }
}

/// 一个尺寸值。`none` 用 `Option::None` 表示。百分比不在此刻折算 —— 它要按**包含块
/// 的宽度**来算，那是排版期才知道的数，见 [`Length::resolve`]。带百分比的字段都存
/// 这个类型（外边距、内边距与 `text-indent` 在 CSS 里同样折算自包含块宽，真书上是大头），
/// 层叠期折成 px 等于拿窗口宽猜。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Length {
    Px(f32),
    /// 比例，`50%` 存成 `0.5`。
    Percent(f32),
    /// `ch`：CSS 定义为 `"0"` 字形的 advance。层叠期拿不到字体度量，存
    /// `(倍数, 0.5em 近似 px)`；排版期按本元素字体解析成真值，见 [`Self::resolved`]。
    Ch(f32, f32),
    /// `auto`。**只有外边距会走到这一档**：CSS 里 `padding: auto` 与 `text-indent: auto`
    /// 是非法值（层叠期就判不认识），`width: auto` 那一族用 `Option::None` 表示。
    ///
    /// 层叠期不折成 0：`margin-left/right: auto` 是「横向剩余宽度均分」（CSS 2.1
    /// §10.3.3），剩余宽取决于作者 `width` 折出来多少，那是排版期的一对数。折成 0
    /// 等于宣布「本书没有块级居中」，写着 `margin: 0 auto` 的定宽插图一律贴左缘。
    /// 求解在 `layout::collect::solve_block_width`；[`Length::resolve`] 给 `auto` 回 0。
    Auto,
}

impl Length {
    /// 每个长度字段的初值。`Px(0.0)` 而不是 `None`：`None` 在这一族里表示
    /// 「作者写了 `auto` / `none`」，与「没写过」是两件事。
    pub const ZERO: Length = Length::Px(0.0);

    /// 按包含块基准长度折算成 px。`Auto` 给 0 —— 它真正的用处由排版层拿去均分
    /// （见 [`Length::Auto`]），单看这一格就是「不占位」。`Ch` 用层叠期备下的
    /// `0.5em` 近似值，让没有度量上下文的后处理也能给出旧口径的数。
    pub fn resolve(self, basis: f32) -> f32 {
        match self {
            Length::Px(v) => v,
            Length::Percent(p) => p * basis,
            Length::Ch(_, fallback) => fallback,
            Length::Auto => 0.0,
        }
    }

    /// 排版期拿到字体度量后的折算。`zero_advance` 是本元素字体下 `"0"` 的 advance。
    pub fn resolved(self, zero_advance: f32) -> Self {
        match self {
            Length::Ch(units, _) => Length::Px(units * zero_advance),
            other => other,
        }
    }

    /// 这一格是不是 `auto`。横向求解要靠它分辨「作者写的 0」与「作者要均分」。
    pub fn is_auto(self) -> bool {
        matches!(self, Length::Auto)
    }
}
