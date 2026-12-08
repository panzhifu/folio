//! 阅读页从正文里升起来的几张卡：问 AI、切稿规则、词典、译文。
//! 从 `reading_page.rs` 单独成子模块的理由只有一条：那个文件在 FOLIO-GOV-004 的债务基线上，
//! 只许变短；这几张卡只组合已有会话状态，放哪里都不改变它们的归属。

use super::*;

/// 问 AI 那张卡。头部那颗下拉换的是**问法**（三档，见 `folio_core::net::ai::Ask`），
/// 换一次重新问一遍 —— 这一族不落缓存，所以「换一档」就是一次真请求，界面上不装作免费。
pub(super) fn ai_card(
    reader: &Entity<ReaderSession>,
    page: &Entity<ReadingPage>,
    cx: &mut Context<PopoverState>,
) -> AnyElement {
    let ai_reader = reader.clone();
    // 当前那一档在**建卡这一刻**读一次就够：菜单每次打开重建的是勾选项，而这张卡本身
    // 每帧重建（见 `translation_card` 上那条同样的话），闭包里再借 `reader` 就会让
    // 借用检查把它的生命周期拖进闭包。
    let current_ask = reader.read(cx).ai.as_ref().map(|state| state.ask);
    let ask_menu = move |menu: PopupMenu, _: &mut Window, _cx: &mut Context<PopupMenu>| {
        let mut menu = menu.min_w(px(200.));
        for ask in Ask::ALL {
            let item_reader = ai_reader.clone();
            menu = menu.item(
                PopupMenuItem::new(tr(_cx, ask_label_key(ask)).to_string())
                    .checked(Some(ask) == current_ask)
                    .on_click(move |_, _, cx| {
                        item_reader.update(cx, |reader, cx| reader.set_ai_ask(ask, cx))
                    }),
            );
        }
        menu
    };
    let Some(state) = reader.read(cx).ai.as_ref() else {
        // 弹层开着而状态没了（返回键刚收掉那一帧）：画一张空卡比 panic 诚实。
        return div().into_any_element();
    };
    let excerpt: SharedString = {
        let mut head: String = state.source.chars().take(120).collect();
        if state.source.chars().count() > 120 {
            head.push('…');
        }
        head.into()
    };
    let body = match &state.status {
        AiStatus::Pending => div()
            .py_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(tr(cx, "reader.ai.pending")),
        // 流式途中：已到的字边到边画，底下挂一颗「停止」—— 取消在传输的块边界生效，
        // 已到的字不回滚（见 `model::ai`）。
        AiStatus::Streaming { text } => {
            let stop_reader = reader.clone();
            v_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().foreground)
                        .child(text.clone()),
                )
                .child(
                    h_flex().gap_2().child(
                        Button::new("ai-stop")
                            .ghost()
                            .small()
                            .label(tr(cx, "reader.ai.stop").to_string())
                            .on_click(move |_, _, cx| {
                                stop_reader.update(cx, |reader, cx| reader.stop_ai(cx))
                            }),
                    ),
                )
        }
        AiStatus::Done { text, tokens } => v_flex()
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().foreground)
                    .child(text.clone()),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(state.label.clone()),
                    )
                    .children(tokens.map(|count| {
                        let count = count.to_string();
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(tf(cx, "reader.ai.tokens", &[("n", &count)]))
                    })),
            ),
        AiStatus::Failed(error) => {
            // 配置档的错误（没配好 / 密钥被拒 / 配额）光重试没有用，加一颗「去设置」。
            let config_tier = matches!(
                error,
                AiError::NotConfigured(_)
                    | AiError::MissingKey
                    | AiError::Unauthorized
                    | AiError::Quota
            );
            let retry_reader = reader.clone();
            let settings_reader = reader.clone();
            let settings_page = page.clone();
            v_flex()
                .gap_2()
                .child(
                    div()
                        .py_1()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(tf(
                            cx,
                            "reader.ai.failed",
                            &[("reason", &error.to_string())],
                        )),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("ai-retry")
                                .ghost()
                                .small()
                                .label(tr(cx, "reader.ai.retry").to_string())
                                .on_click(move |_, _, cx| {
                                    retry_reader.update(cx, |reader, cx| reader.retry_ai(cx))
                                }),
                        )
                        .children(config_tier.then(|| {
                            let settings_reader = settings_reader.clone();
                            let settings_page = settings_page.clone();
                            Button::new("ai-settings")
                                .ghost()
                                .small()
                                .label(tr(cx, "reader.ai.go_settings").to_string())
                                .on_click(move |_, _, cx| {
                                    settings_reader.update(cx, |reader, cx| reader.close_ai(cx));
                                    settings_page.update(cx, |page, cx| page.open_settings(cx));
                                })
                        })),
                )
        }
    };
    let close_reader = reader.clone();
    let close_label = tr(cx, "reader.ai.dismiss");
    v_flex()
        .w(TRANSLATION_CARD_W)
        .gap_2()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap_1()
                .child(
                    Button::new("ai-ask")
                        .ghost()
                        .small()
                        .label(tr(cx, ask_label_key(state.ask)).to_string())
                        .accessibility_label(tr(cx, "reader.ai.ask"))
                        .dropdown_menu_with_anchor(Anchor::TopLeft, ask_menu),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(state.label.clone()),
                )
                .child(
                    Button::new("ai-close")
                        .ghost()
                        .small()
                        .icon(IconName::X)
                        .tooltip(close_label.clone().to_string())
                        .accessibility_label(close_label)
                        .on_click(move |_, _, cx| {
                            close_reader.update(cx, |reader, cx| reader.close_ai(cx))
                        }),
                ),
        )
        .child(
            // 引文与答案同住一条滚动区，头部钉在它外面：换问法那颗下拉在哪儿都够得着。
            div()
                .id("reader-ai-scroll")
                .max_h(px(280.0))
                .overflow_y_scrollbar()
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .line_clamp(2)
                                .text_color(cx.theme().muted_foreground)
                                .child(excerpt),
                        )
                        .child(body),
                ),
        )
        .into_any_element()
}

