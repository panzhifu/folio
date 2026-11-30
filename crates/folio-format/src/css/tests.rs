//! CSS 子集：规则装配、层叠与 specificity。只依赖公开 API。

use crate::css::computed::{Color, ComputedStyle, cascade};
use crate::css::{Origin, RuleSet, chapter_style_rules, style_tag_text, style_text_of};
use crate::dir_of;
use crate::dom::{Dom, NodeId};

fn rules(text: &str) -> RuleSet {
    RuleSet::parse(text, Origin::Author)
}

fn first_p(dom: &Dom) -> NodeId {
    dom.elements()
        .find(|(_, n)| {
            n.tag
                .as_ref()
                .map(|t| t.local.to_string())
                .unwrap_or_default()
                == "p"
        })
        .map(|(id, _)| id)
        .expect("应有 p")
}

/// `@charset` / `@import` 没有块，在分号处结束。把它们和后面那条规则一起当成
/// 「at-rule 前奏」吞掉，是最典型的「样式表明明在、body 规则却凭空没了」。
#[test]
fn statement_at_rules_end_at_the_semicolon() {
    let set =
        rules("@charset \"utf-8\"; body { font-family: serif } @import \"x\"; p { color: red }");
    assert_eq!(set.rules.len(), 2, "两条普通规则都要活下来");
    assert_eq!(set.rules[0].declarations[0].property, "font-family");
    assert_eq!(set.rules[1].declarations[0].property, "color");
    // `@charset` 静默吞掉（字节入口已按 UTF-8 解码），只有 `@import` 计不支持。
    assert_eq!(set.ignored, 1, "只有 @import 计一条不支持");
}

#[test]
fn parses_plain_rules() {
    let set = rules("p { color: red; font-size: 14px } .intro { text-indent: 2em; }");
    assert_eq!(set.rules.len(), 2);
    assert_eq!(set.rules[0].declarations.len(), 2);
    assert_eq!(set.rules[0].declarations[0].property, "color");
    assert_eq!(set.rules[0].declarations[0].value, "red");
    assert_eq!(set.rules[1].declarations[0].value, "2em");
    assert_eq!(set.ignored, 0);
}

#[test]
fn trailing_semicolon_and_missing_one_are_both_fine() {
    for text in ["p { color: red }", "p { color: red; }", "p{color:red;}"] {
        let set = rules(text);
        assert_eq!(set.rules.len(), 1, "{text}");
        assert_eq!(set.rules[0].declarations.len(), 1, "{text}");
    }
}

#[test]
fn comments_do_not_break_rule_splitting() {
    let set = rules("/* p { color: blue } */ p { color: red } /* 尾巴 */");
    assert_eq!(set.rules.len(), 1, "注释里的规则不该被当真规则");
    assert_eq!(set.rules[0].declarations[0].value, "red");
}

