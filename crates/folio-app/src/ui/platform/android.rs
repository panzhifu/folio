//! Android 入口

use gpui_kit::TextRenderingMode::Grayscale;
use gpui_kit::{App, Application};
use gpui_mobile::android::jni;
use std::fmt::Write as _;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use tracing::Subscriber;
use tracing::field::{Field, Visit};
use tracing_subscriber::layer::{Context, Layer};

use folio_core::infra::logging::BoxedLayer;

/// 由 `android-activity` 在专用原生线程调用。
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    let process_start = crate::ui::services::startup_perf::process_start();
    // 安装 logcat
    install_logcat_logger();
    //　logcat　panic
    jni::install_panic_hook();
    log::info!("android_main: entered");
    let _platform = jni::init_platform(&app);
    crate::ui::services::startup_perf::note_duration("platform.init", process_start);
    super::android_speech::install();
    log::info!("android_main: platform initialised");
    // 应用专属内部目录（`/data/user/0/<包名>/files`）：属主是本应用，
    match app.internal_data_path() {
        Some(root) => {
            let files = root.join("files");
            log::info!("android_main: 应用目录 {files:?}");
            folio_core::infra::paths::set_app_dirs(
                files.join("folio/config"),
                files.join("folio/data"),
            );
        }
        None => {
            log::error!("android_main: internal_data_path() 给了 None，偏好与进度无法落盘");
        }
    }

    // 目录报上来之后才读得到配置，而 `logging` 那一节就在配置里 —— 所以日志装在这里，
    // 不在 `super::boot` 里：那之前的这几行（JNI、平台、应用目录）正是真机上最容易出问题
    // 的一段，不能等到界面起来才有记录。`boot` 里那一次会返回 Err 并被忽略，
    // 这是预期的：一个进程只有一个 subscriber。
    // 读配置 + 装日志一步到位（§5.6 配置 → 日志），配置留着传给 `boot` ——
    // **只读一次**（§2.3）：以前这里读一次、`boot` 里又读一次。
    if !super::restore::activate() {
        return;
    }
    let (resolved, log_err) = folio_core::infra::logging::init_from_config(logcat_layer());
    crate::ui::services::startup_perf::note_duration("config.ready", process_start);
    // 配置到手，logcat 那层的 target 过滤也就有了它要的那一档：folio 自己的按
    // `logging.level` 放行，依赖库固定 WARN 以上（判据收在 core 的 `is_own_target` /
    // `DEPS_LEVEL`，与 tracing 那层同一份口径）。装之前是默认的 Info，够启动那几行用。
    OWN_LEVEL.store(
        own_level_raw(folio_core::infra::logging::own_level(
            &resolved.effective.logging,
        )),
        Ordering::Relaxed,
    );
    if let Err(err) = log_err {
        log::error!("android_main: 日志装不上，只有 logcat：{err}");
    }

    // 拿到能交给 GPUI 的 SharedPlatform（全局 Arc<AndroidPlatform> 的 Rc 包装）。
    let shared = match jni::shared_platform() {
        Some(shared) => shared,
        None => {
            log::error!("android_main: shared_platform() returned None — aborting");
            return;
        }
    };
    // 网盘授权的回跳（`folio://aliyun/callback?code=…`）：平台把 URL 交给 Rust，
    // 这里接一手送进队列（见 `services::cloud_link`）。装在 `run` 之前 —— 应用可能
    // 就是**被这条链接拉起**的，那一条要在第一帧之前就排上。
    crate::ui::services::cloud_link::install();
    // 网络可用性监听（断→连补一次云盘同步）：boot 前装一次，进程活着就一直报。
    register_network_watch();
    tracing::info!("android_main: creating GPUI Application");
    Application::with_platform(shared.into_rc())
        // 图标子集（folio 用到的 + gpui-kit 组件默认名单兜底），不再嵌全部 1830 个
        // lucide svg —— 名单见 platform::icons。
        .with_assets(super::icons::FolioAssets)
        .run(move |cx: &mut App| {
            crate::ui::services::startup_perf::note_since_start("app.run.callback");
            tracing::info!("android_main: run callback — booting the app shell");
            // 启用灰度抗锯齿像素渲染
            cx.set_text_rendering_mode(Grayscale);
            super::boot(cx, resolved);
            crate::ui::services::startup_perf::note_since_start("boot.done");
        });

    // `run` 返回 = activity 即将结束、`App` 已 drop（它的 `AppStore` 句柄也放了）。
    // 这时按 §1.3/§5.6 的有序收尾：停监听/传书 → 关作业池 → 放掉最后一个书库句柄。
    folio_core::speech::shutdown();
    crate::ui::services::resident::shutdown();

    tracing::info!("android_main: Application::run returned — activity will finish");

    // 收尾之后**必须把这个进程带走**，不能只是让 `android_main` 返回。
    //
    // 理由是两条撞在一起的事实：
    // - `android-activity` 每条 Activity 实例都换一根**新的** native 线程跑 `android_main`；
    // - `gpui_mobile` 的 `PLATFORM` 是进程内的 `OnceLock`，里面那个 `AndroidDispatcher`
    //   记的是**第一次**那根线程的 `ALooper`（`AndroidDispatcher::new()` 当场
    //   `ALooper_forThread()` 存的）。
    //
    // 所以只要进程活到下一次进入，新的 `android_main` 就会拿旧 looper 去
    // `App::new_app` → `assert!(is_main_thread(), "must construct App on main thread")`
    // → SIGABRT。2026-10-18 在 Meizu 20 上实测到整条链：按返回键结束 Activity 后进程留在
    // 后台（logcat：`The Process dev.folio.reader Already Exists in BG. So sending its
    // PID: 28388`），再点开是同一 pid、新的 tid 28688，日志停在
    // `android_main: creating GPUI Application` 紧跟一句
    // `PANIC ... app.rs:927:9: must construct App on main thread`。第三次能进是因为那次
    // abort 已经把进程带走了 —— 也就是说「闪退一次」本身就是这个 bug 的自愈。
    //
    // 同一根因还有第二处症状：第二次进入时 `日志装不上：这个进程里只有一个 subscriber 的
    // 位置`（tracing 的全局 dispatcher 也只有一个坑位），所以那一次连日志都是残的。
    //
    // 按 HOME 退到后台**不走这条路**：Activity 没结束、`run` 不返回，进程留着是好事
    // （再进来是瞬时的，不用重开书、不用重排）。这里退的只有「Activity 已经决定结束」
    // 那一种情况，而它下一次进来本来就要重建整个应用。
    //
    // 真正的长期解不在这一句：要么把 `PLATFORM` 做成可重绑（要动 gpui-mobile 那份 fork），
    // 要么迁到 fork 里 `android::host` 那条进程常驻渲染线程的路（它存在的理由就是这一条）。
    //
    // 用 `_exit` 而不是 `std::process::exit`：后者会跑 atexit 与全局析构，而 Android 的
    // HWUI 工作线程正好去拿那把已经被销毁的锁 —— 2026-10-18 实测
    // `FORTIFY: pthread_mutex_lock called on a destroyed mutex` → `Fatal signal 6` in
    // `hwuiTask0`，「不闪退」的退出自己变成了闪退。`_exit` 直接陷进 `exit_group`，一个
    // 处理器都不跑；上面那句 `run returned` 与有序收尾都已经写完了，日志的最后一两行可能
    // 留在缓冲区里没落盘，换一次不崩的启动是划算的。
    unsafe { libc::_exit(0) };
}

