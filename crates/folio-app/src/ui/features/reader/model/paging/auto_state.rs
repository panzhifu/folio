//! 自动前进那一帧的在途状态，从 `paging.rs` 分出来只为文件规模基线。

/// 自动前进那一帧的在途状态：上一帧的时刻、分页档攒下的间隔债、滚动档攒下的
/// 不足 1px 的余数。
///
/// 推进由**渲染帧**驱动（`view::body::render`），不再有 16ms 后台定时器：那条
/// 定时器与 vsync 的 16.67ms 互相拍频，有的帧收到 0 次推进、有的收到 2 次，
/// 读起来就是「自动滚动在抖」。帧驱动保证每画一帧恰好推一次。
pub(in crate::ui::features::reader) struct AutoState {
    pub(super) last: std::time::Instant,
    pub(super) debt: f32,
    /// 滚动档不足 1 逻辑像素的那点位移：攒到整 1px 才落到 `scroll_y`。
    /// 慢速档（2 页/分 ≈ 每帧 0.3px）才不会被 0.5px 死区逐帧吞掉、
    /// 攒几帧突然跳一下。
    pub(super) remainder: f32,
    /// 滚动档这一趟的时间轴起点：推进量按 `speed × (now − origin) + origin_scroll` 算，
    /// 而不是逐帧累加 dt。
    ///
    /// 逐帧累加的问题在**抖动**：`now` 来自 `Instant::now()`，帧间隔本身在
    /// 16.0 / 16.8 / 17.2 ms 之间跳，累加出来的位移跟着一帧快一帧慢。时间轴每帧只
    /// 重新折一次「从起点到现在走了多远」，帧间隔跳多少都不影响这一帧该在的位置 ——
    /// 掉帧时它自己追上，停顿一段再回来也不会多推。
    pub(super) origin: std::time::Instant,
    /// 时间轴起点对应的那个 `scroll_y`。读者手动滚动、或坐标链补偿挪了位置时，
    /// 这一格跟着重设 —— 否则「读者拖了 100px」会被下一帧的时间轴抹掉。
    pub(super) origin_scroll: f32,
    /// 时间轴是否已经起表。`false` = 刚开自动 / 刚切到滚动档 / 刚被挪过，下一帧
    /// 才把起点与基准一起记下。
    pub(super) timed: bool,
    /// 视口高（逻辑像素），折「一页 = 一屏」用。会话自己不存屏高 —— `mark_scroll`
    /// 每帧从视图递进来，开着自动时顺手喂一份；默认 600 是第一次推进前的兜底。
    pub(in crate::ui::features::reader) viewport: f32,
}

impl Default for AutoState {
    fn default() -> Self {
        Self {
            last: std::time::Instant::now(),
            debt: 0.0,
            remainder: 0.0,
            origin: std::time::Instant::now(),
            origin_scroll: 0.0,
            timed: false,
            viewport: 600.0,
        }
    }
}

