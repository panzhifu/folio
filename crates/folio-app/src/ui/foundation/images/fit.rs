//! `object-fit` / `object-position`：替换元素在盒里的采样矩形。
//!
//! 从 `images.rs` 切出来只因为那个文件贴着行数上限；对外路径经 `pub use` 不变。

use folio_core::content::format::css::computed::{
    BackgroundAxis, BackgroundEdge, BackgroundPosition, Length,
};

/// 一张图在它的盒里怎么摆（CSS 的 `object-fit`），绘制那一层用。
///
/// 与 `folio_core::content::format::css::computed::ObjectFit` 一一对应。在这里再落一份
/// 是为了让绘制层不必透过 `folio_core` 的 CSS 模块去取名 —— 那是排版内部的面，界面这一侧
/// 只该拿到「怎么画」这一格。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ObjectFit {
    /// 拉伸填满，不管比例。CSS 初值，也是「以前直接画满盒」的行为。
    #[default]
    Fill,
    /// 保比例缩到盒内，留底。
    Contain,
    /// 保比例铺满盒，超出裁掉。
    Cover,
    /// 原尺寸，超出裁掉。
    None,
    /// `cover` 与 `contain` 里更小的那一个（不放大）。
    ScaleDown,
}

impl From<folio_core::content::format::css::computed::ObjectFit> for ObjectFit {
    fn from(fit: folio_core::content::format::css::computed::ObjectFit) -> Self {
        use folio_core::content::format::css::computed::ObjectFit as Core;
        match fit {
            Core::Fill => Self::Fill,
            Core::Contain => Self::Contain,
            Core::Cover => Self::Cover,
            Core::None => Self::None,
            Core::ScaleDown => Self::ScaleDown,
        }
    }
}

impl ObjectFit {
    /// 把源图（`src_w × src_h`）按这一档摆进 `box_w × box_h` 的盒里，返回要画的矩形
    /// 相对于盒的偏移与尺寸。
    ///
    /// `Fill` 直接铺满；`Contain` 保比例缩到能放下；`Cover` 保比例铺满后**超出盒的那一圈
    /// 由调用方裁**；`None` 原尺寸；`ScaleDown` 是 `None` 与 `Contain` 里不放大、只缩小的
    /// 那一档。`position` 是 `object-position`，缺省居中。
    ///
    /// 源图尺寸拿不到（0）时全部退回铺满 —— 与「以前怎么画」等价，不会把图画成 0 大。
    pub fn placement(
        self,
        src_w: f32,
        src_h: f32,
        box_w: f32,
        box_h: f32,
        position: BackgroundPosition,
    ) -> (f32, f32, f32, f32) {
        let fill = (0.0, 0.0, box_w, box_h);
        if src_w <= 0.0 || src_h <= 0.0 || box_w <= 0.0 || box_h <= 0.0 {
            return fill;
        }
        let contain = (box_w / src_w).min(box_h / src_h);
        let cover = (box_w / src_w).max(box_h / src_h);
        let (w, h) = match self {
            Self::Fill => (box_w, box_h),
            Self::Contain => (src_w * contain, src_h * contain),
            Self::Cover => (src_w * cover, src_h * cover),
            Self::None => (src_w, src_h),
            Self::ScaleDown => {
                let scale = contain.min(1.0);
                (src_w * scale, src_h * scale)
            }
        };
        (
            position_offset(box_w - w, &position.x),
            position_offset(box_h - h, &position.y),
            w,
            h,
        )
    }
}

/// `object-position` 一轴的落点；百分比与关键字都按「盒 − 图」的余量折，
/// 与 `background-position` 同一口径。
fn position_offset(free: f32, axis: &BackgroundAxis) -> f32 {
    match axis {
        BackgroundAxis::Length(length) => resolve_length(*length, free).unwrap_or(0.0),
        BackgroundAxis::Fraction(fraction) => free * fraction,
        BackgroundAxis::Edge(edge, offset) => {
            let push = offset
                .and_then(|length| resolve_length(length, free))
                .unwrap_or(0.0);
            match edge {
                BackgroundEdge::Start => push,
                BackgroundEdge::Center => free / 2.0 + push,
                BackgroundEdge::End => free - push,
            }
        }
    }
}

fn resolve_length(length: Length, basis: f32) -> Option<f32> {
    match length {
        Length::Px(value) => Some(value),
        Length::Percent(percent) => Some(percent * basis),
        Length::Ch(_, fallback) => Some(fallback),
        Length::Auto => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{BackgroundAxis, BackgroundEdge, Length, position_offset};

    /// 边缘语法里的内推量：从起始边量是 `push`，从结束边量是 `free - push`。
    #[test]
    fn edge_offsets_push_the_box_away_from_the_named_side() {
        let end = BackgroundAxis::Edge(BackgroundEdge::End, Some(Length::Px(10.0)));
        assert_eq!(position_offset(100.0, &end), 90.0);
        let start = BackgroundAxis::Edge(BackgroundEdge::Start, Some(Length::Px(20.0)));
        assert_eq!(position_offset(100.0, &start), 20.0);
    }
}
