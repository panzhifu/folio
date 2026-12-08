//! 整页画（固定底图章 / 单图页 / Calibre 封面）的识别与图片挑选。
//!
//! 这一层只回答「这一章/这一页有没有整页画、用哪几张、铺 cover 还是 contain」。
//! 元素树的摆放仍在 `body` 里：背板、读数带、翻页位移都由那边决定。

use crate::ui::features::reader::model::book::Book;
use crate::ui::features::reader::model::chapter_layout::Document;
use folio_core::content::format::css::computed::BackgroundSize;
use folio_core::layout::DecorSeed;

/// 这一帧当前章要画成整页画时的那张画（见 [`current_page_art`]）。
#[derive(Clone)]
pub(super) struct PageArt {
    /// 属于哪一章：绘制时只对**这一章**跳过版心里的那张图。
    pub(super) chapter: usize,
    /// 按窗口尺寸交给 `scene::backdrop_decor` 折格子的层。
    pub(super) pictures: Vec<folio_core::layout::DecorPicture>,
    /// 单图页：那唯一一张图已经在背板上，正文那一章整章不画。
    pub(super) picture_only: bool,
    /// `background-attachment: fixed` 的根底图：连续滚动档钉在视口，不随内容滚。
    pub(super) fixed: bool,
}

/// 这一帧的整页画：当前章（视口顶所在的那章）是一整页底图、或整章只有一张满宽图。
///
/// 阅读器把它贴到**整窗**上、读数带浮在上面（Reeden 那种画法），而不是排进版心：
/// 版心从页眉下面开始、左右还让着页边距，整页的画在那里永远只是一截。
/// 这一章的**整页底图**：根上那张铺满整章的背景图。
///
/// 两档，判据与 [`page_art_for_doc`] 第 1 条同一份：
///
/// - `full_bleed`（作者写了 `background-attachment: fixed`）无条件算；
/// - 其余根底图只在**这一章没有可读正文**时算 —— 扉页那种「底图 + 标题图、一个字没有」
///   的章，底图也该铺满整窗。
///
/// 返回装饰种子里那一条；绘制侧按它的 `pictures` 铺，排版侧按它决定「块里那份别画」。
pub(super) fn page_backdrop(doc: &Document) -> Option<&DecorSeed> {
    page_backdrop_index(doc).and_then(|index| doc.decor_seeds().get(index))
}

/// [`page_backdrop`] 挑中的那一条种子在 `decor_seeds()` 里的**下标**。
///
/// 判据与那一问完全同一份，只是多回一个位置：绘制侧要跳过的正是**这一条**，而
/// `full_bleed` 只是它的一个特例。《哈利·波特全集》`v1.xhtml` 的底图没写
/// `background-attachment: fixed`，从前按 `full_bleed` 筛的那一道闸（`scene::place_decorations`）
/// 拦不住它，于是同一张图既进了整窗背板、又留在版心里画了一遍 —— 而版心那一份压在
/// 不透明的纸底色下面，读者只看得见被裁成章高一条的那一截（2026-11-02 真机）。
pub(super) fn page_backdrop_index(doc: &Document) -> Option<usize> {
    let seeds = doc.decor_seeds();
    if let Some(index) = seeds
        .iter()
        .position(|seed| seed.full_bleed && seed.has_pictures())
    {
        return Some(index);
    }
    if doc.has_text() {
        return None;
    }
    seeds
        .iter()
        .position(|seed| seed.x.abs() < 0.5 && seed.y.abs() < 0.5 && seed.has_pictures())
}

pub(super) fn current_page_art(book: &Book, want_aspect: f32) -> Option<PageArt> {
    let chapter = book.chapter_index();
    let doc = book.span_doc(chapter)?;
    // 排版还没落地的那一帧没有可信的种子与行盒：等下一帧。
    if !doc.is_current() {
        return None;
    }
    page_art_for_doc(chapter, doc, want_aspect)
}