/// 卡片本体。四档状态画四样东西，其中「解开了但切不动」那一档**没有**「用上」那颗按钮：
/// 判据是引擎按整本书算出来的章数与中位字数（`novel::draft::Preview::is_usable`），
/// 摆一颗会写坏配置的按钮比不摆更坏 —— 那条规则会全局生效，而这本书只是没切出来。
pub(super) fn draft_card(
    reader: &Entity<ReaderSession>,
    cx: &mut Context<PopoverState>,
) -> AnyElement {
    let Some(state) = reader.read(cx).rules_draft.as_ref() else {
        // 弹层开着而状态没了（返回键刚收掉那一帧）：画一张空卡比 panic 诚实。
        return div().into_any_element();
    };
    let head = match &state.status {
        DraftStatus::Pending => v_flex().gap_1().child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(tr(cx, "reader.draft.pending")),
        ),
        DraftStatus::Ready {
            draft,
            preview,
            usable,
        } => {
            let shape = match draft.marker.kind {
                MatchKind::Regex => draft
                    .marker
                    .pattern
                    .as_deref()
                    .unwrap_or_default()
                    .to_string(),
                MatchKind::Literal => draft.marker.text.as_deref().unwrap_or_default().to_string(),
            };
            let measure = tf(
                cx,
                "reader.draft.preview",
                &[
                    ("chapters", &preview.chapters.to_string()),
                    ("median", &preview.median_body_chars.to_string()),
                ],
            );
            let titles = preview.titles.join(" · ");
            let body = v_flex()
                .gap_1()
                // 理由与形状：读者先认「它说的是不是我这本」，再看那条模式。
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().foreground)
                        .child(draft.reason.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(draft.marker.name.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .font_family(cx.theme().mono_font_family.clone())
                        .child(shape),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().foreground)
                        .child(measure),
                );
            let body = if titles.is_empty() {
                body
            } else {
                body.child(
                    div()
                        .text_xs()
                        .line_clamp(2)
                        .text_color(cx.theme().muted_foreground)
                        .child(tf(cx, "reader.draft.titles", &[("titles", &titles)])),
                )
            };
            if *usable {
                body.child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("draft-apply")
                                .label(tr(cx, "reader.draft.apply").to_string())
                                .primary()
                                .on_click({
                                    let apply = reader.clone();
                                    move |_, _, cx| {
                                        apply
                                            .update(cx, |reader, cx| reader.apply_chapter_rules(cx))
                                    }
                                }),
                        )
                        .child(
                            Button::new("draft-keep-away")
                                .ghost()
                                .label(tr(cx, "reader.draft.dismiss").to_string())
                                .on_click({
                                    let away = reader.clone();
                                    move |_, _, cx| {
                                        away.update(cx, |reader, cx| reader.close_rules_draft(cx))
                                    }
                                }),
                        ),
                )
            } else {
                body.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(tr(cx, "reader.draft.unusable")),
                )
            }
        }
        DraftStatus::Applied { name } => {
            v_flex()
                .gap_1()
                .child(div().text_sm().text_color(cx.theme().foreground).child(tf(
                    cx,
                    "reader.draft.applied",
                    &[("name", name)],
                )))
        }
        DraftStatus::Failed(reason) => v_flex().gap_1().child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(tf(cx, "reader.draft.failed", &[("reason", reason)])),
        ),
    };
    let close_label = tr(cx, "reader.draft.close");
    let close_reader = reader.clone();
    v_flex()
        .w(TRANSLATION_CARD_W)
        .gap_2()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(tr(cx, "reader.draft.title")),
                )
                .child(
                    Button::new("draft-close")
                        .ghost()
                        .small()
                        .icon(IconName::X)
                        .tooltip(close_label.clone().to_string())
                        .accessibility_label(close_label)
                        .on_click(move |_, _, cx| {
                            close_reader.update(cx, |reader, cx| reader.close_rules_draft(cx))
                        }),
                ),
        )
        .child(head)
        .into_any_element()
}

