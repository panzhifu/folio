//! 增量排版的缓存与键：块级的 `BlockCache`，以及给块键用的子树样式哈希。
//!
//! 从 `layout` 主模块切出来只为了一个文件能一次读完；跨文件的条目用
//! `pub(super)`，即**只对 `layout` 内部开放**，不属于对外公开面。
//!
//! 缓存的**失效键**不在这里定义，在 [`LayoutKey`](super::LayoutKey)：多级键必然漂，
//! 所以只有一把。

use std::collections::{HashMap, VecDeque};

use super::collect::DEFAULT_STYLE;
use super::geometry::{BlockBox, LineBox};
use folio_format::css::computed::StyledDom;
use folio_format::dom::{Dom, NodeId};

/// 块级排版缓存的键：**块节点 + 该块子树的样式哈希 + 宽度**。
///
/// 子树样式哈希（[`subtree_style_hash`]）让「改一个块的样式」只改它自己的哈希，
/// 从而只失效那一个块（它的祖先虽然哈希也变了，但祖先重排时会逐个问子节点，
/// 没变的子节点照样命中）。宽度按位存，因为 `f32` 不能当 `HashMap` 键。
///
/// 键里**不含 DOM 内容、字体表与度量口径** —— 那三样是**整张缓存的复用范围**，
/// 由 [`BlockCache::context_rev`] 一次守住：它们任一变了，样式哈希没变也不能留下
/// （旧 `NodeId` 命中新 DOM 会排错章，旧字体表算出的宽度会与新字体对不上）。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct BlockKey {
    pub(super) node: NodeId,
    pub(super) style_hash: u64,
    pub(super) width: u32,
    /// 包含块宽（`layout::collect::block` 的那个 `basis`），按位存。
    ///
    /// 眼下 `(style_hash, width)` 其实**已经**唯一决定 `basis`：块的 `width` 就是
    /// `basis − 自己的边距`，边距是百分比也好是 px 也好，都折自同一个 `basis`，反解
    /// 只有一个正数解。留这一格是因为那条等式随时会断 —— 排版层一旦接块级 `width`
    /// （`value::edge_px` 的注释里已经预告过），同一个 `width` 就能配着不同的父容器宽
    /// 出现，而 `padding` / `text-indent` 的百分比恰恰折自后者。
    pub(super) basis: u32,
    /// 包含块的高（`layout::collect::block` 的那个 `cb_h`），按位存，`None` = 父块没明确
    /// 写过 `height`，这一块的百分比高整族按 `auto`。
    ///
    /// 与上面 `basis` 同一类理由：`height: 50%` 折出来是多少**只**由这一格决定，同一块
    /// 换一个父块就会换高，键里少了它就是「命中了一份用错基准的排版」。留 `Option` 而不是
    /// 直接存位，是因为 `Some(0.0)` 与 `None` 是两件事（`.container { height: 0 }` 真写 0）。
    pub(super) cb_h: Option<u32>,
    /// 旁边站着哪些浮动盒 —— `layout::collect::Ctx::float_key` 按**相对这一块的偏移**
    /// 折出来的一个数。
    ///
    /// 没有浮动盒时恒为 `0`：正文那几百万块照旧跨位置复用，一格都不多付。有浮动盒时
    /// 必须把它们折进键 —— 一块让开多少宽取决于旁边站着多大的图，而这块缓存原本的
    /// 成立条件是「同一块在任何容器旁边都长一样」。折相对偏移而不是绝对坐标，整块
    /// 搬到别的 `(x, y)` 上仍是同一个键，两栏对开靠的就是这一点。
    pub(super) floats: u64,
    /// 父块 children() 已为这一块付过的「折叠后上边距」（bit 存）。`None` = 不可折叠的首子。
    /// 不同的已付间距会让首孙行的位置相对块盒不同，所以按值分键而非只按 bool。
    pub(super) first_child_top: Option<u32>,
}

