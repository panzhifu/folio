//! 冷开书的后台读盘结果与共同收尾。从 content_update.rs 拆出以守住该文件存量阈值。
//! token 防换书 / 关闭后的迟到结果装错书；warm 重开仍走同步快路。

use std::sync::Arc;

use folio_core::Locator;
use folio_core::content::document::Document as OpenedDocument;
use folio_core::store::{RevisionFence, RevisionLease};
use gpui_kit::{AppContext as _, Context, Hsla};

use crate::ui::features::reader::model::book::Book;
use crate::ui::features::reader::model::chrome::PageMode;
use crate::ui::features::reader::model::fixed_book::FixedBook;
use crate::ui::features::reader::model::session::{ReaderSession, Source};
use crate::ui::services::source_updates;

impl ReaderSession {
    /// 冷开书后台读盘完成：核对 token，装文档并接共同尾部。
    pub(in crate::ui::features::reader) fn finish_cold_open(
        &mut self,
        book_id: i64,
        fence: RevisionFence,
        lease: RevisionLease,
        result: std::result::Result<Arc<dyn OpenedDocument>, String>,
        mode: String,
        locator: Locator,
        page_bg: Option<Hsla>,
        cx: &mut Context<Self>,
    ) {
        let Some(token) = self.content_version.cold_open else {
            return;
        };
        if (token.book_id, token.fence) != (book_id, fence) {
            drop(lease);
            return;
        }
        self.content_version.cold_open = None;
        self.content_version.opening = token.opening_before;
        self.open_prewarm = token.prewarm_before;
        let store = self.store.clone().expect("冷开书必有 store");
        let doc = match result {
            Ok(doc) => doc,
            Err(error) => {
                self.content_version.failure = Some(error);
                if self.book_id.is_none() {
                    self.content_version.opening = Some(book_id);
                }
                if self.content_version.lease.is_none() {
                    self.content_version.lease = self
                        .book_id
                        .zip(self.content_version.fence)
                        .and_then(|(id, fence)| store.retain_revision(id, fence).ok());
                }
                drop(lease);
                cx.notify();
                return;
            }
        };
        self.persist_position();
        self.stop_speech();
        self.flush_book_settings(cx);
        self.settle_reading();
        self.content_version.lease = Some(lease);
        self.content_version.fence = Some(fence);
        self.content_version.pending = None;
        self.content_version.failure = None;
        self.content_version.opening = None;
        self.content_version.opened_from_revision = true;
        let _ = store.touch_opened(book_id);
        self.apply_book_settings(book_id, cx);
        crate::ui::foundation::reading_theme::set_page_bg(page_bg);
        let warm = doc.clone();
        cx.background_spawn(async move { warm.warm() }).detach();
        self.source = if doc.is_fixed() {
            Source::Fixed(Box::new(FixedBook::new(doc, locator.clone())))
        } else {
            Source::Book(Box::new(Book::new(
                doc,
                self.prefs.clone(),
                locator.clone(),
            )))
        };
        self.atlas.update(cx, |atlas, cx| atlas.clear(cx));
        let known = folio_core::text::cached_known_families(|| cx.text_system().all_font_names());
        self.font_cache.reset((*known).clone());
        self.finish_open_common(book_id, fence, mode, locator, cx);
    }

    /// 冷 / 暖开书共同的收尾：重置各类会话状态并恢复阅读位置。
    pub(in crate::ui::features::reader) fn finish_open_common(
        &mut self,
        book_id: i64,
        fence: RevisionFence,
        mode: String,
        locator: Locator,
        cx: &mut Context<Self>,
    ) {
        self.book_fonts_rev = self.book().map(|book| book.fonts_revision()).unwrap_or(0);
        self.clear_selection();
        self.footnote = None;
        self.jump_back = None;
        self.mode = PageMode::from_storage_name(&mode);
        self.mode_undecided = mode.is_empty();
        self.reset_fixed_zoom();
        self.turn = None;
        self.pending_turn = None;
        self.pending_chapter_turn = None;
        self.swipe = None;
        self.capture_dirty = true;
        self.capture_box_dirty = true;
        self.captured_page = None;
        self.captured_size = None;
        self.captured_back = None;
        self.captured_incoming = None;
        self.capture_committed = Default::default();
        self.capture_back_committed = Default::default();
        self.capture_incoming_committed = Default::default();
        self.curl_bake_origin = Default::default();
        self.incoming_bake_origin = Default::default();
        // 同书同版本重开也真要重画一次：Document 的表留着，但这一帧仍得把首屏字形
        // 重新 paint 进 GPUI 图集。阅读页据此罩一张纸色盖布，下一帧揭开。
        self.open_prewarm = true;
        self.book_id = Some(book_id);
        let store = self.store.clone().expect("开书必有 store");
        self.read = store
            .read_chapters_for_revision(book_id, fence)
            .unwrap_or_default();
        self.begin_reading(cx);
        self.load_annotations();
        self.load_bookmarks();
        self.undo = None;
        self.undo_seq = self.undo_seq.wrapping_add(1);
        self.translation = None;
        self.translation_seq = self.translation_seq.wrapping_add(1);
        self.ai = None;
        self.ai_seq = self.ai_seq.wrapping_add(1);
        self.dictionary = None;
        self.dictionary_seq = self.dictionary_seq.wrapping_add(1);
        self.rules_draft = None;
        self.rules_draft_seq = self.rules_draft_seq.wrapping_add(1);
        self.close_image_viewer(cx);
        self.rebuild_image_sequence();
        self.stack_motion = None;
        self.scroll_y = 0.0;
        self.page = 0;
        self.wheel_accum = 0.0;
        self.content_height = 0.0;
        self.saved_chapter = locator.chapter as usize;
        self.saved_offset = locator.offset;
        self.pend_restore((self.mode.is_continuous() || locator.offset > 0).then_some(locator));
        self.refresh_content_update(cx);
        if let Some((bookmark, id)) = self.content_version.jump_record.take() {
            self.goto_record(bookmark, id, cx);
        }
        source_updates::poll_now(cx);
    }
}
