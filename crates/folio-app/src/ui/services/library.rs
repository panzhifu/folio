//! 书库管理里两端共用的那几件事：怎么认出一份副本、删一本书删掉哪些东西、
//! 书库目录从哪儿来。
//!
//! 判据只有一条：**库里的行一定删，文件只删我们自己拷进来的那份**。两端导入时都会
//! 先复制一份进书库（拷贝、解析、落库都在后端管线里，见 `folio_core::ingest::import`），
//! 所以删掉一本书不该牵连到读者自己手里那个原件 —— 原件在别的目录里，从书库里
//! 移掉一本书不等于把人家硬盘上的文件删了。

use std::path::{Path, PathBuf};
use std::rc::Rc;

use folio_core::Library;
use folio_core::Store;
use gpui_kit::{App, AppContext as _, Entity, Global, PathPromptOptions, Task};

use super::config::ConfigHolder;
use crate::ui::foundation::error::{Context as _, Result};

/// 导入的目标目录：读者确认过的那个。
///
/// 没确认过时是 `None`，调用方**必须**拦住导入而不是拿默认值凑一次 —— 拷贝这件事
/// 会在硬盘上留下东西，留哪儿得先说清楚。
pub fn target_dir(library: &Library) -> Option<PathBuf> {
    library
        .is_confirmed()
        .then(|| PathBuf::from(library.dir.trim()))
}

/// 建议位置：`<数据根>/books`。确认面板里默认填的就是它。
pub fn suggested_dir() -> PathBuf {
    folio_core::infra::paths::books_dir()
}

/// 把启动阶段发现的不可用书源记进日志。只报告，不删任何读者数据。
pub fn report_unavailable_sources(store: &Store) {
    match store.unavailable_sources() {
        Ok(unavailable) if !unavailable.is_empty() => {
            tracing::warn!(
                "boot: {} 本书的源文件不可用，已保留数据：{unavailable:?}",
                unavailable.len()
            );
        }
        Ok(_) => {}
        Err(err) => tracing::warn!("boot: 检查书源失败：{err:#}"),
    }
}

/// 启动时清掉书库目录里上次崩溃留下的半成品。
///
/// 两档：`.part`（暂存区里没写完的字节）与**没人认领的哈希名副本**（改名进书库根之后、
/// 落行之前被杀留下的那一种）。后者需要库才问得出「哪些副本有人认领」，所以放在
/// `app_store` 装上之后；位置没确认过就两档都不做。清掉几个只记日志 —— 这是自愈
/// 动作，不该刷屏。
pub fn sweep_partials(cx: &App) {
    let Some(dir) = target_dir(&ConfigHolder::library(cx)) else {
        return;
    };
    let removed = folio_core::sweep_partials(&dir);
    if removed > 0 {
        tracing::warn!(
            "library: 清掉 {removed} 个上次留下的 .part 半成品（{}）",
            dir.display()
        );
    }
    // 崩溃在「rename 进书库根 → add_book」之间留下的副本：库里没有行，谁也打不开它。
    // 只认我们自己的命名，见 `folio_core::sweep_orphan_copies`。
    if let Some(store) = crate::ui::services::app_store::handle(cx) {
        let orphans = folio_core::sweep_orphan_copies(&store, &dir);
        if orphans > 0 {
            tracing::warn!(
                "library: 清掉 {orphans} 份没人认领的副本（{}）",
                dir.display()
            );
        }
    }
}

