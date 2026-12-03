//! 外部笔记交换：N0 模型在 folio-model，这里放格式适配（Readest）与解析/生成行为。
//! 书匹配、CFI 核验、冲突判定与事务应用属于后续阶段，这里只做数据往返与未知版本拒绝。

pub mod bridge;
pub mod readest;

pub use folio_model::note_exchange as model;
