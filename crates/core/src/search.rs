//! Search results grouped by kind: what each chip counts and which kinds the page shows.

use jellyfin::models::{BaseItemDto, BaseItemKind};

/// The kinds of result a search has, in the order of the kinds' chips.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SearchKind {
    #[default]
    All,
    /// Films and shows together.
    Titles,
    Episodes,
    People,
}

impl SearchKind {
    pub const ALL: [SearchKind; 4] = [
        SearchKind::All,
        SearchKind::Titles,
        SearchKind::Episodes,
        SearchKind::People,
    ];
    /// The result groups, without *All*.
    pub const GROUPS: [SearchKind; 3] = [SearchKind::Titles, SearchKind::Episodes, SearchKind::People];
}

/// What a search found: films, shows and episodes, and people.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub items: Vec<BaseItemDto>,
    pub people: Vec<BaseItemDto>,
}

impl Found {
    pub fn of(&self, kinds: &[BaseItemKind]) -> Vec<&BaseItemDto> {
        self.items.iter().filter(|item| kinds.contains(&item.kind)).collect()
    }

    /// The cards of a result group: films and shows together, episodes, or people.
    pub fn cards_of(&self, kind: SearchKind) -> Vec<&BaseItemDto> {
        match kind {
            SearchKind::Titles => self.of(&[BaseItemKind::Movie, BaseItemKind::Series]),
            SearchKind::Episodes => self.of(&[BaseItemKind::Episode]),
            SearchKind::People => self.people.iter().collect(),
            SearchKind::All => Vec::new(),
        }
    }

    /// How many results a kind's chip counts.
    pub fn count(&self, kind: SearchKind) -> usize {
        let titles = self.of(&[BaseItemKind::Movie, BaseItemKind::Series]).len();
        let episodes = self.of(&[BaseItemKind::Episode]).len();
        match kind {
            SearchKind::All => titles + episodes + self.people.len(),
            SearchKind::Titles => titles,
            SearchKind::Episodes => episodes,
            SearchKind::People => self.people.len(),
        }
    }

    /// A chosen kind a new answer has nothing of goes back to *All*, so the chips never leave
    /// the pane blank.
    pub fn settle(&self, chosen: SearchKind) -> SearchKind {
        settle(chosen, |kind| self.count(kind))
    }

    /// The result groups to draw for the chosen kind, in order, leaving out empty ones.
    pub fn groups(&self, chosen: SearchKind) -> Vec<SearchKind> {
        SearchKind::GROUPS
            .into_iter()
            .filter(|kind| (chosen == SearchKind::All || chosen == *kind) && self.count(*kind) > 0)
            .collect()
    }
}

/// A chosen kind a new answer has nothing of goes back to *All*.
pub fn settle(chosen: SearchKind, count: impl Fn(SearchKind) -> usize) -> SearchKind {
    if chosen != SearchKind::All && count(chosen) == 0 {
        SearchKind::All
    } else {
        chosen
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{BaseItemDto, BaseItemKind};

    use super::{Found, SearchKind};

    fn item(kind: BaseItemKind) -> BaseItemDto {
        BaseItemDto {
            kind,
            ..Default::default()
        }
    }

    fn found() -> Found {
        Found {
            items: vec![
                item(BaseItemKind::Movie),
                item(BaseItemKind::Series),
                item(BaseItemKind::Episode),
            ],
            people: vec![item(BaseItemKind::Person), item(BaseItemKind::Person)],
        }
    }

    #[test]
    fn the_kinds_count_what_they_hold() {
        let found = found();
        assert_eq!(found.count(SearchKind::All), 5);
        assert_eq!(found.count(SearchKind::Titles), 2);
        assert_eq!(found.count(SearchKind::Episodes), 1);
        assert_eq!(found.count(SearchKind::People), 2);
        assert_eq!(found.cards_of(SearchKind::Titles).len(), 2);
        assert_eq!(found.cards_of(SearchKind::Episodes).len(), 1);
        assert_eq!(found.cards_of(SearchKind::People).len(), 2);
    }

    #[test]
    fn a_chosen_kind_with_no_result_settles_on_all() {
        let found = Found {
            items: vec![item(BaseItemKind::Movie)],
            people: Vec::new(),
        };
        assert_eq!(found.settle(SearchKind::People), SearchKind::All);
        assert_eq!(found.settle(SearchKind::Titles), SearchKind::Titles);
        assert_eq!(found.settle(SearchKind::All), SearchKind::All);
        assert_eq!(found.groups(SearchKind::All), vec![SearchKind::Titles]);
        assert_eq!(found.groups(SearchKind::People), Vec::new());
        assert_eq!(found.groups(SearchKind::Titles), vec![SearchKind::Titles]);
    }

    #[test]
    fn groups_keep_their_order_and_leave_empty_kinds_out() {
        let found = found();
        assert_eq!(
            found.groups(SearchKind::All),
            vec![SearchKind::Titles, SearchKind::Episodes, SearchKind::People]
        );
        assert_eq!(found.groups(SearchKind::Episodes), vec![SearchKind::Episodes]);
    }
}
