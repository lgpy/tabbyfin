//! The menu an item has wherever it's shown: playing it, its marks, playlists, the queue, its
//! download.

use jellyfin::models::BaseItemDto;

use crate::screens::State;
use crate::ui::Entry;

/// What can be done with `item`, for [`crate::ui::menu_anchor`] on its card and for the *More*
/// button of its page.
pub fn item_menu(item: &BaseItemDto) -> impl Fn(&State) -> Vec<Entry> + 'static {
    let _item = item.clone();
    |_| Vec::new()
}
