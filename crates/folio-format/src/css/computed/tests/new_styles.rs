//! 新增的样式开关回归：OpenType 特性、毛玻璃、cursor、column-fill、column-rule。
//!
//! 从 `tests.rs` 切出来只因为那个文件贴着行数上限；辅助函数仍从父模块取。

use super::{author, style, tag};
use crate::css::computed::{
    BackgroundAxis, BackgroundEdge, BorderStyle, BreakWhen, ColumnFill, ColumnSpan, Cursor,
    FontKerning, FontSmoothing, FontStretch, FontVariantCaps, Hyphens, Length, TextCombine,
    TextRendering,
};

/// `ch` / `q` 单位：`ch` 留成倍数交给排版期按 `"0"` 字形解析，`q` 是 1/4 mm 精确折算。
#[test]
fn ch_and_q_units_resolve() {
    let page = author("<p>x</p>", "p { width: 2ch; height: 4q }");
    let p = style(&page, tag(&page, "p"));
    assert_eq!(
        p.width,
        Some(Length::Ch(2.0, 16.0)),
        "2ch 层叠期留 2 倍与 0.5em 近似 16px"
    );
    assert_eq!(
        p.height,
        Some(Length::Px(4.0 * 96.0 / 25.4 / 4.0)),
        "4q = 4 × 1/4mm"
    );
}

/// `recto` / `verso` / `avoid-column` 折成已有的断页意图，不再计不认识。
#[test]
fn recto_verso_and_avoid_column_map_to_existing_break_modes() {
    for (word, want) in [
        ("recto", BreakWhen::Right),
        ("verso", BreakWhen::Left),
        ("avoid-column", BreakWhen::Avoid),
    ] {
        let css = format!("p {{ break-before: {word} }}");
        let page = author("<p>x</p>", &css);
        assert_eq!(style(&page, tag(&page, "p")).break_before, want, "{css}");
        assert_eq!(page.styled.ignored, 0, "{css}");
    }
}

/// `border-*-radius` 四角长写与简写共用同一份 `[Length;4]` 角表（CSS 角序：
/// 左上/右上/右下/左下）；负值整条作废，已写过的角被后写覆盖。
#[test]
fn border_radius_longhands_write_the_corner_table() {
    let page = author(
        "<p>x</p>",
        "p { border-radius: 1px; border-top-right-radius: 4px; border-bottom-left-radius: 6px }",
    );
    let p = style(&page, tag(&page, "p"));
    assert_eq!(
        p.border_radius,
        [
            Length::Px(1.0),
            Length::Px(4.0),
            Length::Px(1.0),
            Length::Px(6.0),
        ]
    );
    assert_eq!(page.styled.ignored, 0);

    let bad = author("<p>x</p>", "p { border-top-left-radius: -1px }");
    assert_eq!(bad.styled.ignored, 1, "负半径整条作废");
}

/// 转换器的 `-ms-hyphens` 前缀与标准 `hyphens` 同解：《Project Hail Mary》34 个元素写的
/// 就是 `-ms-hyphens: auto`，漏掉它会被 css-gap 报成「不认识」。下游 `Auto` 暂按
/// `Manual` 执行（无连字词典），这一格只钉「认得、写进样式、不计 ignored」。
#[test]
fn ms_hyphens_prefix_is_the_same_declaration() {
    let page = author("<p>x</p>", "p { -ms-hyphens: auto }");
    assert_eq!(style(&page, tag(&page, "p")).hyphens, Hyphens::Auto);
    assert_eq!(page.styled.ignored, 0);

    for prefix in ["", "-webkit-", "-epub-", "-moz-", "-ms-"] {
        let css = format!("p {{ {prefix}hyphens: none }}");
        let page = author("<p>x</p>", &css);
        assert_eq!(
            style(&page, tag(&page, "p")).hyphens,
            Hyphens::None,
            "{css}"
        );
        assert_eq!(page.styled.ignored, 0, "{css}");
    }
}

