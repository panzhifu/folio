//! 块级多栏容器（`columns` / `column-count` / `column-width`）的纯尺寸数学。
//!
//! 栏数解算与配平这两个数不碰排版表，独立可测；盒子摆放与平移在
//! `collect::columns_layout`。降级口径写在 `ComputedStyle::column_count` 上。

use folio_format::css::computed::{ColumnFill, ComputedStyle};

/// 多栏容器的解算结果：栏数与栏缝。
///
/// `gap` 是折好的 px（`column-gap` 没写时取 `normal` = 1em）；`count ≥ 2` 才是
/// 多栏，折出 1 栏的容器退回普通块流，与没写一样。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub count: u16,
    pub gap: f32,
    /// `column-fill`：`Balance` 走最小化最大栏高，`Auto` 按序装满。
    pub fill: ColumnFill,
}

/// 解一份多栏方案。`column-count` 优先；只写 `column-width` 时按 CSS 的
/// 「先塞满再折栏」公式折出栏数（`(盒 + 缝) / (栏 + 缝)` 向下取整，至少 1）。
/// 两条都没写（或宽度非正）不是多栏。
pub fn plan(
    count: Option<u16>,
    width: Option<f32>,
    gap: f32,
    content_w: f32,
    fill: ColumnFill,
) -> Option<Plan> {
    let gap = gap.max(0.0);
    let n = match (count, width) {
        (Some(n), _) => n,
        (None, Some(w)) if w > 0.0 && content_w.is_finite() => {
            (((content_w + gap) / (w + gap)).floor().max(1.0)) as u16
        }
        _ => return None,
    };
    (n >= 2).then_some(Plan {
        count: n,
        gap,
        fill,
    })
}

/// 从计算样式解一份多栏方案；缝没写取 `normal` = 1em（多栏语境的初值，与 Flex
/// 那一档「`normal` = 0」不同源，别共用一把尺）。
pub fn plan_for(style: &ComputedStyle, content_w: f32) -> Option<Plan> {
    let gap = style
        .column_gap
        .map(|l| l.resolve(content_w).max(0.0))
        .unwrap_or(style.font_size);
    plan(
        style.column_count,
        style.column_width.map(|l| l.resolve(content_w)),
        gap,
        content_w,
        style.column_fill,
    )
}

/// 把一列已量好的单元高**贪心装进 `count` 栏**：目标栏高 = 总高 ÷ 栏数，
/// 当前栏装不下（且非空）就换下一栏；最后一栏收走全部剩余。
///
/// CSS 的配平是最小化最大栏高，那是 NP 难的一档；贪心按序装栏是它的
/// 一阶近似——单元按文档序进栏、栏内次序不乱，栏高差一截是允许的降级
/// （记在 `ComputedStyle::column_count` 的文档上）。权重带上各单元的
/// 上外边距，首栏不空时才不至于把第一个单元顶格。
pub fn balance(weights: &[f32], count: u16, fill: ColumnFill) -> Vec<Vec<usize>> {
    if weights.is_empty() || count == 0 {
        return (0..count).map(|_| Vec::new()).collect();
    }
    match fill {
        ColumnFill::Auto => pack(weights, weights.iter().sum::<f32>() / count as f32, count),
        ColumnFill::Balance => balanced(weights, count),
    }
}

/// 按 `target` 一栏高贪心装满：当前栏放不下（且非空）就换下一栏，最后一栏收走剩余。
fn pack(weights: &[f32], target: f32, count: u16) -> Vec<Vec<usize>> {
    let mut columns: Vec<Vec<usize>> = (0..count).map(|_| Vec::new()).collect();
    let mut col = 0usize;
    let mut filled = 0.0f32;
    for (i, &w) in weights.iter().enumerate() {
        let overflow = filled > 0.0 && filled + w > target;
        let last = col == columns.len() - 1;
        if overflow && !last {
            col += 1;
            filled = 0.0;
        }
        columns[col].push(i);
        filled += w;
    }
    columns
}

/// 按 `target` 一栏高装，需要几栏。与 [`pack`] 同一套判据，只是不记账。
fn columns_for(weights: &[f32], target: f32) -> usize {
    let mut columns = 1usize;
    let mut filled = 0.0f32;
    for &w in weights {
        if filled > 0.0 && filled + w > target {
            columns += 1;
            filled = 0.0;
        }
        filled += w;
    }
    columns
}

/// `column-fill: balance`：把 `n` 个单元按文档序切成至多 `count` 段连续区间，
/// 最小化最长那栏的高度。单元不跨栏拆，所以这正是「连续分段最小化最大段和」，
/// 用 DP 精确求解（O(n²·count)）；单元数超过阈值时退回二分贪心，避免大章卡顿。
const DP_LIMIT: usize = 64;

