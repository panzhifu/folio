//! Flex/Grid 的容器对齐与方向枚举，从 `computed.rs` 切出来守行数基线。

/// `flex-direction`：主轴方向（四档全收，`-reverse` 只反主轴）。它是**逻辑**方向：
/// `row` 沿行内轴，`column` 沿块轴，竖排由 [`WritingMode`] 投影成物理坐标。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FlexDirection {
    #[default]
    Row,
    RowReverse,
    Column,
    ColumnReverse,
}

impl FlexDirection {
    /// 主轴是否从终边往起边排。
    pub fn is_reverse(self) -> bool {
        matches!(self, Self::RowReverse | Self::ColumnReverse)
    }

    /// 主轴是否为横向（逻辑行内轴）。
    pub fn is_row(self) -> bool {
        matches!(self, Self::Row | Self::RowReverse)
    }
}

/// `flex-wrap`：主轴放不下时是否换行。`WrapReverse` 与 `Wrap` 同序装箱，交叉轴整叠反转。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FlexWrap {
    #[default]
    NoWrap,
    Wrap,
    WrapReverse,
}

/// `grid-auto-flow`：自动放置的方向与是否回填洞。初值 `row`（行主序，游标不回溯）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GridAutoFlow {
    #[default]
    Row,
    Column,
    RowDense,
    ColumnDense,
}

impl GridAutoFlow {
    /// 是否回填前面的洞；`dense` 档允许游标回溯。
    pub fn dense(self) -> bool {
        matches!(self, Self::RowDense | Self::ColumnDense)
    }

    /// 主轴是否为列；`column` 档先往下填再换列。
    pub fn column_major(self) -> bool {
        matches!(self, Self::Column | Self::ColumnDense)
    }
}

/// `justify-self`：grid 子项在自身格子里的**行内轴**对齐。初值 `auto` 按 stretch 处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum JustifySelf {
    #[default]
    Auto,
    Start,
    End,
    Center,
    Stretch,
}

/// `align-items`：子项在**交叉轴**上的对齐；`baseline` 对首行字形取基线，无字块用块高。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AlignItems {
    #[default]
    Stretch,
    Start,
    End,
    Center,
    Baseline,
}

/// `justify-content`：子项在**主轴**上的分布；`space-around` 首尾半缝，`space-evenly` 首尾整缝。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum JustifyContent {
    #[default]
    Start,
    End,
    Center,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

/// `align-content`：多行 Flex 容器在**交叉轴**上的行间分布；目前只在 row + wrap 的多行场景生效。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AlignContent {
    #[default]
    Stretch,
    Start,
    End,
    Center,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

/// Grid 命名线：模板里 `[name]` 声明的线名，与子项 `grid-column/row: name` 的起点名。
/// 线名表按线号存：`line_names[i]` 是第 `i+1` 条显式线上的所有名字，长度为轨道数 + 1。
/// 放在这里只为守 `computed.rs` 的行数基线；字段本身仍归 `ComputedStyle`。
#[derive(Debug, Clone, Default, PartialEq, Hash)]
pub struct GridNames {
    pub column_lines: std::sync::Arc<[Vec<String>]>,
    pub row_lines: std::sync::Arc<[Vec<String>]>,
    pub column_start_name: Option<String>,
    pub row_start_name: Option<String>,
    /// `grid-template-areas` 的区域矩形：名字 → (行start, 行end, 列start, 列end)，1-based，end 为后一条线。
    pub area_rects: std::sync::Arc<[(String, (u16, u16, u16, u16))]>,
}

/// `text-orientation`：竖排里字形朝哪。`Mixed` 初值（拉丁在竖排里按浏览器的
/// sideways 语义本应旋转，但 fork 早期没有字形旋转通道，一直降级成直立）；
/// `Upright` 所有字直立；`Sideways` 非竖排文字整体旋转 90°。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextOrientation {
    #[default]
    Mixed,
    Upright,
    Sideways,
}

impl TextOrientation {
    /// 解析 `mixed` / `upright` / `sideways`（大小写不敏感）。
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "mixed" => Self::Mixed,
            "upright" => Self::Upright,
            "sideways" => Self::Sideways,
            _ => return None,
        })
    }
}