/// 藏起 / 还原系统栏（阅读沉浸）。状态栏与导航栏一起藏；读者按完返回、书还在往外走的那一段，
/// 阅读层自己让开顶上那条线（挖孔 / 状态栏）与底下那条线，所以藏栏不会让返回栏贴到屏幕顶。
/// 递给 Java，它自己切回 UI 线程，所以这里可以在 GPUI 的原生线程上调用而不阻塞。失败只写日志：
/// 藏不成只是顶上多一条状态栏，不该把阅读页拖退。
pub(crate) fn set_immersive(on: bool) {
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    // 本文件顶部把 `gpui_mobile::android::jni` 引进成了 `jni`，所以这里必须写 `::jni`
    // 走 crate 根，否则 `jni::objects` 指的是 fork 那个模块而不是 jni crate。
    use ::jni::objects::JValue;
    match with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.GpuiSystemUi")?;
        env.call_static_method(
            &cls,
            ::jni::jni_str!("setImmersive"),
            ::jni::jni_sig!("(Landroid/app/Activity;Z)V"),
            &[JValue::Object(&act), JValue::Bool(on)],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
    }) {
        Ok(()) => tracing::debug!("set_immersive: {on} 已递给系统"),
        Err(err) => tracing::warn!("set_immersive: {err}"),
    }
}