/// 三档问法的文案键。住在界面这一侧：键名是文案的事，core 那边只管提示词。
pub(super) fn ask_label_key(ask: Ask) -> &'static str {
    match ask {
        Ask::Explain => "reader.ai.ask.explain",
        Ask::Terms => "reader.ai.ask.terms",
        Ask::Plain => "reader.ai.ask.plain",
    }
}

pub(super) fn dictionary_card(
    reader: &Entity<ReaderSession>,
    cx: &mut Context<PopoverState>,
) -> AnyElement {
    let Some(state) = reader.read(cx).dictionary.as_ref() else {
        // 弹层开着而状态没了（返回键刚收掉的那一帧）：画一张空卡比 panic 诚实。
        return div().into_any_element();
    };
    let close_label = tr(cx, "reader.dict.dismiss");
    let body = match &state.status {
        DictionaryStatus::Pending => div()
            .py_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(tr(cx, "reader.dict.pending")),
        DictionaryStatus::Done { hits } if hits.is_empty() => div()
            .py_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(tf(cx, "reader.dict.empty", &[("word", &state.query)])),
        DictionaryStatus::Done { hits } => v_flex().gap_3().children(hits.iter().map(|hit| {
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .items_baseline()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(hit.word.clone()),
                        )
                        .children(hit.phonetic.clone().map(|phonetic| {
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(phonetic)
                        })),
                )
                .child(div().text_sm().child(hit.meaning.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(hit.source.clone()),
                )
        })),
        DictionaryStatus::Failed(reason) => div()
            .py_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(tf(cx, "reader.dict.failed", &[("reason", reason)])),
    };
    let close_reader = reader.clone();
    v_flex()
        .w(DICTIONARY_CARD_W)
        .gap_2()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr(cx, "reader.dictionary")),
                )
                .child(div().flex_1())
                .child(
                    Button::new("dictionary-close")
                        .ghost()
                        .small()
                        .icon(IconName::X)
                        .tooltip(close_label.clone().to_string())
                        .accessibility_label(close_label)
                        .on_click(move |_, _, cx| {
                            close_reader.update(cx, |reader, cx| reader.close_dictionary(cx))
                        }),
                ),
        )
        .child(
            div()
                .id("reader-dictionary-scroll")
                .max_h(px(320.0))
                .overflow_y_scrollbar()
                .child(body),
        )
        .into_any_element()
}

