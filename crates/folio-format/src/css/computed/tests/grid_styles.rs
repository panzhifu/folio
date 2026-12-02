//! 新增 grid 轨道声明的解析用例；从 `tests.rs` 切出来守行数基线。

use super::*;
use crate::css::computed::GridAutoFlow;

/// `grid-template-rows` 与列一样逐 token 解析；不认识的值整条作废。
#[test]
fn grid_template_rows_are_parsed_and_counted() {
    let ok = author(
        "<div class='g'></div>",
        ".g { display: grid; grid-template-rows: 40px 1fr minmax(20px, 80px) }",
    );
    let g = style(&ok, tag(&ok, "div"));
    assert_eq!(g.grid_template_rows.len(), 3);
    assert!(matches!(g.grid_template_rows[0], GridTrack::Length(_)));
    assert!(matches!(g.grid_template_rows[1], GridTrack::Fr(_)));
    assert!(matches!(g.grid_template_rows[2], GridTrack::MinMax(_, _)));
    assert_eq!(ok.styled.ignored, 0, "合法的轨道不该算落差");

    let bad = author(
        "<div class='g'></div>",
        ".g { display: grid; grid-template-rows: 40px nope }",
    );
    assert_eq!(bad.styled.ignored, 1, "整条作废并留一条痕迹");
    assert!(style(&bad, tag(&bad, "div")).grid_template_rows.is_empty());
}

/// `grid-auto-flow` 四档（行/列主序 × dense）进样式、进哈希。
#[test]
fn grid_auto_flow_parses_all_four_modes() {
    for (value, want) in [
        ("row", GridAutoFlow::Row),
        ("column", GridAutoFlow::Column),
        ("dense", GridAutoFlow::RowDense),
        ("row dense", GridAutoFlow::RowDense),
        ("column dense", GridAutoFlow::ColumnDense),
    ] {
        let css = format!(".g {{ grid-auto-flow: {value} }}");
        let page = author("<div class=g>x</div>", &css);
        let got = style(&page, tag(&page, "div")).grid_auto_flow;
        assert_eq!(got, want, "{css}");
    }
}

/// 命名线 `[name]` 进线名表、子项 `grid-column: name` 进 start-name。
#[test]
fn grid_named_lines_are_parsed() {
    let page = author(
        "<div class=g><span class=a>x</span></div>",
        ".g { display: grid; grid-template-columns: [left] 1fr [mid] 1fr [end] } \
         .a { grid-column: mid }",
    );
    let g = style(&page, tag(&page, "div"));
    assert_eq!(g.grid_template_columns.len(), 2);
    let lines = &g.grid_names.column_lines;
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0], vec!["left".to_string()]);
    assert_eq!(lines[1], vec!["mid".to_string()]);
    assert_eq!(lines[2], vec!["end".to_string()]);
    let a = style(&page, tag(&page, "span"));
    assert_eq!(a.grid_names.column_start_name.as_deref(), Some("mid"));
    assert_eq!(a.grid_column_start, None);
    assert_eq!(page.styled.ignored, 0);
    // 名字→线号：mid 是第 2 条线。
    assert_eq!(
        crate::css::computed::resolve_named_line(lines, "mid"),
        Some(2)
    );
}

/// grid-template-areas 二维表格：区域名折成 1-based 矩形线号；非矩形整条作废。
#[test]
fn grid_template_areas_parse_to_rects() {
    let page = author(
        "<div class=g><span class=a>x</span><span class=b>y</span></div>",
        ".g { display: grid; grid-template-areas: 'a a . b' 'a a . b'; \
             grid-template-columns: 40px 40px 40px 40px } \
         .a { grid-area: a } .b { grid-area: b }",
    );
    let g = style(&page, tag(&page, "div"));
    let rects = &g.grid_names.area_rects;
    assert_eq!(rects.len(), 2);
    let a = rects.iter().find(|(n, _)| n == "a").unwrap().1;
    let b = rects.iter().find(|(n, _)| n == "b").unwrap().1;
    assert_eq!(a, (1, 3, 1, 3), "a 占两行两列");
    assert_eq!(b, (1, 3, 4, 5), "b 占两行一列");
    let a_style = style(&page, tag(&page, "span"));
    assert_eq!(a_style.grid_row_span, 2);
    assert_eq!(a_style.grid_column_span, 2);
    assert_eq!(page.styled.ignored, 0);

    let bad = author("<p>x</p>", "p { grid-template-areas: 'a . a' }");
    assert_eq!(bad.styled.ignored, 1, "非矩形整条作废");
}
