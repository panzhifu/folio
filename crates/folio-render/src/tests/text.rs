//! `text-transform` 与 `content: attr()` 的收集层用例。

use super::{RUBY_CSS, justify_css, ruby_ink, typeset, typeset_with};
use crate::{FontKey, JustifyMode, LineFragment, LineMetrics, Measure};
use folio_format::css::computed::{Color, EmphasisPosition, EmphasisStyle};

/// `uppercase` / `lowercase` 在字节与字符数都不变时生效。
#[test]
fn text_transform_changes_case_when_offsets_stay_aligned() {
    let (_dom, laid) = typeset(
        "<p class='u'>abc</p>",
        "p { text-indent: 0 } .u { text-transform: uppercase }",
        300.0,
    );
    assert_eq!(laid.line_text(0), "ABC");
    let (_dom, laid) = typeset(
        "<p class='l'>ABC</p>",
        "p { text-indent: 0 } .l { text-transform: lowercase }",
        300.0,
    );
    assert_eq!(laid.line_text(0), "abc");
}

/// 改长度或改字符数的（`ß → SS`）保留原文 —— 锚点按源文本字节走。
#[test]
fn text_transform_keeps_length_changing_forms_verbatim() {
    let (_dom, laid) = typeset(
        "<p class='u'>straße</p>",
        "p { text-indent: 0 } .u { text-transform: uppercase }",
        300.0,
    );
    assert_eq!(laid.line_text(0), "straße");
}

/// `capitalize` 只大写每个空白分隔词的首字符。
#[test]
fn text_transform_capitalize_touches_word_starts() {
    let (_dom, laid) = typeset(
        "<p class='c'>hello world</p>",
        "p { text-indent: 0 } .c { text-transform: capitalize }",
        300.0,
    );
    assert_eq!(laid.line_text(0), "Hello World");
}

/// `content: attr(名字)` 取所属元素的属性值。
#[test]
fn content_attr_reads_the_owner_attribute() {
    let (_dom, laid) = typeset(
        "<p><span class='n' data-end='完'>中</span></p>",
        "p { text-indent: 0 } .n::after { content: attr(data-end) }",
        300.0,
    );
    let text = laid.line_text(0);
    assert!(text.contains('完'), "attr 生成字符：{text}");
}

/// `no-open-quote` 抵掉 UA 给 `q` 的开引号。
#[test]
fn no_open_quote_suppresses_the_default_quote() {
    let (_dom, laid) = typeset(
        "<p>前<q>中</q>后</p>",
        "p { text-indent: 0 } q::before { content: no-open-quote }",
        300.0,
    );
    let text = laid.line_text(0);
    assert!(!text.contains('“'), "开引号被抵掉：{text}");
}