/// `font-stretch` 九档关键字与百分比按 CSS 边界就近折档（静态选面），
/// 百分比另留原始值供可变 wdth 轴；继承，越界整条作废。
#[test]
fn font_stretch_keywords_and_percentages_are_recognised() {
    let page = author(
        "<p>字</p><b>字</b>",
        "body { font-stretch: condensed } b { font-stretch: 125% }",
    );
    assert_eq!(
        style(&page, tag(&page, "p")).font_stretch,
        FontStretch::Condensed
    );
    assert_eq!(
        style(&page, tag(&page, "b")).font_stretch,
        FontStretch::SemiExpanded,
        "125% 正落在 semi-expanded 的下边界"
    );
    assert_eq!(
        style(&page, tag(&page, "b")).font_width.map(f32::from_bits),
        Some(125.0),
        "连续值单独留档供可变 wdth 轴"
    );
    assert_eq!(
        style(&page, tag(&page, "p")).font_width,
        None,
        "关键字不设连续值"
    );
    assert_eq!(page.styled.ignored, 0);

    let normal = author("<p>x</p>", "p { font-stretch: 100% }");
    assert_eq!(
        style(&normal, tag(&normal, "p")).font_stretch,
        FontStretch::Normal
    );
    let bad = author("<p>x</p>", "p { font-stretch: 250% }");
    assert_eq!(bad.styled.ignored, 1);
    assert_eq!(
        style(&bad, tag(&bad, "p")).font_stretch,
        FontStretch::Normal
    );
}

/// 三个 OpenType 开关都落在 shaping 表里：可继承、`text-rendering` 的速度档先关、
/// `font-feature-settings` 后写覆盖；标签写坏整条作废。
#[test]
fn font_kerning_features_and_text_rendering_reach_the_shaping_table() {
    let page = author(
        "<p>字字</p>",
        "body { font-kerning: none; text-rendering: optimizeSpeed; \
         font-feature-settings: \"liga\" 0, palt 1 }",
    );
    let p = style(&page, tag(&page, "p"));
    assert_eq!(p.font_kerning, FontKerning::None);
    assert_eq!(p.text_rendering, TextRendering::OptimizeSpeed);
    assert_eq!(
        p.font_features.as_ref(),
        &[("liga".to_string(), 0), ("palt".to_string(), 1)],
        "特性表按书写顺序留下来"
    );
    let features = p.shaping_features();
    assert_eq!(
        features.iter().filter(|(t, _)| t == "kern").count(),
        1,
        "同名标签只留一条"
    );
    assert_eq!(features.iter().find(|(t, _)| t == "kern").unwrap().1, 0);
    assert_eq!(features.iter().find(|(t, _)| t == "liga").unwrap().1, 0);
    assert_eq!(features.iter().find(|(t, _)| t == "calt").unwrap().1, 0);
    assert_eq!(features.iter().find(|(t, _)| t == "palt").unwrap().1, 1);
    assert_eq!(page.styled.ignored, 0, "写对了的三条都不该计落差");

    let bad = author("<p>x</p>", "p { font-feature-settings: 'toolong' 1 }");
    assert_eq!(bad.styled.ignored, 1, "五字符的标签不是 OpenType tag");
}

/// `-webkit-font-smoothing` 可继承，四档逐元素覆盖；写坏整条作废。
#[test]
fn font_smoothing_is_inherited_and_overridable() {
    let page = author(
        "<p>字</p><b>字</b><i>字</i>",
        "body { -webkit-font-smoothing: antialiased } \
         b { -webkit-font-smoothing: subpixel-antialiased } \
         i { -webkit-font-smoothing: none }",
    );
    assert_eq!(
        style(&page, tag(&page, "p")).font_smoothing,
        FontSmoothing::Antialiased
    );
    assert_eq!(
        style(&page, tag(&page, "b")).font_smoothing,
        FontSmoothing::SubpixelAntialiased
    );
    assert_eq!(
        style(&page, tag(&page, "i")).font_smoothing,
        FontSmoothing::None
    );
    assert_eq!(page.styled.ignored, 0);

    let bad = author("<p>x</p>", "p { -webkit-font-smoothing: smooth }");
    assert_eq!(bad.styled.ignored, 1);
    assert_eq!(
        style(&bad, tag(&bad, "p")).font_smoothing,
        FontSmoothing::Auto
    );
}

