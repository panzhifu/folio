//! 行内级 display（inline-block / inline-table）与 `vertical-align` 行内档位的退化口径。

use super::{typeset, typeset_images};
use crate::tests::MockImages;

/// `vertical-align: top/bottom/middle` 在行内图片上真的挪墨迹，而不是退化成基线。
#[test]
fn line_box_vertical_align_moves_inline_images() {
    let imgs = MockImages(vec![("i.png", 20.0, 20.0)]);
    let html = "<p><img src='i.png'></p>";
    // 父盒 20px、line-height 1 → strut 20px；Mono 量出 ascent 16 / descent 4。
    // 小图 10px：top 抬 16−10=6，bottom 沉 10−20=−10，middle 抬 6（x 高按默认度量）。
    let cases = [
        ("top", 6.0),
        ("bottom", -4.0),
        ("middle", -4.0),
    ];
    for (value, expected) in cases {
        let css = format!(
            "p {{ font-size: 20px; line-height: 1; text-indent: 0 }} \
             img {{ width: 10px; height: 10px; vertical-align: {value} }}"
        );
        let (_, laid) = typeset_images(html, &css, 200.0, &imgs);
        let img = laid.lines[0].images().next().unwrap();
        assert_eq!(
            img.baseline_shift, expected,
            "{value} 该挪图片的基线偏移：{img:?}"
        );
    }
}

/// 行内 `vertical-align` 对文字也生效：run 上的位移参与行盒几何，不进 ignored。
#[test]
fn line_box_vertical_align_moves_inline_text() {
    let html = "<p>前<span class='hi'>中</span>后</p>";
    let css = "p { text-indent: 0 } .hi { vertical-align: top; font-size: 20px }";
    let (_, laid) = typeset(html, css, 400.0);
    let run = laid.lines[0]
        .fragments
        .iter()
        .find_map(|f| match f {
            crate::LineFragment::Text(run) if run.style.font_size == 20.0 => Some(run),
            _ => None,
        })
        .expect("那一档字号的 run 在行内");
    assert!(run.style.baseline_shift > 0.0, "top 要抬起文字：{run:?}");
}

/// `opacity` 沿祖先相乘后落到行内图片上：绘制层按这一格整张降 alpha。
#[test]
fn inline_image_carries_multiplied_opacity() {
    let imgs = MockImages(vec![("i.png", 20.0, 20.0)]);
    let (_, laid) = typeset_images(
        "<p><img src='i.png'></p>",
        "p { opacity: 0.5; text-indent: 0 } img { width: 10px; height: 10px; opacity: 0.5 }",
        200.0,
        &imgs,
    );
    let img = laid.lines[0].images().next().unwrap();
    assert!((img.opacity - 0.25).abs() < 1e-6, "{img:?}");
}

/// `object-position` 从样式进到行内图片的摆位。
#[test]
fn inline_image_carries_object_position() {
    let imgs = MockImages(vec![("i.png", 20.0, 20.0)]);
    let (_, laid) = typeset_images(
        "<p><img src='i.png'></p>",
        "p { text-indent: 0 } img { width: 10px; height: 10px; object-position: left bottom }",
        200.0,
        &imgs,
    );
    let img = laid.lines[0].images().next().unwrap();
    use folio_format::css::computed::{BackgroundAxis, BackgroundEdge};
    assert_eq!(
        img.position.x,
        BackgroundAxis::Edge(BackgroundEdge::Start, None)
    );
    assert_eq!(
        img.position.y,
        BackgroundAxis::Edge(BackgroundEdge::End, None)
    );
}

/// `inline-block`（脚注图标那种裹一层图的写法）留在段落同一行，不把段落劈成块。
#[test]
fn inline_block_content_stays_in_the_paragraph_line() {
    let (_dom, laid) = typeset(
        "<p>前<span class='b'>中</span>后</p>",
        "p { text-indent: 0 } .b { display: inline-block }",
        400.0,
    );
    assert_eq!(laid.lines.len(), 1, "inline-block 不该断行");
    assert_eq!(laid.line_text(0), "前中后");
}