#[test]
fn braces_inside_strings_are_balanced_correctly() {
    let set = rules(r#"p[content="{"] { color: red }"#);
    assert_eq!(set.rules.len(), 1);
}

#[test]
fn media_queries_are_inlined_and_other_at_rules_dropped() {
    let set = rules(
        "@media screen { p { color: red } } @font-face { font-family: X } @page { margin: 1cm }",
    );
    assert_eq!(set.rules.len(), 1, "只有 @media 里的规则该被收进来");
    assert_eq!(set.rules[0].declarations[0].property, "color");
    assert_eq!(
        set.ignored, 0,
        "@page 的页边距与 @font-face 都有去处，不算被忽略"
    );
    assert_eq!(
        set.page_margins.top,
        Some(crate::css::computed::Length::Px(96.0 / 2.54)),
        "1cm 按 96 dpi 折成像素"
    );
    assert_eq!(
        set.font_faces.len(),
        1,
        "@font-face 是「这本书带了字体」的唯一线索，丢了就等于对内嵌字体装看不见"
    );
    assert_eq!(set.font_faces[0].family, "X");
}

/// `@page` 的边距是整本书的默认页边距：简写按 CSS 的四值规则展开，没出现的边保持
/// `None`（后一份样式表才能只覆盖自己写的那几条）。认不出的页属性逐条计 ignored。
#[test]
fn page_margins_are_parsed_for_the_reader() {
    use crate::css::computed::Length;

    let set = rules("@page { margin: 1px 2% 3px 4px; padding: 0 }");
    assert_eq!(set.page_margins.top, Some(Length::Px(1.0)));
    assert_eq!(set.page_margins.right, Some(Length::Percent(0.02)));
    assert_eq!(set.page_margins.bottom, Some(Length::Px(3.0)));
    assert_eq!(set.page_margins.left, Some(Length::Px(4.0)));
    assert_eq!(set.ignored, 1, "@page 里的 padding 没有去处");

    let sides = rules("@page { margin-top: 12px; margin-bottom: 0 }");
    assert_eq!(sides.page_margins.top, Some(Length::Px(12.0)));
    assert_eq!(sides.page_margins.bottom, Some(Length::Px(0.0)));
    assert_eq!(sides.page_margins.left, None, "没写的边不能被补成 0");
    assert_eq!(sides.ignored, 0);

    // 百分比边距由阅读器按页框宽折；没声明的边折出来是 0。
    let (top, bottom) = sides.page_margins.vertical_px(600.0);
    assert_eq!((top, bottom), (12.0, 0.0));
    let percent = rules("@page { margin-top: 10% }");
    assert_eq!(percent.page_margins.top, Some(Length::Percent(0.1)));
    assert_eq!(
        percent.page_margins.vertical_px(600.0),
        (60.0, 0.0),
        "百分比按页框宽折"
    );
}

/// 多份样式表按出现顺序拼接：后一份的 `@page` 只覆盖它写出来的边，没写的边保留前一份。
#[test]
fn a_later_page_rule_only_overrides_the_sides_it_writes() {
    let mut first = rules("@page { margin-top: 10px; margin-bottom: 20px }");
    first.extend(rules("@page { margin-top: 30px }"));
    assert_eq!(
        first.page_margins.top,
        Some(crate::css::computed::Length::Px(30.0))
    );
    assert_eq!(
        first.page_margins.bottom,
        Some(crate::css::computed::Length::Px(20.0)),
        "后一份没写 bottom，前一份的值要留着"
    );
}

/// `src` 的写法比我们能用的多：`format()` 与 `tech()` 是修饰前一个来源的函数，
/// 逗号把多个来源分开，而 `url()` 里的路径自己可能带逗号。
#[test]
fn font_face_src_keeps_urls_and_locals() {
    let set = rules(
        "@font-face { font-family: Body; src: url(../Fonts/body.otf) format(\"opentype\"), \
             local(\"Book Serif\"), url(\"Fonts/body italic.otf\") }",
    );
    assert_eq!(set.font_faces.len(), 1);
    assert_eq!(
        set.font_faces[0].src,
        vec![
            crate::css::FontSrc::Url("../Fonts/body.otf".into()),
            crate::css::FontSrc::Local("Book Serif".into()),
            crate::css::FontSrc::Url("Fonts/body italic.otf".into()),
        ],
        "来源要保住书写顺序：第一个是首选"
    );
}

/// 远程字体一期不取，但也不能假装这本书没有字体：只丢这一条来源，同块里的
/// 本地来源照收。
#[test]
fn remote_src_is_dropped_but_local_ones_survive() {
    let set = rules(
        "@font-face { font-family: Body; src: url(https://x/y.otf), url(//z.otf), \
             url(C:/Fonts/y.otf), url(y.otf) }",
    );
    assert_eq!(
        set.font_faces[0].src,
        vec![
            crate::css::FontSrc::Url("C:/Fonts/y.otf".into()),
            crate::css::FontSrc::Url("y.otf".into()),
        ],
        "带协议的三条被丢；盘符开头的不是协议，得留着"
    );
}

/// `res://` / `file://` / 绝对路径指的是**设备上的字体文件**，不是容器里的资源：
/// 留下来交给平台层按文件名找系统家族；http(s) 仍然丢掉。
#[test]
fn device_font_sources_are_kept_as_system_references() {
    let set = rules(
        "@font-face { font-family: Body; src: url(res:///system/fonts/DroidSansFallback.ttf), \
             url(file:///usr/share/fonts/x.otf), url(/system/fonts/y.ttc), \
             url(https://x/z.otf), url(//host/w.otf) }",
    );
    assert_eq!(
        set.font_faces[0].src,
        vec![
            crate::css::FontSrc::System("res:///system/fonts/DroidSansFallback.ttf".into()),
            crate::css::FontSrc::System("file:///usr/share/fonts/x.otf".into()),
            crate::css::FontSrc::System("/system/fonts/y.ttc".into()),
        ],
        "设备字体来源要保住书写顺序；远程那两条仍然丢"
    );
}

/// 一条声明挂两个别名是 CSS 的正常写法（同一份数据，两个名字都能引用到）。
#[test]
fn font_face_family_list_yields_one_face_per_name() {
    let set = rules("@font-face { font-family: \"Body\", BodyAlt; src: url(y.otf) }");
    let families: Vec<&str> = set.font_faces.iter().map(|f| f.family.as_str()).collect();
    assert_eq!(
        families,
        ["Body", "BodyAlt"],
        "先去引号再切逗号会把这串削坏"
    );
}

#[test]
fn font_face_weight_and_style_are_parsed() {
    let set = rules(
        "@font-face { font-family: B; font-weight: 700 900; font-style: oblique; src: url(b.otf) }",
        // 区间取第一个值；oblique 在 FontKey 那一侧与 italic 同一个布尔。
    );
    assert_eq!(set.font_faces[0].weight, 700);
    assert_eq!(set.font_faces[0].italic, Some(true));

    let plain = rules("@font-face { font-family: B; src: url(b.otf) }");
    assert_eq!(plain.font_faces[0].weight, 400);
    assert_eq!(
        plain.font_faces[0].italic, None,
        "没写 font-style 不等于写了 normal"
    );
}

/// 缺 `font-family` 的那块无处可查，整块作废；其余认不出的写法只少一条线索。
#[test]
fn font_face_without_family_is_dropped_but_stray_declarations_are_not() {
    let no_family = rules("@font-face { src: url(y.otf) }");
    assert!(no_family.font_faces.is_empty());

    let stray = rules("@font-face { font-family: B; src: url(y.otf); panax: 3 }");
    assert_eq!(stray.font_faces.len(), 1, "认不出的声明不该带走整块");
    assert_eq!(stray.ignored, 1);
}

#[test]
fn font_faces_from_both_stylesheets_are_kept_in_order() {
    let mut set = rules("@font-face { font-family: A; src: url(a.otf) }");
    set.extend(rules("@font-face { font-family: B; src: url(b.otf) }"));
    let families: Vec<&str> = set.font_faces.iter().map(|f| f.family.as_str()).collect();
    assert_eq!(
        families,
        ["A", "B"],
        "两份 CSS 的字体声明都要活着，按出现顺序"
    );
}

/// 字族匹配是**整串同名**。`"Book Serif"` 里就含 `serif`，用子串会把泛族名
/// 也认成书的字体，而那正是要落回读者偏好字体的那一种。
#[test]
fn font_face_matches_are_whole_string_and_case_insensitive() {
    assert!(crate::css::font_face_matches("Book Serif", "book serif"));
    assert!(!crate::css::font_face_matches("serif", "Book Serif"));
    assert!(!crate::css::font_face_matches("", "Book Serif"));
}

#[test]
fn important_flag_is_recognised() {
    let set = rules("p { color: red !important; font-size: 12px }");
    assert!(set.rules[0].declarations[0].important);
    assert!(!set.rules[0].declarations[1].important);
}

#[test]
fn state_pseudo_class_rules_are_kept_and_never_match() {
    // 状态伪类 2026-11-28 起收认（见 `selector::PseudoClass`）：规则不再整块丢，
    // 但静态阅读器没有这些状态，声明永不落到元素上。
    let dom = Dom::parse(b"<p>x</p>");
    let set = rules("p:hover { color: red; font-size: 1px } p { color: blue }");
    assert_eq!(set.rules.len(), 2, "状态伪类收进来，不再整块丢");
    assert_eq!(set.ignored, 0);
    assert_eq!(
        winner(&dom, &set, "color"),
        "blue",
        ":hover 永不命中，段落吃裸 p 的颜色"
    );
}

/// 被整块丢掉的规则要留下原文：`ignored` 只有计数，`css-gap` 点名靠的是这一列。
#[test]
fn an_ignored_rule_keeps_its_source_for_the_probe() {
    let set = rules(
        "p:focus-within { color: red; font-size: 1px } @keyframes spin { from { opacity: 0 } }",
    );
    assert_eq!(set.ignored, 3, "两条声明 + 一条没有去处的 @ 规则");
    assert_eq!(set.ignored_rules.len(), 2, "按规则去重，不是按声明");
    let selector = &set.ignored_rules[0];
    assert_eq!(selector.kind, "selector");
    assert_eq!(selector.prelude, "p:focus-within");
    assert_eq!(selector.declarations, 2);
    assert!(
        selector.source.contains("color: red"),
        "原文要留下来：{}",
        selector.source
    );
    let at_rule = &set.ignored_rules[1];
    assert_eq!(at_rule.kind, "at-rule");
    assert_eq!(at_rule.prelude, "@keyframes spin");
    assert!(
        at_rule.source.contains("opacity: 0"),
        "块内原文要留下来：{}",
        at_rule.source
    );
}

#[test]
fn malformed_tail_does_not_panic() {
    for text in [
        "p { color: red",
        "}",
        "{ color: red }",
        "p {",
        "",
        "p { }",
        "p { : red }",
        "@media",
    ] {
        let _ = rules(text);
    }
}

fn winner(dom: &Dom, set: &RuleSet, property: &str) -> String {
    let p = first_p(dom);
    set.matching_declarations(dom, p)
        .into_iter()
        .rfind(|d| d.property == property)
        .map(|d| d.value.clone())
        .unwrap_or_default()
}

#[test]
fn author_normal_beats_reader_normal() {
    let dom = Dom::parse(b"<p id='b'>x</p>");
    let mut set = RuleSet::parse("p { color: black }", Origin::Reader);
    set.extend(RuleSet::parse("p { color: red }", Origin::Author));
    assert_eq!(winner(&dom, &set, "color"), "red");
}

#[test]
fn four_cascade_levels_follow_the_css_order() {
    let dom = Dom::parse(b"<p id='b'>x</p>");

    // 普通声明：作者盖读者。
    let mut normal = RuleSet::parse("p { color: black }", Origin::Reader);
    normal.extend(RuleSet::parse("p { color: red }", Origin::Author));
    assert_eq!(winner(&dom, &normal, "color"), "red");

    // 加了 !important 反过来：读者盖作者。
    let mut flipped = RuleSet::parse("p { color: green !important }", Origin::Reader);
    flipped.extend(RuleSet::parse("p { color: red }", Origin::Author));
    assert_eq!(winner(&dom, &flipped, "color"), "green");

    // 两边都 !important 时仍是读者赢 —— CSS Cascade 从低到高是
    // UA normal < user normal < author normal < author !important < user !important。
    let mut both = RuleSet::parse("p { color: green !important }", Origin::Reader);
    both.extend(RuleSet::parse(
        "p { color: red !important }",
        Origin::Author,
    ));
    assert_eq!(winner(&dom, &both, "color"), "green");
}

#[test]
fn important_is_ordered_per_declaration_not_per_rule() {
    // 一条规则里混了重要与普通声明：按规则聚合排序会把两条一起抬到
    // AuthorImportant 级，让普通的 font-size 错误地盖掉后面的作者规则。
    let dom = Dom::parse(b"<p>x</p>");
    let mut set = RuleSet::parse(
        "p { color: red !important; font-size: 99px }",
        Origin::Author,
    );
    set.extend(RuleSet::parse("p { font-size: 20px }", Origin::Author));
    assert_eq!(
        winner(&dom, &set, "font-size"),
        "20px",
        "普通声明不该被同规则里的 !important 抬级"
    );
    assert_eq!(winner(&dom, &set, "color"), "red");
}

#[test]
fn higher_specificity_wins_when_both_are_author() {
    let dom = Dom::parse(b"<p class='a' id='b'>x</p>");
    let set = rules("p { color: one } .a { color: two } #b { color: three }");
    assert_eq!(winner(&dom, &set, "color"), "three");
}

#[test]
fn equal_specificity_later_rule_wins() {
    let dom = Dom::parse(b"<p>x</p>");
    let set = rules("p { color: one } p { color: two }");
    assert_eq!(winner(&dom, &set, "color"), "two");
}

/// 写在章里的 `<style>` 也要能变成规则表：样式表**文件**按位置清单回容器取，而这一份
/// 随正文一起到达 —— 作者把样式写在哪一份里，层叠结果都不该有差别（EasyPub 那一族工具
/// 的封面页就是这么写的）。排版那一侧与量 CSS 缺口的工具读的都是这一个出口。
///
/// 顺带钉住这条路上的 `url(...)` 折算：基准是**这一章自己的目录**，与元素上那句
/// `style="…"` 同一个数。漏折的表现与漏接 `background-image` 一模一样 —— 图片索引按
/// 容器路径精确查，查不到就白底，而屏上看不出「是没接住」还是「折错了层」。
#[test]
fn a_chapters_own_style_block_becomes_author_rules() {
    let source = "<html><head><style>p { color: #C0392B }\n\
                      body { background: url(../Images/back.jpg) no-repeat center } }</style></head>\
                      <body><p>字</p></body></html>";
    let dom = Dom::parse(source.as_bytes());
    let base_dir = dir_of("OEBPS/Text/v2.xhtml");
    let rules = chapter_style_rules(&dom, &base_dir);
    assert_eq!(rules.rules.len(), 2, "章里就两条规则：{:?}", rules.rules);

    let styles = cascade(&dom, &rules, &ComputedStyle::default(), &base_dir);
    let p = first_p(&dom);
    assert_eq!(
        styles.get(p).unwrap().color,
        Some(Color(0xC0, 0x39, 0x2B, 255)),
        "章内 <style> 的颜色要落到 p 上"
    );
    let backdrop = styles
        .iter()
        .find_map(|(_, style)| style.background_pictures().next())
        .expect("章内 <style> 的那张底图该折出一层");
    assert_eq!(
        backdrop.image.as_deref(),
        Some("OEBPS/Images/back.jpg"),
        "按这一章的目录折；少一层就是「有样式、没底色」"
    );
}

/// 章内 `<style>` 与外链 `<link>` 在同一份文档里**交错**出现时，收进规则表的次序
/// 必须是文档序。先把所有 `<style>` 收完再接所有外链，等于把 specificity 打平时
/// 那一刀反着落 —— 这条钉住 `format::html` 那一族逐元素收的写法。
#[test]
fn style_text_of_returns_only_the_style_tags_text_in_document_order() {
    let dom = Dom::parse(
        b"<html><head><style>p { color: red }</style><link rel=stylesheet href=a.css>\
           <style>h1 { color: blue }</style></head><body><p>x</p></body></html>",
    );
    let mut collected = Vec::new();
    for (id, _) in dom.elements() {
        if let Some(text) = style_text_of(&dom, id) {
            collected.push(text.trim().to_string());
        }
    }
    assert_eq!(
        collected,
        vec![
            "p { color: red }".to_string(),
            "h1 { color: blue }".to_string()
        ],
        "两块 <style> 按文档序各给一条，`<link>` 不从这里走"
    );
    assert_eq!(
        style_tag_text(&dom).trim(),
        "p { color: red }\nh1 { color: blue }",
        "整份拼接的就是这两块"
    );
}

/// `@media` 只认「这条查询说的是不是纸」：`print` 独有的块整块丢掉（纸质的页眉页脚与
/// 分页收进来就是错），含 `screen` / `all`、以及判不了的条件照收。
#[test]
fn print_only_media_blocks_are_dropped_while_screen_ones_are_kept() {
    let color_of = |css: &str| -> Option<Color> {
        let dom = Dom::parse("<p>x</p>".as_bytes());
        let styled = cascade(&dom, &rules(css), &ComputedStyle::default(), "");
        styled.get(first_p(&dom)).and_then(|s| s.color)
    };
    assert_eq!(
        color_of("@media print { p { color: #ff0000 } } p { color: #123456 }"),
        Some(Color(0x12, 0x34, 0x56, 255)),
        "print 里那条不许生效"
    );
    assert_eq!(
        color_of("@media screen and (min-width: 100px) { p { color: #111111 } }"),
        Some(Color(0x11, 0x11, 0x11, 255)),
        "screen / 判不了的条件照收"
    );
    assert_eq!(
        color_of("@media all and (max-width: 600px) { p { color: #222222 } }"),
        Some(Color(0x22, 0x22, 0x22, 255)),
        "含 all 的照收"
    );
}

/// `@media` 的宽度条件按**视口**筛：手机不套宽屏规则，桌面不套窄屏规则。
/// `em` 按媒体查询的初始字号 16px 折，不跟读者的正文字号走。
#[test]
fn media_width_conditions_follow_the_viewport() {
    let css = "@media (max-width: 420px) { p { color: #ff0000 } } \
               @media (min-width: 40em) { p { background-color: #00ff00 } }";
    let probe = |width: f32| {
        let mut set = rules(css);
        set.retain_for_viewport(width);
        let dom = Dom::parse("<p>x</p>".as_bytes());
        let styled = cascade(&dom, &set, &ComputedStyle::default(), "");
        let style = styled.get(first_p(&dom)).expect("p 应有样式");
        (style.color, style.background_color)
    };
    let red = Some(Color(0xff, 0x00, 0x00, 255));
    let green = Some(Color(0x00, 0xff, 0x00, 255));
    assert_eq!(probe(390.0), (red, None), "窄屏只吃 max-width");
    assert_eq!(probe(800.0), (None, green), "宽屏只吃 min-width");
    assert_eq!(probe(639.0), (None, None), "40em 是 640px，639 还不到");
    assert_eq!(probe(640.0), (None, green), "边界按闭区间");
}

/// 逗号是「或」：`print` 那一支丢掉，剩下那支仍按视口判。
#[test]
fn comma_separated_media_keeps_the_screen_branch() {
    let css = "@media print, (min-width: 700px) { p { color: #ff0000 } }";
    let at = |width: f32| {
        let mut set = rules(css);
        set.retain_for_viewport(width);
        let dom = Dom::parse("<p>x</p>".as_bytes());
        let styled = cascade(&dom, &set, &ComputedStyle::default(), "");
        styled.get(first_p(&dom)).and_then(|s| s.color)
    };
    assert_eq!(at(800.0), Some(Color(0xff, 0x00, 0x00, 255)));
    assert_eq!(at(600.0), None);
}

/// 阅读页首帧要从 `books.css` 里同步认出「整页底色」：从前它得等异步排版
/// 把 `<body background-color>` 折成装饰块才画上去，读者先看见自己选的纸色、
/// 再跳成书里那一档。这几条钉住「只认根规则、后者胜、透明当没写」。
#[test]
fn the_page_background_is_read_from_root_rules_only() {
    use crate::css::Rgba8;
    use crate::css::page_background_color;

    let bg = |css: &str| page_background_color(css);
    let brown = Some(Rgba8 {
        r: 0xc4,
        g: 0xaa,
        b: 0x87,
        a: 255,
    });

    assert_eq!(bg("body { background-color: #c4aa87 }"), brown);
    assert_eq!(bg("html, body { background-color: #c4aa87 }"), brown);
    // `<body class="brownll">` 配 `.brownll { … }`：《人类简史》那一档。
    assert_eq!(bg(".brownll { background: #c4aa87 }"), brown);
    assert_eq!(bg("body.brownll { background-color: #c4aa87 }"), brown);

    // 正文里某一块的底色不算整页。
    assert_eq!(bg("p.foo { background-color: #c4aa87 }"), None);
    assert_eq!(bg("div p { background-color: #c4aa87 }"), None);
    assert_eq!(bg("body { color: #c4aa87 }"), None);
    // transparent / currentcolor 当「没写」。
    assert_eq!(bg("body { background-color: transparent }"), None);
    assert_eq!(bg("body { background-color: currentcolor }"), None);
    assert_eq!(bg(""), None);

    // 两条同名声明后者胜。
    assert_eq!(
        bg("body { background-color: #111111 } body { background-color: #222222 }"),
        Some(Rgba8 {
            r: 0x22,
            g: 0x22,
            b: 0x22,
            a: 255
        })
    );
}

/// `@supports` 用层叠的判据筛兼容块：接得住的进规则，接不住的整块丢。
/// 逗号列表只取任一成立，括号里的 `or` / `and` 按顶层分词，判不了的仍照收。
#[test]
fn supports_blocks_follow_declaration_support() {
    let accepted = rules(
        "@supports (display: grid) { p { color: red } } \
         @supports (writing-mode: vertical-rl), (no-such-property: x) { span { color: blue } }",
    );
    let color_of = |set: &RuleSet| -> Option<String> {
        set.rules
            .iter()
            .find_map(|r| r.declarations.iter().find(|d| d.property == "color"))
            .map(|d| d.value.clone())
    };
    assert_eq!(
        color_of(&accepted).as_deref(),
        Some("red"),
        "支持的特性块应进规则"
    );
    assert_eq!(accepted.rules.len(), 2, "逗号列表任一成立即可");

    let skipped = rules("@supports (display: no-such-value) { p { color: red } }");
    assert!(skipped.rules.is_empty(), "不支持的整块丢掉");
    let parsed = rules("@supports (unknown: fn(value)) { p { color: red } }");
    assert_eq!(
        color_of(&parsed).as_deref(),
        Some("red"),
        "判不了的特性宁可照收"
    );

    let logic = rules(
        "@supports (display: grid) and (writing-mode: vertical-rl) { p { color: red } } \
         @supports (display: grid) and (no-such-property: x) { p { color: blue } } \
         @supports (no-such-property: x) or (writing-mode: vertical-rl) { p { color: green } } \
         @supports not (no-such-property: x) { p { color: yellow } } \
         @supports ((display: grid) and (writing-mode: vertical-rl)) or (no-such-property: x) { p { color: cyan } }",
    );
    let colors: Vec<_> = logic
        .rules
        .iter()
        .filter_map(|r| r.declarations.iter().find(|d| d.property == "color"))
        .map(|d| d.value.as_str())
        .collect();
    assert_eq!(
        colors,
        ["red", "green", "yellow", "cyan"],
        "and/or/not 与嵌套括号按条件求值；不成立块不留"
    );
}

// ---- @import 展开 ----

use crate::css::expand_css_imports as expand_imports;

/// 文件名 → 正文 的假容器。
fn files_with<'a>(files: &'a [(&'a str, &'a str)]) -> impl FnMut(&str) -> Option<String> + 'a {
    move |path| {
        files
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, text)| (*text).to_string())
    }
}

