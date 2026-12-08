//! The library's genres and tags popover, hung from the toolbar's pill: a search box, the
//! filters chosen so far, and every genre and tag as a pill. A click on a pill includes its
//! value, a second excludes it, a third, or a right click, lets it go. Items with every
//! included genre and tag show (the two kinds must both match), and items with any excluded
//! value are left out, whatever else they have. Each click reloads the grid behind the popover
//! (the page's `apply_value_cycle`, reached through the `State` helpers below).
//!
//! With touch it opens as a sheet from the bottom ([`sheet`]), as every phone menu does.
//!
//! The popover's open state is its own ([`ValueFilters::is_open`]), kept by the page between
//! frames, as the egui popup memory was. The search box takes the keyboard while it's open on
//! a pointer: typing narrows the pills, Enter cycles the highlighted one (the field's submit).
//! Up and Down move the highlight through the pills while the field doesn't own the keyboard
//! (the touch sheet, whose box waits for a tap); while the box is focused they stay in the
//! box, a known approximation: Rune's capture stands aside for a focused field, so the page
//! never sees them. Esc closes it the same way (the pill toggles it again).

use rune::{Cx, El, Key, PointerPress, ScrollSpec, TextEdit, Tx, col, el, row};

use crate::app::State;
use crate::config::LibraryView;
use crate::i18n::tr;
use crate::keyboard::Kind;
use crate::keys::Press;
use crate::theme::Tokens;
use crate::views::library::{FilterValues, ValueKind};
use crate::widgets::pill::{self, Mark};
use crate::widgets::{field, label, popup, round_button, sheet};

/// The popover's width.
const WIDTH: f32 = 380.;
/// How tall the pills may get before they scroll.
const LIST_MAX_H: f32 = 320.;
/// The room between pills, across and down.
const PILL_GAP: f32 = 6.;
/// The room around the popover's contents, inside the panel's own padding.
const PAD: f32 = 8.;
/// The search box's leading magnifier (Material Symbols search).
const GLYPH_SEARCH: &str = "\u{ef7a}";

/// The popover's own state, kept by the page between frames.
#[derive(Default)]
pub struct ValueFilters {
    /// Whether the popover is showing.
    open: bool,
    /// What the search box holds; cleared each time the popover opens.
    search: TextEdit,
    /// The search text the highlight was last set against: a different search restarts it.
    last_search: String,
    /// Whether the search changed since the highlight was set (cleared on the next key
    /// handling, which takes the highlight with it).
    search_changed: bool,
    /// Index into the pills the search leaves, for the keyboard.
    highlighted: Option<usize>,
}

impl ValueFilters {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the popover with an empty search box. With touch the box waits for a tap: the
    /// soft keyboard would come up over the pills before anyone asked to search; otherwise it
    /// takes the keyboard at once.
    pub fn open(&mut self, touch: bool) {
        let mut search = TextEdit::new("");
        search.focused = !touch;
        *self = Self {
            open: true,
            search,
            ..Default::default()
        };
    }