pub(super) fn translation_card(
    reader: &Entity<ReaderSession>,
    cx: &mut Context<PopoverState>,
) -> AnyElement {
    let current_lang = translation::target_lang(cx);
    let language_label: SharedString = translation::LANGUAGES
        .iter()
        .find(|(code, _)| *code == current_lang)
        .map(|(_, label)| (*label).into())
        .unwrap_or_else(|| current_lang.clone().into());
    let close_label = tr(cx, "reader.translation.dismiss");
    // 语言下拉的选中态在菜单每次打开时重建（builder 是 `Fn`），当前码从配置现读；
    // 换一档 = 写配置 + 源文原样重译，命令在会话里（`set_translation_lang`）。
    let lang_reader = reader.clone();
    let lang_menu = move |menu: PopupMenu, _: &mut Window, cx: &mut Context<PopupMenu>| {
        let current = translation::target_lang(cx);
        let mut menu = menu.min_w(px(180.));
        for (code, label) in translation::LANGUAGES {
            let (item_reader, item_code) = (lang_reader.clone(), *code);
            menu = menu.item(
                PopupMenuItem::new(*label)
                    .checked(*code == current)
                    .on_click(move |_, _, cx| {
                        item_reader
                            .update(cx, |reader, cx| reader.set_translation_lang(item_code, cx))
                    }),
            );
        }
        menu
    };
    let Some(translation) = reader.read(cx).translation.as_ref() else {
        // 弹层开着而状态没了（返回键刚收掉的那一帧）：画一张空卡比 panic 诚实。
        return div().into_any_element();
    };
    let excerpt: SharedString = {
        let mut head: String = translation.source.chars().take(120).collect();
        if translation.source.chars().count() > 120 {
            head.push('…');
        }
        head.into()
    };
    let body = match &translation.status {
        TranslationStatus::Pending => div()
            .py_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(tr(cx, "reader.translation.pending")),
        TranslationStatus::Done {
            text,
            detected,
            cached,
        } => v_flex()
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().foreground)
                    .child(text.clone()),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(match detected {
                                Some(code) => {
                                    tf(cx, "reader.translation.detected", &[("lang", &code)])
                                }
                                None => translation.engine.clone(),
                            }),
                    )
                    .when(*cached, |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(tr(cx, "reader.translation.cached")),
                        )
                    }),
            ),
        TranslationStatus::Failed(reason) => div()
            .py_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(tf(cx, "reader.translation.failed", &[("reason", reason)])),
    };
    let close_reader = reader.clone();
    // 卡的表面（底色、描边、投影、12 内边距）由 `Popover` 的 `appearance` 给，这里不再
    // 叠第二份 —— 从前这里也来一份 `popover_style` + `p_3`，于是「卡里还有一层卡」，
    // 里外两圈投影与描边各画一遍，读起来像弹窗里又浮了一层。
    v_flex()
        .w(TRANSLATION_CARD_W)
        .gap_2()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap_1()
                .child(
                    Button::new("translation-lang")
                        .ghost()
                        .small()
                        .label(language_label.to_string())
                        .accessibility_label(language_label)
                        .dropdown_menu_with_anchor(Anchor::TopLeft, lang_menu),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(translation.engine.clone()),
                )
                .child(
                    Button::new("translation-close")
                        .ghost()
                        .small()
                        .icon(IconName::X)
                        .tooltip(close_label.clone().to_string())
                        .accessibility_label(close_label)
                        .on_click(move |_, _, cx| {
                            close_reader.update(cx, |reader, cx| reader.close_translation(cx))
                        }),
                ),
        )
        .child(
            // 引文与译文同住一条滚动区，头部钉在它外面：换语言的那颗下拉在哪儿都够得着。
            div()
                .id("reader-translation-scroll")
                .max_h(px(280.0))
                .overflow_y_scrollbar()
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .line_clamp(2)
                                .text_color(cx.theme().muted_foreground)
                                .child(excerpt),
                        )
                        .child(body),
                ),
        )
        .into_any_element()
}