/// 整机扫描的起点。判据与 [`candidate_dirs`] 同一条：只扫读者放得进东西的地方 ——
/// 桌面扫**家目录**（`/` 全盘会把 `/proc`、`/sys` 也卷进来，那里没有书），
/// Android 扫共享存储根（本应用自己的外部目录在 `Android/data` 底下，要作为噪音
/// 规则的豁免区传给 [`folio_core::ingest::scan::find`]），iOS / 鸿蒙的沙盒就那么大，扫数据根。
///
/// Android 上 `all_files` 说的是「所有文件访问」拿到了没有（[`crate::ui::platform`]::
/// request_storage_access 的结果）：拿到了才扫共享存储根；没拿到时能扫的只有应用
/// 自己的外部目录 —— 那里是 `adb push` 的法定落点，退化路径也有东西可找。
pub fn scan_roots(all_files: bool) -> Vec<PathBuf> {
    if cfg!(target_os = "android") {
        if all_files {
            return vec![PathBuf::from("/storage/emulated/0")];
        }
        return vec![PathBuf::from(format!(
            "/storage/emulated/0/Android/data/{PACKAGE}/files"
        ))];
    }
    // iOS 的沙盒就那么大；鸿蒙的 `cfg!` 不认识 `target_os = "ohos"`（编译目标名
    // 不在标准清单里），桌面分支拿不到 HOME 时也落回数据根 —— 三者共用这条。
    if !cfg!(target_os = "android") && std::env::var_os("HOME").is_none_or(|h| h.is_empty()) {
        return vec![folio_core::infra::paths::data_dir()];
    }
    match std::env::var_os("HOME") {
        Some(home) if !home.is_empty() => vec![PathBuf::from(home)],
        _ => Vec::new(),
    }
}

/// Android 上噪音规则的豁免区：本应用自己的外部目录（`adb push` 的书都堆在那儿），
/// 虽然在 `Android/data` 底下但必须照扫。其他平台没有这一层，返回空。
pub fn scan_noise_exempt() -> Vec<PathBuf> {
    if cfg!(target_os = "android") {
        return candidate_dirs();
    }
    Vec::new()
}

/// 本应用的 Android 包名。应用专属外部目录的路径里有它，
/// 必须与 `crates/folio-app/android/app/build.gradle.kts` 的 `applicationId` 一致。
pub const PACKAGE: &str = "dev.folio.reader";

/// 能当书库用的候选目录：本应用**真的写得进去**的那几个。
///
/// 这是「默认建议」与「没装文件选择器时」的兜底；读者也可以直接用系统文件夹选择器
/// 挑任意目录（[`pick_dir`]）——`gpui-mobile` 的 `prompt_for_paths{directories: true}`
/// 现在走 `ACTION_OPEN_DOCUMENT_TREE`：本地卷（内部存储 / SD 卡）会尽量解析回真实文件
/// 路径。但「解析得出路径」不等于「`std::fs` 写得进」—— 后者取决于「所有文件访问」
/// 那档授权在不在手，[`choose_dir`] 开选择器之前会先把这道门要一遍；要不到时只有
/// 本列表这几处（与应用外部目录、Download / Documents）仍有得写。解析不出真实路径的
/// 提供方（云盘等）退回 tree URI，那种位置拷不了，会在导入时报错而不是静默失败。
///
/// 外部那条排在前面：它在系统文件管理器和 `adb push` 里都看得见，读者既能自己放书，
/// 也能自己核对拷过去的是什么。内部那条就是 [`suggested_dir`]。
pub fn candidate_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if cfg!(target_os = "android") {
        out.push(PathBuf::from(format!(
            "/storage/emulated/0/Android/data/{PACKAGE}/files/folio/books"
        )));
    }
    out.push(suggested_dir());
    out
}

/// 打开系统文件夹选择器，选中把目录交给 `picked`（在界面线程上执行）。
/// 取消与出错只记日志 —— 读者点「取消」不该清掉任何东西。
///
/// Android 上先在**后台线程**把「所有文件访问」（[`crate::ui::platform`]::
/// request_storage_access）这道门走完，再开选择器。为什么要这道门：选择器交回的是
/// fork 解析出来的**真实路径**（`GpuiPathPicker.resolveTreeUri`），而后面往里拷书走的是
/// `std::fs` —— 没有这一档授权，共享存储里挑出来的目录（应用自己的外部目录与
/// Download / Documents 这几个系统放行的除外）建得了目录、建不了文件，导入会在暂存
/// 那一格被 `EPERM` 拒掉。2026-10-24 Meizu 20 / Android 16 实测：书库指在
/// `/storage/emulated/0/folio` 时，选完书整批以「读不动」收场，界面上书架纹丝不动，
/// 而 logcat 里 MediaProvider 报 `Primary directory folio not allowed … allowed
/// directories are [Download, Documents]`。请求本身是阻塞的（把调用线程停在闩上，
/// 直到读者从系统设置页回来），所以照书架「扫描」那道门（`start_scan`）的规矩只能
/// 丢给后台线程。
///
/// **没拿到授权不再照样开选择器**（2026-11-05 改的）：那条退化把失败从「按下这一格」
/// 推到「导入跑完」才爆，界面上看不出为什么。现在把这一问问出来，要不要走退化路径由
/// 读者自己说（[`answer`]）。
pub fn choose_dir(
    cx: &mut App,
    pick: Pick,
    picked: impl Fn(&mut App, &Path) + 'static,
) -> Task<()> {
    run(cx, pick, true, Rc::new(picked))
}

