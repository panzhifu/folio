//! 网格布局的集成用例：列宽、显式行/列、自动放置与对齐。
//! 从 `tests.rs` 分出，只因为那个文件贴着行数上限；共享 helper 经 `super` 取用。

use super::{find, typeset};
use crate::{Dom, Layout};
use folio_format::dom::NodeId;

/// 容器各子元素的边框盒（x, y, w, h），按 DOM 顺序。
fn child_boxes(dom: &Dom, laid: &Layout, container: NodeId) -> Vec<(f32, f32, f32, f32)> {
    dom.element_children(container)
        .filter_map(|id| {
            laid.blocks
                .iter()
                .find(|b| b.node == id && b.border_box)
                .map(|b| (b.x, b.y, b.width, b.height))
        })
        .collect()
}

/// `1fr 1fr` 两列平分内容宽。
#[test]
fn grid_two_fr_tracks_split_the_content_width() {
    let (dom, laid) = typeset(
        "<div class='g'><div>甲</div><div>乙</div></div>",
        ".g { display: grid; grid-template-columns: 1fr 1fr; column-gap: 0 } .g > div { margin: 0 }",
        200.0,
    );
    let grid = find(&dom, "div");
    let boxes = child_boxes(&dom, &laid, grid);
    assert_eq!(boxes.len(), 2);
    assert!((boxes[0].2 - 100.0).abs() < 1.0, "第一列 100：{boxes:?}");
    assert!((boxes[1].2 - 100.0).abs() < 1.0, "第二列 100：{boxes:?}");
    assert!((boxes[0].0 - 0.0).abs() < 1.0 && (boxes[1].0 - 100.0).abs() < 1.0);
}

/// 固定轨道 + `fr`：固定先拿，剩余按 fr 分。
#[test]
fn grid_fixed_track_takes_its_width_first() {
    let (dom, laid) = typeset(
        "<div class='g'><div>甲</div><div>乙</div></div>",
        ".g { display: grid; grid-template-columns: 60px 1fr } .g > div { margin: 0 }",
        200.0,
    );
    let grid = find(&dom, "div");
    let boxes = child_boxes(&dom, &laid, grid);
    assert!((boxes[0].2 - 60.0).abs() < 1.0, "固定列 60：{boxes:?}");
    assert!((boxes[1].2 - 140.0).abs() < 1.0, "余下 140：{boxes:?}");
}

/// 显式 `grid-column` 落位；`justify-self: end` 在格子里靠右。
#[test]
fn grid_explicit_column_and_justify_self_end() {
    let (dom, laid) = typeset(
        "<div class='g'><div class='a'>式</div><div class='n'>(1)</div></div>",
        ".g { display: grid; grid-template-columns: 1fr auto; column-gap: 8px } .g > div { margin: 0 } .n { grid-column: 2; justify-self: end; width: 30px }",
        200.0,
    );
    let grid = find(&dom, "div");
    let boxes = child_boxes(&dom, &laid, grid);
    assert_eq!(boxes.len(), 2);
    let (x, _, w, _) = boxes[1];
    assert!((x + w - 200.0).abs() < 1.0, "靠右：{boxes:?}");
}

/// 自动放置按行主序换行：两个子项填满第一行后，第三个从下一行开始。
#[test]
fn grid_auto_placement_wraps_to_the_next_row() {
    let (dom, laid) = typeset(
        "<div class='g'><div>甲</div><div>乙</div><div>丙</div></div>",
        ".g { display: grid; grid-template-columns: 1fr 1fr } .g > div { margin: 0 }",
        200.0,
    );
    let grid = find(&dom, "div");
    let boxes = child_boxes(&dom, &laid, grid);
    assert_eq!(boxes.len(), 3);
    assert!(
        (boxes[0].1 - boxes[1].1).abs() < 0.5,
        "前两个同一行：{boxes:?}"
    );
    assert!(boxes[2].1 > boxes[0].1, "第三个换行：{boxes:?}");
}

/// 显式 `grid-row` 把子项放到后面的行，自动项仍从第一行开始填。
#[test]
fn grid_row_places_an_item_on_a_later_row() {
    let (dom, laid) = typeset(
        "<div class='g'><div class='r2'>甲</div><div>乙</div></div>",
        ".g { display: grid; grid-template-columns: 1fr 1fr } .g > div { margin: 0 } .r2 { grid-row: 2 }",
        200.0,
    );
    let grid = find(&dom, "div");
    let boxes = child_boxes(&dom, &laid, grid);
    assert_eq!(boxes.len(), 2);
    assert!(boxes[0].1 > boxes[1].1, "显式第二行在自动项下方：{boxes:?}");
}

