//! 工具栏浮层开着时，正文滚动输入该整体让位的回归门；从 `swipe.rs` 分出来只为文件规模基线。

use super::super::harness::{flow, open_scroll, prefs, raw_touch_at, settle};
use folio_core::Locator;
use gpui_kit::{TestAppContext, TouchPhase, point, px};

/// 工具栏露头时，连续滚动那一档也不该被手指带着走：读者按偏一点想点底栏，
/// 不该把刚开的工具栏顺手滑掉。翻页那两路已有各自的门，这里钉住滚动事件的总闸。
#[gpui_kit::test]
pub(super) fn body_scroll_yields_while_the_overlay_is_up(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (view, handle) = open_scroll(
        cx,
        &flow(),
        "markdown",
        prefs(16.0),
        Locator::start(),
        460.0,
    );
    settle(cx, handle);
    let before = view.read_with(cx, |v, _| v.scroll_y);

    let drag = |cx: &mut TestAppContext| {
        raw_touch_at(cx, handle, TouchPhase::Started, point(px(200.0), px(400.0)));
        raw_touch_at(cx, handle, TouchPhase::Moved, point(px(200.0), px(300.0)));
        raw_touch_at(cx, handle, TouchPhase::Moved, point(px(200.0), px(200.0)));
        raw_touch_at(cx, handle, TouchPhase::Ended, point(px(200.0), px(200.0)));
    };

    view.update(cx, |v, cx| v.set_overlay_open(true, cx));
    drag(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.scroll_y),
        before,
        "浮层开着时手指滑动不该带着正文滚"
    );

    view.update(cx, |v, cx| v.set_overlay_open(false, cx));
    drag(cx);
    assert!(
        view.read_with(cx, |v, _| v.scroll_y) > before,
        "收了浮层，同样的滑动照旧滚正文"
    );
}