/// 把整个任务丢回后台（返回键走到栈底那一档，见 `platform::send_task_to_back` 那条）。
///
/// 形状照 [`set_immersive`]：递给 Java、它自己切回 UI 线程（`moveTaskToBack` 是
/// `@MainThread`，在 GPUI 的原生线程直调会撞 `CalledFromWrongThreadException`），失败只写
/// 日志 —— 退不回后台不该把返回键这一按变成崩，最坏情况就是再按一次 HOME。
pub(crate) fn send_task_to_back() {
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    // 同上：本文件顶部把 `gpui_mobile::android::jni` 引进成了 `jni`，这里要走 crate 根。
    use ::jni::objects::JValue;
    match with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.GpuiSystemUi")?;
        env.call_static_method(
            &cls,
            ::jni::jni_str!("moveTaskToBack"),
            ::jni::jni_sig!("(Landroid/app/Activity;Z)V"),
            &[JValue::Object(&act), JValue::Bool(true)],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
    }) {
        Ok(()) => tracing::info!("send_task_to_back: 已递给系统"),
        Err(err) => tracing::warn!("send_task_to_back: {err}"),
    }
}

/// 阅读界面的亮度：这一屏要压多暗（`None` = 交还系统）。
///
/// 这一格是**窗口级**的背光覆盖（对面 `GpuiSystemUi.setWindowBrightness` 写
/// `WindowManager.LayoutParams.screenBrightness`）：不需要权限，不动别的 app、也不改
/// 系统设置；读者离开这一屏时把 -1.0（`BRIGHTNESS_OVERRIDE_NONE`）写回去就是交还。
///
/// **必须切回 UI 线程**（对面自己在 Java 里 `runOnUiThread`）：`Window.setAttributes`
/// 会走到 `ViewRootImpl.requestLayout`，那一条自 API 36 起有线程检查 —— 实测 MEIZU 20 /
/// Android 16 上，在 GPUI 的原生线程直写抛
/// `CalledFromWrongThreadException: ... Expected: main Calling: android_main`，
/// 而 fork 那版 `gpui_mobile::set_screen_brightness` 正是在那个线程直写（见下）。
/// 形状照 [`set_immersive`]：递给 Java、它自己切线程，失败只写日志 —— 背光没跟上
/// 是小事，不该把翻页拖退。
///
/// 为什么不再调 fork 的 `gpui_mobile::set_screen_brightness`：那个实现在原生线程上
/// 直接 `getAttributes` / `setAttributes`，在 Android 16 上每一次调用都落进那条线程
/// 检查（只能吞掉那个 Java 异常），所以那一格在真机上从来没真正生效过。
/// 阈值与 sentinel 与它保持一致：`Some` 夹到 0.0–1.0，`None` / 非有限值归 -1.0。
pub(crate) fn set_screen_brightness(value: Option<f32>) {
    let wanted = match value {
        Some(v) if v.is_finite() => v.clamp(0.0, 1.0),
        _ => -1.0,
    };
    use ::jni::objects::JValue;
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    match with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.GpuiSystemUi")?;
        env.call_static_method(
            &cls,
            ::jni::jni_str!("setWindowBrightness"),
            ::jni::jni_sig!("(Landroid/app/Activity;F)V"),
            &[JValue::Object(&act), JValue::Float(wanted)],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
    }) {
        Ok(()) => tracing::debug!("set_screen_brightness: {wanted} 已递给系统"),
        Err(err) => tracing::warn!("set_screen_brightness: {err}"),
    }
}

/// 阅读页挂着时让屏幕常亮（`on=false` 交还系统）。窗口 flag：不用权限、不动别的
/// app，`FLAG_KEEP_SCREEN_ON` 的加减就是全部语义。形状照 [`set_screen_brightness`]：
/// 递给 Java、它自己切回 UI 线程（窗口 flag 属于 UI 线程，理由同那一条），失败只写
/// 日志 —— 亮不亮都是小事，不该把阅读页拖退。
pub(crate) fn set_keep_screen_on(on: bool) {
    use ::jni::objects::JValue;
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    match with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.GpuiSystemUi")?;
        env.call_static_method(
            &cls,
            ::jni::jni_str!("setKeepScreenOn"),
            ::jni::jni_sig!("(Landroid/app/Activity;Z)V"),
            &[JValue::Object(&act), JValue::Bool(on)],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
    }) {
        Ok(()) => tracing::debug!("set_keep_screen_on: {on} 已递给系统"),
        Err(err) => tracing::warn!("set_keep_screen_on: {err}"),
    }
}