/// 「选文件夹」按下时没拿到「所有文件访问」，这一问在等回答。
///
/// 分三格是因为三格后面要做的事不同：书库位置是往里**拷书**（`std::fs` 写），监听目录是
/// 往里**读与改名**，词典是从里头**读一份副本**。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    Library,
    Watch,
    Dictionary,
}

/// 挑中目录之后要做的第一件事（在界面线程上执行）。这一族签名在两处重复，写全
/// `Rc<dyn Fn(&mut App, &Path)>` 会被 clippy 报 `type_complexity` —— 与 `spec::Setter`
/// 同一处理：起个名字比数它的复杂度便宜。
type Picked = Rc<dyn Fn(&mut App, &Path)>;

/// 待答的问题连着**当初那个回调**一起存：答「去开启」或「照样挑」要重跑的是同一趟，
/// 而只有按下那一格的那一层知道往里写什么。
struct Pending {
    pick: Pick,
    picked: Picked,
}

/// 那一问的状态。**必须挂实体**：静态设置页每帧重建规格，面板摆不摆得有个实体能被
/// `notify`（形状抄 `services/storage.rs` 的确认面板，`ask` / `answer` 同一对名字）。
#[derive(Default)]
pub struct AccessQuestion {
    pending: Option<Pending>,
}

impl AccessQuestion {
    /// 现在等着回答的是哪一格。
    pub fn pending(&self) -> Option<Pick> {
        self.pending.as_ref().map(|pending| pending.pick)
    }
}

pub struct AccessHolder(pub Entity<AccessQuestion>);

impl Global for AccessHolder {}

/// 取实体，没有就建（同 `storage::entity`：设置页构造时手里就是 `&mut App`，不必等外壳装）。
pub fn access(cx: &mut App) -> Entity<AccessQuestion> {
    if let Some(holder) = cx.try_global::<AccessHolder>() {
        return holder.0.clone();
    }
    let entity = cx.new(|_| AccessQuestion::default());
    cx.set_global(AccessHolder(entity.clone()));
    entity
}

/// 当前等着回答的是哪一格；没装实体就是 `None`。渲染每帧现读，不捕获建规格那一刻的数。
pub fn pending_pick(cx: &App) -> Option<Pick> {
    cx.try_global::<AccessHolder>()
        .and_then(|holder| holder.0.read(cx).pending())
}

/// 只把这一问收掉，什么都不做 —— 读者还没决定。「去开启」那颗走 [`answer`]，
/// 别用这一条：那条要重跑那道门。
pub fn dismiss(cx: &mut App) {
    let entity = access(cx);
    entity.update(cx, |state, cx| {
        if state.pending.take().is_some() {
            cx.notify();
        }
    });
}

/// 回答那一问。`grant_first = false` 是「照样挑」：明知道多半写不进去也让他挑 ——
/// 退化路径留着，但这一句要**读者自己说**，不再由代码替他默认。
pub fn answer(cx: &mut App, grant_first: bool) {
    let entity = access(cx);
    let taken = entity.update(cx, |state, cx| {
        let taken = state.pending.take();
        if taken.is_some() {
            cx.notify();
        }
        taken
    });
    let Some(Pending { pick, picked }) = taken else {
        return;
    };
    run(cx, pick, grant_first, picked).detach();
}

/// 没拿到授权时开不开选择器。这一格唯一的一条判断，单独抽出来是为了能被钉住。
///
/// 从前它写死成「照开」，于是「挑了个写不进去的目录」要等到导入跑完才露出来，界面上书架
/// 纹丝不动（`2026-10-24 Meizu 20` 那次）。现在它由读者的回答决定：没拿到又没说过「照样挑」,
/// 就把这一问问出来。
fn opens_picker(granted: bool, grant_first: bool) -> bool {
    granted || !grant_first
}

