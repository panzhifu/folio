//! 外部笔记交换的 DTO（N0）。形状显式带 format/version 与原文保全，
//! 内部 uid 与外部记录身份分开：外部幂等键是 (source_app, source_book, source_record_id)。
//!
//! 这个模块只放数据；书匹配、CFI 核验、冲突判定与事务应用都在 folio-core/folio-store。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 交换包格式标识。未知格式或版本必须拒绝应用但保留原文，不静默当空包。
pub const EXCHANGE_FORMAT: &str = "folio-note-exchange";
pub const EXCHANGE_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExchangePackage {
    pub format: String,
    pub version: u32,
    /// 原始导出时间（外部时间单位由 `time_unit` 说明），不当本地同步逻辑版本。
    pub exported_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<String>,
    pub source: SourceInfo,
    pub book: BookIdentity,
    /// 记录上限由 core 在解析时按资源预算检查，这里只带数据。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<ExchangeRecord>,
    /// 不支持的记录（全局标注、手写等）原文保全，不伪装成普通高亮。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<UnsupportedRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceInfo {
    pub app: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BookIdentity {
    /// 来源命名空间 + 源书标识（OPF identifier 等）。
    pub source_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash_alg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    /// 建锚时的内容修订（hash 或 revision 号），不同修订一律预览确认。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExchangeRecord {
    /// 来源记录 ID（缺时用 `id_kind=fingerprint` 的规范指纹）。
    pub source_record_id: String,
    /// `id` / `fingerprint`，决定幂等键的可信度。
    pub id_kind: String,
    /// 记录种类：highlight / underline / bookmark / excerpt 等。
    pub kind: String,
    /// 目标 EPUB 的 CFI（未定位记录可为空）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cfi: Option<String>,
    /// 引文/上下文，用于同修订核验与重定位。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    /// 外部原始时间字段，原样保真，不写进本地 updated_at。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub raw_times: BTreeMap<String, String>,
    /// 导入匹配等级：exact / relocated / unresolved / duplicate / conflict。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_level: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnsupportedRecord {
    pub kind: String,
    /// 原始载荷（JSON 片段或文本），不丢笔记原文。
    pub raw: String,
}

impl ExchangePackage {
    pub fn new(source: SourceInfo, book: BookIdentity) -> Self {
        Self {
            format: EXCHANGE_FORMAT.into(),
            version: EXCHANGE_VERSION,
            exported_at: 0,
            time_unit: None,
            source,
            book,
            records: Vec::new(),
            unsupported: Vec::new(),
        }
    }
}

/// 一条记录的导入判定：目标锚点（能定位时）+ 等级 + 给读者看的理由。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedRecord {
    pub record_index: usize,
    /// 记录种类：highlight / underline / bookmark 等。
    pub kind: String,
    /// exact / relocated / unresolved / duplicate / conflict。
    pub level: String,
    /// 能落库时带目标锚点；未定位/冲突为 `None`（原文仍在 exchange 包里保全）。
    pub anchor: Option<crate::anchor::TextAnchor>,
    pub reason: String,
}

/// 导入预览：一次批次的判定结果，确认前不改库。计数与逐条判定同源。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteExchangePreview {
    pub source_app: String,
    pub source_book_id: String,
    pub import_batch_id: String,
    pub records: Vec<PlannedRecord>,
    pub unsupported_count: usize,
    pub exact: usize,
    pub relocated: usize,
    pub unresolved: usize,
    pub duplicate: usize,
    pub conflict: usize,
}

impl NoteExchangePreview {
    /// 按逐条判定算汇总，避免计数与明细各写一遍漂移。
    pub fn from_records(
        source_app: String,
        source_book_id: String,
        import_batch_id: String,
        unsupported_count: usize,
        records: Vec<PlannedRecord>,
    ) -> Self {
        let count = |level: &str| records.iter().filter(|r| r.level == level).count();
        Self {
            source_app,
            source_book_id,
            import_batch_id,
            exact: count("exact"),
            relocated: count("relocated"),
            unresolved: count("unresolved"),
            duplicate: count("duplicate"),
            conflict: count("conflict"),
            records,
            unsupported_count,
        }
    }
}
