//! 设置整页：主窗口里的一屏，不是独立窗口，也不是对话框。
//!
//! 这一屏以前是一份独立的开-or-聚焦小窗口（`settings/window.rs`）。删掉它的理由：
//! `Settings` 组件内部是一个 `h_resizable`（页面导航 + 正文两栏），它要一个**确定的**盒子 ——
//! 而主窗口的内容区正是这样一个盒子，不必再开一个 OS 窗口去拿。少一个窗口也少一处
//! 「这功能那端有没有」的问题，`open` / `open_at` / `close` 和那份记窗口句柄的 `Global`
//! 跟着一起没了：这一屏和书架、统计、笔记是同一格里并排的四个目的地之一。
//!
//! 页面导航那一栏比框架默认（250px）窄，也比参照的那份（190px）窄：这一页旁边还站着应用
//! 自己的导航栏（48 或 260px），而独立窗口的旁边没有它。正文窄到 480px 以下时组件会把
//! 每项字段竖着堆起来（框架自己的窄档排版，不是坏了），窗口拉宽就回到一行一项。

use gpui_kit::component::group_box::GroupBoxVariant;
use gpui_kit::component::setting::{SelectIndex, Settings};
use gpui_kit::component::{ActiveTheme, v_flex};
use gpui_kit::{
    AppContext as _, Context, ElementId, Entity, InteractiveElement, IntoElement, ParentElement,
    Render, Styled, Subscription, TestSupportExt, Window, px,
};

use super::{NotesSheet, SettingsPage, pages};

/// 页面导航那一栏的宽与可调范围。
const SIDEBAR_WIDTH: f32 = 170.0;
const SIDEBAR_MIN: f32 = 140.0;
const SIDEBAR_MAX: f32 = 220.0;

/// 「我的」那一个目的地，以及阅读页「设置」那一格所指向的一屏。
pub struct SettingsView {
    /// 对「存储」那一屏读数实体的订阅。**必须是个字段**：gpui 的 `Subscription` 一掉就
    /// 退订（`impl Drop for Subscription` 里直接调 `unsubscribe`），绑成局部变量等于没订阅。
    /// 少了它，后台扫完那一趟永远不会让这一屏重画。
    _storage_watch: Subscription,
    /// 对「没拿到所有文件访问」那一问的订阅：面板的摆与收都靠它 notify 这一屏。
    _access_watch: Subscription,
    /// 对「检查更新」状态实体的订阅，理由与上面那条一模一样：一次 GitHub 往返在**后台线程**
    /// 上结束，那一格要从「正在检查…」变成结果，只能靠实体 `notify` 唤醒这一屏。
    /// 少了这条订阅，症状是按钮按下去就永远停在「正在检查…」，而日志里那次检查是成功的。
    _update_watch: Subscription,
    /// 对配置实体的订阅：关于页那两格自动检查开关与频率改完要当场重绘。
    _config_watch: Option<Subscription>,
    /// 对「反馈日志」状态实体的订阅。同上一条：读盘与拼快照在后台线程上跑，
    /// 那一格要从「正在整理日志…」变成结果，只能靠实体 notify 唤醒这一屏。
    _feedback_watch: Subscription,
    /// 对「WebDAV 同步」状态实体的订阅。同步那趟在后台线程上结束，状态与计数靠
    /// 实体 notify 才能出现在设置页上。
    _sync_watch: Subscription,
    /// 对「会员兑换」状态实体的订阅。那一趟在后台线程上结束，到期日与结果那句都要靠
    /// 实体 notify 才出现在这一屏上。
    _activation_watch: Subscription,
    /// 对本地词典状态实体的订阅：导入 / 删除在后台跑完要靠它唤醒这一屏。
    _dictionary_watch: Subscription,
    /// 对「备份」状态实体的订阅：读目录与打包在后台跑完要靠它唤醒这一屏。
    _backup_watch: Subscription,
    _speech_watch: Subscription,
    /// 对「调试」那一页读数实体的订阅。只在 debug 构建里有这一页，所以整格跟着编掉；
    /// 后台读数回来要靠它 notify 这一屏（与上面几条同一理由）。
    #[cfg(any(debug_assertions, feature = "debug-ui"))]
    _debug_watch: Subscription,
    /// 「更新日志」那张卡片。**本屏一份**：关于那一页的按钮拿的是这一个句柄，挂的也是这一屏，
    /// 所以从阅读页压进来的那一屏关掉卡片时，不会把底下那一屏的退场动画一起接管过去。
    notes: Entity<NotesSheet>,
    /// 要定位到的那一页。**只在第一次渲染时取用** —— 组件的选择状态挂在
    /// `window.use_keyed_state(id)` 上，之后再传 `default_selected_index` 也没用，
    /// 所以取走之后就置 `None`，屏内换页由组件自己管。
    initial: Option<usize>,
}