/// 走那道门，再按回答决定开不开选择器。`grant_first` 是「没拿到就把这一问问出来」，
/// `false` 是读者已经说过「照样挑」。
fn run(cx: &mut App, pick: Pick, grant_first: bool, picked: Picked) -> Task<()> {
    let entity = access(cx);
    let requested =
        cx.background_spawn(async move { crate::ui::platform::request_storage_access() });
    let holder = entity.clone();
    cx.spawn(async move |cx| {
        let granted = requested.await;
        tracing::info!(
            "choose_dir: 存储授权 = {granted}，没授权也开 = {}",
            !grant_first
        );
        if !opens_picker(granted, grant_first) {
            // 摆出这一问，而不是悄悄照开。
            holder.update(cx, |state, cx| {
                state.pending = Some(Pending {
                    pick,
                    picked: picked.clone(),
                });
                cx.notify();
            });
            return;
        }
        // 这一版的 `AsyncApp::update` 直接把闭包的值交回来（不包 `Result`）。
        let receiver = cx.update(|cx| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: None,
            })
        });
        let picked_dir = match receiver.await {
            Ok(Ok(Some(mut paths))) => paths.pop(),
            Ok(Ok(None)) => None,
            Ok(Err(err)) => {
                tracing::error!("choose_dir: 文件夹选择器失败 {err}");
                None
            }
            Err(_) => None,
        };
        if let Some(dir) = picked_dir {
            cx.update(|cx| picked(cx, &dir));
        }
    })
}

/// 打开系统文件夹选择器，选中就把书库位置写进配置。返回的 `Task` 要不要持有由调用方定：
/// 静态设置页拿不住句柄，用 `detach()` 让它跑完即可；有实体的页面可以存起来随页面一起取消。
///
/// 取消（`Ok(None)`）与出错都只记一条日志，不改配置 —— 读者点「取消」不该把书库位置清空。
pub fn pick_dir(cx: &mut App) -> Task<()> {
    choose_dir(cx, Pick::Library, |cx, dir| {
        let path = dir.display().to_string();
        tracing::info!("pick_dir: 书库位置选为 {path}");
        ConfigHolder::edit_library(cx, |library| library.dir = path);
    })
}

/// 监听的默认去处：`<数据根>/inbox`（[`folio_core::infra::paths::inbox_dir`]）。开关打开时
/// 没选过目录就落在这里 —— 一个独立于书库的「收件箱」，往里丢书就自动入库。
pub fn suggested_watch_dir() -> PathBuf {
    folio_core::infra::paths::inbox_dir()
}

/// 封面补齐：把升级 / 清缓存 / 备份恢复弄丢的封面从书文件里重新抽一次。
///
/// 后台按需重建，不改书文件身份或路径；每本的根从它自己
/// 那行 `books.path` 反推（`folio_core::store::book_root`）。整机只跑一次，记号在库里的
/// `prefs` 表，所以书库没确认过也照投 —— 老库升级的用户往往正卡在「还没确认目录」。
pub fn schedule_cover_backfill(cx: &App) {
    let Some(store) = super::app_store::handle(cx) else {
        tracing::debug!("library: 书库没装上，封面补齐这一趟不投");
        return;
    };
    let _report = super::resident::pool().submit_with(folio_core::Priority::Cleanup, move |ctx| {
        Ok(folio_core::backfill_covers(&store, ctx))
    });
    tracing::info!("library: 封面补齐这一趟已投进 Cleanup 档");
}