/// `grid-row: span 2` 占住两行，行高不够时把缺口均摊进去。
#[test]
fn grid_row_span_covers_two_rows() {
    let (dom, laid) = typeset(
        "<div class='g'><div class='s'>高</div><div>甲</div><div>乙</div></div>",
        ".g { display: grid; grid-template-columns: 1fr 1fr } .g > div { margin: 0 } .s { grid-row: span 2; font-size: 48px }",
        200.0,
    );
    let grid = find(&dom, "div");
    let boxes = child_boxes(&dom, &laid, grid);
    let container = laid
        .blocks
        .iter()
        .find(|b| b.node == grid && b.border_box)
        .unwrap();
    assert!(
        container.height + 0.5 >= boxes[0].3,
        "两行合起来要撑住跨行项：{container:?} {boxes:?}"
    );
}

/// 固定行高与行间距按模板落地，作者写的行不被内容顶高。
#[test]
fn grid_template_rows_set_fixed_row_heights() {
    let (dom, laid) = typeset(
        "<div class='g'><div>甲</div><div>乙</div></div>",
        ".g { display: grid; grid-template-columns: 1fr 1fr; grid-template-rows: 40px 80px; row-gap: 10px; height: 150px } .g > div { margin: 0 } .g > div:nth-child(2) { grid-row: 2 }",
        200.0,
    );
    let grid = find(&dom, "div");
    let boxes = child_boxes(&dom, &laid, grid);
    assert_eq!(boxes.len(), 2);
    assert!((boxes[0].3 - 40.0).abs() < 1.0, "第一行 40：{boxes:?}");
    assert!(
        (boxes[1].1 - boxes[0].1 - 50.0).abs() < 1.0,
        "第二行起点 = 40 + row-gap：{boxes:?}"
    );
    assert!((boxes[1].3 - 80.0).abs() < 1.0, "第二行 80：{boxes:?}");
}

/// 行模板里的 `fr` 在有明确容器高时按比例分配。
#[test]
fn grid_template_rows_fr_tracks_split_the_container_height() {
    let (dom, laid) = typeset(
        "<div class='g'><div>甲</div><div>乙</div></div>",
        ".g { display: grid; grid-template-columns: 1fr; grid-template-rows: 1fr 2fr; height: 300px } .g > div { margin: 0 } .g { grid-column: 1 } .g > div:nth-child(1) { grid-column: 1; grid-row: 1 } .g > div:nth-child(2) { grid-column: 1; grid-row: 2 }",
        200.0,
    );
    let grid = find(&dom, "div");
    let boxes = child_boxes(&dom, &laid, grid);
    assert_eq!(boxes.len(), 2);
    assert!((boxes[0].3 - 100.0).abs() < 1.0, "1fr 行 100：{boxes:?}");
    assert!((boxes[1].3 - 200.0).abs() < 1.0, "2fr 行 200：{boxes:?}");
}

/// 模板只写一行时，多出来的自动放置行按内容高，不继承模板长度。
#[test]
fn grid_rows_beyond_the_template_are_implicit_auto() {
    let (dom, laid) = typeset(
        "<div class='g'><div>甲</div><div>乙</div><div>丙</div></div>",
        ".g { display: grid; grid-template-columns: 1fr 1fr; grid-template-rows: 30px } .g > div { margin: 0 }",
        200.0,
    );
    let grid = find(&dom, "div");
    let boxes = child_boxes(&dom, &laid, grid);
    assert_eq!(boxes.len(), 3);
    assert!((boxes[0].3 - 30.0).abs() < 1.0, "模板第一行 30：{boxes:?}");
    assert!(boxes[2].1 > boxes[0].1, "第三个换行：{boxes:?}");
    assert!(
        boxes[2].3 > 0.0 && boxes[2].3 < 30.0,
        "隐式行按内容高：{boxes:?}"
    );
}