impl SettingsView {
    /// `cx` 只为两件事：几条订阅（「存储」那一页现读读数实体、「关于」那一格现读更新状态 ——
    /// 静态设置页拿不住 `Task`，后台跑完的那一趟要靠实体 `notify` 唤醒这一屏），以及建本屏那
    /// 一张「更新日志」卡片。理由与 [`CompactSettings::new`] 同一份，两边都不等外壳先装句柄：
    /// `entity` 没有就建。
    pub fn new(page: SettingsPage, cx: &mut Context<Self>) -> Self {
        let storage = crate::ui::services::storage::entity(cx);
        let watch = cx.observe(&storage, |_, _, cx| cx.notify());
        let update = crate::ui::services::update::entity(cx);
        let update_watch = cx.observe(&update, |_, _, cx| cx.notify());
        let config_watch = cx
            .try_global::<crate::ui::services::config::ConfigHolder>()
            .map(|holder| holder.0.clone());
        let config_watch =
            config_watch.map(|config| cx.observe(&config, |_, _, cx| cx.notify()));
        let feedback = crate::ui::services::feedback::entity(cx);
        let feedback_watch = cx.observe(&feedback, |_, _, cx| cx.notify());
        let sync = crate::ui::services::sync::entity(cx);
        let sync_watch = cx.observe(&sync, |_, _, cx| cx.notify());
        let activation = crate::ui::services::activation::entity(cx);
        let activation_watch = cx.observe(&activation, |_, _, cx| cx.notify());
        let notes = cx.new(NotesSheet::new);
        // 「没拿到所有文件访问」那一问：面板摆不摆由这份实体说了算，它一 notify 这一屏就得
        // 重画（与上面那几条订阅同一理由，也与 [`super::compact::CompactSettings`] 那份成对）。
        let question = crate::ui::services::library::access(cx);
        let question_watch = cx.observe(&question, |_, _, cx| cx.notify());
        let dictionary = crate::ui::services::dictionary::entity(cx);
        let dictionary_watch = cx.observe(&dictionary, |_, _, cx| cx.notify());
        let backup = crate::ui::services::backup::entity(cx);
        let backup_watch = cx.observe(&backup, |_, _, cx| cx.notify());
        let speech = crate::ui::services::speech::entity(cx);
        let speech_watch = cx.observe(&speech, |_, _, cx| cx.notify());
        // 调试页只有 debug 构建才有。桌面这一屏**没有**「钻进某页」的钩子（页的选择在
        // `Settings` 组件内部），所以读数不从建屏时起 —— 那一趟该由读者在那页上按「重新读取」
        // 才发生，免得每一扇设置窗都为它读一遍盘。这条订阅只管「后台读完 → 这一屏重画」。
        #[cfg(any(debug_assertions, feature = "debug-ui"))]
        let debug_watch = {
            let panel = crate::ui::services::debug_panel::entity(cx);
            cx.observe(&panel, |_, _, cx| cx.notify())
        };
        Self {
            _storage_watch: watch,
            _update_watch: update_watch,
            _config_watch: config_watch,
            _feedback_watch: feedback_watch,
            _sync_watch: sync_watch,
            _activation_watch: activation_watch,
            _access_watch: question_watch,
            _dictionary_watch: dictionary_watch,
            _backup_watch: backup_watch,
            _speech_watch: speech_watch,
            #[cfg(any(debug_assertions, feature = "debug-ui"))]
            _debug_watch: debug_watch,
            notes,
            initial: Some(page.index()),
        }
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 组件的键按实例一份：同一扇窗口里可以同时站着两屏（「我的」那一格的根，
        // 和从阅读页压进来的那一屏），共用键就是共用选择状态与共用那条可拖拽的分隔线 ——
        // 于是第二屏会无视它自己带来的那一页，停在第一屏停过的地方。
        let settings = Settings::new(ElementId::from(("folio-settings", cx.entity().entity_id())))
            .with_group_variant(GroupBoxVariant::Fill)
            .sidebar_width(px(SIDEBAR_WIDTH))
            .sidebar_size_range(px(SIDEBAR_MIN)..px(SIDEBAR_MAX))
            .pages(pages(cx, &self.notes));
        // `take` 一次：第二帧起这一页的选择就交给组件里的 keyed state。
        let settings = match self.initial.take() {
            Some(page_ix) => settings.default_selected_index(SelectIndex {
                page_ix,
                group_ix: None,
            }),
            None => settings,
        };
        v_flex()
            .id("folio-settings")
            // 「更新日志」那张卡片是绝对定位的一层，要有一个能落位的父盒子；与架面那三块同一形状。
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            // 宿主测试按这一格确认「我的」那一个目的地画的确实是设置整页。
            .test_support()
            .child(settings)
            // 卡片每帧都要交元素（弹簧的采样在里面），收稳的那一程它自己不给内容。
            .child(self.notes.clone())
    }
}

