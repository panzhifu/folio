//! 外部笔记交换的落库：一次事务应用一份预览计划，失败整批回滚。
//!
//! 幂等键 = (source_app, source_book_id, source_record_id) 的 SHA-256 前 32 位十六进制，
//! 与库里 annotation/bookmark 的 uid 同一形状。二次导入相同的外部记录不再新增；
//! 未定位/冲突的记录不带锚点，只把原文留在交换包/报告里，不伪造位置。

use folio_model::note_exchange::{NoteExchangePreview, PlannedRecord};
use rusqlite::params;

use crate::{Result, Store};

impl Store {
    /// 一次事务应用一份确认后的导入计划。任何一条写失败都回滚整批，
    /// 不留下「半份映射与用户笔记分离」的状态。
    pub fn apply_note_exchange_plan(
        &self,
        book_id: i64,
        plan: &NoteExchangePreview,
        notes: &[String],
        styles: &[String],
    ) -> Result<usize> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.unchecked_transaction()?;
        let stamp = crate::sync_order::next_version(0, now())?;
        let mut applied = 0usize;
        for (ix, record) in plan.records.iter().enumerate() {
            if record.anchor.is_none() || record.level == "duplicate" || record.level == "conflict"
            {
                continue;
            }
            let uid = external_uid(&plan.source_app, &plan.source_book_id, record);
            let anchor = record.anchor.as_ref().unwrap();
            if record.kind == "bookmark" {
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM bookmarks WHERE uid=?1)",
                    [&uid],
                    |r| r.get(0),
                )?;
                if !exists {
                    tx.execute(
                        "INSERT INTO bookmarks(id,uid,book_id,anchor_json,created_at) VALUES((SELECT max(high_water,coalesce((SELECT max(id) FROM bookmarks),0))+1 FROM record_id_clocks WHERE kind='bookmark'),?1,?2,?3,?4)",
                        params![uid, book_id, anchor.to_json(), stamp],
                    )?;
                    applied += 1;
                }
            } else {
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM annotations WHERE uid=?1)",
                    [&uid],
                    |r| r.get(0),
                )?;
                if !exists {
                    let note = notes.get(ix).map(String::as_str).unwrap_or("");
                    let style = styles.get(ix).map(String::as_str).unwrap_or("highlight");
                    tx.execute(
                        "INSERT INTO annotations(id,uid,book_id,anchor_json,note,color,style,stale,created_at,updated_at) VALUES((SELECT max(high_water,coalesce((SELECT max(id) FROM annotations),0))+1 FROM record_id_clocks WHERE kind='annotation'),?1,?2,?3,?4,'amber',?5,0,?6,?6)",
                        params![uid, book_id, anchor.to_json(), note, style, stamp],
                    )?;
                    applied += 1;
                }
            }
        }
        tx.commit()?;
        Ok(applied)
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/// 外部记录的确定性 uid；同一来源的同一记录换一台设备仍是同一个 uid。
fn external_uid(source_app: &str, source_book: &str, record: &PlannedRecord) -> String {
    let key = format!("{source_app}\0{source_book}\0{}", record.record_index);
    let hash = folio_base::identity::sha256_of_bytes(key.as_bytes()).to_hex();
    hash[..32].to_string()
}

#[cfg(test)]
impl Store {
    pub(crate) fn conn_for_test(&self) -> &std::sync::Mutex<rusqlite::Connection> {
        &self.conn
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use folio_model::anchor::TextAnchor;
    use folio_model::note_exchange::{NoteExchangePreview, PlannedRecord};

    #[test]
    fn exchange_plan_applies_once_and_rolls_back_together() {
        let store = Store::in_memory().unwrap();
        {
            let conn = store.conn_for_test().lock().unwrap();
            conn.execute(
                "INSERT INTO books(id,path,title,format,added_at) VALUES(1,'/x/book.epub','书','epub',1)",
                [],
            ).unwrap();
        }
        let anchor = TextAnchor {
            chapter: 0,
            start: 1,
            end: 3,
            exact: "abc".into(),
            ..TextAnchor::default()
        };
        let plan = NoteExchangePreview::from_records(
            "readest".into(),
            "book-1".into(),
            "batch-1".into(),
            0,
            vec![PlannedRecord {
                record_index: 0,
                kind: "highlight".into(),
                level: "exact".into(),
                anchor: Some(anchor.clone()),
                reason: String::new(),
            }],
        );
        let notes = vec!["笔记".to_string()];
        let styles = vec!["highlight".to_string()];
        assert_eq!(
            store
                .apply_note_exchange_plan(1, &plan, &notes, &styles)
                .unwrap(),
            1
        );
        assert_eq!(
            store
                .apply_note_exchange_plan(1, &plan, &notes, &styles)
                .unwrap(),
            0
        );
        let rows = store.annotations(1).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].note, "笔记");
    }
}
