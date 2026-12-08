//! 本地/远端来源与暂存落地。持久来源描述和一次性 cache 路径分开。
//! 本地捕获复用取消、容量、稳定性检查及同流哈希；网络来源沿用 Transport 的 Sink。

use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use crate::error::Error;
use crate::error::IoResultExt as _;
use crate::error::Result;
use crate::infra::paths;
use crate::infra::task::StageCtx;
use crate::ingest::external_source::ExternalSourceAccess;
use crate::ingest::external_source::capture_external;
use crate::net::cloud::Drive;
use crate::net::remote::Method;
use crate::net::remote::Request;
use crate::net::remote::Sink;
use crate::net::remote::Transport;

use super::Candidate;
use super::ImportKind;
use super::Origin;
use super::Source;

/// 本地来源分块捕获到暂存；失败和取消只清理本次 create_new 拥有的半成品。
pub(crate) fn stage_local(
    candidate: &Candidate,
    staging_dir: &Path,
    ctx: &StageCtx,
) -> Result<PathBuf> {
    let Origin::Local(source_path) = &candidate.origin else {
        return Err(Error::Io {
            path: PathBuf::from(&candidate.name),
            source: "本地 stage 不该接到远端候选".to_string().into(),
        });
    };
    std::fs::create_dir_all(staging_dir).io_path(staging_dir)?;
    let dest = staging_dir.join(staged_name(&candidate.name));
    super::capture::copy_hash(source_path, &dest, ctx)?;
    Ok(dest)
}

/// 暂存区里的临时名：`.<建议名前 40 字>.<序号>.part`。
///
/// 带序号是因为同一份文件**可以从同一个来源同时来两次**（选择器里连点、监听攒批里同一
/// 路径出现两轮）。两个候选若写到同一个名字，后写的那一份会盖掉前一份的半成品，之后
/// 算出的哈希属于一份「混合过的」文件 —— 那是最坏的一种错，因为它看起来是成功的。
/// 建议名留在前面只为人看日志时认得出是哪一本；它对最终文件名没有任何影响。
pub(crate) fn staged_name(display_name: &str) -> String {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let cleaned: String = display_name
        .chars()
        .filter(|c| !paths::is_unsafe_name_char(*c))
        .take(40)
        .collect();
    let cleaned = cleaned.trim();
    let stem = if cleaned.is_empty() { "book" } else { cleaned };
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!(".{stem}.{n}.part")
}

/// 一批**现成的本地路径** —— 八种来源里六种最终都落成它：选择器交回的算
/// [`ImportKind::Picked`]，其余（清单勾选、传书、监听）由调用方带着自己的 [`ImportKind`] 进来。
///
/// 旧形状里那份 `Policy`（立场）现在整条不需要了：副本叫什么由内容哈希定，所以没有
/// 「重名怎么办」这一问；在不在库里由哈希判重定，所以没有「要不要跳过」这一问。
/// 来源之间剩下的唯一差别只有「日志里这是哪一类」。
pub struct PathsSource {
    links: std::collections::HashMap<PathBuf, crate::ingest::external_source::SourceLink>,
    paths: Vec<PathBuf>,
    kind: ImportKind,
    /// 这些路径是不是**用完即弃的临时副本**。
    ///
    /// 只有系统选择器会先把选中的文件拷进应用自己的 cache（Android 的
    /// `GpuiPathPicker`：`cache/gpui-import-<uuid>/<原名>`；iOS 的 sandbox copy 同理），
    /// 再把拷贝的路径交出来。导入读完之后这些路径就没人要了，Drop 时连那个只装它
    /// 一个文件的临时目录一起清掉。
    ///
    /// 扫描 / 传书 / 监听交的都是读者自己的文件；桌面选择器给的也是原文件 ——
    /// 那几路绝不能打开这个开关，删了就是数据事故。
    remove_on_drop: bool,
}

impl PathsSource {
    /// 选择器选的文件。路径指向读者自己的原件 —— 导入只拷贝，Drop 时不许删。
    pub fn picked(paths: Vec<PathBuf>) -> Self {
        Self {
            links: Default::default(),
            paths,
            kind: ImportKind::Picked,
            remove_on_drop: false,
        }
    }

