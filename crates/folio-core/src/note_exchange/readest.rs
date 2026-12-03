//! Readest `readest-annotations` v1 的双向适配。
//!
//! 只映射有 Folio 语义的记录（annotation/bookmark/excerpt 的高亮、下划线、书签），
//! 全局标注、手写、XPointer-only 等原样进 `unsupported`，不伪装成普通高亮。
//! 外部时间原样保留在 `raw_times`，绝不写进本地同步逻辑版本。

use std::collections::BTreeMap;

use folio_model::note_exchange::{
    BookIdentity, ExchangePackage, ExchangeRecord, SourceInfo, UnsupportedRecord,
};
use serde::{Deserialize, Serialize};

pub const READEST_FORMAT: &str = "readest-annotations";
pub const READEST_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadestExport {
    #[serde(rename = "$format")]
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub exported_at: i64,
    pub book: ReadestBook,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<ReadestEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadestBook {
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta_hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadestEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cfi: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub style: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default)]
    pub global: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xpointer0: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xpointer1: Option<String>,
    #[serde(default, rename = "createdAt")]
    pub created_at: i64,
    #[serde(default, rename = "updatedAt")]
    pub updated_at: i64,
}

/// 严格解析：格式名或版本不对就拒绝，不把未知版本当空包。
pub fn parse(bytes: &[u8]) -> Result<ExchangePackage, String> {
    let export: ReadestExport =
        serde_json::from_slice(bytes).map_err(|e| format!("Readest JSON 解析失败：{e}"))?;
    if export.format != READEST_FORMAT || export.version != READEST_VERSION {
        return Err(format!(
            "不支持的交换格式 {} v{}（只认 {READEST_FORMAT} v{READEST_VERSION}）",
            export.format, export.version
        ));
    }
    let source_id = export
        .book
        .hash
        .clone()
        .or(export.book.meta_hash.clone())
        .unwrap_or_else(|| export.book.title.clone());
    let mut package = ExchangePackage::new(
        SourceInfo {
            app: "readest".into(),
            app_version: None,
        },
        BookIdentity {
            source_id,
            title: Some(export.book.title.clone()),
            hash_alg: export.book.hash.as_ref().map(|_| "readest-hash".into()),
            hash: export.book.hash.clone(),
            revision: None,
        },
    );
    package.exported_at = export.exported_at;
    for entry in export.annotations {
        let mut raw_times = BTreeMap::new();
        raw_times.insert("createdAt".into(), entry.created_at.to_string());
        raw_times.insert("updatedAt".into(), entry.updated_at.to_string());
        if entry.global || entry.xpointer0.is_some() || entry.xpointer1.is_some() {
            package.unsupported.push(UnsupportedRecord {
                kind: entry.kind.clone(),
                raw: serde_json::to_string(&entry).unwrap_or_default(),
            });
            continue;
        }
        let kind = match entry.kind.as_str() {
            "annotation" | "excerpt" => "highlight",
            "bookmark" => "bookmark",
            other => other,
        };
        package.records.push(ExchangeRecord {
            source_record_id: entry.id,
            id_kind: "id".into(),
            kind: kind.into(),
            cfi: (!entry.cfi.is_empty()).then_some(entry.cfi),
            quote: entry.text,
            note: entry.note,
            color: entry.color,
            raw_times,
            match_level: None,
        });
    }
    Ok(package)
}

/// 生成 Readest JSON：只导出有目标修订验证的 CFI，未定位记录不伪造 CFI 条目。
pub fn generate(package: &ExchangePackage) -> Result<Vec<u8>, String> {
    if package.version != folio_model::note_exchange::EXCHANGE_VERSION {
        return Err(format!("不支持的交换版本 {}", package.version));
    }
    let mut annotations = Vec::new();
    for record in &package.records {
        let Some(cfi) = record.cfi.as_ref().filter(|c| !c.is_empty()) else {
            continue; // 未定位记录留在 Folio 交换格式里，不伪造 Readest 条目
        };
        let kind = match record.kind.as_str() {
            "highlight" | "underline" => "annotation",
            "bookmark" => "bookmark",
            other => other,
        };
        let raw = |key: &str| {
            record
                .raw_times
                .get(key)
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(0)
        };
        annotations.push(ReadestEntry {
            id: record.source_record_id.clone(),
            kind: kind.into(),
            cfi: cfi.clone(),
            text: record.quote.clone(),
            style: String::new(),
            color: record.color.clone(),
            note: record.note.clone(),
            global: false,
            xpointer0: None,
            xpointer1: None,
            created_at: raw("createdAt"),
            updated_at: raw("updatedAt"),
        });
    }
    let export = ReadestExport {
        format: READEST_FORMAT.into(),
        version: READEST_VERSION,
        exported_at: package.exported_at,
        book: ReadestBook {
            title: package.book.title.clone().unwrap_or_default(),
            author: String::new(),
            hash: package.book.hash.clone(),
            meta_hash: None,
        },
        annotations,
    };
    serde_json::to_vec(&export).map_err(|e| format!("Readest JSON 生成失败：{e}"))
}

#[cfg(test)]
mod tests {
    use super::{generate, parse};

    const SAMPLE: &str = r#"{
        "$format":"readest-annotations","version":1,"exportedAt":1700000000,
        "book":{"title":"书","author":"作者","hash":"h"},
        "annotations":[
            {"id":"r1","type":"annotation","cfi":"epubcfi(/6/4!/4/2/1:10)","text":"引文","note":"笔记","style":"highlight","color":"yellow","createdAt":1,"updatedAt":2},
            {"id":"r2","type":"bookmark","cfi":"epubcfi(/6/4!/4/2/1:20)","text":"","note":"","createdAt":3,"updatedAt":4},
            {"id":"r3","type":"annotation","cfi":"","text":"全局","note":"","global":true,"createdAt":5,"updatedAt":6}
        ]
    }"#;

    #[test]
    fn readest_roundtrip_keeps_id_note_and_unsupported_records() {
        let package = parse(SAMPLE.as_bytes()).unwrap();
        assert_eq!(package.records.len(), 2);
        assert_eq!(package.unsupported.len(), 1, "全局标注原文保全");
        assert_eq!(package.records[0].source_record_id, "r1");
        assert_eq!(package.records[0].note, "笔记");
        let bytes = generate(&package).unwrap();
        let back = parse(&bytes).unwrap();
        assert_eq!(back.records.len(), 2);
        assert_eq!(back.records[0].source_record_id, "r1");
        assert_eq!(back.records[0].raw_times.get("updatedAt").unwrap(), "2");
    }

    #[test]
    fn unknown_version_is_rejected_not_treated_as_empty() {
        let bad = SAMPLE.replace("\"version\":1", "\"version\":2");
        assert!(parse(bad.as_bytes()).is_err());
    }

    #[test]
    fn unresolved_records_are_not_fabricated_into_readest() {
        let mut package = parse(SAMPLE.as_bytes()).unwrap();
        package.records[0].cfi = None;
        let bytes = generate(&package).unwrap();
        let back = parse(&bytes).unwrap();
        assert_eq!(back.records.len(), 1, "未定位记录不伪造 CFI 条目");
    }
}
