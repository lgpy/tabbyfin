//! What a view draws with: the look, the images, the signed-in services and the window's size.

use jellyfin::models::BaseItemDto;
use tabbyfin_core::item_menu;
use tabbyfin_engine::services::Services;

use crate::pictures::Pictures;
use crate::theme::Look;

#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub look: Look,
    pub pictures: &'a Pictures,
    pub services: &'a Services,
    /// Unwatched episodes hide their picture and summary.
    pub hide_spoilers: bool,
    /// The window, in points.
    pub width: f32,
    pub height: f32,
    /// Device pixels in a point.
    pub scale: f32,
    pub full_screen: bool,
}

impl Scene<'_> {
    pub fn hides(&self, item: &BaseItemDto) -> bool {
        self.hide_spoilers && item_menu::is_spoiler(item)
    }
}
