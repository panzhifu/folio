//! 外壳转场的纯判据：方向、位移、淡入淡出。
//! 抽成子模块是为 FOLIO-GOV-004：`shell/mod.rs` 只在债务基线上，只许变短。

use gpui_kit::base::NavOperation;
use gpui_kit::base::motion::{PresencePhase, PresenceSample};

/// 画在上面那一张在转场里走的距离，按视口宽的比例。
pub(super) const LEAVE: f32 = 0.35;
/// 进书时阅读层从右边多远淡入。Readest 的 view-transition 用 30px 的小幅滑动，
/// 比整页宽的比例轻得多 —— 书不是从远处飞进来，是从架面上轻轻浮起来。
pub(super) const ENTER_DISTANCE: f32 = 30.0;
/// 底下一张走的距离：只走这一小段。两张同向、不同速才读成「一摞纸被抽走」，
/// 走同样的量就是两张卡片各自平移。
pub(super) const FOLLOW: f32 = 0.12;

/// 一页在转场中的横向位移与不透明度。
///
/// 抽成纯函数是为了钉住**方向**：返回时正文往右走、架面从左外滑回来；进书正好反过来。
/// 接反了不报错，只会在真机上读成「书是从右边来的」，而这一层是宿主测试唯一摸得到的地方。
///
/// `progress` 是 `NavStack` 已经过完缓动的那个数：0 = 刚起步，1 = 动完。
pub(super) fn nav_offset(
    operation: NavOperation,
    phase: PresencePhase,
    progress: f32,
    width: f32,
) -> (f32, f32) {
    match (operation, phase) {
        // 返回：被弹掉的那一张画在上面，往右走满 `LEAVE` 并淡出。全场只有它淡 —— 它是唯一
        // 一张「身后露出别的东西」的，淡入的那一张身后只有外壳背景。
        (NavOperation::Pop, PresencePhase::Exiting) => (width * LEAVE * progress, 1.0 - progress),
        (NavOperation::Pop, PresencePhase::Entering) => (-width * FOLLOW * (1.0 - progress), 1.0),
        // 进书：新那一张从右外走满 `LEAVE` 盖上来，底下那一张往左退 `FOLLOW`，两张都不淡。
        (NavOperation::Push | NavOperation::Replace, PresencePhase::Entering) => {
            (width * LEAVE * (1.0 - progress), 1.0)
        }
        (NavOperation::Push | NavOperation::Replace, PresencePhase::Exiting) => {
            (-width * FOLLOW * progress, 1.0)
        }
        // 栈定住的时候 `NavStack` 给的是 `Present` 且 `operation` 为 `None`，走不到这里；
        // 这一支只负责把 match 补全，不让漏档变成编译期的猜测。
        _ => (0.0, 1.0),
    }
}

/// 阅读层在进出那一段里的位移与不透明度。
///
/// `Presence` 报的是「还有多在场」（进场 0→1、退场 1→0），而 [`nav_offset`] 要的是「这一趟
/// 走了多远」—— 进场那一段两者同向，退场那一段正好相反。这一格就是把两句话接对头的地方：
/// 接反了不报错，画面是「书一边出现一边往右 drift 走」。
///
/// 定住（`Present` / `Absent`）时一个样式都不加。
pub(super) fn layer_offset(phase: PresencePhase, present: f32, width: f32) -> (f32, f32) {
    match phase {
        PresencePhase::Exiting => nav_offset(
            NavOperation::Pop,
            PresencePhase::Exiting,
            1.0 - present,
            width,
        ),
        // 进书：整层从右 30px 滑入，但 alpha 恒为 1 —— 这一层盖在书架之上，
        // 半透明会让底下书架的书名与阅读页正文叠成一层「重影」。Readest 的
        // 淡入之所以不重影，是因为它淡的是整页快照、底下同时淡出；我们没有
        // 那套双快照交叉，就让新层始终不透明，只留位移表达「浮上来」。
        PresencePhase::Entering => (ENTER_DISTANCE * (1.0 - present), 1.0),
        _ => (0.0, 1.0),
    }
}

/// 导航栏在书盖上来时还剩多少可见度。`Presence` 的 `progress` 说的是书「在场多少」：
/// 进场 0→1、退场 1→0，正好是导航该留下的那一半。
pub(super) fn nav_opacity(sample: Option<PresenceSample>) -> f32 {
    sample.map_or(1.0, |sample| 1.0 - sample.progress)
}
