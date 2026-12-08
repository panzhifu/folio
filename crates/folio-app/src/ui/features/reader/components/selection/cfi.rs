//! 选区的 CFI 导出：把章内可见偏移折成 EPUB CFI 并复制。
//!
//! 单独成文件只为守住 `selection.rs` 的行数基线；document 的 owner 仍是 `Book`
//! （`Book::opened()` 返回底层 `OpenedDocument`），这里只借用它，不改状态归属。

use gpui_kit::{ClipboardItem, Context};

use crate::ui::features::reader::model::session::ReaderSession;

impl ReaderSession {
    /// 只有能读到原 OPF 与章节 XHTML 的书才生成 CFI；读不到就安静返回，不伪造定位。
    pub(in crate::ui::features::reader) fn copy_cfi(&mut self, cx: &mut Context<Self>) {
        let Some(selection) = self.selection() else {
            return;
        };
        let (chapter, offset) = (selection.chapter, selection.range.start);
        let Some(book) = self.book() else { return };
        let opened = book.opened();
        let Some(cfi) =
            folio_core::note_exchange::bridge::cfi_for_document(&*opened, chapter, offset)
        else {
            return;
        };
        self.selection_menu_open = false;
        cx.notify();
        cx.write_to_clipboard(ClipboardItem::new_string(cfi));
    }
}