#[test]
fn import_expands_url_and_string_forms() {
    let files = [("styles/b.css", "p{color:green}")];
    let mut read = files_with(&files);
    for statement in ["@import url(\"b.css\")", "@import 'b.css'"] {
        let out = expand_imports(
            &format!("{statement};\np{{color:red}}"),
            "styles/",
            0,
            &mut Default::default(),
            &mut read,
        );
        assert!(!out.contains("@import"), "{statement} 的语句头要被换掉");
        let set = rules(&out);
        let colors: Vec<_> = set
            .rules
            .iter()
            .filter_map(|r| r.declarations.iter().find(|d| d.property == "color"))
            .map(|d| d.value.as_str())
            .collect();
        assert_eq!(colors, ["green", "red"], "{statement} 展开后被引规则先进来");
    }
}

#[test]
fn import_resolves_against_importer_dir_and_nested_files() {
    // a 引 b（同目录），b 引 c（再下一层）；c 的 url() 按 c 自己的目录折。
    let files = [
        ("styles/a.css", "@import url(\"deep/b.css\");\n.a{}\n"),
        (
            "styles/deep/b.css",
            "@import url(\"c.css\");\n.b{background:url(logo.png)}\n",
        ),
        ("styles/deep/c.css", ".c{}\n"),
    ];
    let mut read = files_with(&files);
    let out = expand_imports(
        "@import url(\"a.css\");",
        "styles/",
        0,
        &mut Default::default(),
        &mut read,
    );
    for marker in [".a{}", ".b{", "url(\"styles/deep/logo.png\")", ".c{}"] {
        assert!(out.contains(marker), "嵌套展开应含 {marker}：{out}");
    }
    assert!(!out.contains("@import"), "两层嵌套都应换掉");
}

