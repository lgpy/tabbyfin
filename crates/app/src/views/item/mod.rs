//! Detail page for a movie, series, season or episode, and for collections and playlists.
//! (Being ported; see git history for the egui version. The data fetch and the shuffle are
//! already framework-free and moved over unchanged.)

pub mod prefetch;

use jellyfin::Client;
use jellyfin::models::{BaseItemDto, ItemField, ItemSortBy};
use jellyfin::ItemsQuery;
use rune::{Cx, El};

use crate::app::State;
use crate::views::{Page, placeholder};

/// What an item page loads to draw: the item itself. (The full load — children, seasons,
/// shelves — returns with the page's port.)
pub struct ItemData {
    pub item: BaseItemDto,
}

/// Loads an item's page data. The stub until the page is ported.
pub async fn load(client: Client, item_id: String) -> jellyfin::Result<ItemData> {
    let query = ItemsQuery {
        ids: vec![item_id],
        ..Default::default()
    };
    let item = client.items(&query).await?.items.into_iter().next();
    match item {
        Some(item) => Ok(ItemData { item }),
        None => Err(jellyfin::Error::NotFound),
    }
}

/// Fisher-Yates with a random seed (uuid's v4 is the randomness the app already has).
pub fn shuffle<T>(items: &mut [T]) {
    let mut state = uuid::Uuid::new_v4().as_u128() as u64 | 1;
    for i in (1..items.len()).rev() {
        // xorshift64
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        items.swap(i, (state % (i as u64 + 1)) as usize);
    }
}

/// A collection's movies (and shows) by release date, as its page lists them. Playback's
/// previous and next movie follow the same order.
pub async fn collection_items(
    client: &Client,
    collection_id: &str,
    fields: &[ItemField],
) -> jellyfin::Result<Vec<BaseItemDto>> {
    let query = ItemsQuery {
        parent_id: Some(collection_id.to_owned()),
        sort_by: vec![ItemSortBy::PremiereDate, ItemSortBy::SortName],
        fields: fields.to_vec(),
        ..Default::default()
    };
    Ok(client.items(&query).await?.items)
}

pub struct ItemPage {
    #[allow(dead_code)]
    id: String,
    name: String,
}

impl ItemPage {
    pub fn new(id: String, name: String) -> Self {
        Self { id, name }
    }
}

impl Page for ItemPage {
    fn title(&self) -> String {
        self.name.clone()
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        placeholder(s, cx, &self.name.clone())
    }
}