    /// What clicking its button does.
    pub fn toggle(&mut self, touch: bool) {
        if self.open {
            self.close();
        } else {
            self.open(touch);
        }
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    /// Whether the search box has the keyboard (the page's `text_focused`).
    pub fn search_focused(&self) -> bool {
        self.search.focused
    }

    /// The search box's edit, for its `on_edit` handler. A search that changed since the
    /// highlight was set marks it stale; [`Self::shown_highlight`] then shows none.
    pub(crate) fn search_mut(&mut self) -> &mut TextEdit {
        if self.search.text != self.last_search {
            self.search_changed = true;
            self.last_search = self.search.text.clone();
        }
        &mut self.search
    }

    /// The pills the search leaves, genres then tags.
    pub(crate) fn shown(&self, values: &FilterValues) -> Vec<(ValueKind, String)> {
        matching(values, &self.search.text)
    }

    /// The highlight to draw: none while the search just changed (it restarts on the next
    /// key), nor past the pills the search leaves.
    fn shown_highlight(&self, shown_len: usize) -> Option<usize> {
        if self.search_changed {
            return None;
        }
        self.highlighted.filter(|&index| index < shown_len)
    }

    /// Up or Down through the pills the search leaves (`dir` -1 or 1), wrapping round.
    pub(crate) fn step_highlight(&mut self, dir: i32, shown_len: usize) {
        self.take_search_change();
        self.highlighted = popup::step(self.highlighted, dir, shown_len);
    }

    /// The highlighted pill, clearing a stale highlight first.
    pub(crate) fn highlighted_entry(&mut self, values: &FilterValues) -> Option<(ValueKind, String)> {
        self.take_search_change();
        let shown = self.shown(values);
        self.highlighted
            .filter(|&index| index < shown.len())
            .and_then(|index| shown.get(index).cloned())
    }

    /// Puts the highlight on `kind`'s `value` in the shown pills, as a click on it does.
    pub(crate) fn highlight(&mut self, kind: ValueKind, value: &str, values: &FilterValues) {
        self.highlighted = self
            .shown(values)
            .iter()
            .position(|(k, v)| *k == kind && v == value);
        self.search_changed = false;
        self.last_search = self.search.text.clone();
    }

    fn take_search_change(&mut self) {
        if std::mem::take(&mut self.search_changed) {
            self.highlighted = None;
        }
    }

    /// One captured key press while the popover is open: Up and Down move the highlight, Enter
    /// cycles the highlighted pill (returned for the caller to apply to the view), Esc closes.
    /// Whether the caller used it is [`ValueFilters::is_open`] before and after for Esc, and
    /// the returned cycle for Enter.
    pub fn on_key(
        &mut self,
        press: &Press,
        values: &FilterValues,
        _view: &LibraryView,
    ) -> Option<(ValueKind, String, bool)> {
        match press.key {
            Key::Up => {
                self.step_highlight(-1, self.shown(values).len());
                None
            }
            Key::Down => {
                self.step_highlight(1, self.shown(values).len());
                None
            }
            Key::Enter => self
                .highlighted_entry(values)
                .map(|(kind, value)| (kind, value, false)),
            Key::Escape => {
                self.close();
                None
            }
            _ => None,
        }
    }

    /// The popover hung from the pill keyed `anchor_key` while it's open (a sheet with touch):
    /// `values` is what the library offers and `view` what's chosen. A pill press applies the
    /// cycle to the top library page's view and reloads its grid (see the module doc).
    pub fn view(
        &self,
        anchor_key: &str,
        values: &FilterValues,
        view: &LibraryView,
        tokens: &Tokens,
        scale: f32,
        touch: bool,
        s: &State,
        cx: &mut Cx<State>,
    ) -> El {
        if !self.open {
            return el().key("library-values-closed");
        }
        let content = self.contents(values, view, tokens, scale, touch);
        if touch {
            sheet::sheet(
                Some(&tr!("library-filter-values")),
                None,
                tokens,
                scale,
                content,
                |st: &mut State| st.value_filters_close(),
                s,
                cx,
            )
        } else {
            popup::panel_view(anchor_key, WIDTH, false, false, tokens, content)
        }
    }

    /// The popover's contents: its search box, the chosen pills and every genre and tag as a
    /// pill, as tall as it may get.
    fn contents(&self, values: &FilterValues, view: &LibraryView, tokens: &Tokens, scale: f32, touch: bool) -> El {
        let shown = self.shown(values);
        let highlighted = self.shown_highlight(shown.len());
        let mut contents = col().key("library-values").w_full().gap(0.0).padding(PAD).child(
            field::single_line(
                "library-values-search",
                &tr!("library-values-find"),
                &self.search,
                |st: &mut State| st.value_filters_search_mut(),
                &tr!("library-values-find"),
                Kind::Search,
                tokens,
                scale,
                Some(round_button::glyph(GLYPH_SEARCH, 18.0 * scale, tokens.ink_muted, true)),
                None,
                |st: &mut State, _tx: &mut Tx| st.value_filters_submit(),
            ),
        );

        let chosen = chosen(view);
        if !chosen.is_empty() {
            let mut row_els = row().key("library-values-chosen").w_full().gap(PILL_GAP).flex_wrap();
            for (kind, value, mark) in &chosen {
                row_els = row_els.child(cycle_pill(
                    pill::filter(value, *mark, false, tokens, scale),
                    *kind,
                    value.clone(),
                ));
            }
            contents = contents.child(el().h(10.0)).child(row_els);
        }

        contents = contents.child(el().h(12.0));
        if shown.is_empty() {
            contents = contents.child(
                el().key("library-values-list").child(label::muted(
                    tr!("library-values-none-match", search = self.search.text.trim()),
                    tokens,
                    scale,
                )),
            );
        } else {
            let mut list = col().key("library-values-groups").w_full().gap(0.0);
            let mut index = 0;
            for (kind, title) in [
                (ValueKind::Genre, tr!("library-values-genres")),
                (ValueKind::Tag, tr!("library-values-tags")),
            ] {
                let group: Vec<&String> = shown
                    .iter()
                    .filter(|(k, _)| *k == kind)
                    .map(|(_, value)| value)
                    .collect();
                if group.is_empty() {
                    continue;
                }
                if index > 0 {
                    list = list.child(el().h(12.0));
                }
                list = list.child(label::overline(&title, tokens, scale)).child(el().h(6.0));
                let mut row_els = row()
                    .key(format!("library-values-{}", kind_name(kind)))
                    .w_full()
                    .gap(PILL_GAP)
                    .flex_wrap();
                for value in group {
                    let is_highlighted = highlighted == Some(index);
                    row_els = row_els.child(cycle_pill(
                        pill::filter(value, mark(view, kind, value), is_highlighted, tokens, scale),
                        kind,
                        value.clone(),
                    ));
                    index += 1;
                }
                list = list.child(row_els);
            }
            contents = contents.child(
                el()
                    .key("library-values-scroll")
                    .w_full()
                    .max_h(LIST_MAX_H)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .child(list),
            );
        }

        let hint = if touch {
            tr!("library-values-hint-touch")
        } else {
            tr!("library-values-hint-mouse")
        };
        contents.child(el().h(10.0)).child(label::note(hint, tokens, scale))
    }
}

/// A pill in the popover: a press cycles its value, a right-click (a long press with touch,
/// not carried over) lets it go.
fn cycle_pill(pill: El, kind: ValueKind, value: String) -> El {
    let press_value = value.clone();
    pill.on_press(move |s: &mut State| s.value_filters_cycle(kind, press_value.clone(), false))
        .on_secondary_press(move |s: &mut State, _press: PointerPress, _tx: &mut Tx| {
            s.value_filters_cycle(kind, value.clone(), true)
        })
}

fn kind_name(kind: ValueKind) -> &'static str {
    match kind {
        ValueKind::Genre => "genres",
        ValueKind::Tag => "tags",
    }
}

