//! 便签图标的独立命中区：绘制时登记窗口矩形，事件时先查它，
//! 不再依赖批注那几块文本矩形（图标挪到行盒外也点得着）。

use gpui_kit::{Bounds, Pixels, Point};

/// 一枚便签图标的命中矩形与它所属的批注身份。
#[derive(Clone)]
pub(in crate::ui::features::reader) struct NoteHit {
    pub(in crate::ui::features::reader) chapter: usize,
    pub(in crate::ui::features::reader) range: std::ops::Range<usize>,
    pub(in crate::ui::features::reader) id: i64,
    pub(in crate::ui::features::reader) rect: Bounds<Pixels>,
    pub(in crate::ui::features::reader) frame: u64,
}

/// 按窗口坐标找最近几帧登记过的图标；后画的压在上面，倒序取。
pub(in crate::ui::features::reader) fn note_hit_at(
    hits: &std::cell::RefCell<Vec<NoteHit>>,
    frame: u64,
    at: Point<Pixels>,
) -> Option<NoteHit> {
    let fresh = frame.saturating_sub(2);
    hits.borrow()
        .iter()
        .rev()
        .find(|hit| hit.frame >= fresh && hit.rect.contains(&at))
        .cloned()
}

/// 绘制便签图标时登记其窗口矩形（只在非捕获副本那一份调用）。
pub(in crate::ui::features::reader) fn register(
    hits: &std::cell::RefCell<Vec<NoteHit>>,
    frame: u64,
    chapter: usize,
    range: std::ops::Range<usize>,
    id: i64,
    rect: Bounds<Pixels>,
) {
    hits.borrow_mut().push(NoteHit {
        chapter,
        range,
        id,
        rect,
        frame,
    });
}