/// `opacity` 的绘制值乘祖先：层叠仍看本元素自己的 `opacity`。
#[test]
fn nested_opacity_multiplies_for_painting_only() {
    let page = author(
        "<div><p>字</p></div>",
        "div { opacity: 0.5 } p { opacity: 0.5 }",
    );
    let p = style(&page, tag(&page, "p"));
    assert_eq!(p.opacity, 0.5, "层叠上下文只认本元素的声明");
    assert_eq!(p.paint_opacity, 0.25, "绘制 alpha 要乘祖先");
    assert_eq!(page.styled.ignored, 0);
}

/// 毛玻璃只收单个 `blur()`：连写别的滤镜整条作废，不偷偷只做一半。
#[test]
fn backdrop_filter_takes_one_blur_and_rejects_filter_chains() {
    let page = author("<div>x</div>", "div { backdrop-filter: blur(6px) }");
    assert_eq!(style(&page, tag(&page, "div")).backdrop_blur, Some(6.0));
    assert_eq!(page.styled.ignored, 0);

    let bad = author(
        "<div>x</div>",
        "div { -webkit-backdrop-filter: blur(6px) brightness(0.5) }",
    );
    assert_eq!(bad.styled.ignored, 1, "滤镜链不在这一层做");
    assert_eq!(style(&bad, tag(&bad, "div")).backdrop_blur, None);

    let none = author("<div>x</div>", "div { backdrop-filter: none }");
    assert_eq!(style(&none, tag(&none, "div")).backdrop_blur, None);
    assert_eq!(none.styled.ignored, 0);
}

/// `cursor` 可继承，认得的关键字进枚举；没有对应形状的照实计不认识。
#[test]
fn cursor_keywords_are_recognised_and_inherited() {
    let page = author(
        "<p><a href=\"#x\">链</a></p>",
        "body { cursor: pointer } a { cursor: default }",
    );
    assert_eq!(style(&page, tag(&page, "p")).cursor, Cursor::Pointer);
    assert_eq!(style(&page, tag(&page, "a")).cursor, Cursor::Default);
    assert_eq!(page.styled.ignored, 0);

    let bad = author("<p>x</p>", "p { cursor: wait }");
    assert_eq!(bad.styled.ignored, 1, "gpui 没有等待形状，不悄悄当 auto");
    assert_eq!(style(&bad, tag(&bad, "p")).cursor, Cursor::Auto);
}

/// `column-fill` 两档都认；写坏的值整条作废。
#[test]
fn column_fill_parses_both_keywords() {
    let page = author("<div>x</div>", "div { column-count: 2; column-fill: auto }");
    let div = style(&page, tag(&page, "div"));
    assert_eq!(div.column_count, Some(2));
    assert_eq!(div.column_fill, ColumnFill::Auto);
    assert_eq!(page.styled.ignored, 0);

    let balanced = author("<div>x</div>", "div { column-fill: balance }");
    assert_eq!(
        style(&balanced, tag(&balanced, "div")).column_fill,
        ColumnFill::Balance
    );

    let bad = author("<div>x</div>", "div { column-fill: balance-all }");
    assert_eq!(bad.styled.ignored, 1);
    assert_eq!(
        style(&bad, tag(&bad, "div")).column_fill,
        ColumnFill::Balance,
        "作废的声明不改默认值"
    );
}