/// 删掉一本书：先删库里的行（章节、正文、图片、进度、批注、集合都跟着级联走），
/// 再连带删掉属于书库的那份副本。
///
/// `staged_dir` 由调用方给（生产代码传 [`target_dir`] 那个确认过的目录，没确认过时
/// 传 `None`，那就只删行），是为了让「哪个目录算应用自己的」这条判据在测试里可换 ——
/// 它不该靠改环境变量来挪：那是进程级的，同一二进制里并发跑的别的用例会读到错的那份。
///
/// 顺序是有意的：文件先删而库没删成，会留下一条指向不存在文件的记录，界面上就是
/// 一本点不开的书；库先删成而文件没删掉，只是多占一点空间，读者看不见任何异常。
pub fn delete_book(store: &Store, id: i64, staged_dir: Option<&Path>) -> Result<()> {
    let row = match store.book(id) {
        Ok(row) => row,
        Err(err) => {
            // 查路径是尽力而为：查不到只是不认领那份副本，不该拦住删行 ——
            // 删行才是「删除」的本体，剩下的只是一个占地方的文件。
            tracing::warn!("delete_book: 查第 {id} 本的路径失败：{err}");
            None
        }
    };
    // 只预取路径；移除记录失败时连封面也必须保全。
    let cover = store.orphan_cover_file(id).ok().flatten();
    let cover_hash = store
        .book_cover_ref(id)
        .ok()
        .flatten()
        .map(|cover| cover.hash);
    store
        .remove_book(id)
        .with_context(|| format!("删掉第 {id} 本的库内记录"))?;
    // 移除行与租约登记共用Store协调点；删行后不会再授予本书的新租约。
    if store.book_has_leases(id) {
        return Ok(());
    }
    if let Some(file) = cover
        && let Some(hash) = cover_hash
        && store.rows_sharing_cover(&hash, id).unwrap_or(1) == 0
        && let Err(error) = std::fs::remove_file(&file)
    {
        tracing::warn!("delete_book: 封面 {file:?} 没删掉：{error}");
    }
    let copy = row
        .as_ref()
        .and_then(|row| staged_dir.and_then(|dir| owned_copy(&row.path, dir)));
    let Some(copy) = copy else { return Ok(()) };
    // 内容寻址之后「两条记录共用一个副本」是允许的状态（自愈会把一条记录接到一份已存在的
    // 文件上），所以删之前问一句：还有别人指着它就不删 —— 删了的代价是另一本的正文与
    // 批注一起没，而「多占一个文件」没有任何可见后果
    // 。
    let others = store
        .rows_sharing_path(&copy.to_string_lossy(), id)
        // 问不出来（语句出错、库被别处锁着）按「有人指着」处理：偏向少删一次。
        .with_context(|| format!("问 {copy:?} 还有几条记录指着"))
        .unwrap_or(1);
    if others > 0 {
        tracing::info!("delete_book: 副本 {copy:?} 还有 {others} 条记录指着，删行不删文件");
        return Ok(());
    }
    if let Err(err) = std::fs::remove_file(&copy) {
        tracing::warn!("delete_book: 副本 {copy:?} 没删掉：{err}");
    }
    // 漫画那一族（CB7 / CBR / CBT）在第一次打开时把整本图片解到了磁盘缓存，
    // 那一格比副本本身还大，而它没人认领就永远留在盘上 —— 删书是它唯一的清账时机。
    folio_core::content::format::comic_cache::drop_for(&copy);
    Ok(())
}

/// 删掉这本书的封面文件 —— **只在没有别人指着同一张的时候**。
///
/// 与副本那条规矩同出一源：封面是**它自己
/// 字节**的身份，两本书共用一张封面时磁盘上只有一个文件。删掉一本而把文件带走，
/// 会让另一本的封面凭空消失，且没有任何报错。
///
/// 判据全在 [`Store::orphan_cover_file`] 里（共用计数、老库那一档、文件名怎么拼），
/// 这一层只负责删。**必须在 `remove_book` 之前调**：行删掉之后就问不出 `cover_hash`。
///
/// 失败只记日志：多留一个封面文件没有任何可见后果，而「删书失败」不该由封面引起 ——
/// 所以这里不回 `Result`，调用方也没有要处理的分支。
pub fn delete_cover_file(store: &Store, id: i64) {
    let orphan = match store.orphan_cover_file(id) {
        Ok(found) => found,
        Err(err) => {
            // 问不出来按「有人指着」处理：偏向少删一次。
            tracing::warn!("delete_cover_file: 问第 {id} 本的封面失败，留着不删：{err:#}");
            return;
        }
    };
    let Some(file) = orphan else { return };
    if let Err(err) = std::fs::remove_file(&file) {
        tracing::warn!("delete_cover_file: 封面 {file:?} 没删掉：{err}");
    }
}