#[test]
fn import_cycle_and_depth_stop_expansion() {
    // 环：a→b→a。第二个 a 不再展开，也不死循环。
    let files = [
        ("a.css", "@import url(\"b.css\");\n.a{}\n"),
        ("b.css", "@import url(\"a.css\");\n.b{}\n"),
    ];
    let mut read = files_with(&files);
    let out = expand_imports(
        "@import url(\"a.css\");",
        "",
        0,
        &mut Default::default(),
        &mut read,
    );
    assert!(
        out.contains(".a{}") && out.contains(".b{}"),
        "环上两份各进来一次：{out}"
    );
    assert_eq!(out.matches(".a{}").count(), 1, "环上的 a 只展开一次");

    // 深度：4 层链在第 4 层停。
    let files = [
        ("l0.css", "@import url(\"l1.css\");\n.l0{}"),
        ("l1.css", "@import url(\"l2.css\");\n.l1{}"),
        ("l2.css", "@import url(\"l3.css\");\n.l2{}"),
        ("l3.css", ".l3{}"),
    ];
    let mut read = files_with(&files);
    let out = expand_imports(
        "@import url(\"l0.css\");",
        "",
        0,
        &mut Default::default(),
        &mut read,
    );
    assert!(
        out.contains(".l2{}") && !out.contains(".l3{}"),
        "三跳封顶：l3 进不来：{out}"
    );
}