/// `column-rule` 三要素与简写：与边框同构、缺项按 `medium none currentColor` 重置、
/// 不继承；写坏的值整条作废。
#[test]
fn column_rule_shorthand_and_longhands_are_applied() {
    let page = author(
        "<div><p>字</p></div>",
        "div { column-count: 2; column-rule: 1px dashed #123456 }",
    );
    let div = style(&page, tag(&page, "div"));
    assert_eq!(div.column_rule.width, 1.0);
    assert_eq!(div.column_rule.style, BorderStyle::Dashed);
    assert_eq!(div.column_rule.color.map(|c| c.0), Some(0x12));
    assert_eq!(
        style(&page, tag(&page, "p")).column_rule.style,
        BorderStyle::None,
        "column-rule 不继承"
    );
    assert_eq!(page.styled.ignored, 0);

    // 只给 style：宽回到 medium、色回到 None（currentColor），不是保留前一条的宽。
    let style_only = author(
        "<div>x</div>",
        "div { column-rule-width: 5px; column-rule: solid }",
    );
    let div = style(&style_only, tag(&style_only, "div"));
    assert_eq!(div.column_rule.width, 3.0);
    assert_eq!(div.column_rule.style, BorderStyle::Solid);
    assert_eq!(div.column_rule.color, None);

    // 三条子属性各自只改一格。
    let longhands = author(
        "<div>x</div>",
        "div { column-rule-width: thin; column-rule-style: double; column-rule-color: red }",
    );
    let div = style(&longhands, tag(&longhands, "div"));
    assert_eq!(div.column_rule.width, 1.0);
    assert_eq!(div.column_rule.style, BorderStyle::Double);
    assert!(div.column_rule.color.is_some());

    let bad = author("<div>x</div>", "div { column-rule: 1px groovy }");
    assert_eq!(bad.styled.ignored, 1);
}

/// `column-span` 只收 `none` / `all`，不继承，写坏整条作废。
#[test]
fn column_span_recognises_all_and_none() {
    let page = author(
        "<div><p>字</p></div>",
        "div { column-count: 2; column-span: all }",
    );
    assert_eq!(style(&page, tag(&page, "div")).column_span, ColumnSpan::All);
    assert_eq!(
        style(&page, tag(&page, "p")).column_span,
        ColumnSpan::None,
        "column-span 不继承"
    );
    assert_eq!(page.styled.ignored, 0);

    let none = author("<div>x</div>", "div { column-span: none }");
    assert_eq!(
        style(&none, tag(&none, "div")).column_span,
        ColumnSpan::None
    );
    let bad = author("<div>x</div>", "div { column-span: start }");
    assert_eq!(bad.styled.ignored, 1);
}

/// `text-combine-upright` 与旧 WebKit 名共用一档；`digits 2` 起按两位并格，
/// 越界与多余 token 整条作废。`text_combine` 可继承。
#[test]
fn text_combine_recognises_upright_and_webkit_names() {
    let page = author(
        "<p>12</p><b>34</b>",
        "body { -webkit-text-combine: horizontal } b { text-combine-upright: digits 2 }",
    );
    assert_eq!(style(&page, tag(&page, "p")).text_combine, TextCombine::All);
    assert_eq!(
        style(&page, tag(&page, "b")).text_combine,
        TextCombine::Digits(2)
    );
    let page = author(
        "<p>123</p><b>1234</b>",
        "p { text-combine-upright: digits 3 } b { text-combine-upright: digits 4 }",
    );
    assert_eq!(
        style(&page, tag(&page, "p")).text_combine,
        TextCombine::Digits(3)
    );
    assert_eq!(
        style(&page, tag(&page, "b")).text_combine,
        TextCombine::Digits(4)
    );
    assert_eq!(page.styled.ignored, 0);

    let bad = author("<p>x</p>", "p { text-combine-upright: digits 5 }");
    assert_eq!(bad.styled.ignored, 1);
    assert_eq!(style(&bad, tag(&bad, "p")).text_combine, TextCombine::None);
}

