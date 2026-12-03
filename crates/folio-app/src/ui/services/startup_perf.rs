//! 启动分段计时。
//!
//! 口径与 `reader::model::perf` 一致：量时间、不进断言，只在
//! `logging.targets = ["folio_app::perf=debug"]` 时打一条。`Instant` 本身很便宜，
//! 不因为探针关闭就删掉调用点；输出前先查 `enabled!`，不把整份启动降成 DEBUG。
//!
//! 日志只写阶段名和毫秒数，不写路径、配置或用户数据。

use std::sync::OnceLock;
use std::time::{Duration, Instant};

static PROCESS_START: OnceLock<Instant> = OnceLock::new();

/// 记下进程起点。重复调用只保留第一次。
pub fn process_start() -> Instant {
    *PROCESS_START.get_or_init(Instant::now)
}

/// 输出从进程起点到当前的累计耗时。
pub fn note_since_start(stage: &'static str) {
    if let Some(start) = PROCESS_START.get()
        && tracing::enabled!(target: "folio_app::perf", tracing::Level::DEBUG)
    {
        tracing::debug!(
            target: "folio_app::perf",
            stage,
            total_ms = elapsed_ms(start.elapsed()),
            "startup"
        );
    }
}

/// 输出一段工作的耗时。
pub fn note_duration(stage: &'static str, started: Instant) {
    if tracing::enabled!(target: "folio_app::perf", tracing::Level::DEBUG) {
        tracing::debug!(
            target: "folio_app::perf",
            stage,
            duration_ms = elapsed_ms(started.elapsed()),
            "startup"
        );
    }
}

/// 毫秒取整：日志够用，避免浮点格式把每阶段多打成一串小数。
pub fn elapsed_ms(elapsed: Duration) -> u64 {
    elapsed.as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::elapsed_ms;
    use std::time::Duration;

    #[test]
    fn startup_perf_elapsed_ms_truncates_to_milliseconds() {
        assert_eq!(elapsed_ms(Duration::from_millis(0)), 0);
        assert_eq!(elapsed_ms(Duration::from_millis(12)), 12);
        assert_eq!(elapsed_ms(Duration::from_micros(1999)), 1);
    }
}
