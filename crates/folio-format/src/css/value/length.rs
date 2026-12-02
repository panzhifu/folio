//! `ch` 的单位解析：留成倍数与 0.5em 近似，真 advance 到排版期再折。

use super::Length;

/// 若 `value` 是 `ch` 长度，返回 `(倍数, 0.5em 近似 px)`；否则 `None`。
pub(super) fn ch(value: &str, font_size: f32) -> Option<Length> {
    let v = value.trim().to_ascii_lowercase();
    let number = v.strip_suffix("ch")?;
    let n: f32 = number.trim().parse().ok()?;
    Some(Length::Ch(n, n * font_size * 0.5))
}