/// 装饰线厚度/下划线偏移进字段；简写带长度不再整条作废。
#[test]
fn decoration_thickness_and_underline_offset_are_recorded() {
    let page = author(
        "<p>甲</p>",
        "p { text-decoration: underline 2px; text-underline-offset: 3px }",
    );
    let p = style(&page, tag(&page, "p"));
    assert!(p.underline, "简写里的下划线要接住");
    assert_eq!(p.decoration_thickness, Some(2.0));
    assert_eq!(p.decoration_underline_offset, Some(3.0));
    assert_eq!(page.styled.ignored, 0, "带长度的简写不该整条作废");

    let thick = author(
        "<p>x</p>",
        "p { text-decoration: underline; text-decoration-thickness: thick }",
    );
    let p = style(&thick, tag(&thick, "p"));
    assert_eq!(p.decoration_thickness, Some(3.0), "thick 折 3px");
    assert_eq!(thick.styled.ignored, 0);
}

/// `object-position` 与 `background-position` 同一套两值语法；初值居中。
#[test]
fn object_position_parses_like_background_position() {
    let page = author("<img src='a.png'>", "img { object-position: left bottom }");
    let img = style(&page, tag(&page, "img"));
    assert_eq!(
        img.object_position.x,
        BackgroundAxis::Edge(BackgroundEdge::Start, None)
    );
    assert_eq!(
        img.object_position.y,
        BackgroundAxis::Edge(BackgroundEdge::End, None)
    );

    let page = author("<img src='a.png'>", "img { object-position: 25% 75% }");
    let img = style(&page, tag(&page, "img"));
    assert_eq!(img.object_position.x, BackgroundAxis::Fraction(0.25));
    assert_eq!(img.object_position.y, BackgroundAxis::Fraction(0.75));
    assert_eq!(page.styled.ignored, 0);

    let page = author(
        "<img src='a.png'>",
        "img { object-position: right 10px bottom 20px }",
    );
    let img = style(&page, tag(&page, "img"));
    assert_eq!(
        img.object_position.x,
        BackgroundAxis::Edge(BackgroundEdge::End, Some(Length::Px(10.0)))
    );
    assert_eq!(
        img.object_position.y,
        BackgroundAxis::Edge(BackgroundEdge::End, Some(Length::Px(20.0)))
    );
    assert_eq!(page.styled.ignored, 0);

    let default = author("<img src='a.png'>", "");
    let img = style(&default, tag(&default, "img"));
    assert_eq!(
        img.object_position,
        crate::css::computed::BackgroundPosition::center()
    );
}

/// 三值/四值 `background-position`：边缘关键字后的长度是这一边的内推量；
/// 两值写法仍是先横后纵，`center` 不会吞掉后面的长度。
#[test]
fn background_position_accepts_edge_offsets() {
    let parse = |css: &str| {
        let page = author("<p>x</p>", css);
        let layers = &style(&page, tag(&page, "p")).background_layers;
        assert_eq!(layers.len(), 1, "{css} ignored={}", page.styled.ignored);
        (layers[0].position, page.styled.ignored)
    };
    let edge = |axis| BackgroundAxis::Edge(axis, None);
    let offset = |axis, px| BackgroundAxis::Edge(axis, Some(Length::Px(px)));

    let (position, ignored) = parse("p { background-position: right 10px bottom 20px }");
    assert_eq!(position.x, offset(BackgroundEdge::End, 10.0));
    assert_eq!(position.y, offset(BackgroundEdge::End, 20.0));
    assert_eq!(ignored, 0);

    let (position, ignored) = parse("p { background-position: left 10px center }");
    assert_eq!(position.x, offset(BackgroundEdge::Start, 10.0));
    assert_eq!(position.y, edge(BackgroundEdge::Center));
    assert_eq!(ignored, 0);

    let (position, ignored) = parse("p { background-position: center top 10px }");
    assert_eq!(position.x, edge(BackgroundEdge::Center));
    assert_eq!(position.y, offset(BackgroundEdge::Start, 10.0));
    assert_eq!(ignored, 0);

    let (position, ignored) = parse("p { background-position: left top 10px }");
    assert_eq!(position.x, edge(BackgroundEdge::Start));
    assert_eq!(position.y, offset(BackgroundEdge::Start, 10.0));
    assert_eq!(ignored, 0);

    // 两值仍是「先横后纵」：`right 10px` 是横轴靠右、纵轴 10px。
    let (position, ignored) = parse("p { background-position: right 10px }");
    assert_eq!(position.x, edge(BackgroundEdge::End));
    assert_eq!(position.y, BackgroundAxis::Length(Length::Px(10.0)));
    assert_eq!(ignored, 0);

    // 两个同轴锚点、`center` 后跟长度、或多余的长度都整条作废。
    for css in [
        "p { background-position: left 10px right 20px }",
        "p { background-position: center 10px top }",
        "p { background-position: left 10px 20px }",
    ] {
        let page = author("<p>x</p>", css);
        assert_eq!(page.styled.ignored, 1, "{css}");
        assert!(
            style(&page, tag(&page, "p")).background_layers.is_empty(),
            "{css}"
        );
    }
}