/// 浮动盒相对这一块落点的键：与平移无关，块搬到别处照样命中（两栏对开靠这一点）。
pub(super) fn float_key(floats: &[crate::collect::PlacedFloat], x: f32, y: f32) -> u64 {
    if floats.is_empty() {
        return 0;
    }
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for f in floats {
        super::key::quantize_px(f.x - x).hash(&mut h);
        super::key::quantize_px(f.y - y).hash(&mut h);
        super::key::quantize_px(f.width).hash(&mut h);
        super::key::quantize_px(f.height).hash(&mut h);
        f.right.hash(&mut h);
    }
    h.finish()
}

/// 一块排好后的产物，坐标**相对该块边框盒左上角**（复用时要平移到新位置）。
///
/// `lines` 的区间在 `blocks` 里是相对上面这张 `lines` 表的（0 起）—— 复用时要整体
/// 加上落点偏移，`blocks` 的 `lines` 区间再平移到 `Layout::lines` 里。
///
/// `floats` 是这一块**摆出去**的浮动盒（CSS 里它们会活着影响后面的兄弟行带）。
/// 缓存命中时 `children()` 那一趟不跑，浮动表就没人填 —— 所以把它一起存、一起搬回，
/// 不然一块浮动的插图在滚回来之后就消失了，后面的字不再绕它。
pub(super) struct CachedBlock {
    pub(super) lines: Vec<LineBox>,
    pub(super) blocks: Vec<BlockBox>,
    pub(super) height: f32,
    pub(super) floats: Vec<crate::collect::PlacedFloat>,
    /// 这一块子树收起来的绝对盒：命中时 `children()` 不跑，得和浮动一样搬回来。
    pub(super) absolutes: Vec<crate::collect::absolutes::AbsAnchor>,
}

/// 块级排版缓存。对应 KOReader 的 `_renderedBlockCache`。
///
/// 批注高亮（改一个块的样式）就是它的主场：只有某些块的样式变了，就只重排那些块。
///
/// **默认不限容量**（换章时 [`clear`](Self::clear) 整清，所以上限就是一章的块数）。
/// 这里刻意不照搬 KOReader 的「256 条 LRU」：一次整章重排是**顺序扫过所有块**，只要
/// 容量小于块数，LRU 就会在下一趟把每块都淘汰掉 —— 命中率归零（实测 600 段落一章
/// 全未命中）。想限容量用 [`with_capacity`](Self::with_capacity)，那时才启用 LRU。
pub struct BlockCache {
    entries: HashMap<BlockKey, CachedBlock>,
    /// LRU 顺序，最近用过的在末尾。只在**限容量**时维护（不限容量时永不淘汰）。
    order: VecDeque<BlockKey>,
    /// `None` = 不限容量。
    cap: Option<usize>,
    /// 这份缓存是为哪个**复用范围**建的（[`LayoutKey::context_rev`](super::LayoutKey::context_rev)）；对不上就整清。
    /// 复用范围 = 章文本 + 图片索引 + 字体集 + 度量版本，见 [`BlockKey`] 的说明。
    context: Option<u64>,
    /// 命中 / 未命中次数，测试与基准用来核对「只重排了一块」。
    pub hits: u64,
    pub misses: u64,
}

impl BlockCache {
    /// 不限容量（推荐）：上限是一章的块数，换章时整清。
    pub fn new() -> Self {
        Self::with_capacity_opt(None)
    }

    /// 限容量（LRU 淘汰）。**注意**：容量小于一章块数时，整章顺序重排会来回淘汰、
    /// 命中率归零，所以只在「工作集确实小」时用。
    pub fn with_capacity(cap: usize) -> Self {
        Self::with_capacity_opt(Some(cap.max(1)))
    }

