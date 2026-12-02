//! Grid 命名线的解析与名字→线号查询。
//!
//! 从 `computed/apply/values.rs` 切出来守行数基线；这里只处理 `[name]` 这种
//! 线名 token，尺寸轨道仍由 `apply_grid_tracks` 自己解析。

/// 把 token 流里的 `[name ...]` 抽成每张显式线的名字表。
///
/// CSS 的线号从 1 起、`N` 条轨道有 `N+1` 条线；返回的 `lines[i]` 是第 `i+1` 条线上的
/// 所有名字。只有尺寸 token 不计入；`[]` 或格式不对的块整条判失败。
pub(crate) fn parse_line_names(tokens: &[String]) -> Option<Vec<Vec<String>>> {
    let mut lines: Vec<Vec<String>> = vec![Vec::new()];
    let mut saw_track = false;
    for token in tokens {
        if token.starts_with('[') {
            if !token.ends_with(']') || token.len() <= 2 {
                return None;
            }
            let inner = &token[1..token.len() - 1];
            for name in inner.split_whitespace() {
                lines
                    .last_mut()
                    .expect("lines 至少有一个空槽")
                    .push(name.to_string());
            }
        } else {
            if !saw_track {
                // 第一条尺寸 token 已由调用方计数；这里只补线槽。
                saw_track = true;
            }
            lines.push(Vec::new());
        }
    }
    Some(lines)
}

/// 名字→1-based 线号；同一名字出现多次时取第一次（最小可行口径）。
pub fn resolve_named_line(lines: &[Vec<String>], name: &str) -> Option<u16> {
    lines
        .iter()
        .position(|names| names.iter().any(|n| n == name))
        .map(|i| (i + 1) as u16)
}

/// `[name]` token 之外的 ident 是否可作单端命名线（字母/连字符/下划线）。
pub(crate) fn is_line_name(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphabetic() || b == b'-' || b == b'_')
}