/// 这条 `books.path` 是不是应用自己拷进书库的那份。
///
/// 判据是「在不在书库目录底下」而不是「存不存在」：后者会把恰好同名、但躺在别处的
/// 读者文件一起算进来。读者中途改过书库位置时，旧书库里那些副本不再被认领 ——
/// 不会误删，只是留在原地。
pub fn owned_copy(path: &str, dir: &Path) -> Option<PathBuf> {
    let file = Path::new(path);
    file.starts_with(dir).then(|| file.to_path_buf())
}

#[cfg(test)]
mod tests {
    //! 这一层只有两件事值得钉住：**导入落库落全了没有**，以及**删一本书删掉的是哪些文件**。
    //!
    //! 删的那条判据最贵，因为判错的代价不对称。库里存的路径在两端长得一样 —— 移动端是
    //! `<数据根>/books/x.epub`（导入时拷的），桌面端是 `/home/…/我的书/x.epub`
    //! （读者自己的）。前者不删是留垃圾，后者删了是删掉人家硬盘上的原件，所以两头都要钉住。

    use std::path::Path;

    use crate::ui::services::library::{delete_book, owned_copy, target_dir};
    use folio_core::ChapterExt;
    use folio_core::content::format::{Chapter, DocMeta, FlowDoc, Format};
    use folio_core::{Library, Store};

    fn meta(title: &str) -> DocMeta {
        DocMeta {
            title: title.into(),
            authors: vec!["作者".into()],
            format: Format::Epub,
            size: 10,
            ..DocMeta::default()
        }
    }

    fn flow() -> FlowDoc {
        FlowDoc {
            chapters: vec![
                Chapter::inline(
                    "第一章",
                    // 契约：`Chapter::source` 是引擎就绪的 XHTML。这里不进排版，
                    // 但造数据也照契约来，免得下次有人拿它当「纯文本也能塞」的例子。
                    "<p>正文</p>",
                )
                .with_spine_href("c1.xhtml"),
            ],
            ..Default::default()
        }
    }

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"not really an epub").unwrap();
    }

    #[test]
    fn the_predicate_only_accepts_paths_inside_the_apps_own_directory() {
        let books = Path::new("/data/folio/books");
        assert!(owned_copy("/data/folio/books/a.epub", books).is_some());
        assert!(owned_copy("/home/noke/Books/a.epub", books).is_none());
        // 文件名一样不算同一种东西：判的是位置。
        assert!(owned_copy("/home/noke/books/a.epub", books).is_none());
        // 相对路径没有落进那个目录，就不该被当成副本。
        assert!(owned_copy("a.epub", books).is_none());
    }

    /// 没确认过位置时 `target_dir` 必须是 `None`，而不是悄悄给一个默认值 ——
    /// 导入会往硬盘上拷一份文件，落点没说过就不该动手。
    #[test]
    fn an_unconfirmed_library_blocks_the_import_rather_than_picking_for_the_reader() {
        assert_eq!(target_dir(&Library::default()), None);
        assert_eq!(
            target_dir(&Library {
                dir: "   ".into(),
                watch: None
            }),
            None
        );
        assert_eq!(
            target_dir(&Library {
                dir: " /x/books ".into(),
                watch: None
            }),
            Some(Path::new("/x/books").to_path_buf())
        );
    }

    #[test]
    fn deleting_a_book_removes_the_row_its_chapters_and_our_copy() {
        let dir = tempfile::tempdir().unwrap();
        let books = dir.path().join("books");
        let staged = books.join("a.epub");
        touch(&staged);

        let store = Store::in_memory().unwrap();
        let id = store.add_book(&staged, &meta("甲")).unwrap();
        store.save_flow(id, &flow(), Format::Epub).unwrap();

        delete_book(&store, id, Some(&books)).unwrap();

        assert!(store.book(id).unwrap().is_none(), "书要没");
        assert!(store.load_flow(id).unwrap().is_none(), "章节要跟着级联没");
        assert!(!staged.exists(), "我们自己拷进来的那份要一起删掉");
    }

    #[test]
    fn deleting_a_book_leaves_the_readers_own_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        let books = dir.path().join("books");
        std::fs::create_dir_all(&books).unwrap();
        let original = dir.path().join("我的书/a.epub");
        touch(&original);

        let store = Store::in_memory().unwrap();
        let id = store.add_book(&original, &meta("乙")).unwrap();
        store.save_flow(id, &flow(), Format::Epub).unwrap();

        delete_book(&store, id, Some(&books)).unwrap();

        assert!(store.book(id).unwrap().is_none(), "从书库里移掉……");
        assert!(original.exists(), "……不等于把读者的原文件删了");
    }

    #[test]
    fn source_revision_deletion_keeps_copy_and_cover_while_a_reader_or_backup_has_a_lease() {
        use folio_core::StageCtx;
        use folio_core::ingest::import::{PathsSource, import_from};
        use folio_core::ingest::updates::open_revision_document;

        let dir = tempfile::tempdir().unwrap();
        let books = dir.path().join("library");
        let original = dir.path().join("original.md");
        std::fs::write(&original, "# Book\n\nPreserved paragraph.").unwrap();
        let store = Store::in_memory().unwrap();
        let outcomes = import_from(
            &PathsSource::picked(vec![original.clone()]),
            &books,
            &store,
            &StageCtx::detached(),
        );
        assert!(outcomes[0].result.is_ok());
        let book = store.list_books().unwrap().remove(0);
        store
            .set_cover_ref(book.id, &"c".repeat(64), "image/png")
            .unwrap();
        let cover = store.orphan_cover_file(book.id).unwrap().unwrap();
        std::fs::create_dir_all(cover.parent().unwrap()).unwrap();
        std::fs::write(&cover, b"preserved cover").unwrap();
        let leased = store.acquire_revision(book.id).unwrap();

        delete_book(&store, book.id, Some(&books)).unwrap();

        assert!(store.book(book.id).unwrap().is_none());
        assert!(Path::new(&book.path).is_file());
        assert_eq!(std::fs::read(&cover).unwrap(), b"preserved cover");
        assert!(original.is_file());
        assert!(
            open_revision_document(leased.snapshot, None)
                .unwrap()
                .chapter_source(0)
                .unwrap()
                .contains("Preserved paragraph")
        );
        drop(leased.lease);
    }
}