/// 把音量键这一按还给系统：调一格 `STREAM_MUSIC`，并照常出系统音量条。
///
/// 为什么需要应用自己调：音量键交给 native 之后系统那一路就不再动了，而阅读页把它们花在
/// 翻页上 —— 于是「当前不在阅读页」这一档必须有人补这一次调整（对面那份 Java 是
/// `GpuiSystemUi.adjustVolume`）。形状照 [`set_immersive`]：递给 Java 它自己切回 UI 线程，
/// 失败只写日志 —— 音量没动是小事，不该把按键派发拖退。
pub(crate) fn adjust_volume(up: bool) {
    use ::jni::objects::JValue;
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    match with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.GpuiSystemUi")?;
        env.call_static_method(
            &cls,
            ::jni::jni_str!("adjustVolume"),
            ::jni::jni_sig!("(Landroid/app/Activity;Z)V"),
            &[JValue::Object(&act), JValue::Bool(up)],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
    }) {
        Ok(()) => tracing::debug!("adjust_volume: up={up} 已递给系统"),
        Err(err) => tracing::warn!("adjust_volume: {err}"),
    }
}

/// 这台设备的 Android API 档位（`ro.build.version.sdk`），进程内读一次。
///
/// 「所有文件访问」这一档在 API 30 处断成两半，递权限的那一侧需要这个数才问得对
/// （见 [`super::request_storage_access`]）。
///
/// 不用 `ndk_sys::android_get_device_api_level()`：那个符号 API 29 起才进 libc，而 Rust
/// 没有 NDK 头里 `__INTRODUCED_IN` 那档守卫，对着更低的平台编出去仍然是**强**未定义引用 ——
/// `.so` 在 API 26–28 上直接 dlopen 失败（fork 在 OPPO R11s / Android 8.1 上复现过，
/// 而本应用的 minSdk 就是 26）。读系统属性自 API 1 就有，不引新符号。
pub(crate) fn api_level() -> i32 {
    static LEVEL: OnceLock<i32> = OnceLock::new();
    *LEVEL.get_or_init(|| {
        let mut value = [0u8; libc::PROP_VALUE_MAX as usize];
        let len = unsafe {
            libc::__system_property_get(c"ro.build.version.sdk".as_ptr(), value.as_mut_ptr().cast())
        };
        if len <= 0 {
            // 读不到就报最低档：宁可少要一次授权，也不拿着一个高版本才存在的判据去撞低版本。
            return 0;
        }
        std::str::from_utf8(&value[..len as usize])
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0)
    })
}

/// 把一张图的字节交给系统分享面板（对面是 `GpuiSystemUi.shareImage`）。
///
/// 字节从这边过去而不是递一个文件路径：图存在容器里（EPUB 是 zip），Reader 手上本来
/// 就没有盘上的文件；那边收下字节自己落进 `cache/share/` 再用 FileProvider 发出去。
/// 形状照 [`set_immersive`]：递给 Java、它自己切回 UI 线程，失败只写日志。
/// 这台设备有没有允许本应用「请求安装应用」。
///
/// 读的是 `PackageManager.canRequestPackageInstalls()`（API 26+，minSdk 就是 26，不用版本门）。
/// 返回 `false` 时**不去猜**读者会不会同意，直接把他送到系统那一页自己去开。
pub(crate) fn can_request_installs() -> bool {
    use ::jni::objects::{JValue, JValueOwned};
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.GpuiSystemUi")?;
        match env.call_static_method(
            &cls,
            ::jni::jni_str!("canRequestInstalls"),
            ::jni::jni_sig!("(Landroid/app/Activity;)Z"),
            &[JValue::Object(&act)],
        ) {
            // 返回值是 `JValueOwned`（调用方持有），不是传参用的 `JValue`；
            // 而这版 jni 的 Bool 变体装的是 Rust bool，不是 u8。两处都不是能猜的。
            Ok(JValueOwned::Bool(v)) => Ok(v),
            Ok(other) => Err(format!("canRequestInstalls 回了个非布尔：{other:?}")),
            Err(err) => Err(err.to_string()),
        }
    })
    .unwrap_or_else(|err| {
        // 问不到就当没授权：症状是多跳一次系统设置页，而不是拿着一个装不上的包去撞安装器。
        tracing::warn!("can_request_installs: {err}");
        false
    })
}

