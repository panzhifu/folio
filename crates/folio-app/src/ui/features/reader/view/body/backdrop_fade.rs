//! 固定底图换章接续时「旧章底图滑走」那一层。
//!
//! 旧图整张画在整窗、按 `top` 随手指位移（往下滚时 top 为负、往上滑出屏幕），
//! 新章底图从下方接上 —— 像两张纸上下接续，不淡入淡出。单独成文件只为让
//! `reflowable` 那趟渲染专注几何与装配，不背装饰层细节。
//!
//! `href` 是容器绝对路径，按哪一章的图片索引问都是同一张，所以旧章的图片
//! 层可以直接拿当前章的 `ChapterImages` 折格子。

use gpui_kit::{AnyElement, App, Entity, EntityId};

use crate::ui::features::reader::model::chapter_layout::Document;
use crate::ui::features::reader::model::image_atlas::ImageAtlas;
use crate::ui::features::reader::view::scene::backdrop_decor;

use super::art::scroll_pictures;
use super::decor::decoration_child;

/// 把旧章底图画到整窗、`top` 由调用方随滚动给，追加到 `backdrops`。
pub(super) fn paint_old_backdrop(
    pictures: &[folio_core::layout::DecorPicture],
    top: f32,
    width: f32,
    height: f32,
    doc: &Document,
    atlas: &Entity<ImageAtlas>,
    view: EntityId,
    backdrops: &mut Vec<AnyElement>,
    cx: &mut App,
) {
    let pictures = scroll_pictures(pictures, width, height, doc.images());
    if let Some(decor) = backdrop_decor(&pictures, 0.0, top, width, height, doc.images()) {
        backdrops.extend(decoration_child(decor, atlas, view, cx));
    }
}