#[cfg(test)]
mod picker_tests {
    //! 这一格能钉的只有**那条判断**：拿没拿到授权 × 读者有没有说「照样挑」。
    //! 网络与选择器不在这里 —— 它们没有分支，而且测试里一次真的都不该发：
    //! `request_storage_access` 会把读者送去系统设置页，`prompt_for_paths` 会起系统选择器。

    use super::{Pick, dismiss, opens_picker, pending_pick};
    use gpui_kit::{App, TestAppContext};

    /// 四格全钉。只有「没拿到 且 读者没答」那一格该把问题摆出来而不开选择器 ——
    /// 那一格从前是「照样开」，症状就是读者的原话：还没给权限就直接跳到文件夹选择了。
    #[test]
    fn the_picker_opens_only_when_it_should() {
        let table = [
            (true, true, true, "拿到了就直接开"),
            (true, false, true, "拿到了，「照样挑」那一答用不上"),
            (false, true, false, "没拿到、读者还没答：摆问题，不开选择器"),
            (false, false, true, "没拿到，但读者说了照样挑：开"),
        ];
        for (granted, grant_first, want, note) in table {
            assert_eq!(opens_picker(granted, grant_first), want, "{note}");
        }
    }

    /// `dismiss` 只收问题：待答清空，不碰配置、不发请求。
    #[gpui_kit::test]
    fn dismissing_the_question_leaves_nothing_behind(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx: &mut App| {
            let entity = super::access(cx);
            entity.update(cx, |state, _| {
                state.pending = Some(super::Pending {
                    pick: Pick::Library,
                    picked: std::rc::Rc::new(|_, _| {}),
                });
            });
            assert_eq!(
                pending_pick(cx),
                Some(Pick::Library),
                "前置：这一问该在等着回答"
            );
            dismiss(cx);
            assert_eq!(pending_pick(cx), None, "收掉之后不该留下待答的问题");
        });
    }
}