/// 某一章的整页画：根上的底图章，或整章只有一张满宽图。
pub(super) fn page_art_for_doc(
    chapter: usize,
    doc: &Document,
    want_aspect: f32,
) -> Option<PageArt> {
    // 1) 根上的底图。两档：
    //
    //    - `full_bleed`（作者写了 `background-attachment: fixed`）：卷首 / 画廊那类
    //      整页底图章，**不管有没有正文**都铺满；
    //    - 其余根底图只在**这一章没有可读正文**时铺满。《哈利·波特全集》`v1.xhtml`
    //      是「body 背景 + 两张标题图、一个字没有」的扉页，底图没写 `fixed`，从前掉进
    //      正文页，于是顶上顶着一条不透明页眉带、图从它下面起（读者报的
    //      「封面没有全屏，上面空出来一大片白」）。
    //
    //    判据用的是「有没有可读正文」（`Document::has_text`），不是「这一屏有没有字」：
    //    按屏判会让页眉带在滚动中忽隐忽现，比现在这版更吵。
    if let Some(seed) = page_backdrop(doc) {
        return Some(PageArt {
            chapter,
            pictures: seed.pictures().cloned().collect(),
            picture_only: false,
            fixed: seed.fixed_root,
        });
    }
    // 2) 单图页：Calibre 封面、整页插图章。判据**不问界面**——排版层切完片之后那一片
    //    自己带着旗（`Fragment::picture_page`：这一片没有一行有宽度的正文，而且恰好一张
    //    铺到版心八成以上的图）。连续滚动那一档一片装完整章，所以这一问等价于从前
    //    「扫整章」那一条，但只有一份实现。
    //
    //    从前这里还要求「同目录里有一张与窗口宽高比差 ≤0.2 的兄弟图」（`0.jpg` 旁边
    //    摆 `0~slim.jpg` 那种封面变体）才肯拉满屏——两道闸只有封面页过得去，
    //    正文里那张独占一页的照片因此从来没被当整页画过。铺满那一档已定为 cover
    //    （盖住整窗、超出裁掉），比例不合不再是理由。
    let hrefs = doc.slice_of(0, 0)?.picture_page.clone();
    let [href] = hrefs.as_slice() else {
        return None;
    };
    // 4:3 的 `0.jpg` 与手机版的 `0~slim.jpg` 并排时，按屏幕比例挑更合身的那张：
    // 否则 cover 会把 4:3 左右各裁一截（读者报的「标题两端被切」）。
    let href = doc
        .images()
        .closest_portrait_variant(href, want_aspect)
        .unwrap_or_else(|| href.clone());
    // 铺满那一档一律 `contain`：**不裁**。
    //
    // 从前后是按比例分两档 —— 比例和屏幕差得远就用 `contain`，差得近就用 `cover`。
    // `cover` 会把图按屏幕比例放大，再被外框裁掉超出那一条：封面那种竖图在手机
    // 屏上左右各切一截，标题两端就没了。读者报的「封面被裁切」正是这一档。
    //
    // 现在改成：图**完整显示**，四周不够的地方由纸色补（`contain` 居中，上下或
    // 左右留出的就是纸色）。代价是宽高比和屏幕差得远的图会留出明显的边，但那是
    // 看得见的纸色，而不是「看不见的那一截内容」。整窗背板本来就是一张图铺一屏，
    // 读者要的是「看到整张」而不是「铺满但被切」。
    let fit = BackgroundSize::Contain;
    Some(PageArt {
        chapter,
        pictures: vec![crate::ui::features::reader::view::scene::full_page_picture(
            &href, fit,
        )],
        picture_only: true,
        fixed: false,
    })
}

/// 滚动档的整页画：宽度铺满这一格的图改成**贴顶**画（`background-position-y: 0`），
/// 其余原样。
///
/// 读者要的是「封面那种图在滚动档里贴着系统栏」——`contain` 居中会在顶上留一条底色，
/// 看起来像页眉下面又空了一块（Reeden 那张封面就是宽度铺满、贴顶、余下的地方留给底色）。
/// 分页 / 双页不走这里：那两档要的是「单独居中放一页」。
pub(super) fn scroll_art_pictures(
    art: &PageArt,
    width: f32,
    height: f32,
    images: &crate::ui::foundation::images::ChapterImages,
) -> Vec<folio_core::layout::DecorPicture> {
    scroll_pictures(&art.pictures, width, height, images)
}

