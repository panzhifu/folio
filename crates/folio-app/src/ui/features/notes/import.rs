//! 笔记页的「导入外部笔记」：选 Readest JSON → 对当前书定位成预览 → 确认后一次事务落库。
//!
//! 状态归 `NotesView`（这一屏自己的动作），重活（读文件、CFI 定位）在后台线程，
//! 只有弹确认框与写库回到界面线程。未定位与不支持的记录只进预览计数，
//! 确认后也不伪造位置 —— 原文留在交换包里，不降章首、不猜锚点。

use std::sync::Arc;

use gpui_kit::PathPromptOptions;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::component::{Sizable as _, WindowExt as _};
use gpui_kit::{AnyElement, App, AppContext as _, Context, Entity, IntoElement, Window};

use crate::ui::features::notes::NotesView;
use crate::ui::services::app_store;
use crate::ui::services::l10n::{tf, tr};

/// 一次导入的中间结果，活着只为把确认框的计数和落库用的数组绑在同一份数据上。
struct ImportDraft {
    preview: folio_core::note_exchange::model::NoteExchangePreview,
    notes: Vec<String>,
    styles: Vec<String>,
}

impl NotesView {
    /// 弹层 header 上那颗「导入」。作用对象是这一本（与旁边的导出同一条纪律）。
    pub(in crate::ui::features::notes) fn import_button(
        &self,
        book_id: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.entity().clone();
        let label = tr(cx, "notes.import");
        let hint = tr(cx, "notes.import_hint");
        Button::new("notes-import")
            .ghost()
            .small()
            .icon(gpui_kit::assets::IconName::FileUp)
            .tooltip(hint)
            .accessibility_label(label)
            .on_click(move |_, window, cx| {
                view.update(cx, |this, cx| this.pick_note_file(book_id, window, cx));
            })
            .into_any_element()
    }

    /// 选一个 Readest JSON。取消、选错、解析失败都不改库。
    fn pick_note_file(&mut self, book_id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = app_store::handle(cx) else {
            return;
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let view = cx.entity().clone();
        window
            .spawn(cx, async move |async_cx| {
                let path = match receiver.await {
                    Ok(Ok(Some(paths))) => paths.into_iter().next(),
                    _ => None,
                };
                let Some(path) = path else { return };
                let read = async_cx
                    .background_spawn(async move { std::fs::read(&path) })
                    .await;
                let bytes = match read {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        tracing::warn!(?err, "笔记: 读交换文件失败");
                        return;
                    }
                };
                let opened = store.acquire_revision(book_id).ok();
                let draft = async_cx
                    .background_spawn(async move {
                        let package = folio_core::note_exchange::readest::parse(&bytes).ok()?;
                        let leased = opened?;
                        let document = folio_core::ingest::updates::open_revision_document(
                            leased.snapshot,
                            None,
                        )
                        .ok()?;
                        let (preview, notes, styles) =
                            folio_core::note_exchange::bridge::preview_for_document(
                                &*document, &package,
                            );
                        Some(Arc::new(ImportDraft {
                            preview,
                            notes,
                            styles,
                        }))
                    })
                    .await;
                let Some(draft) = draft else {
                    tracing::warn!(book_id, "笔记: 交换包无法对这本书定位");
                    let _ = async_cx.update(|window, cx| {
                        window.push_notification(
                            gpui_kit::component::notification::Notification::warning(tr(
                                cx,
                                "notes.import_failed",
                            )),
                            cx,
                        );
                    });
                    return;
                };
                let _ = async_cx.update(|window, cx| {
                    show_import_dialog(view.clone(), book_id, draft, window, cx);
                });
            })
            .detach();
    }

    /// 真正落库：一次事务应用可定位的记录，未定位的留在包里不伪造位置。
    fn apply_import(&mut self, book_id: i64, draft: &ImportDraft, cx: &mut Context<Self>) {
        let Some(store) = app_store::handle(cx) else {
            return;
        };
        match store.apply_note_exchange_plan(book_id, &draft.preview, &draft.notes, &draft.styles) {
            Ok(n) => {
                tracing::info!(book_id, n, "笔记: 导入交换包");
                self.refresh(cx);
            }
            Err(err) => tracing::error!(book_id, ?err, "笔记: 导入事务失败，整批未写"),
        }
    }
}

/// 预览计数 + 确认。计数从 `NoteExchangePreview` 的同一份明细算，不另写一遍。
fn show_import_dialog(
    view: Entity<NotesView>,
    book_id: i64,
    draft: Arc<ImportDraft>,
    window: &mut Window,
    cx: &mut App,
) {
    let title = tr(cx, "notes.import_preview_title");
    let body = tf(
        cx,
        "notes.import_preview_body",
        &[
            ("exact", &draft.preview.exact),
            ("unresolved", &draft.preview.unresolved),
            ("duplicate", &draft.preview.duplicate),
            ("unsupported", &draft.preview.unsupported_count),
        ],
    );
    let ok = tf(cx, "notes.import_confirm", &[("n", &draft.preview.exact)]);
    let cancel = tr(cx, "shelf.cancel");
    window.open_alert_dialog(cx, move |alert, _, _| {
        let on_ok_view = view.clone();
        let on_ok_draft = draft.clone();
        let on_ok_body = body.clone();
        let on_ok_ok = ok.clone();
        let on_ok_cancel = cancel.clone();
        alert
            .title(title.clone())
            .description(on_ok_body)
            .confirm()
            .button_props(
                DialogButtonProps::default()
                    .ok_text(on_ok_ok)
                    .ok_variant(ButtonVariant::Primary)
                    .cancel_text(on_ok_cancel)
                    .on_ok(move |_, _, cx| {
                        let on_ok_draft = on_ok_draft.clone();
                        let _ = on_ok_view
                            .update(cx, |this, cx| this.apply_import(book_id, &on_ok_draft, cx));
                        true
                    }),
            )
    });
}