/// `text-combine` 把连续两位数字并成一格：竖排四个数字只占两格；
/// 每位带交叉轴偏移，与绘制同源。
#[test]
fn text_combine_pairs_digits_into_one_cell() {
    use crate::LineFragment;

    let runs = |laid: &crate::Layout| {
        laid.lines[0]
            .fragments
            .iter()
            .filter_map(|frag| match frag {
                LineFragment::Text(run) => Some(run.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let css = "body { writing-mode: vertical-rl } \
               p { text-indent: 0; font-size: 20px; font-family: monospace; \
                   white-space: nowrap; -webkit-text-combine: horizontal }";
    let (_dom, combined) = typeset("<p class='p'>1234</p>", css, 400.0);
    let combined = runs(&combined);
    assert_eq!(
        combined.iter().map(|run| run.width).collect::<Vec<_>>(),
        vec![20.0, 0.0, 20.0, 0.0],
        "两对数字各占一格"
    );
    assert_eq!(
        combined
            .iter()
            .map(|run| run.cross_offset)
            .collect::<Vec<_>>(),
        vec![0.0, -10.0, 0.0, -10.0],
        "每对第二位在 vertical-rl 里沿交叉轴挪到右边（正深度往左）"
    );
    assert_eq!(
        combined.iter().map(|run| run.x_offset).collect::<Vec<_>>(),
        vec![0.0, -20.0, 0.0, -20.0],
        "第二位回退一格，与第一位同处一格"
    );

    let plain_css = "body { writing-mode: vertical-rl } \
                     p { text-indent: 0; font-size: 20px; font-family: monospace; white-space: nowrap }";
    let (_dom, plain) = typeset("<p class='p'>1234</p>", plain_css, 400.0);
    let plain = runs(&plain);
    assert_eq!(plain.len(), 1, "不带 text-combine 时四位数字仍是一段");
    assert_eq!(plain[0].width, 40.0);
}

/// `text-combine: all rotated` 只给并格数字加逐片旋转角，邻居文字不转；
/// 宽度、交叉偏移与命中几何同非旋转档一致。
#[test]
fn text_combine_rotated_sets_the_angle_only_on_grouped_digits() {
    use crate::LineFragment;

    let runs = |laid: &crate::Layout| {
        laid.lines[0]
            .fragments
            .iter()
            .filter_map(|frag| match frag {
                LineFragment::Text(run) => Some(run.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let css = "body { writing-mode: vertical-rl } \
               p { text-indent: 0; font-size: 20px; font-family: monospace; \
                   white-space: nowrap; text-combine-upright: all rotated }";
    let (_dom, laid) = typeset("<p class='p'>甲12乙</p>", css, 400.0);
    let runs = runs(&laid);
    let angles: Vec<Option<f32>> = runs.iter().map(|run| run.style.rotate_glyph).collect();
    assert!(
        angles.iter().any(|a| a.is_some()),
        "并格数字该带旋转角：{angles:?}"
    );
    assert!(
        angles.iter().any(|a| a.is_none()),
        "邻居汉字不该转：{angles:?}"
    );
    // 竖排 rl：并格第二位沿交叉轴挪半格，据此认出两个数字片。
    let grouped: Vec<_> = runs
        .iter()
        .filter(|run| run.cross_offset != 0.0)
        .collect();
    assert!(!grouped.is_empty(), "并格第二位该有交叉偏移");
    assert!(
        grouped
            .iter()
            .all(|run| run.style.rotate_glyph.is_some()),
        "并格数字都转"
    );
}

/// 并格只认 ASCII 数字，多字节汉字不能被按字节劈开。
#[test]
fn text_combine_keeps_multibyte_neighbours_intact() {
    use crate::LineFragment;

    let css = "body { writing-mode: vertical-rl } \
               p { text-indent: 0; font-size: 20px; font-family: monospace; \
                   white-space: nowrap; -webkit-text-combine: horizontal }";
    let (_dom, laid) = typeset("<p class='p'>甲12乙</p>", css, 400.0);
    assert_eq!(laid.line_text(0), "甲12乙");
    let widths = laid.lines[0]
        .fragments
        .iter()
        .filter_map(|frag| match frag {
            LineFragment::Text(run) => Some(run.width),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        widths,
        vec![25.0, 25.0, 0.0, 20.0],
        "汉字按 1.25em 回退度量，数字对仍只占一格"
    );
}

/// 断点不落进数字对中间：宽度只够一格半时，`012` 只能断在成对之后。
#[test]
fn text_combine_does_not_break_inside_a_pair() {
    let css = "body { writing-mode: vertical-rl } \
               p { text-indent: 0; font-size: 20px; font-family: monospace; \
                   -webkit-text-combine: horizontal }";
    let (_dom, laid) = typeset("<p class='p'>012</p>", css, 20.0);
    assert!(laid.lines.len() >= 2, "三格内容放不进一格半的列高");
    assert!(
        laid.line_text(0).contains("01"),
        "第一行不能把 01 拆开：{}",
        laid.line_text(0)
    );
}

/// `digits 3/4` 与全角数字成组并排，不足一组的尾部留在原格。
#[test]
fn text_combine_groups_three_and_four_digits() {
    use crate::LineFragment;
    let widths_of = |laid: &crate::Layout| -> Vec<f32> {
        laid.lines[0]
            .fragments
            .iter()
            .filter_map(|frag| match frag {
                LineFragment::Text(run) => Some(run.width),
                _ => None,
            })
            .collect()
    };
    let css = "body { writing-mode: vertical-rl }                p { text-indent: 0; margin: 0; font-size: 20px; font-family: monospace;                    white-space: nowrap; text-combine-upright: digits 3 }";
    let (_dom, laid) = typeset("<p>１２34</p>", css, 400.0);
    let widths = widths_of(&laid);
    assert_eq!(widths.len(), 4);
    assert!(
        widths[0] >= 20.0 && widths[1] == 0.0 && widths[2] == 0.0,
        "前三位并一格：{widths:?}"
    );
    assert_eq!(widths[3], 10.0, "第四位不足一组，按单字原宽留在原格");

    let css = "body { writing-mode: vertical-rl }                p { text-indent: 0; margin: 0; font-size: 20px; font-family: monospace;                    white-space: nowrap; text-combine-upright: digits 4 }";
    let (_dom, laid) = typeset("<p>123456</p>", css, 400.0);
    let widths = widths_of(&laid);
    assert_eq!(
        widths,
        vec![40.0, 0.0, 0.0, 0.0, 10.0, 10.0],
        "四位一组按最大字宽撑格，余两位不成组"
    );
}

/// `-webkit-text-stroke` 与 `text-emphasis` 从作者 CSS 一路进到行内 run，
/// 且只改墨迹：断行、行宽、行高、基线都不许动（两者都不参与 shaping）。
#[test]
fn stroke_and_emphasis_reach_the_run_without_changing_geometry() {
    let html = "<p>前<em class=m>标</em>后</p>";
    let (_, plain) = typeset(html, "", 200.0);
    let (_, marked) = typeset(
        html,
        ".m { -webkit-text-stroke: 2px #123456; text-emphasis: filled dot #f00 }",
        200.0,
    );
    let run = marked.lines[0]
        .fragments
        .iter()
        .find_map(|f| match f {
            LineFragment::Text(run) if run.style.text_stroke.is_some() => Some(run),
            LineFragment::Text(_) | LineFragment::Image(_) | LineFragment::Marker(_) => None,
        })
        .expect("强调那一段该在行内");
    let stroke = run.style.text_stroke.expect("描边该随样式到 run");
    assert_eq!(stroke.width, 2.0);
    assert_eq!(stroke.color, Some(Color(0x12, 0x34, 0x56, 0xff)));
    assert_eq!(run.style.emphasis, EmphasisStyle::FilledDot);
    assert_eq!(run.style.emphasis_color, Some(Color(0xff, 0, 0, 0xff)));
    assert_eq!(
        run.style.emphasis_position,
        EmphasisPosition::OverRight,
        "单值 `over` 的次轴默认 `right`"
    );
    assert_eq!(marked.lines.len(), plain.lines.len(), "墨迹装饰不改断行");
    assert_eq!(marked.lines[0].width, plain.lines[0].width);
    assert_eq!(marked.lines[0].height, plain.lines[0].height);
    assert_eq!(marked.lines[0].baseline, plain.lines[0].baseline);
}

/// `text-decoration: overline` 与下划线/删除线走同一条传播链：只到 run，不改几何。
#[test]
fn overline_reaches_the_run_without_changing_geometry() {
    let html = "<p>正文<em class=o>上划</em></p>";
    let (_, plain) = typeset(html, "", 200.0);
    let (_, marked) = typeset(html, ".o { text-decoration: overline }", 200.0);
    let run = marked.lines[0]
        .fragments
        .iter()
        .find_map(|f| match f {
            LineFragment::Text(run) if run.style.overline => Some(run),
            LineFragment::Text(_) | LineFragment::Image(_) | LineFragment::Marker(_) => None,
        })
        .expect("上划线那一段该在行内");
    assert!(run.style.overline);
    assert!(!run.style.underline, "没写的下划线不该跟着出现");
    assert!(!run.style.line_through);
    assert_eq!(marked.lines[0].width, plain.lines[0].width);
    assert_eq!(marked.lines[0].height, plain.lines[0].height);
}

/// `inter-character` 的三个同义写法在排版层必须走同一条「拉字间」的路：
/// 只钉解析值不够，屏上摊在哪种隙上才是这条声明的作用。
#[test]
fn inter_character_aliases_choose_char_gaps() {
    let html = format!("<p>{}</p>", "汉 ".repeat(20).trim());
    let (_, auto) = typeset(&html, &justify_css(""), 170.0);
    let auto_line = auto
        .lines
        .iter()
        .take(auto.lines.len().saturating_sub(1))
        .find(|l| l.justify.is_some())
        .expect("auto 该有可摊的行");
    assert_eq!(auto_line.justify.unwrap().mode, JustifyMode::Spaces);
    for alias in ["inter-character", "inter-ideograph", "distribute"] {
        let (_, laid) = typeset(
            &html,
            &justify_css(&format!("text-justify: {alias}")),
            170.0,
        );
        assert_eq!(laid.lines.len(), auto.lines.len(), "`{alias}` 不该改行数");
        let line = laid
            .lines
            .iter()
            .take(laid.lines.len().saturating_sub(1))
            .find(|l| l.justify.is_some())
            .expect("该有可摊的行");
        assert_eq!(
            line.justify.unwrap().mode,
            JustifyMode::Chars,
            "`{alias}` 该摊在字间"
        );
    }
}

/// `text-decoration-thickness` / `text-underline-offset` 从样式进到 run。
#[test]
fn decoration_thickness_and_offset_reach_the_run() {
    let (_, laid) = typeset(
        "<p class='u'>甲</p>",
        "p { text-indent: 0 } .u { text-decoration: underline 2px; text-underline-offset: 3px }",
        300.0,
    );
    let run = laid.lines[0]
        .fragments
        .iter()
        .find_map(|f| match f {
            LineFragment::Text(run) if run.style.underline => Some(run),
            _ => None,
        })
        .expect("带下划线的 run 在行内");
    assert_eq!(run.style.decoration_thickness, Some(2.0));
    assert_eq!(run.style.decoration_underline_offset, Some(3.0));
}

/// 开引号/开括号在下一个汉字前也压半格（字墨偏右），与收尾标点同一口径。
#[test]
fn an_opening_bracket_takes_half_an_em_before_the_next_han() {
    let (_, layout) = typeset("<p>「你好」</p>", "p { font-size: 20px; margin: 0 }", 500.0);
    let widths: Vec<f32> = layout.lines[0]
        .fragments
        .iter()
        .filter_map(|fragment| match fragment {
            LineFragment::Text(run) => Some(run.width),
            LineFragment::Image(_) | LineFragment::Marker(_) => None,
        })
        .collect();
    // 未压时四字各 20px = 80；「压半格 -10、」在行尾走悬挂不压，合计 70。
    assert_eq!(widths.iter().sum::<f32>(), 70.0);
}

/// RTL 行也做两端对齐，余量往左摊（shift 取负号），墨迹宽铺满可用宽。
#[test]
fn rtl_lines_are_justified_towards_the_left() {
    let (_, layout) = typeset(
        "<p dir=rtl>abcdefghij klmnopqrstu vwxyz</p>",
        "p { direction: rtl; text-align: justify; text-justify: inter-character; font-size: 20px; margin: 0 }",
        120.0,
    );
    let line = &layout.lines[0];
    let j = line.justify.expect("RTL 行也该有对齐方案");
    assert!(j.rtl, "RTL 标志要传给绘制/命中/选区");
    assert!(j.shift(1) < 0.0, "余量往左摊，位移取负");
    assert!(line.ink_width() >= line.width, "墨迹宽含摊开的余量");
}

/// `list-style-position: inside` 的标记从行盒内容起点起排，不挂到外侧留白里。
#[test]
fn inside_marker_starts_at_the_line_content_edge() {
    let html = "<ol style=\"list-style-position:inside\"><li>一</li></ol>";
    let (_, layout) = typeset(html, "", 300.0);
    let marker = layout.lines[0]
        .fragments
        .iter()
        .find_map(|f| match f {
            LineFragment::Marker(m) => Some(m),
            _ => None,
        })
        .expect("首行应有标记");
    assert_eq!(marker.offset, 0.0, "inside 标记从内容起点起排");
}

/// 父子 top margin 折叠：父 10 + 子 20 只留 20（不是 30）。
#[test]
fn parent_and_first_child_top_margins_collapse() {
    let (_, layout) = typeset(
        "<div class=p><p>甲</p></div>",
        ".p { margin-top: 10px } p { margin-top: 20px; font-size: 16px }",
        200.0,
    );
    let p = layout
        .blocks
        .iter()
        .find(|b| !b.text.is_empty())
        .expect("段落块");
    assert_eq!(p.y, 20.0, "max(10,20)=20，而不是相加的 30：{}", p.y);
}

/// 正 margin 与负 margin 折叠：max(10,-5)+min(10,-5) = 5。
#[test]
fn parent_and_child_top_margins_collapse_with_negative() {
    let (_, layout) = typeset(
        "<div class=p><p>甲</p></div>",
        ".p { margin-top: 10px } p { margin-top: -5px; font-size: 16px }",
        200.0,
    );
    let p = layout.blocks.iter().find(|b| !b.text.is_empty()).unwrap();
    assert_eq!(p.y, 5.0, "max(10,-5)+min(10,-5)=5：{}", p.y);
}

/// 父块有上内边距时不折叠：10(padding) + 20(child margin) = 30。
#[test]
fn parent_padding_top_disables_first_child_collapse() {
    let (_, layout) = typeset(
        "<div class=p><p>甲</p></div>",
        ".p { margin-top: 10px; padding-top: 4px } p { margin-top: 20px; font-size: 16px }",
        200.0,
    );
    let p = layout.blocks.iter().find(|b| !b.text.is_empty()).unwrap();
    assert_eq!(p.y, 34.0, "pad4 隔断折叠：10+4+20=34：{}", p.y);
}

/// 一款把 `"0"` 量成 10px 的假字体：默认 `Mono` 那款是 8px（16 × 0.5）。
/// 同一句 CSS 在两款字体下必须给出不同的 `ch`，否则就是还在走 0.5em 近似。
struct ZeroTen;

impl Measure for ZeroTen {
    fn char_width(&self, ch: char, _font: &FontKey, size: f32) -> f32 {
        if ch == '0' { 10.0 } else if ch == ' ' { size * 0.25 } else { size * 0.5 }
    }
    fn run_metrics(&self, text: &str, _font: &FontKey, size: f32) -> LineMetrics {
        LineMetrics {
            width: text.chars().map(|c| self.char_width(c, _font, size)).sum(),
            ascent: size * 0.8,
            descent: size * 0.2,
        }
    }
}

#[test]
fn ch_width_uses_the_real_zero_advance() {
    let html = "<p>字</p>";
    let css = "body { margin: 0; padding: 0 } p { width: 2ch; margin: 0; padding: 0 }";
    let narrow = typeset_with(&super::Mono, html, css, 300.0);
    let wide = typeset_with(&ZeroTen, html, css, 300.0);
    let width = |laid: &crate::Layout| {
        laid.blocks
            .iter()
            .find(|b| b.text == "字")
            .expect("段落该有块")
            .width
    };
    assert_eq!(width(&narrow.1), 16.0, "Mono 的 '0' 是 8px，2ch=16px");
    assert_eq!(width(&wide.1), 20.0, "ZeroTen 的 '0' 是 10px，2ch=20px");
}

#[test]
fn ch_text_indent_uses_the_real_zero_advance() {
    let html = "<p>字</p>";
    let css = "body { margin: 0; padding: 0 } p { text-indent: 2ch; margin: 0; padding: 0 }";
    let narrow = typeset_with(&super::Mono, html, css, 300.0);
    let wide = typeset_with(&ZeroTen, html, css, 300.0);
    let x = |laid: &crate::Layout| laid.lines[0].x;
    assert_eq!(x(&narrow.1), 16.0, "Mono：2ch=16px");
    assert_eq!(x(&wide.1), 20.0, "ZeroTen：2ch=20px");
}
/// `ruby-align` 的分散档位把注音摊到基字宽：`space-between` 首字贴头，
/// `space-around` 首尾半缝，`distribute` 首尾整缝。额外字距进 `letter_spacing`
/// （绘制/命中同源），首字偏移进 `x_offset`。
#[test]
fn ruby_align_spreads_the_annotation_across_the_base() {
    let cases = [
        ("space-between", 0.0, 20.0 / 3.0),
        ("space-around", 2.5, 5.0),
        ("distribute", 4.0, 4.0),
    ];
    for (value, ink_left, gap) in cases {
        let css = format!("{} ruby {{ ruby-align: {value} }}", RUBY_CSS);
        let (_, laid) = typeset("<p>前<ruby>愚者<rt>Fool</rt></ruby>后</p>", &css, 600.0);
        let note = laid.lines[0]
            .text_runs()
            .find(|run| run.style.font_size == 10.0)
            .expect("注音那一跑");
        assert!(
            (note.style.letter_spacing - gap).abs() < 0.01,
            "`ruby-align: {value}` 的字距该是 {gap}，量出来 {}",
            note.style.letter_spacing
        );
        assert!(
            (ruby_ink(&laid)[2].1 - (20.0 + ink_left)).abs() < 0.01,
            "`ruby-align: {value}` 的注音起点该是 {}，量出来 {}",
            20.0 + ink_left,
            ruby_ink(&laid)[2].1
        );
    }
}

/// 横排下 `inter-character` 降级为 over 的行为，与显式 `over` 一致：
/// 注音仍叠在基字上方、回挪进容器，不伪造字间格几何。
#[test]
fn ruby_inter_character_falls_back_to_over_in_horizontal_writing() {
    let css_over = format!("{} ruby {{ ruby-position: over }}", RUBY_CSS);
    let css_inter = format!("{} ruby {{ ruby-position: inter-character }}", RUBY_CSS);
    let (_, over) = typeset("<p>前<ruby>汉<rt>a</rt></ruby>后</p>", &css_over, 600.0);
    let (_, inter) = typeset("<p>前<ruby>汉<rt>a</rt></ruby>后</p>", &css_inter, 600.0);
    let note = |laid: &crate::Layout| {
        let run = laid.lines[0]
            .text_runs()
            .find(|run| run.style.font_size == 10.0)
            .expect("注音那一跑");
        (run.x_offset, run.style.baseline_shift)
    };
    let a = note(&over);
    let b = note(&inter);
    assert_eq!(a.0, b.0, "横排 inter-character 走 over 的回挪");
    assert_eq!(a.1, b.1, "抬升量也一致");
}

/// 回归门：《藩屏》里「《藩献记》作者」那种书名号串，前置的 `《` 不许把后面
/// 一整块挤窄。此前 `《` 埋在 piece 内部被减半格，piece 的总宽从 60px 掉到 50px，
/// 而绘制端按 shaping 的 advance 摆字形仍占 60px —— 下一个 piece 的 `》` 落点
/// 提前半格，正好压在末字上，看着就是「右书名号遮住文字」。
#[test]
fn opening_book_title_mark_does_not_shrink_the_piece_it_sits_in() {
    let (_, layout) = typeset(
        "<p>《藩献记》作者</p>",
        "p { font-size: 20px; margin: 0 }",
        500.0,
    );
    let frags: Vec<_> = layout.lines[0]
        .fragments
        .iter()
        .filter_map(|fragment| match fragment {
            LineFragment::Text(run) => Some((run.norm.clone(), run.width, run.x_offset)),
            _ => None,
        })
        .collect();
    // `《` 与 `》` 各占一个独立 piece；前者不缩整块，后者整格不压。
    assert_eq!(frags[0], (0..3, 10.0, -10.0), "《 单独成块，字形左移半格");
    assert_eq!(frags[1], (3..12, 60.0, 0.0), "藩献记三字仍占满三格");
    assert_eq!(frags[2], (12..15, 20.0, 0.0), "》 墨迹越过半格，行内不压");
    assert_eq!(frags[3], (15..21, 40.0, 0.0), "作者从整格之后起笔");
}

/// 右闭合标点只在行尾悬挂，不占行内后字的空档。《藩屏》随书的仿宋 f6 里
/// `》` 的墨迹到 0.587em，按半格压就叫后字压上去。
#[test]
fn a_right_closing_punctuation_keeps_its_full_advance_before_han() {
    let (_, layout) = typeset(
        "<p>藩献记》作者</p>",
        "p { font-size: 20px; margin: 0 }",
        500.0,
    );
    let widths: Vec<f32> = layout.lines[0]
        .fragments
        .iter()
        .filter_map(|fragment| match fragment {
            LineFragment::Text(run) => Some(run.width),
            _ => None,
        })
        .collect();
    assert_eq!(widths, vec![60.0, 20.0, 40.0], "》 占满一格，后字才不压墨");
}

/// `list-style-image: url(...)` 把 marker 折成图片片：几何按 1em 方盒，
/// 图源存进 marker，绘制层按 href 取字节；文字标记不动。
#[test]
fn a_list_item_with_an_image_marker_keeps_the_href_and_a_one_em_box() {
    let (_, layout) = typeset(
        "<ul><li>甲</li></ul>",
        "li { list-style-image: url('/OEBPS/dot.png') }",
        200.0,
    );
    let LineFragment::Marker(marker) = &layout.lines[0].fragments[0] else {
        panic!("行首应是图片 marker");
    };
    assert_eq!(marker.image.as_deref(), Some("/OEBPS/dot.png"));
    assert_eq!(marker.width, 16.0, "16px 字号的一格方盒");
    assert_eq!(marker.ascent, 16.0);
    assert!(marker.text.is_empty(), "图 marker 不产文字");
    assert_eq!(layout.line_text(0), "甲", "图 marker 不进可见文本");
}

/// `position: sticky` 排完折出锚点，绘制期按滚动量算位移。
#[test]
fn sticky_anchor_follows_scroll_within_its_container() {
    let (_, layout) = typeset(
        "<div class='box'><p class='s'>标题</p><p>正文</p><p>正文</p></div>",
        ".box { height: 100px } p { margin: 0; font-size: 10px } \
         .s { position: sticky; top: 5px }",
        300.0,
    );
    let anchor = layout.sticky.iter().find(|a| a.top.is_some()).expect("sticky 锚点");
    assert_eq!(anchor.top, Some(5.0));
    // 位移口径：min(max(scroll + top − static_y, 0), 包含块底约束)。
    for scroll in [0.0, anchor.static_y, anchor.static_y + 20.0, 1000.0] {
        let got = layout.sticky_shift(anchor, scroll);
        let want = (scroll + 5.0 - anchor.static_y).clamp(
            0.0,
            (anchor.container_height - layout.blocks[anchor.block].height).max(0.0),
        );
        assert!((got - want).abs() < 0.01, "scroll={scroll} 的位移该是 {want}，实际 {got}");
    }
}