    /// 选择器交回的是应用自己先拷好的临时副本：读完即弃，Drop 时把文件和那个
    /// `gpui-import-<uuid>` 空目录一起清掉。
    ///
    /// 判据由平台侧给（app 的 `ui::host::picked_files_are_temporary`），这里只记住结果；
    /// 扫描 / 传书 / 监听那几路仍走 [`Self::picked`] / [`Self::new`]。
    pub fn picked_temporary(paths: Vec<PathBuf>) -> Self {
        Self {
            links: Default::default(),
            paths,
            kind: ImportKind::Picked,
            remove_on_drop: true,
        }
    }

    /// 调用方直接给的一批路径，`kind` 说清这是谁交的（扫描 / 监听 / 传书各报各自的名）。
    pub fn new(paths: Vec<PathBuf>, kind: ImportKind) -> Self {
        Self {
            links: Default::default(),
            paths,
            kind,
            remove_on_drop: false,
        }
    }

    pub(crate) fn candidates_from(paths: &[PathBuf]) -> Vec<Candidate> {
        paths
            .iter()
            .filter_map(|path| {
                let name = path.file_name()?.to_string_lossy().into_owned();
                let size = std::fs::metadata(path).ok().map(|m| m.len());
                Some(Candidate {
                    origin: Origin::Local(path.clone()),
                    name,
                    size,
                })
            })
            .collect()
    }

    pub fn with_links(
        paths: Vec<PathBuf>,
        links: Vec<(PathBuf, crate::ingest::external_source::SourceLink)>,
        temporary: bool,
    ) -> Self {
        Self {
            paths,
            links: links.into_iter().collect(),
            kind: ImportKind::Picked,
            remove_on_drop: temporary,
        }
    }
}

impl Source for PathsSource {
    fn kind(&self) -> ImportKind {
        self.kind
    }

    fn candidates(&self, _book_dir: &Path, _ctx: &StageCtx) -> Result<Vec<Candidate>> {
        Ok(Self::candidates_from(&self.paths))
    }

    fn stage(&self, candidate: &Candidate, staging_dir: &Path, ctx: &StageCtx) -> Result<PathBuf> {
        stage_local(candidate, staging_dir, ctx)
    }

    fn stage_with_hash(
        &self,
        candidate: &Candidate,
        staging_dir: &Path,
        ctx: &StageCtx,
    ) -> Result<(PathBuf, Option<String>)> {
        let Origin::Local(path) = &candidate.origin else {
            return self.stage(candidate, staging_dir, ctx).map(|p| (p, None));
        };
        std::fs::create_dir_all(staging_dir).io_path(staging_dir)?;
        let dest = staging_dir.join(staged_name(&candidate.name));
        let hash = super::capture::copy_hash(path, &dest, ctx)?;
        Ok((dest, Some(hash)))
    }

    fn persistent_local(&self, candidate: &Candidate) -> Option<PathBuf> {
        if self.remove_on_drop
            || !matches!(
                self.kind,
                ImportKind::Picked | ImportKind::Paths | ImportKind::Scan | ImportKind::Watch
            )
        {
            return None;
        }
        match &candidate.origin {
            Origin::Local(path) => Some(path.clone()),
            _ => None,
        }
    }

    fn source_link(
        &self,
        candidate: &Candidate,
    ) -> Option<crate::ingest::external_source::SourceLink> {
        if let Origin::Local(path) = &candidate.origin
            && let Some(link) = self.links.get(path)
        {
            return Some(link.clone());
        }
        self.persistent_local(candidate)
            .map(|path| crate::ingest::external_source::SourceLink {
                kind: "local".into(),
                locator: path.to_string_lossy().into_owned(),
            })
    }
}

impl Drop for PathsSource {
    fn drop(&mut self) {
        if !self.remove_on_drop {
            return;
        }
        for path in &self.paths {
            remove_temporary(path);
        }
    }
}