#[test]
fn import_remote_missing_and_condition_keep_honest() {
    let files = [("styles/b.css", "p{color:green}")];
    let text = concat!(
        "@import url(https://example.com/x.css);\n",
        "@import url(\"nope.css\");\n",
        "@import url(\"b.css\") screen;\n",
        "/* @import url(\"ghost.css\"); 注释里的不算 */\n",
        "@importfoo p{}\n",
    );
    let mut read = files_with(&files);
    let out = expand_imports(text, "styles/", 0, &mut Default::default(), &mut read);
    assert!(
        out.contains("@import url(https://example.com/x.css);"),
        "远程原样留下"
    );
    assert!(
        out.contains("@import url(\"styles/nope.css\");"),
        "读不到的语句留下，路径照样折好：{out}"
    );
    assert!(out.contains("p{color:green}"), "带媒体条件的照常展开");
    assert!(!out.contains("screen;"), "媒体条件收下不判，尾部剥掉");
    assert!(
        !out.contains("ghost.css"),
        "注释里的 @import 不展开（注释与 absolutize 同一条：清掉）"
    );
    assert!(!out.contains("/*"), "注释不进输出，与 absolutize 口径一致");
    assert!(out.contains("@importfoo"), "关键字的词边界不误匹配");
}

#[test]
fn import_expansion_keeps_parser_behavior() {
    // 展开后的文本走真解析：规则、@font-face 都要活着进来。
    let files = [(
        "styles/fonts.css",
        "@font-face{font-family:'Custom';src:url(custom.ttf)}\n",
    )];
    let mut read = files_with(&files);
    let out = expand_imports(
        "@import url(\"fonts.css\");",
        "styles/",
        0,
        &mut Default::default(),
        &mut read,
    );
    let set = rules(&out);
    assert_eq!(
        set.font_faces.len(),
        1,
        "被引文件里的 @font-face 要进规则表：{out}"
    );
}