/// 打开系统那一页（「允许安装未知应用」），让读者自己授权。
pub(crate) fn open_install_permission_settings() {
    use ::jni::objects::JValue;
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    let _ = with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.GpuiSystemUi")?;
        env.call_static_method(
            &cls,
            ::jni::jni_str!("openInstallPermissionSettings"),
            ::jni::jni_sig!("(Landroid/app/Activity;)V"),
            &[JValue::Object(&act)],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
    });
}

/// 把下好的 APK 交给系统安装器。
///
/// `path` 必须落在 `res/xml/file_paths.xml` 声明过的那个根里（`folio/data/apk/`），
/// 否则 Java 那头 `FileProvider` 抛 `IllegalArgumentException` —— 那是安全设计，不是 bug，
/// 所以这里不试图绕过去（比如换个目录再试）。
pub(crate) fn install_apk(path: &std::path::Path) {
    use ::jni::objects::JValue;
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    let _ = with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.GpuiSystemUi")?;
        let arg = env
            .new_string(path.display().to_string())
            .map_err(|e| e.to_string())?;
        env.call_static_method(
            &cls,
            ::jni::jni_str!("installApk"),
            ::jni::jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)V"),
            &[JValue::Object(&act), JValue::Object(&arg)],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
    });
}

pub(crate) fn share_file(bytes: &[u8], mime: &str, name: &str) {
    use ::jni::objects::JValue;
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    match with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.GpuiSystemUi")?;
        let data = env
            .byte_array_from_slice(bytes)
            .map_err(|e| e.to_string())?;
        let mime = env.new_string(mime).map_err(|e| e.to_string())?;
        let name = env.new_string(name).map_err(|e| e.to_string())?;
        env.call_static_method(
            &cls,
            ::jni::jni_str!("shareImage"),
            ::jni::jni_sig!("(Landroid/app/Activity;[BLjava/lang/String;Ljava/lang/String;)V"),
            &[
                JValue::Object(&act),
                JValue::Object(&data),
                JValue::Object(&mime),
                JValue::Object(&name),
            ],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
    }) {
        Ok(()) => tracing::debug!("share_file: 已递给系统"),
        Err(err) => tracing::warn!("share_file: {err}"),
    }
}

/// 把一张图存进系统相册（对面是 `GpuiSystemUi.saveImageToGallery`）。
pub(crate) fn save_image(bytes: &[u8], mime: &str, name: &str) {
    use ::jni::objects::JValue;
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    match with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.GpuiSystemUi")?;
        let data = env
            .byte_array_from_slice(bytes)
            .map_err(|e| e.to_string())?;
        let mime = env.new_string(mime).map_err(|e| e.to_string())?;
        let name = env.new_string(name).map_err(|e| e.to_string())?;
        env.call_static_method(
            &cls,
            ::jni::jni_str!("saveImageToGallery"),
            ::jni::jni_sig!("(Landroid/app/Activity;[BLjava/lang/String;Ljava/lang/String;)V"),
            &[
                JValue::Object(&act),
                JValue::Object(&data),
                JValue::Object(&mime),
                JValue::Object(&name),
            ],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
    }) {
        Ok(()) => tracing::debug!("save_image: 已递给系统"),
        Err(err) => tracing::warn!("save_image: {err}"),
    }
}

/// folio 自己的日志在 logcat 里放到哪一档（整数档位，Error=1 … Trace=5，见 [`own_level_raw`]）。
/// 由 `Config::logging.level` 定，装 subscriber 之前是默认的 `Info`（3，够启动那几行用）。
/// 依赖库不看它，见 [`FilteredLogcat`]。
static OWN_LEVEL: AtomicUsize = AtomicUsize::new(3);

/// logcat 那个 `log` 后端。只建一次（`log` 全局位置只让占一次）。
static LOGCAT: OnceLock<FilteredLogcat> = OnceLock::new();

/// 包 `android_logger` 一层，**按 target 挡**依赖库的噪音。
///
/// 为什么非要这一层：依赖库（html5ever / tendril / cssparser / selectors / wgpu …）用 `log`
/// facade，记录**直接落在这一层**，不经过 `Config::logging` 那套 tracing 过滤。不挡的话
/// html5ever 每个 token 都写一次 logcat —— 实测把导入一本书的解析从 ~0.3 s 拖到 21 s。
///
/// 挡法沿用同一份口径（[`folio_core::infra::logging::is_own_target`] +
/// [`DEPS_LEVEL`](folio_core::infra::logging::DEPS_LEVEL)）：folio 自己的按配置级别放行，
/// 其余固定 WARN 以上。这样 logcat 里也能看到 folio 的 debug，而不引来看库的刷屏。
///
/// 内部那个 `AndroidLogger` 的 `max_level` 设成 `Trace`：真正的筛选在这里做完，别让底下
/// 再卡一道（`AndroidLogger::log` 会自己再过一遍 `enabled`）。
struct FilteredLogcat {
    inner: android_logger::AndroidLogger,
}