/// 删掉一份选择器临时副本，再尽力删掉它那个只装这一份的空目录。
///
/// 父目录用 `remove_dir` 而不是 `remove_dir_all`：正常形状下它是 `gpui-import-<uuid>`，
/// 删完文件就空了；万一哪天路径形状变了，这也不会递归带走别的文件。删除只记
/// debug：释放缓存是自愈动作，不值得为它刷警告，而 `NotFound` 更是预期内的重复清理。
fn remove_temporary(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        Err(err) => {
            tracing::debug!("import: 临时副本 {} 没清掉：{err}", path.display());
            return;
        }
    }
    if let Some(parent) = path.parent()
        && let Err(err) = std::fs::remove_dir(parent)
        && !matches!(
            err.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
        )
    {
        tracing::debug!("import: 临时目录 {} 没清掉：{err}", parent.display());
    }
}

/// 下载的落盘策略：先写**临时名**，下完（`finish`）改名成正式副本；任何一半途
/// 而废（`abort`）都把临时文件清掉 —— 临时文件要么变成正式文件，要么消失，
/// 不会留下第三种状态（与 [`Transport::download`] 的契约是同一句话）。
struct FileSink {
    dest: PathBuf,
    partial: PathBuf,
    file: Option<std::fs::File>,
}

impl FileSink {
    /// 在 `dest` 旁边开一个 `.{文件名}.part`。同目录保证 `rename` 是原子的。
    fn start(dest: PathBuf) -> Result<Self> {
        let mut partial = dest.clone();
        let name = dest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        partial.set_file_name(format!(".{name}.part"));
        let file = std::fs::File::create(&partial).io_path(&partial)?;
        Ok(Self {
            dest,
            partial,
            file: Some(file),
        })
    }
}

impl Sink for FileSink {
    fn write(&mut self, chunk: &[u8]) -> std::io::Result<()> {
        use std::io::Write as _;
        self.file
            .as_mut()
            .expect("finish/abort 之后不该再写")
            .write_all(chunk)
    }

    fn finish(&mut self) -> std::io::Result<()> {
        let file = self.file.take();
        if let Some(file) = file {
            file.sync_all()?;
        }
        std::fs::rename(&self.partial, &self.dest)
    }

    fn abort(&mut self) {
        self.file.take(); // 关掉句柄，删除才有意义
        let _ = std::fs::remove_file(&self.partial);
    }
}