/// `font-variant-*` 三条长写折进 shaping 特性表；`normal` 回到初值，后写覆盖前写。
#[test]
fn font_variant_longhands_fold_into_shaping_features() {
    let page = author(
        "<p>x</p>",
        "p { font-variant-numeric: tabular-nums slashed-zero; \
             font-variant-ligatures: none; \
             font-variant-east-asian: traditional full-width }",
    );
    let features = style(&page, tag(&page, "p")).shaping_features();
    let has = |tag: &str, value: u32| {
        features
            .iter()
            .any(|(name, got)| name == tag && *got == value)
    };
    assert!(has("tnum", 1), "{features:?}");
    assert!(has("zero", 1), "{features:?}");
    assert!(has("liga", 0), "{features:?}");
    assert!(has("calt", 0), "{features:?}");
    assert!(has("trad", 1), "{features:?}");
    assert!(has("fwid", 1), "{features:?}");
    assert_eq!(page.styled.ignored, 0);

    let page = author(
        "<p>x</p><i>x</i>",
        "p { font-variant-numeric: tabular-nums } i { font-variant-numeric: normal }",
    );
    let features = style(&page, tag(&page, "i")).shaping_features();
    assert!(
        features
            .iter()
            .any(|(name, got)| name == "tnum" && *got == 0),
        "子级 normal 关掉继承来的 tnum：{features:?}"
    );

    let page = author(
        "<p>x</p>",
        "p { font-feature-settings: \"tnum\" 0; font-variant-numeric: tabular-nums }",
    );
    let features = style(&page, tag(&page, "p")).shaping_features();
    assert!(
        features
            .iter()
            .any(|(name, got)| name == "tnum" && *got == 1),
        "后写的长写覆盖前面的特性表：{features:?}"
    );
}