fn balanced(weights: &[f32], count: u16) -> Vec<Vec<usize>> {
    let n = weights.len();
    let k = count as usize;
    if n <= DP_LIMIT {
        return balanced_dp(weights, k);
    }
    // 大章仍走二分贪心：单元按序进栏，栏高差一截是文档记下的降级。
    let total: f32 = weights.iter().sum();
    let tallest = weights.iter().copied().fold(0.0f32, f32::max);
    let (mut lo, mut hi) = (tallest, total.max(tallest));
    for _ in 0..32 {
        let mid = (lo + hi) * 0.5;
        if columns_for(weights, mid) <= k {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    pack(weights, hi, count)
}

/// 前缀和：一次算出 `[0..i)` 的单元高之和。
fn prefix_sums(weights: &[f32]) -> Vec<f32> {
    let mut sums = Vec::with_capacity(weights.len() + 1);
    sums.push(0.0);
    for &w in weights {
        let last = *sums.last().unwrap();
        sums.push(last + w);
    }
    sums
}

/// 连续分段的精确 DP：`best[c][i]` = 前 `i` 个单元分到 `c` 栏时的最小「最大栏高」，
/// `split[c][i]` 记下第 `c` 栏的起点用于回溯。允许空栏（单元数少于栏数）。
fn balanced_dp(weights: &[f32], k: usize) -> Vec<Vec<usize>> {
    let n = weights.len();
    let sums = prefix_sums(weights);
    let k = k.max(1);
    let inf = f32::INFINITY;
    let mut best = vec![vec![inf; n + 1]; k + 1];
    let mut split = vec![vec![0usize; n + 1]; k + 1];
    best[0][0] = 0.0;
    for c in 1..=k {
        for i in 0..=n {
            // j 是这一栏的起点（0..=i），本栏高 = sums[i] - sums[j]。
            for j in 0..=i {
                let h = sums[i] - sums[j];
                let cost = best[c - 1][j].max(h);
                if cost < best[c][i] {
                    best[c][i] = cost;
                    split[c][i] = j;
                }
            }
        }
    }
    // 回溯：从 (k, n) 往前切；若切点没动说明空栏，跳过继续。
    let mut columns: Vec<Vec<usize>> = (0..k).map(|_| Vec::new()).collect();
    let mut i = n;
    for c in (1..=k).rev() {
        let j = split[c][i];
        if j < i {
            columns[c - 1].extend(j..i);
        }
        i = j;
    }
    columns
}

#[cfg(test)]
mod tests {
    use super::{Plan, balance, plan};
    use folio_format::css::computed::ColumnFill;

    #[test]
    fn count_wins_and_width_derives_the_column_number() {
        assert_eq!(
            plan(Some(2), None, 16.0, 600.0, ColumnFill::Balance),
            Some(Plan {
                count: 2,
                gap: 16.0,
                fill: ColumnFill::Balance,
            })
        );
        // 只写栏宽：616 / (200+16) = 2.85 → 2 栏
        assert_eq!(
            plan(None, Some(200.0), 16.0, 600.0, ColumnFill::Auto).map(|p| p.count),
            Some(2)
        );
        // 栏宽太宽折出 1 栏：不是多栏，退普通流
        assert_eq!(plan(None, Some(600.0), 16.0, 600.0, ColumnFill::Auto), None);
        // 两条都没写：不是多栏
        assert_eq!(plan(None, None, 16.0, 600.0, ColumnFill::Auto), None);
        // 非正宽不折栏
        assert_eq!(plan(None, Some(0.0), 16.0, 600.0, ColumnFill::Auto), None);
    }

    #[test]
    fn auto_fills_a_column_until_the_target_then_moves_on() {
        // 4 个 100 高的单元装 2 栏：目标 200，每栏恰好 2 个。
        assert_eq!(
            balance(&[100.0; 4], 2, ColumnFill::Auto),
            vec![vec![0, 1], vec![2, 3]]
        );
        // 3 个装 2 栏：目标 150 装不下第二个 100，后两格进下一栏 —— 高度差一截
        // 是允许的贪心结果（最优解的最大栏高同为 200）。
        assert_eq!(
            balance(&[100.0, 100.0, 100.0], 2, ColumnFill::Auto),
            vec![vec![0], vec![1, 2]]
        );
        // 单元比目标还高：空栏也直接收它（不跨栏拆单元）。
        assert_eq!(
            balance(&[500.0, 50.0], 2, ColumnFill::Auto),
            vec![vec![0], vec![1]]
        );
        // 最后一栏收走全部剩余：溢出不再换栏（60×5、目标 150 → 2+3 格）。
        assert_eq!(
            balance(&[60.0; 5], 2, ColumnFill::Auto),
            vec![vec![0, 1], vec![2, 3, 4]]
        );
        // 空表给空栏，不 panic。
        let empty: Vec<Vec<usize>> = balance(&[], 3, ColumnFill::Auto);
        let want: Vec<Vec<usize>> = vec![vec![], vec![], vec![]];
        assert_eq!(empty, want);
    }

    /// `balance` 找「能装进 N 栏的最小目标高」，单元高矮不一时会挪矮的那几个。
    #[test]
    fn balance_evens_out_the_tallest_column() {
        // 5 个 60：最优最大栏高 180（2+3 或 3+2 同分），DP 取靠前的切点。
        assert_eq!(
            balance(&[60.0; 5], 2, ColumnFill::Balance),
            vec![vec![0, 1], vec![2, 3, 4]]
        );
        // 100×3：最优最大栏高 200，DP 取靠前的切点。
        assert_eq!(
            balance(&[100.0; 3], 2, ColumnFill::Balance),
            vec![vec![0], vec![1, 2]]
        );
        // 高矮不一时矮的那个跟着高的走，不按总高均分切开。
        assert_eq!(
            balance(&[200.0, 100.0], 2, ColumnFill::Balance),
            vec![vec![0], vec![1]]
        );
        // 空表同样给空栏。
        let want: Vec<Vec<usize>> = vec![vec![], vec![], vec![]];
        assert_eq!(balance(&[], 3, ColumnFill::Balance), want);
    }

    /// 贪心会把矮单元堆到最后一栏撑高；DP 连续分段找到更平的切点。
    #[test]
    fn balance_dp_beats_greedy_on_uneven_units() {
        // 目标 = 220/2 = 110，贪心：[70] / [60,50,40]=150；DP：[70,60]=130 / [50,40]=90。
        let cols = balance(&[70.0, 60.0, 50.0, 40.0], 2, ColumnFill::Balance);
        assert_eq!(cols, vec![vec![0, 1], vec![2, 3]]);
    }
}