/// 从一条 URL 取「这本书该叫什么」：路径末段、百分号解码、换掉文件系统
/// 不认的字符。查询串与锚点不算名字的一部分（签名直链的末段通常还是书名）。
/// 什么都剩不下就给一个带时间戳的占位名 —— 解析失败时错误里至少有它。
pub(crate) fn url_name(url: &str) -> String {
    // 剥掉 scheme:// 与 authority（到第一个 / 为止），末段才是路径里的东西；
    // 查询串与锚点不算名字。剥不出路径（URL 就是个裸域名）→ 占位名。
    let after_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let after_authority = after_scheme
        .split_once('/')
        .map(|(_, rest)| rest)
        .unwrap_or("");
    let path = after_authority
        .split(['?', '#'])
        .next()
        .unwrap_or(after_authority);
    let last = path
        .rsplit('/')
        .find(|segment| !segment.is_empty())
        .unwrap_or_default();
    let decoded = percent_decode(last);
    let cleaned: String = decoded
        .chars()
        .map(|c| {
            if paths::is_unsafe_name_char(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().to_string();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        format!("download-{}", now_secs())
    } else {
        trimmed
    }
}

/// 最小百分号解码：`%XX` 解回字节，其余原样。解码失败（半个 `%`）原样保留 ——
/// 名字是给人看的，不是给文件系统解析的。
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        // 凑不齐 `%` 后面那两个字节就当没有解码这回事（下面那片原样推出去）。
        if bytes[i] == b'%' && i + 3 <= bytes.len() {
            let hex = &bytes[i + 1..i + 3];
            if let Ok(byte) = u8::from_str_radix(&String::from_utf8_lossy(hex), 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 一条网络直链：粘贴一个 http(s) 地址，下载、落成副本、照常解析入库。
///
/// `stage` 是流式的：响应体按块交给 [`FileSink`]，取消在块与块之间生效 ——
/// 半截的下载留不下半个文件。名字取自 URL 末段（见 [`url_name`]）；
/// 签名直链（`?token=…`）不在查询串里找名字，所以末段通常还是书名。
pub struct UrlSource {
    url: String,
    transport: Arc<dyn Transport>,
    headers: Vec<(String, String)>,
}

impl UrlSource {
    pub fn new(url: String, transport: Arc<dyn Transport>) -> Self {
        Self {
            url,
            transport,
            headers: Vec::new(),
        }
    }

    /// 带请求头（OPDS 书源常要求 Basic 认证）。头只活在这个源对象里，不写进
    /// `Origin` / 日志 —— 下载结束或取消时随对象一起丢。
    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.headers = headers;
        self
    }
}

impl Source for UrlSource {
    fn kind(&self) -> ImportKind {
        ImportKind::Url
    }

    fn candidates(&self, _book_dir: &Path, ctx: &StageCtx) -> Result<Vec<Candidate>> {
        let name = url_name(&self.url);
        tracing::debug!(
            "import: URL 候选 {name} ← {}",
            crate::net::remote::strip_query(&self.url)
        );
        ctx.message(format!("下载《{name}》"));
        Ok(vec![Candidate {
            origin: Origin::Remote {
                url: self.url.clone(),
                path: self.url.clone(),
                size: None,
            },
            name,
            size: None,
        }])
    }

    fn stage(&self, candidate: &Candidate, staging_dir: &Path, ctx: &StageCtx) -> Result<PathBuf> {
        let Origin::Remote { url, .. } = &candidate.origin else {
            return Err(Error::Io {
                path: PathBuf::from(&candidate.name),
                source: "URL 候选不该是本地出处".to_string().into(),
            });
        };
        std::fs::create_dir_all(staging_dir).io_path(staging_dir)?;
        // 下载也只有一个去处：暂存区。`FileSink` 在那里面写 `.{名}.part`、下完改名成
        // 暂存区里的这一份，再由管线第 5 步 rename 进根 —— 全程书库根看不到半成品。
        let dest = staging_dir.join(staged_name(&candidate.name));
        let mut sink = FileSink::start(dest.clone())?;
        let mut req = Request::new(Method::Get, url.clone());
        for (name, value) in &self.headers {
            req = req.header(name.clone(), value.clone());
        }
        let total = self.transport.download(req, &mut sink, ctx.cancel())?;
        ctx.bytes(total, Some(total), &candidate.name);
        Ok(dest)
    }
}

/// 浏览界面上勾下的一个网盘条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudItem {
    /// 网盘内路径（[`crate::net::cloud::Drive`] 的 `path` 语义）。
    pub path: String,
    /// 建议名：就是列表里显示的那一行。扩展名只是判定层的线索，
    /// 最终文件名由内容哈希决定。
    pub name: String,
    pub size: Option<u64>,
}

/// 从网盘勾的几本书：候选在浏览界面上就定死了（勾了哪些），`stage` 把每一本经
/// [`Drive`] 流式下载进暂存区 —— 与 [`UrlSource`] 同一条落盘策略（[`FileSink`]：
/// `.part` 起步、下完改名、半途清场），取消也在块与块之间生效。
///
/// `drive` 是**为这一批现造的**（凭据与传输都定死在里面），随源对象一起 Drop ——
/// 网盘凭据不该比一次下载活得更久。
pub struct CloudSource {
    drive: Box<dyn Drive>,
    items: Vec<CloudItem>,
}

impl CloudSource {
    pub fn new(drive: Box<dyn Drive>, items: Vec<CloudItem>) -> Self {
        Self { drive, items }
    }
}

impl Source for CloudSource {
    fn kind(&self) -> ImportKind {
        ImportKind::Cloud
    }

    fn candidates(&self, _book_dir: &Path, ctx: &StageCtx) -> Result<Vec<Candidate>> {
        let label = self.drive.label();
        let candidates: Vec<Candidate> = self
            .items
            .iter()
            .map(|item| {
                tracing::debug!("import: 网盘候选 {} ← {label}:{}", item.name, item.path);
                Candidate {
                    origin: Origin::Cloud {
                        drive: label,
                        path: item.path.clone(),
                        size: item.size,
                    },
                    name: item.name.clone(),
                    size: item.size,
                }
            })
            .collect();
        // label 是给日志与出处用的 ASCII 名，不拼进给读者看的那行字。
        ctx.message(format!("准备取 {} 本", candidates.len()));
        Ok(candidates)
    }

    fn stage(&self, candidate: &Candidate, staging_dir: &Path, ctx: &StageCtx) -> Result<PathBuf> {
        let Origin::Cloud { path, .. } = &candidate.origin else {
            return Err(Error::Io {
                path: PathBuf::from(&candidate.name),
                source: "网盘候选不该是本地出处".to_string().into(),
            });
        };
        std::fs::create_dir_all(staging_dir).io_path(staging_dir)?;
        let dest = staging_dir.join(staged_name(&candidate.name));
        let mut sink = FileSink::start(dest.clone())?;
        let total = self.drive.download(path, &mut sink, ctx.cancel())?;
        ctx.bytes(total, Some(total), &candidate.name);
        Ok(dest)
    }
}

/// 平台文档提供方交来的一条文档：定位串、建议名、大小。
#[derive(Debug, Clone)]
pub struct DocumentRef {
    /// 平台来源定位串（Android SAF 的 `content://…`）。解读归平台的
    /// [`ExternalSourceAccess`]。
    pub locator: String,
    /// 建议名：提供方报的 display_name，取不到时调用方给个中性名。
    pub name: String,
    pub size: Option<u64>,
    /// 持久授权拿到了没有。拿不到时 [`Source::source_link`] 不发 link，导入按
    /// 一次性输入收档——字节照样进暂存区，不回退预拷贝。
    pub linked: bool,
}

/// 一批**平台文档**（Android SAF）：选择器交回 URI、intent 送进 URI，两路共用。
///
/// 与本地路径那族的本质差别是**没有可以预拷的文件**——字节只在提供方手里。所以
/// [`Source::stage_with_hash`] 直接经 [`capture_external`] 流式写进暂存区：SHA-256
/// 同趟算，前后元数据核验、取消、8 GiB 上限全部继承那份契约。原先「选择器先拷进
/// cache、管线再拷进暂存区」的那一遍重复 IO 就是从这里省掉的。
pub struct DocumentsSource {
    docs: Vec<DocumentRef>,
    access: Arc<dyn ExternalSourceAccess>,
    kind: ImportKind,
}

impl DocumentsSource {
    /// 一批文档。选择器与 intent 两路都按 [`ImportKind::Picked`] 报；授权成败由
    /// [`DocumentRef::linked`] 随条目带着，这里不再区分。
    pub fn new(docs: Vec<DocumentRef>, access: Arc<dyn ExternalSourceAccess>) -> Self {
        Self {
            docs,
            access,
            kind: ImportKind::Picked,
        }
    }
}

impl Source for DocumentsSource {
    fn kind(&self) -> ImportKind {
        self.kind
    }

    fn candidates(&self, _book_dir: &Path, _ctx: &StageCtx) -> Result<Vec<Candidate>> {
        Ok(self
            .docs
            .iter()
            .map(|doc| Candidate {
                origin: Origin::External {
                    locator: doc.locator.clone(),
                },
                name: doc.name.clone(),
                size: doc.size,
            })
            .collect())
    }

    fn stage(&self, candidate: &Candidate, staging_dir: &Path, ctx: &StageCtx) -> Result<PathBuf> {
        self.stage_with_hash(candidate, staging_dir, ctx)
            .map(|(path, _)| path)
    }

    fn stage_with_hash(
        &self,
        candidate: &Candidate,
        staging_dir: &Path,
        ctx: &StageCtx,
    ) -> Result<(PathBuf, Option<String>)> {
        let Origin::External { locator } = &candidate.origin else {
            return Err(Error::Io {
                path: PathBuf::from(&candidate.name),
                source: "文档候选不该是本地出处".to_string().into(),
            });
        };
        let staged = capture_external(self.access.as_ref(), locator, staging_dir, ctx)?;
        let (path, hash) = staged.hand_off();
        Ok((path, Some(hash)))
    }

    fn persistent_local(&self, _candidate: &Candidate) -> Option<PathBuf> {
        // 平台文档没有本地原件；持久授权的成败在 link 里，不在路径上。
        None
    }

    fn source_link(
        &self,
        candidate: &Candidate,
    ) -> Option<crate::ingest::external_source::SourceLink> {
        let Origin::External { locator } = &candidate.origin else {
            return None;
        };
        self.docs
            .iter()
            .find(|doc| &doc.locator == locator)
            .filter(|doc| doc.linked)
            .map(|doc| crate::ingest::external_source::SourceLink {
                kind: "android-document".into(),
                locator: doc.locator.clone(),
            })
    }
}

#[cfg(test)]
mod documents_tests {
    use super::DocumentRef;
    use super::DocumentsSource;
    use super::{Origin, Source};
    use crate::infra::task::StageCtx;
    use crate::ingest::external_source::{ExternalSourceAccess, SourceMetadata};
    use std::io::{Cursor, Read};
    use std::sync::Arc;

    /// 内存里的一台「文档提供方」，形状照 external_source 的测试件。
    struct FakeAccess {
        bytes: &'static [u8],
        name: &'static str,
    }
    impl ExternalSourceAccess for FakeAccess {
        fn metadata(&self, _: &str) -> std::io::Result<SourceMetadata> {
            Ok(SourceMetadata {
                size: Some(self.bytes.len() as u64),
                modified: None,
                display_name: self.name.into(),
            })
        }
        fn open(&self, _: &str) -> std::io::Result<Box<dyn Read + Send>> {
            Ok(Box::new(Cursor::new(self.bytes.to_vec())))
        }
    }

    #[test]
    fn documents_stage_streams_into_staging_and_links_only_authorized_ones() {
        use sha2::{Digest as _, Sha256};
        let access = Arc::new(FakeAccess {
            bytes: b"fake book bytes",
            name: "书.epub",
        });
        let source = DocumentsSource::new(
            vec![
                DocumentRef {
                    locator: "content://provider/1".into(),
                    name: "书.epub".into(),
                    size: Some(15),
                    linked: true,
                },
                DocumentRef {
                    locator: "content://provider/2".into(),
                    name: "一次性.pdf".into(),
                    size: None,
                    linked: false,
                },
            ],
            access,
        );
        let staging = tempfile::tempdir().unwrap();
        let ctx = StageCtx::detached();
        let candidates = source.candidates(staging.path(), &ctx).unwrap();
        assert_eq!(candidates.len(), 2);
        assert!(matches!(
            candidates[0].origin,
            Origin::External { ref locator } if locator == "content://provider/1"
        ));

        let (path, hash) = source
            .stage_with_hash(&candidates[0], staging.path(), &ctx)
            .unwrap();
        assert_eq!(path.parent(), Some(staging.path()), "字节必须落在暂存区里");
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes, b"fake book bytes", "流式捕获应当一字不差");
        let mut expected = Sha256::new();
        expected.update(b"fake book bytes");
        assert_eq!(
            hash.as_deref(),
            Some(
                expected
                    .finalize()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
                    .as_str()
            ),
            "哈希应当是同一趟算出的那份"
        );
        assert!(
            source.source_link(&candidates[0]).is_some(),
            "有授权的条目要发 link"
        );
        assert_eq!(
            source.source_link(&candidates[0]).unwrap().kind,
            "android-document"
        );

        // 没拿到持久授权的那条照常捕获（字节进暂存区），只是不发 link。
        let (second, second_hash) = source
            .stage_with_hash(&candidates[1], staging.path(), &ctx)
            .unwrap();
        assert!(second.is_file());
        assert_eq!(second_hash, hash, "同字节同哈希");
        assert!(source.source_link(&candidates[1]).is_none());
        assert!(source.persistent_local(&candidates[0]).is_none());
    }
}
