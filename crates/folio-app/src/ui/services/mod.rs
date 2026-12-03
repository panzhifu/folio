//! 服务：应用级单例与后台管线。
//!
//! 这一层与 [`super::foundation`] 的差别是**生命周期**：地基里的是纯函数和常量，这里每个
//! 模块都持着活的东西 —— 配置实体、书库连接、导入作业池、文件夹监听、传书服务器。
//! 它们可能在后台线程上活着，界面只是拿一个句柄去问或去改。
//!
//! 这里**不出现元素树**（没有 `AnyElement`、没有 `impl Render`）：服务不知道谁在看它。

pub mod activation;
pub mod ai;
pub mod app_store;
pub mod backup;
pub mod cloud_auth;
pub mod cloud_link;
pub mod cloud_providers;
pub mod cloud_upload;
pub mod config;
/// 调试页的读数。页面本身只在 debug 构建或 `debug-ui` 特性下登记，这一份跟着一起编。
#[cfg(any(debug_assertions, feature = "debug-ui"))]
pub mod debug_panel;
pub mod dictionary;
pub mod feedback;
pub mod import_queue;
pub mod intent_import;
pub mod l10n;
pub mod lansync;
pub mod library;
pub mod motion;
pub mod net_watch;
pub mod resident;
pub mod routing;
pub mod source_updates;
pub mod speech;
pub mod speech_remote;
pub mod startup_perf;
pub mod stealth;
pub mod storage;
pub mod sync;
pub mod transfer;
pub mod update;
pub mod user_fonts;
pub mod watch;