impl State {
    /// The top library page's popover search box, for its field's `on_edit`.
    pub(crate) fn value_filters_search_mut(&mut self) -> &mut TextEdit {
        let page = self.library_mut().expect("the values popover is on a library page");
        page.value_filters_mut().search_mut()
    }

    /// A pill's tap (`release`: a right-click, letting it go): applies the cycle to the top
    /// library page's view and reloads its grid behind the popover.
    pub(crate) fn value_filters_cycle(&mut self, kind: ValueKind, value: String, release: bool) {
        let wake = self.wake();
        if let Some(page) = self.library_mut() {
            page.apply_value_cycle(kind, &value, release, &wake);
        }
    }

    /// Enter in the search box: cycles the highlighted pill, if any.
    pub(crate) fn value_filters_submit(&mut self) {
        let wake = self.wake();
        if let Some(page) = self.library_mut() {
            page.cycle_highlighted_value(&wake);
        }
    }

    /// Closes the top library page's popover (a sheet's tap outside it).
    pub(crate) fn value_filters_close(&mut self) {
        if let Some(page) = self.library_mut() {
            page.value_filters_mut().close();
        }
    }
}

/// How many genres and tags are chosen, included or excluded.
pub fn chosen_count(view: &LibraryView) -> usize {
    view.genres.len() + view.tags.len() + view.exclude_genres.len() + view.exclude_tags.len()
}

/// What the toolbar's button says: what's chosen, or what it's for.
pub fn summary(view: &LibraryView) -> String {
    let chosen = chosen(view);
    match chosen.as_slice() {
        [] => tr!("library-filter-values"),
        [one] => describe(one),
        [one, two] => tr!("library-values-two", first = describe(one), second = describe(two)),
        many => tr!("library-values-count", count = many.len()),
    }
}

fn describe((_, value, mark): &(ValueKind, String, Mark)) -> String {
    match mark {
        Mark::Excluded => tr!("library-values-not", value = value.as_str()),
        _ => value.clone(),
    }
}

/// The chosen values, included before excluded, genres before tags within each.
fn chosen(view: &LibraryView) -> Vec<(ValueKind, String, Mark)> {
    let lists = [
        (ValueKind::Genre, &view.genres, Mark::Included),
        (ValueKind::Tag, &view.tags, Mark::Included),
        (ValueKind::Genre, &view.exclude_genres, Mark::Excluded),
        (ValueKind::Tag, &view.exclude_tags, Mark::Excluded),
    ];
    lists
        .into_iter()
        .flat_map(|(kind, list, mark)| list.iter().map(move |value| (kind, value.clone(), mark)))
        .collect()
}

/// The genres, then the tags, whose names contain `search` (ignoring case).
fn matching(values: &FilterValues, search: &str) -> Vec<(ValueKind, String)> {
    let search = search.trim().to_lowercase();
    [(ValueKind::Genre, &values.genres), (ValueKind::Tag, &values.tags)]
        .into_iter()
        .flat_map(|(kind, list)| list.iter().map(move |value| (kind, value)))
        .filter(|(_, value)| value.to_lowercase().contains(&search))
        .map(|(kind, value)| (kind, value.clone()))
        .collect()
}

