//! 连续滚动档固定底图（`background-attachment: fixed` 根底图）换章时的接续位移。
//!
//! 锚章迁到另一章时，旧章底图不淡出，而是跟着手指往上滑走、新章底图从下方
//! 接上来 —— 像两张纸上下接续，方向跟正文一致。位移由滚动位置直接算，不用计时。
//! 只记「上一张 fixed 底图是哪一章、哪几张图」，不进排版、不落库。

use super::ReaderSession;

#[derive(Clone, Debug)]
pub(in crate::ui::features::reader) struct FixedArtFade {
    /// 上一张 fixed 底图属于哪一章：接续期间它跟着手指滑走。
    pub chapter: usize,
    /// 那张底图的图片层（哪张图 + 怎么摆），供 `backdrop_decor` 折格子。
    pub pictures: Vec<folio_core::layout::DecorPicture>,
}

impl ReaderSession {
    /// 记录的旧章与当前锚章不同 → 处于接续中（旧图还要画、正文底色要让开）。
    pub(in crate::ui::features::reader) fn fixed_slide_active(
        &self,
        anchor_chapter: usize,
    ) -> bool {
        self.previous_fixed_art
            .as_ref()
            .is_some_and(|f| f.chapter != anchor_chapter)
    }

    /// 把当前章的 fixed 底图记下来，供下次换章接续。
    pub(in crate::ui::features::reader) fn record_fixed_art(
        &mut self,
        chapter: usize,
        pictures: Vec<folio_core::layout::DecorPicture>,
    ) {
        self.previous_fixed_art = Some(FixedArtFade { chapter, pictures });
    }

    /// 接续结束：清掉旧图，回归固定底图的常态绘制。
    pub(in crate::ui::features::reader) fn clear_fixed_art(&mut self) {
        self.previous_fixed_art = None;
    }
}