    fn with_capacity_opt(cap: Option<usize>) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            cap,
            context: None,
            hits: 0,
            misses: 0,
        }
    }

    /// 整清（换章 / 改 DOM 时调用）。命中计数保留，方便跨轮观察。
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.context = None;
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 已拥有的块/行缓冲估算，不含 allocator、共享样式或 GPU 资源。
    pub fn estimated_bytes(&self) -> usize {
        self.entries
            .values()
            .map(|entry| {
                entry.blocks.capacity() * std::mem::size_of::<BlockBox>()
                    + entry
                        .blocks
                        .iter()
                        .map(|block| block.text.capacity())
                        .sum::<usize>()
                    + entry.lines.capacity() * std::mem::size_of::<LineBox>()
                    + entry
                        .lines
                        .iter()
                        .map(|line| {
                            line.fragments.capacity() * std::mem::size_of::<crate::LineFragment>()
                        })
                        .sum::<usize>()
                    + entry.floats.capacity() * std::mem::size_of::<crate::collect::PlacedFloat>()
            })
            .sum()
    }

    /// 释放可再生产物及其容器容量，保留命中统计。
    pub fn release_memory(&mut self) {
        self.entries = HashMap::new();
        self.order = VecDeque::new();
        self.context = None;
    }

    /// 复用范围变了就整清。返回是否有过清理。
    ///
    /// 传 [`LayoutKey::context_rev`]，不要传 `dom_hash`：后者只盖住章文本那一格，
    /// 字体表或度量口径变了它看不出来，而那些变化下留下的块是按旧口径算的宽度。
    pub(super) fn sync_context(&mut self, context_rev: u64) -> bool {
        if self.context != Some(context_rev) {
            self.entries.clear();
            self.order.clear();
            self.context = Some(context_rev);
            true
        } else {
            false
        }
    }

    fn touch(&mut self, key: &BlockKey) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(*key);
    }

    /// 取一块（克隆一份给调用方）；限容量时顺带把它挪到 LRU 末尾。
    pub(super) fn get(&mut self, key: &BlockKey) -> Option<CachedBlock> {
        let out = self.entries.get(key).map(|entry| CachedBlock {
            lines: entry.lines.clone(),
            blocks: entry.blocks.clone(),
            height: entry.height,
            floats: entry.floats.clone(),
            absolutes: entry.absolutes.clone(),
        })?;
        if self.cap.is_some() {
            self.touch(key);
        }
        Some(out)
    }

    /// 存一块；限容量且超上限时从 LRU 头部淘汰。
    pub(super) fn put(&mut self, key: BlockKey, block: CachedBlock) {
        let fresh = self.entries.insert(key, block).is_none();
        let Some(cap) = self.cap else {
            return; // 不限容量：不维护 LRU，也不淘汰
        };
        if fresh {
            self.touch(&key);
        }
        while self.entries.len() > cap {
            match self.order.pop_front() {
                Some(old) => {
                    self.entries.remove(&old);
                }
                None => break,
            }
        }
    }
}

impl Default for BlockCache {
    fn default() -> Self {
        Self::new()
    }
}

/// 每个节点「自己 + 整棵子树」的样式哈希，供 [`BlockCache`] 做键。
///
/// 后序聚合：`h(node) = hash(own_style(node), h(child₁), h(child₂), …)`。用显式栈做后序，
/// 不依赖「子节点下标一定大于父节点」这种隐含假设（折叠/注入会不会破坏它不好保证）。
/// 一次 `layout_with_blocks` 算一遍，约等于多遍历一次 DOM —— 相对整章排版可忽略。
pub(super) fn subtree_style_hash(dom: &Dom, styles: &StyledDom) -> Vec<u64> {
    use std::hash::{Hash, Hasher};
    let mut preorder: Vec<NodeId> = Vec::with_capacity(dom.nodes.len());
    let mut stack = vec![dom.document];
    while let Some(node) = stack.pop() {
        preorder.push(node);
        for &child in &dom.get(node).children {
            stack.push(child);
        }
    }
    let mut out = vec![0u64; dom.nodes.len()];
    // 前序的**逆序**是一个合法后序：任一节点的子树在逆序里都排在它自己前面。
    for &node in preorder.iter().rev() {
        let mut hasher = std::hash::DefaultHasher::new();
        styles.get(node).unwrap_or(&DEFAULT_STYLE).hash(&mut hasher);
        for &child in &dom.get(node).children {
            out[child as usize].hash(&mut hasher);
        }
        out[node as usize] = hasher.finish();
    }
    out
}