/// 合成封面：三栏各占三分之一，丛书、书名、作者分别落在三栏起点。
#[test]
fn cover_page_three_columns_land_on_thirds() {
    let (dom, laid) = typeset(
        "<div class='cover'><div class='l'>丛书</div><div class='c'>书名</div><div class='r'>作者</div></div>",
        ".cover { display: grid; grid-template-columns: 1fr 1fr 1fr; column-gap: 0 } .cover > div { margin: 0 }",
        300.0,
    );
    let cover = find(&dom, "div");
    let boxes = child_boxes(&dom, &laid, cover);
    assert_eq!(boxes.len(), 3, "封面三栏各有一个盒子：{boxes:?}");
    for (i, want_x) in [0.0, 100.0, 200.0].into_iter().enumerate() {
        assert!(
            (boxes[i].0 - want_x).abs() < 1.0,
            "第 {} 栏起点应为 {want_x}：{boxes:?}",
            i + 1
        );
        assert!(
            (boxes[i].2 - 100.0).abs() < 1.0,
            "第 {} 栏宽应为 100：{boxes:?}",
            i + 1
        );
    }
}

/// 块级 grid 子项递归成内层网格：孙子按内层行/列落位。
#[test]
fn nested_grid_places_grandchildren_in_its_own_tracks() {
    let (dom, laid) = typeset(
        "<div class='g'><div class='i'><div class='a'>甲</div><div class='b'>乙</div></div><div>丙</div></div>",
        ".g { display: grid; grid-template-columns: 1fr 1fr } .g > div { margin: 0 } .i { display: grid; grid-template-columns: 1fr 1fr; grid-template-rows: 20px 20px } .i > div { margin: 0 }",
        200.0,
    );
    let grid = dom
        .elements()
        .find(|(id, _)| dom.classes(*id).any(|c| c == "i"))
        .unwrap()
        .0;
    let boxes = child_boxes(&dom, &laid, grid);
    assert_eq!(boxes.len(), 2);
    assert!(
        (boxes[1].0 - boxes[0].0 - 50.0).abs() < 1.0,
        "内层两列各半：{boxes:?}"
    );
    assert!(
        boxes[1].1 == boxes[0].1,
        "两个内层子项都在第一行（第一行两列）：{boxes:?}"
    );
}

/// `grid-auto-flow: column` 先沿列往下填，填满两行再换下一列。
#[test]
fn grid_auto_flow_column_fills_down_first() {
    let (_, layout) = typeset(
        "<div style=\"display:grid;grid-template-columns:40px 40px;grid-template-rows:20px 20px;grid-auto-flow:column\"><span>一</span><span>二</span><span>三</span><span>四</span></div>",
        "div { font-size: 20px; margin: 0 } span { display: block }",
        200.0,
    );
    let cells: Vec<(f32, f32)> = layout.lines.iter().map(|l| (l.x, l.y)).collect();
    assert_eq!(cells.len(), 4);
    assert_eq!(cells[0].1, 0.0);
    assert!(cells[1].1 > cells[0].1, "第二个填到第一列下一行");
    assert_eq!(cells[2].0, cells[0].0 + 40.0, "满了才换第二列");
}

/// 命名列线让子项落到指定列：`grid-column: mid` 落在第二列。
#[test]
fn grid_named_column_line_places_item() {
    let (dom, laid) = typeset(
        "<div><span class='a'>甲</span><span class='b'>乙</span></div>",
        "div{display:grid;grid-template-columns:[left] 40px [mid] 40px [end]}          span{margin:0}.a{grid-column:mid}",
        100.0,
    );
    let spans = child_boxes(&dom, &laid, find(&dom, "div"));
    assert_eq!(spans.len(), 2);
    assert!(spans[0].0 > spans[1].0, "甲在第二列（x 更大）：{:?}", spans);
}

/// grid-template-areas 的跨两列区域拿到双倍宽（span 消费点正确）。
#[test]
fn grid_area_spanning_two_columns_gets_double_width() {
    let (dom, laid) = typeset(
        "<div><span class='a'>甲</span><span class='b'>乙</span></div>",
        "div{display:grid;grid-template-areas:'a a b';grid-template-columns:40px 40px 40px} \
         span{margin:0}.a{grid-area:a}.b{grid-area:b}",
        120.0,
    );
    let spans = child_boxes(&dom, &laid, find(&dom, "div"));
    assert_eq!(spans.len(), 2);
    assert!(
        (spans[0].2 - 80.0).abs() < 0.01,
        "a 跨两列宽 80：{:?}",
        spans
    );
    assert!((spans[1].2 - 40.0).abs() < 0.01, "b 一列宽 40");
}