fn lists(view: &LibraryView, kind: ValueKind) -> (&Vec<String>, &Vec<String>) {
    match kind {
        ValueKind::Genre => (&view.genres, &view.exclude_genres),
        ValueKind::Tag => (&view.tags, &view.exclude_tags),
    }
}

fn lists_mut(view: &mut LibraryView, kind: ValueKind) -> (&mut Vec<String>, &mut Vec<String>) {
    match kind {
        ValueKind::Genre => (&mut view.genres, &mut view.exclude_genres),
        ValueKind::Tag => (&mut view.tags, &mut view.exclude_tags),
    }
}

pub fn mark(view: &LibraryView, kind: ValueKind, value: &str) -> Mark {
    let (included, excluded) = lists(view, kind);
    if included.iter().any(|v| v == value) {
        Mark::Included
    } else if excluded.iter().any(|v| v == value) {
        Mark::Excluded
    } else {
        Mark::Off
    }
}

/// Off, included, excluded, and off again.
pub fn cycle(view: &mut LibraryView, kind: ValueKind, value: &str) {
    let now = mark(view, kind, value);
    let (included, excluded) = lists_mut(view, kind);
    included.retain(|v| v != value);
    excluded.retain(|v| v != value);
    match now {
        Mark::Off => included.push(value.to_owned()),
        Mark::Included => excluded.push(value.to_owned()),
        Mark::Excluded => {}
    }
}

/// Lets a value go, whichever way it was chosen: a right click on its pill.
fn set_off(view: &mut LibraryView, kind: ValueKind, value: &str) {
    let (included, excluded) = lists_mut(view, kind);
    included.retain(|v| v != value);
    excluded.retain(|v| v != value);
}

/// Applies a pill tap to `view` (a right-click lets it go). Returns whether anything changed.
pub(crate) fn apply_cycle(view: &mut LibraryView, kind: ValueKind, value: &str, release: bool) -> bool {
    let before = mark(view, kind, value);
    if release {
        set_off(view, kind, value);
    } else {
        cycle(view, kind, value);
    }
    mark(view, kind, value) != before
}

#[cfg(test)]
mod tests {
    use super::{Mark, cycle, mark, matching, summary};
    use crate::config::LibraryView;
    use crate::views::library::{FilterValues, ValueKind};

    #[test]
    fn a_pill_cycles_through_include_exclude_and_off() {
        let mut view = LibraryView::default();
        assert_eq!(mark(&view, ValueKind::Genre, "Drama"), Mark::Off);
        cycle(&mut view, ValueKind::Genre, "Drama");
        assert_eq!(view.genres, ["Drama"]);
        cycle(&mut view, ValueKind::Genre, "Drama");
        assert!(view.genres.is_empty());
        assert_eq!(view.exclude_genres, ["Drama"]);
        cycle(&mut view, ValueKind::Genre, "Drama");
        assert_eq!(mark(&view, ValueKind::Genre, "Drama"), Mark::Off);
        assert!(view.exclude_genres.is_empty());
        // The kinds are apart: a tag of the same name is its own.
        cycle(&mut view, ValueKind::Tag, "Drama");
        assert_eq!(mark(&view, ValueKind::Genre, "Drama"), Mark::Off);
        assert_eq!(mark(&view, ValueKind::Tag, "Drama"), Mark::Included);
    }

    #[test]
    fn the_search_narrows_both_kinds() {
        let values = FilterValues {
            genres: vec!["Comedy".to_owned(), "Documentary".to_owned()],
            tags: vec!["test pattern".to_owned(), "multi-version".to_owned()],
            ratings: Vec::new(),
        };
        assert_eq!(matching(&values, "").len(), 4);
        assert_eq!(
            matching(&values, " PATT "),
            [(ValueKind::Tag, "test pattern".to_owned())]
        );
        assert_eq!(matching(&values, "do"), [(ValueKind::Genre, "Documentary".to_owned())]);
        assert!(matching(&values, "western").is_empty());
    }

    #[test]
    fn the_button_says_whats_chosen() {
        let mut view = LibraryView::default();
        assert_eq!(summary(&view), "Genres and tags");
        view.genres.push("Comedy".to_owned());
        view.exclude_tags.push("4K".to_owned());
        assert_eq!(summary(&view), "Comedy, Not 4K");
        view.tags.push(" Kids".trim().to_owned());
        assert_eq!(summary(&view), "3 filters");
    }
}