impl log::Log for FilteredLogcat {
    fn enabled(&self, meta: &log::Metadata<'_>) -> bool {
        let cap = if folio_core::infra::logging::is_own_target(meta.target()) {
            OWN_LEVEL.load(Ordering::Relaxed)
        } else {
            own_level_raw(folio_core::infra::logging::DEPS_LEVEL)
        };
        // `log::Level`（Error=1 … Trace=5）与 `OWN_LEVEL` 里记的编号同序，直接比整数。
        meta.level() as usize <= cap
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            self.inner.log(record);
        }
    }

    fn flush(&self) {
        self.inner.flush();
    }
}

/// 装 logcat 后端。位置被别的东西占了（重复初始化）就作罢，与 `android_logger::init_once`
/// 同一条纪律：日志装不上不影响程序起来。
///
/// 全局 `max_level` 压到 `Info`：依赖库的 trace/debug 在这一道就被 `log` 宏挡下，**连格式化
/// 都省了** —— 这是把导入从 21 s 拉回 0.3 s 的那一步。folio 自己走 `tracing`，由
/// [`Logcat`] 那层绕过这道直接落进 logcat，所以 debug 不受影响。
fn install_logcat_logger() {
    let logger = LOGCAT.get_or_init(|| FilteredLogcat {
        inner: android_logger::AndroidLogger::new(
            android_logger::Config::default()
                .with_max_level(log::LevelFilter::Trace)
                .with_tag("folio-mobile"),
        ),
    });
    let _ = log::set_logger(logger);
    log::set_max_level(log::LevelFilter::Info);
}

/// tracing 那套 `LevelFilter`（`OFF`…`TRACE`）转成整数档位，好与 `log::Level` 的编号比。
/// 两套编号同序（Error=1 … Trace=5），所以只做一次映射就够。
fn own_level_raw(level: tracing_subscriber::filter::LevelFilter) -> usize {
    match level {
        tracing_subscriber::filter::LevelFilter::OFF => 0,
        tracing_subscriber::filter::LevelFilter::ERROR => 1,
        tracing_subscriber::filter::LevelFilter::WARN => 2,
        tracing_subscriber::filter::LevelFilter::INFO => 3,
        tracing_subscriber::filter::LevelFilter::DEBUG => 4,
        tracing_subscriber::filter::LevelFilter::TRACE => 5,
    }
}

/// logcat 那一层：把 `tracing` 的事件转给 `log` facade（它的后端是 [`FilteredLogcat`]）。
///
/// 只带正文与字段，不带时间戳与级别前缀 —— logcat 每行自己会打时间、优先级与 tag，
/// 文件里那份才是完整的。
fn logcat_layer() -> Option<BoxedLayer> {
    Some(Box::new(Logcat) as BoxedLayer)
}

struct Logcat;

impl<S: Subscriber> Layer<S> for Logcat {
    fn on_event(&self, event: &tracing::Event<'_>, _cx: Context<'_, S>) {
        let meta = event.metadata();
        let mut text = String::new();
        event.record(&mut IntoText(&mut text));
        // **不走 `log::log!`**：那个宏先按全局 `max_level` 拦一道，而全局那一档被压到
        // `Info`（好让依赖库的 trace/debug 连格式化都省掉）。folio 自己的 debug 要照进
        // logcat，所以这里直接造一条 record 交给 `log::logger()` —— 绕过全局那一道，
        // 但仍经过 [`FilteredLogcat`] 的 target 过滤（folio 那支按 `OWN_LEVEL` 放行）。
        // `format_args!` 先绑到 `let` 上：它的临时值要活到那一条 record 用完为止。
        let args = format_args!("{text}");
        let record = log::Record::builder()
            .level(log_level(meta.level()))
            .target(meta.target())
            .module_path(meta.module_path())
            .file(meta.file())
            .line(meta.line())
            .args(args)
            .build();
        log::logger().log(&record);
    }
}

/// 把一条事件拼成一句：正文 + 那些 `k = v` 的字段。
struct IntoText<'a>(&'a mut String);