// ---- 状态伪类与 -webkit-text-stroke（2026-11-28 收认）----

fn first_tag(dom: &Dom, tag: &str) -> NodeId {
    dom.elements()
        .find(|(_, n)| {
            n.tag
                .as_ref()
                .map(|tg| tg.local.as_str() == tag)
                .unwrap_or(false)
        })
        .map(|(id, _)| id)
        .expect("fixture 里要有这个标签")
}

#[test]
fn pseudo_class_link_matches_anchors_and_beats_type() {
    // `a:link` 命中带 href 的 <a>；specificity 按 class 档计，反序也盖住裸 `a`。
    let dom = Dom::parse(b"<a href='x'>l</a>");
    let set = rules("a:link { color: blue } a { color: red }");
    let a = first_tag(&dom, "a");
    let color = set
        .matching_declarations(&dom, a)
        .into_iter()
        .rfind(|d| d.property == "color")
        .map(|d| d.value.clone());
    assert_eq!(
        color.as_deref(),
        Some("blue"),
        ":link 的 class 档 specificity 盖住裸 a"
    );
}

#[test]
fn pseudo_class_link_never_hits_anchors_without_href_or_other_tags() {
    let dom = Dom::parse(b"<a>s</a><p>p</p>");
    let set = rules("a:link { color: blue }");
    for (node, _) in dom.elements() {
        assert!(
            set.matching_declarations(&dom, node).is_empty(),
            "无 href 的 <a> 与 <p> 都不吃 :link"
        );
    }
}

#[test]
fn runtime_state_pseudo_classes_parse_but_never_match() {
    let dom = Dom::parse(b"<a href='x'>l</a>");
    let set = rules("a:visited { color: purple } a:hover { color: red }");
    assert_eq!(set.rules.len(), 2, "两条都收进来，不再整块丢");
    let a = first_tag(&dom, "a");
    assert!(
        set.matching_declarations(&dom, a).is_empty(),
        "静态阅读器没有运行时状态，永不命中"
    );
}

#[test]
fn webkit_text_stroke_bad_value_is_unparsed() {
    use crate::css::computed::{DeclStatus, declaration_status};
    let base = ComputedStyle::default();
    let decl = crate::css::Declaration {
        property: "-webkit-text-stroke".into(),
        value: "-webkit-text".into(),
        important: false,
    };
    assert_eq!(declaration_status(&decl, &base, 16.0), DeclStatus::Unparsed);
}