/// 合成脚注图标：`inline-flex` 仍留在段落行内，内容摊平，不建块盒。
#[test]
fn inline_flex_footnote_icon_stays_in_the_paragraph_line() {
    let (dom, laid) = typeset(
        "<p>正文<span class='fn'><span class='n'>1</span><span class='ic'>◆</span></span>后续</p>",
        "p { text-indent: 0 } .fn { display: inline-flex }",
        400.0,
    );
    assert_eq!(laid.lines.len(), 1, "inline-flex 不该断行");
    assert_eq!(laid.line_text(0), "正文1◆后续");
    let icon = dom
        .elements()
        .find(|(id, _)| dom.classes(*id).any(|c| c == "fn"))
        .map(|(id, _)| id)
        .expect("文档里应有脚注图标");
    assert!(
        !laid
            .blocks
            .iter()
            .any(|block| block.node == icon && block.border_box),
        "行内 flex 不建块盒，内容摊平进段落"
    );
}

/// `inline-table`（语调标记的两层 fallback）同样按行内摊平，内容顺序不变。
#[test]
fn inline_table_content_stays_in_the_paragraph_line() {
    let (_dom, laid) = typeset(
        "<p>前<span class='t'><span class='r'><span class='c'>啊</span></span>\
         <span class='r'><span class='c'>△</span></span></span>后</p>",
        "p { text-indent: 0 } .t { display: inline-table }\
         .r { display: table-row } .c { display: table-cell }",
        400.0,
    );
    assert_eq!(laid.lines.len(), 1, "inline-table 不该断行");
    let text = laid.line_text(0);
    assert!(text.starts_with('前') && text.ends_with('后'), "{text}");
    assert!(
        text.contains('啊') && text.contains('△'),
        "内容顺序保留：{text}"
    );
}

/// 文字型浮动盒按 min-content 收缩，不再整块落回常规流：它把后面的行走窄。
#[test]
fn a_text_float_shrinks_to_its_longest_word() {
    let (_, layout) = typeset(
        "<div style=\"float:left\">短</div><p>后面的正文在这条浮动盒旁边绕行</p>",
        "p { font-size: 20px; margin: 0 }",
        400.0,
    );
    let float_box = layout
        .blocks
        .iter()
        .find(|b| b.border_box && b.width > 0.0 && b.width < 400.0)
        .expect("应有收缩后的浮动盒");
    assert!(
        float_box.width <= 20.0 + 1.0,
        "一个汉字 + 内边距边框，不该占满整行：{}",
        float_box.width
    );
}


/// 行内原子盒整体不可断：盒内两字之间虽有 UAX #14 断点，原子仍整块挪行，绝不拆开。
#[test]
fn inline_atomic_box_stays_whole_across_a_narrow_line() {
    let css = "p { margin: 0; text-indent: 0; font-size: 20px; line-height: 1 }                .b { display: inline-block; padding: 0 4px; white-space: normal }";
    let (_dom, laid) = typeset("<p>前<span class=b>二三</span>后</p>", css, 60.0);
    let rows: Vec<String> = (0..laid.lines.len()).map(|i| laid.line_text(i)).collect();
    assert!(
        rows.iter().all(|r| !r.contains('二') || r.contains('三')),
        "原子盒不可拆：{rows:?}"
    );
    assert!(
        rows.iter().all(|r| !r.contains('三') || r.contains('二')),
        "原子盒不可拆：{rows:?}"
    );
    assert_eq!(laid.line_text(0), "前", "首行只容前字");
}

/// 行内原子盒的字节区间与绘制宽度同源：内边距补进首字，行文本与选区区间不变。
#[test]
fn inline_atomic_box_keeps_byte_ranges() {
    let css = "p { margin: 0; text-indent: 0; font-size: 20px; line-height: 1 }                .b { display: inline-block; padding: 0 4px }";
    let (_dom, laid) = typeset("<p>前<span class=b>中</span>后</p>", css, 400.0);
    assert_eq!(laid.line_text(0), "前中后");
    let spans: Vec<(usize, usize, f32)> = laid.lines[0]
        .text_runs()
        .map(|r| (r.orig.start, r.orig.end, r.width))
        .collect();
    assert!(spans.iter().any(|&(_, _, w)| w > 20.0), "原子盒首字含内边距：{spans:?}");
}