impl Visit for IntoText<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if !self.0.is_empty() {
            self.0.push(' ');
        }
        // `tracing` 把格式化出来的正文存在一个叫 `message` 的字段里。
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        } else {
            let _ = write!(self.0, "{}={value:?}", field.name());
        }
    }
}

fn log_level(level: &tracing::Level) -> log::Level {
    match *level {
        tracing::Level::ERROR => log::Level::Error,
        tracing::Level::WARN => log::Level::Warn,
        tracing::Level::INFO => log::Level::Info,
        tracing::Level::DEBUG => log::Level::Debug,
        tracing::Level::TRACE => log::Level::Trace,
    }
}

/// 这台 Android 设备是不是墨水屏：EPD 探针 + 厂商 / 型号名单。
///
/// Android 没有公开的「墨水屏」判定口，判据是两条拼的：
///
/// - **探针**：主流墨水屏的内核都把 EPD 驱动挂在 `/sys/class/epd`，这一条不用维护；
/// - **名单**：[`super::classify_eink`] 认厂商与型号，名单那一头维护。
///
/// 读不到属性、探针不中，就按「不是」算：宁可让读者自己去设置里点一档水墨，也不在
/// LCD 手机上替他定成黑白。进程内只判一次（[`api_level`] 同款 OnceLock）。
pub(crate) fn is_eink_device() -> bool {
    static IS_EINK: OnceLock<bool> = OnceLock::new();
    *IS_EINK.get_or_init(|| {
        if std::path::Path::new("/sys/class/epd").exists() {
            return true;
        }
        let identity = [
            "ro.product.manufacturer",
            "ro.product.model",
            "ro.product.device",
        ]
        .into_iter()
        .filter_map(system_property)
        .collect::<Vec<_>>()
        .join(" ");
        super::classify_eink(&identity)
    })
}

/// 读者认得的设备名：`ro.product.model`（如 `MEIZU 20`）。
///
/// 不返回 `ro.product.device` / 序列号：前者是主板代号（`m86`），后者不是给界面看的。
/// 读不到就交 `None`，由调用方回落到「设备」这个通用名 —— 不拿 `device_id` 冒充。
pub(crate) fn device_name() -> Option<String> {
    system_property("ro.product.model")
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// 读一条系统属性；属性不存在或不是 UTF-8 回 `None`。
///
/// 与 [`api_level`] 同一条路（`__system_property_get` 自 API 1 就有，不引新符号），
/// 键是运行时给的所以过一遍 `CString`。
fn system_property(key: &str) -> Option<String> {
    let mut value = [0u8; libc::PROP_VALUE_MAX as usize];
    let key = std::ffi::CString::new(key).ok()?;
    let len = unsafe { libc::__system_property_get(key.as_ptr(), value.as_mut_ptr().cast()) };
    if len <= 0 {
        return None;
    }
    std::str::from_utf8(&value[..len as usize])
        .ok()
        .map(str::to_string)
}

// ── 网络监听（ConnectivityManager.NetworkCallback） ─────────────────────────

/// 装网络可用性回调（boot 前调一次，见 `android_main`）：Java 侧一条
/// `registerNetworkCallback`，转移经下面的 `nativeNetworkChange` 导出落进
/// `services::net_watch`。失败只写日志 —— 少了这条监听只是恢复网络后要手动同步。
pub(crate) fn register_network_watch() {
    use ::jni::objects::JValue;
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    match with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.GpuiSystemUi")?;
        env.call_static_method(
            &cls,
            ::jni::jni_str!("registerNetworkCallback"),
            ::jni::jni_sig!("(Landroid/app/Activity;)V"),
            &[JValue::Object(&act)],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
    }) {
        Ok(()) => tracing::debug!("register_network_watch: 已装上"),
        Err(err) => tracing::warn!("register_network_watch: {err}"),
    }
}

/// Java → Rust：网络可用性变化（每张网各报一次，去重在 Rust 那侧的状态机里）。
/// 与 `nativeMediaAction` 同一个形状。
///
/// # Safety
/// 只能由 JVM 在持有有效 JNIEnv 的线程上调用。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_dev_gpui_mobile_GpuiSystemUi_nativeNetworkChange(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    available: ::jni::sys::jboolean,
) {
    crate::ui::services::net_watch::deliver(available);
}

// ── 听书前台服务（FolioSpeechService） ──────────────────────────────────────

