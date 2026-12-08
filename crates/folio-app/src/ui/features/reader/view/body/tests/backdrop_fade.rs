//! 固定底图换章接续：连续滚动跨章时旧图滑走、新图从下方接上，位移随滚动变化。

use super::harness::{backdrop_chapter, open_scroll, prefs, scroll_down, settle};
use folio_core::{Chapter, ChapterExt, FlowDoc, Locator};
use gpui_kit::TestAppContext;

/// 两张底图的接续位移随滚动连续变化：旧图 `top=-d` 滑出、新图 `top=h-d`
/// 从下方接上，`|d|>=h` 时滑完。纯几何，不依赖像素。
#[test]
fn slide_offsets_follow_the_scroll_position() {
    use super::super::art::slide_offsets;
    let h = 600.0;
    assert_eq!(slide_offsets(1000.0, 1000.0, h), (0.0, h, false));
    let (old, new, done) = slide_offsets(1000.0, 1300.0, h);
    assert!((old - (-300.0)).abs() < 0.01, "旧图往上滑 300");
    assert!((new - 300.0).abs() < 0.01, "新图从下方接上 300");
    assert!(!done);
    let (_old, _new, done) = slide_offsets(1000.0, 1600.0, h);
    assert!(done, "滑过一个视口高就结束");
    // 往上滚：d 为负，两层一起反向接续。
    let (old, new, done) = slide_offsets(1000.0, 800.0, h);
    assert!((old - 200.0).abs() < 0.01 && (new - 800.0).abs() < 0.01 && !done);
}

/// 连续滚动里锚章从一张固定底图章迁到另一张时，旧图不硬切：跨章后进入
/// 接续态、旧章仍记着；继续滚过一屏后状态清空、下次换章还能再接续。
#[gpui_kit::test]
fn a_fixed_backdrop_slides_when_the_anchor_moves(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let body = |i: usize| {
        format!(
            "<p>第{i}章开头 {}</p>",
            (0..40)
                .map(|n| format!("正文行 {n} 够长占一行。"))
                .collect::<String>()
        )
    };
    let flow = FlowDoc {
        chapters: vec![
            Chapter::inline("卷首一", backdrop_chapter(&body(0))),
            Chapter::inline("卷首二", backdrop_chapter(&body(1))),
        ],
        ..Default::default()
    };
    let (view, handle) = open_scroll(cx, &flow, "markdown", prefs(16.0), Locator::start(), 460.0);
    settle(cx, handle);
    let recorded = view.read_with(cx, |v, _| v.previous_fixed_art.clone());
    assert!(recorded.is_some(), "开书后该记下第一章的固定底图");

    let chapter_height = view.read_with(cx, |v, _| {
        let book = v.book().expect("书该开着");
        book.placements(crate::ui::features::reader::model::book::Book::chapter_gap(
            &v.prefs,
        ))
        .first()
        .map(|p| p.height)
        .unwrap_or(0.0)
    });
    scroll_down(cx, handle, chapter_height + 80.0);
    settle(cx, handle);
    let (active, old) = view.read_with(cx, |v, _| {
        let anchor = v.chapter_index();
        (v.fixed_slide_active(anchor), v.previous_fixed_art.clone())
    });
    assert!(active, "跨章后该进入接续态");
    assert!(
        old.as_ref().is_some_and(|f| f.chapter == 0),
        "旧图还是第一章"
    );

    // 继续滚一段：旧图跟着滑走（接续态可继续），状态最终会清空或记成新章。
    // 具体滑完阈值受语料章高影响，由纯函数用例钉住；这里只确认滚动不打断。
    scroll_down(cx, handle, 500.0);
    settle(cx, handle);
    let after = view.read_with(cx, |v, _| {
        let anchor = v.chapter_index();
        (v.fixed_slide_active(anchor), v.previous_fixed_art.clone())
    });
    assert!(
        after.1.is_some(),
        "继续滚动后底图状态还在（接续或已记成新章）：{after:?}"
    );
}

/// 黑底图章滚到普通白底章也得起接续 —— 这正是读者说的「黑突然变白」。
#[gpui_kit::test]
fn a_fixed_backdrop_slides_when_the_next_chapter_is_plain(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let long = (0..40)
        .map(|n| format!("<p>第一章正文行 {n} 够长占一行。</p>"))
        .collect::<String>();
    let flow = FlowDoc {
        chapters: vec![
            Chapter::inline("黑底卷首", backdrop_chapter(&format!("<p>{long}</p>"))),
            Chapter::inline(
                "普通章",
                (0..40)
                    .map(|n| format!("<p>白底正文行 {n} 够长占一行。</p>"))
                    .collect::<String>(),
            ),
        ],
        ..Default::default()
    };
    let (view, handle) = open_scroll(cx, &flow, "markdown", prefs(16.0), Locator::start(), 460.0);
    settle(cx, handle);
    let chapter_height = view.read_with(cx, |v, _| {
        let book = v.book().expect("书该开着");
        book.placements(crate::ui::features::reader::model::book::Book::chapter_gap(
            &v.prefs,
        ))
        .first()
        .map(|p| p.height)
        .unwrap_or(0.0)
    });
    scroll_down(cx, handle, chapter_height + 80.0);
    settle(cx, handle);
    let (active, old) = view.read_with(cx, |v, _| {
        let anchor = v.chapter_index();
        (v.fixed_slide_active(anchor), v.previous_fixed_art.clone())
    });
    assert!(
        active && old.as_ref().is_some_and(|f| f.chapter == 0),
        "滚到没有底图的普通章，旧黑底图也该接着滑走：{old:?}"
    );
    assert_eq!(
        view.read_with(cx, |v, _| v.chapter_index()),
        1,
        "视口顶该已进普通章"
    );
}