/// `font-variant` 简写：四族一起写、先按初值重置、同组冲突整条作废。
#[test]
fn font_variant_shorthand_covers_caps_ligatures_numeric_and_east_asian() {
    let page = author(
        "<p>x</p>",
        "p { font-variant-numeric: oldstyle-nums; \
             font-variant: small-caps tabular-nums no-common-ligatures jis78 full-width }",
    );
    let computed = style(&page, tag(&page, "p"));
    assert_eq!(computed.font_variant_caps, FontVariantCaps::SmallCaps);
    let features = computed.shaping_features();
    fn has(features: &[(String, u32)], tag: &str, value: u32) -> bool {
        features
            .iter()
            .any(|(name, got)| name == tag && *got == value)
    }
    assert!(has(&features, "tnum", 1), "{features:?}");
    assert!(has(&features, "liga", 0), "{features:?}");
    assert!(has(&features, "jp78", 1), "{features:?}");
    assert!(has(&features, "fwid", 1), "{features:?}");
    assert!(
        has(&features, "onum", 0),
        "简写先重置前一条长写：{features:?}"
    );
    assert_eq!(page.styled.ignored, 0);

    // 子级 `normal` 把继承来的四族一起拉回初值。
    let page = author(
        "<p>x</p><i>x</i>",
        "p { font-variant: small-caps tabular-nums } i { font-variant: normal }",
    );
    let italic = style(&page, tag(&page, "i"));
    assert_eq!(italic.font_variant_caps, FontVariantCaps::Normal);
    assert!(
        italic
            .shaping_features()
            .iter()
            .any(|(name, got)| name == "tnum" && *got == 0),
        "子级 normal 关掉继承来的 tnum：{:?}",
        italic.shaping_features()
    );

    // `none` 只关连字，其余族仍回初值。
    let page = author("<p>x</p>", "p { font-variant: none }");
    let features = style(&page, tag(&page, "p")).shaping_features();
    assert!(has(&features, "liga", 0), "{features:?}");
    assert!(has(&features, "calt", 0), "{features:?}");
    assert!(has(&features, "tnum", 0), "{features:?}");

    // caps 五档都落地；all-small-caps 与 small-caps 共用近似族，petite 档倍率更小。
    let page = author("<p>x</p>", "p { font-variant: all-small-caps }");
    assert_eq!(
        style(&page, tag(&page, "p")).font_variant_caps,
        FontVariantCaps::AllSmallCaps
    );
    assert_eq!(page.styled.ignored, 0);
    let page = author("<p>x</p>", "p { font-variant: petite-caps }");
    assert_eq!(
        style(&page, tag(&page, "p")).font_variant_caps,
        FontVariantCaps::PetiteCaps
    );
    assert_eq!(page.styled.ignored, 0);

    // 同族同组写两个仍整条作废；其余 caps 档各自单独成值。
    let bad = author(
        "<p>x</p>",
        "p { font-variant: common-ligatures no-common-ligatures }",
    );
    assert_eq!(bad.styled.ignored, 1);
    let page = author("<p>x</p>", "p { font-variant: all-petite-caps }");
    assert_eq!(
        style(&page, tag(&page, "p")).font_variant_caps,
        FontVariantCaps::AllPetiteCaps
    );
    assert_eq!(page.styled.ignored, 0);
}

/// `list-style-position` 两档进样式、可继承；简写里的位置词也接住。
#[test]
fn list_style_position_inside_is_inherited() {
    let page = author("<ol><li>一</li></ol>", "ol { list-style-position: inside }");
    assert!(
        style(&page, tag(&page, "li")).list_style_position_inside,
        "li 继承 ol 的 inside"
    );
    let short = author("<p>x</p>", "p { list-style: inside square }");
    assert_eq!(page.styled.ignored, 0);
    assert_eq!(short.styled.ignored, 0, "简写里的 inside 认得");
}

/// 三/四色标渐变进背景层：位置没写的中间色标按两侧均分，五色标整条作废。
#[test]
fn linear_gradient_accepts_three_and_four_stops() {
    let page = author(
        "<p class=t>正文</p>",
        ".t { background: linear-gradient(red, green, blue) }",
    );
    let own = style(&page, tag(&page, "p"));
    let g = own.background_layers[0].gradient.as_ref().unwrap();
    assert_eq!(g.stops.len(), 3);
    assert_eq!(g.stops[0].position, Some(0.0));
    assert_eq!(g.stops[2].position, Some(1.0));
    assert_eq!(g.stops[1].position, None, "中间色标留给绘制期均分");
    assert_eq!(page.styled.ignored, 0);

    let four = author(
        "<p class=t>正文</p>",
        ".t { background: linear-gradient(45deg, red 0%, green 30%, blue 60%, yellow 100%) }",
    );
    let g4 = style(&four, tag(&four, "p")).background_layers[0]
        .gradient
        .clone()
        .unwrap();
    assert_eq!(g4.stops.len(), 4);
    assert_eq!(g4.angle_deg, Some(45.0));
    assert_eq!(g4.stops[2].position, Some(0.6));
}