/// 听书开播 / 换句 / 暂停：把「在念什么」递给前台服务（`FolioSpeechService`）。
/// 服务没起过就借这一条起（`startForegroundService` 幂等），起过了就刷新会话与通知。
/// 副题截断在调用方（120 字），这里原样递。
pub(crate) fn speech_remote_show(playing: bool, title: &str, subtitle: &str) {
    use ::jni::objects::JValue;
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    match with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.FolioSpeechService")?;
        let title = env
            .new_string(title)
            .map_err(|_| "听书标题无法交给系统".to_string())?;
        let subtitle = env
            .new_string(subtitle)
            .map_err(|_| "听书副题无法交给系统".to_string())?;
        env.call_static_method(
            &cls,
            ::jni::jni_str!("start"),
            ::jni::jni_sig!("(Landroid/app/Activity;ZLjava/lang/String;Ljava/lang/String;)V"),
            &[
                JValue::Object(&act),
                JValue::Bool(playing),
                JValue::Object(&title),
                JValue::Object(&subtitle),
            ],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
    }) {
        Ok(()) => tracing::debug!("speech_remote_show: playing={playing} 已递给系统"),
        Err(err) => tracing::warn!("speech_remote_show: {err}"),
    }
}

/// 听书收摊：停掉前台服务、撤掉通知与会话。失败只写日志 —— 通知多挂一会儿不是崩。
pub(crate) fn speech_remote_hide() {
    use ::jni::objects::JValue;
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    match with_env(|env| {
        let act = activity(env)?;
        let cls = find_app_class(env, "dev.gpui.mobile.FolioSpeechService")?;
        env.call_static_method(
            &cls,
            ::jni::jni_str!("stop"),
            ::jni::jni_sig!("(Landroid/app/Activity;)V"),
            &[JValue::Object(&act)],
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
    }) {
        Ok(()) => tracing::debug!("speech_remote_hide: 已递给系统"),
        Err(err) => tracing::warn!("speech_remote_hide: {err}"),
    }
}

/// 通知运行时权限（API 33+）：没授过就在**后台线程**问一次 —— fork 的权限同步 API
/// 会等结果，在界面线程上等就是冻屏。授权前的首枚通知不显示（前台服务照跑、进程照
/// 保护，锁屏控制等授权后才有）。一个进程只问一次：读者拒绝的话，每句朗读前都弹窗
/// 就是骚扰。
pub(crate) fn request_notifications() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static REQUESTED: AtomicBool = AtomicBool::new(false);
    if REQUESTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let _ = std::thread::spawn(|| {
        use ::jni::objects::JValue;
        use gpui_mobile::android::jni::{activity, find_app_class, with_env};
        let result = with_env(|env| {
            let act = activity(env)?;
            let cls = find_app_class(env, "dev.gpui.mobile.GpuiPermissions")?;
            let permission = env
                .new_string("android.permission.POST_NOTIFICATIONS")
                .map_err(|_| "权限名无法交给系统".to_string())?;
            env.call_static_method(
                &cls,
                ::jni::jni_str!("requestPermission"),
                ::jni::jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)I"),
                &[JValue::Object(&act), JValue::Object(&permission)],
            )
            .and_then(|value| value.i())
            .map(|status| status as i64)
            .map_err(|err| err.to_string())
        });
        match result {
            Ok(status) => tracing::info!("request_notifications: 权限状态 {status}"),
            Err(err) => tracing::warn!("request_notifications: {err}"),
        }
    });
}

/// Java → Rust：通知 / 锁屏 / 耳机上的传输键（"play" / "pause" / "stop" / "next" /
/// "previous"）。JNI 按类名解析这个符号；命令排队进 `services::speech_remote`，外壳
/// 渲染帧取走。与 fork `jni.rs` 里 `nativeOnDeepLink` 同一个形状：原始指针进来、
/// `with_env` 包一层、字符串落队。
///
/// # Safety
/// 只能由 JVM 在持有有效 JNIEnv 的线程上调用，`action` 必须是合法的 jstring。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_dev_gpui_mobile_FolioSpeechService_nativeMediaAction(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    action: *mut std::ffi::c_void,
) {
    let action_raw = action as ::jni::sys::jobject;
    let _ = gpui_mobile::android::jni::with_env(|env| {
        let obj = unsafe { ::jni::objects::JObject::from_raw(env, action_raw) };
        let command = gpui_mobile::android::jni::get_string(env, &obj);
        // 字符串落地即放手：JObject 归 JNI 调用帧所有，不能活过这一段。
        drop(obj);
        crate::ui::services::speech_remote::deliver(&command);
        Ok(())
    });
}