#[cfg(test)]
mod tests {
    //! 这一屏能钉住的是**「有一份账 ⇒ 那一个大读数真画得出来」**，含一条反向对照。
    //!
    //! 它钉不到「实体 notify 把这一屏叫醒」那一步：宿主测试里 `render_frame` 本来就会把视图
    //! 树重跑一遍，所以把观察者回调改成空函数，这条照样绿（试过）。那条链只能由源头保证 ——
    //! gpui 的 `Subscription::drop` 直接调 `unsubscribe`（`gpui-pre/src/subscription.rs`），
    //! 所以 [`SettingsView::_storage_watch`] 与 [`super::compact::CompactSettings`] 那份都必须是
    //! **字段**而不是局部变量；外壳里那五份 `_config_watch`/`_shelf_watch` 同一形状。

    use super::{SettingsPage, SettingsView};
    use crate::ui::services::config::ConfigHolder;
    use crate::ui::services::storage::{self, Snapshot};
    use folio_core::Config;
    use folio_core::infra::usage::{Area, Entry, Usage};
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, TestAppContext, px, size};

    /// 一份只填了两类东西的账。书库位置没确认过（`Config::default()` 那一档），
    /// 所以这里不依赖真磁盘 —— 这一条门问的是「有没有被叫醒」，不是「量得准不准」。
    fn ledger() -> Snapshot {
        let mut usage = Usage {
            entries: Area::ALL
                .iter()
                .map(|area| Entry {
                    area: *area,
                    bytes: 0,
                    files: 0,
                })
                .collect(),
            total: 0,
            unreadable: 0,
        };
        for (area, bytes) in [(Area::Database, 4096u64), (Area::Logs, 1024)] {
            let entry = usage
                .entries
                .iter_mut()
                .find(|entry| entry.area == area)
                .unwrap();
            entry.bytes = bytes;
            entry.files = 1;
        }
        usage.total = 5120;
        Snapshot {
            usage,
            freeable: Some(0),
        }
    }

    #[gpui_kit::test]
    async fn the_storage_page_draws_the_readout_once_a_ledger_lands(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        // 这一屏的实体由 `Root` 留住，测试不需要另一份句柄：要问的是**画出来没有**。
        let handle = cx
            .open_window(size(px(900.), px(700.)), |window, cx| {
                ConfigHolder::install(Config::default(), cx);
                // 落点直接给「存储」那一页：组件第一次渲染就选中它，那些自定义行才会进树。
                let settings = cx.new(|cx| SettingsView::new(SettingsPage::Storage, cx));
                Root::new(settings, window, cx)
            })
            .into();

        let shown = |cx: &mut TestAppContext| {
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("storage-total").is_some()
            })
            .expect("窗口应能渲染")
        };

        // 先把对照做出来：空实体 + 渲染一帧 ⇒ 没有那一个大读数。少了这一步，后面那句
        // `is_some()` 在什么都没接上的时候也可能是绿的。
        assert!(
            !shown(cx),
            "还没有账的时候那一屏不该有大读数 —— 这一句反过来就说明那个标记永远在，夹具不可信"
        );

        cx.update(|cx| {
            let store = storage::entity(cx);
            store.update(cx, |state, cx| {
                state.set_snapshot_for_test(ledger());
                cx.notify();
            });
        });
        assert!(
            shown(cx),
            "账交上去之后那一格大读数该画出来：它不在，说明这一页根本没渲染"
        );
    }

    /// 外观页的每一套主题都要真的长成一张卡，而不是又退回一列下拉框：
    /// 注册框架主题之后按卡片的元素 id 找得到默认那两套。桌面这一档是三列网格。
    #[gpui_kit::test]
    async fn the_appearance_page_folds_theme_grids_by_default(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(crate::ui::foundation::theme::register_builtin_themes);
        let handle = cx
            .open_window(size(px(900.), px(700.)), |window, cx| {
                ConfigHolder::install(Config::default(), cx);
                let settings = cx.new(|cx| SettingsView::new(SettingsPage::Appearance, cx));
                Root::new(settings, window, cx)
            })
            .into();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            // 两侧的折叠头都在；卡片默认收起，不进元素树。
            for side in 0..2 {
                assert!(
                    window.try_find(format!("theme-fold-{side}")).is_some(),
                    "找不到主题折叠头 {side}：这一页没有把主题画成可折叠的网格"
                );
            }
            for name in [
                crate::ui::foundation::theme::DEFAULT_LIGHT,
                crate::ui::foundation::theme::DEFAULT_DARK,
            ] {
                assert!(
                    window.try_find(format!("theme-card-{name}")).is_none(),
                    "主题卡 {name} 不该在树里：网格默认收起"
                );
            }
        })
        .expect("窗口应能渲染");
    }

    /// 浅深那一格要画成四张预览卡（浅 / 深 / 水墨 / 跟随系统），而不是退回下拉框。
    /// 默认配置是「跟随系统」，四张卡都得在树里 —— 桌面这一档是四列网格。
    #[gpui_kit::test]
    async fn the_appearance_page_draws_one_preview_card_per_mode(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(crate::ui::foundation::theme::register_builtin_themes);
        let handle = cx
            .open_window(size(px(900.), px(700.)), |window, cx| {
                ConfigHolder::install(Config::default(), cx);
                let settings = cx.new(|cx| SettingsView::new(SettingsPage::Appearance, cx));
                Root::new(settings, window, cx)
            })
            .into();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            for id in [
                "mode-card-light",
                "mode-card-dark",
                "mode-card-ink",
                "mode-card-system",
            ] {
                assert!(
                    window.try_find(id).is_some(),
                    "找不到浅深卡 {id}：这一页没有把浅深画成预览卡"
                );
            }
        })
        .expect("窗口应能渲染");
    }

    /// 钉了深色之后，浅侧整段不出现（连折叠头都不进树），深侧的折叠头在而网格
    /// 默认收起 ——「选浅色出现浅色、选深色出现深色」靠的就是这一格。
    /// 收回「跟随系统」两侧的头都回来。
    #[gpui_kit::test]
    async fn pinning_dark_hides_the_light_theme_grid(cx: &mut TestAppContext) {
        use folio_core::infra::config::Mode;

        cx.update(gpui_kit::init);
        cx.update(crate::ui::foundation::theme::register_builtin_themes);
        let handle = cx
            .open_window(size(px(900.), px(700.)), |window, cx| {
                ConfigHolder::install(Config::default(), cx);
                let settings = cx.new(|cx| SettingsView::new(SettingsPage::Appearance, cx));
                Root::new(settings, window, cx)
            })
            .into();

        // 找的是**折叠头**（卡片默认收起，不进元素树——头在就代表这一侧出现了）。
        let rendered = |cx: &mut TestAppContext| {
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                (
                    window.try_find("theme-fold-0").is_some(),
                    window.try_find("theme-fold-1").is_some(),
                )
            })
            .expect("窗口应能渲染")
        };

        // 跟随系统：两侧的头都在（网格默认收起）。
        let (light, dark) = rendered(cx);
        assert!(light && dark, "跟随系统时两侧主题区都该出现");

        // 钉深色：浅侧整段不出现（连头都不在树里），深侧的头在。
        cx.update(|cx| {
            ConfigHolder::edit_appearance(cx, |appearance| appearance.mode = Mode::Dark);
        });
        let (light, dark) = rendered(cx);
        assert!(!light, "钉深色后浅侧主题区该整段不出现");
        assert!(dark, "钉深色后深侧主题区该出现");

        // 收回跟随系统：浅侧回来。
        cx.update(|cx| {
            ConfigHolder::edit_appearance(cx, |appearance| appearance.mode = Mode::System);
        });
        let (light, dark) = rendered(cx);
        assert!(light && dark, "收回跟随系统后两侧都该回来");
    }
}
