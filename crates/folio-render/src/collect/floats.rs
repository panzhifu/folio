//! 浮动盒让宽的纯查询：行带让宽表与 clear 的净空。
//!
//! 从 `collect.rs` 切出来只因为那份文件贴着行数基线；只读 `Ctx::floats`，
//! 不改摆放、不写缓存，所以搬到这里与留在原处的语义一字不差。

use super::Ctx;
use folio_format::css::computed::Clear;

impl<'a> Ctx<'a> {
    /// 行带 `[top, top + band)` 上被浮动盒占掉的 `(左, 右)` 两段宽，相对内容盒 `[x, x+width]`。
    pub(super) fn float_insets(&self, x: f32, width: f32, top: f32, band: f32) -> (f32, f32) {
        let mut left = 0.0f32;
        let mut right = 0.0f32;
        for f in &self.floats {
            if !f.overlaps(top, band) {
                continue;
            }
            if f.right {
                right = right.max((x + width - f.x).max(0.0));
            } else {
                left = left.max((f.x + f.width - x).max(0.0));
            }
        }
        (left.min(width), right.min(width))
    }

    /// 正文逐行的 `(左, 右)` 让宽表；没有浮动盒给 `None`。
    ///
    /// 表长按浮动盒下缘估：真实行顶要等摆放才知道，而摆放必须先有宽度 —— 两趟不能互相问。
    /// 于是按名义行高定档、摆放照计划走；夹大字号时最多差一档，是有界近似而非漂移。
    pub(super) fn float_bands(
        &self,
        x: f32,
        y: f32,
        width: f32,
        line_px: f32,
    ) -> Option<Vec<(f32, f32)>> {
        if self.floats.is_empty() {
            return None;
        }
        let lowest = self.floats.iter().fold(y, |acc, f| acc.max(f.bottom()));
        let rows = (((lowest - y) / line_px).ceil() as usize) + 2;
        Some(
            (0..rows)
                .map(|k| self.float_insets(x, width, y + k as f32 * line_px, line_px))
                .collect(),
        )
    }

    /// `clear` 要把这一块推到多低：受影响那一侧所有浮动盒下缘的最大值，`None` = 无需让。
    /// 左右分别算：`clear: right` 不该被左边的空位白挪一段。
    pub(super) fn clear_bottom(&self, clear: Clear) -> Option<f32> {
        if clear == Clear::None {
            return None;
        }
        self.floats
            .iter()
            .filter(|f| match clear {
                Clear::Left => !f.right,
                Clear::Right => f.right,
                _ => true,
            })
            .map(|f| f.bottom())
            .reduce(f32::max)
    }
}