/// 同上，但直接吃一组图片层 —— 旧章底图淡出时手上只有 `pictures`、没有 `PageArt`。
pub(super) fn scroll_pictures(
    pictures: &[folio_core::layout::DecorPicture],
    width: f32,
    height: f32,
    images: &crate::ui::foundation::images::ChapterImages,
) -> Vec<folio_core::layout::DecorPicture> {
    let mut pictures = pictures.to_vec();
    for picture in &mut pictures {
        if crate::ui::features::reader::view::scene::picture_fills_width(
            picture, width, height, images,
        ) {
            picture.position.y =
                folio_core::content::format::css::computed::BackgroundAxis::Fraction(0.0);
        }
    }
    pictures
}

/// 分页档里「这一页的整页底图」那一层的元素 id。
///
/// 章与页各占一段：翻页途中两张纸可能同章也可能跨章，id 不能撞；宿主测试按它量
/// 「这张画这一帧在不在、走没走」（见 `body/tests/swipe.rs` 里那条平移用例）。
pub(super) fn page_art_element_id(chapter: usize, page: usize) -> gpui_kit::ElementId {
    (
        "reader-page-art",
        chapter.saturating_mul(1_000_000).saturating_add(page),
    )
        .into()
}

/// 这一章在滚动档里是不是按**窗口坐标**画的（单图页 / Calibre 封面）。
///
/// 命中换算要它：这一档的正文从窗口顶起画（`Scene::build` 拿到的 `top = 0`），
/// 反算时不把「页眉 + 安全区」那一段加回去，点到的是上面一截的字。
/// **固定底图章不算**：它的底图铺满整窗，正文仍从 `content_top` 起画。
///
/// 判据本体在 [`Document::is_picture_only_page`] —— 与 `page_art_for_doc` 的
/// `picture_only` 是同一件事，别在这里另写一份。
pub(in crate::ui::features::reader) fn chapter_is_picture_only_page(doc: &Document) -> bool {
    doc.is_picture_only_page()
}

/// 连续滚动档整页画的 `(top, height)`：fixed 钉视口（顶 0、整窗高），
/// 其余按章盒顶（调用方已减 painted_y）与给定高度。纯函数便于钉住两种口径。
pub(super) fn scroll_backdrop_rect(
    fixed: bool,
    chapter_top: f32,
    height: f32,
    viewport_height: f32,
) -> (f32, f32) {
    if fixed {
        (0.0, viewport_height)
    } else {
        (chapter_top, height)
    }
}

/// 固定底图换章接续的两层位移：`(旧图 top, 新图 top, 是否滑完)`。
///
/// `boundary` 是新章在全局坐标的起点，`painted_y` 是这一帧画在哪个全局 y，
/// `d = painted_y - boundary` 就是手指越过章界多远。往下滚时旧图 `top=-d`
/// 滑出、新图 `top=h-d` 从下方接上，两张整窗图正好盖满视口；往上滚 `d`
/// 为负，两层一起反向接续。`|d| >= h` 时旧图已完全离开，接续结束。
pub(super) fn slide_offsets(boundary: f32, painted_y: f32, viewport_h: f32) -> (f32, f32, bool) {
    let d = painted_y - boundary;
    (-d, viewport_h - d, d.abs() >= viewport_h)
}

#[cfg(test)]
mod rect_tests {
    use super::scroll_backdrop_rect;

    #[test]
    fn fixed_backdrop_pins_to_viewport_others_follow_chapter() {
        assert_eq!(
            scroll_backdrop_rect(true, -500.0, 800.0, 600.0),
            (0.0, 600.0)
        );
        assert_eq!(
            scroll_backdrop_rect(false, -500.0, 800.0, 600.0),
            (-500.0, 800.0)
        );
    }
}
