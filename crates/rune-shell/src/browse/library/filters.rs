//! The library's genres-and-tags popover: a search box, the chosen values and every genre and
//! tag as pills that include, exclude and release on clicks, with the toolbar button's summary.

use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row};
use tabbyfin_core::config::LibraryView;
use tabbyfin_core::library::{Mark as CoreMark, ValueKind, chosen, cycle, mark, matching, set_off};
use tabbyfin_i18n::tr;

use super::LibraryPage;
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{Mark, filter_pill, icons, input, input_box, phrase};

/// How many genres and tags are chosen, included or excluded.
pub(super) fn chosen_count(view: &LibraryView) -> usize {
    view.genres.len() + view.tags.len() + view.exclude_genres.len() + view.exclude_tags.len()
}

/// What the toolbar's button says: what's chosen, or what it's for.
pub(super) fn summary(view: &LibraryView) -> String {
    let chosen = chosen(view);
    match chosen.as_slice() {
        [] => tr!("library-filter-values"),
        [one] => describe(one),
        [one, two] => tr!("library-values-two", first = describe(one), second = describe(two)),
        many => tr!("library-values-count", count = many.len()),
    }
}

fn describe((_, value, mark): &(ValueKind, String, CoreMark)) -> String {
    match mark {
        CoreMark::Excluded => tr!("library-values-not", value = value.as_str()),
        _ => value.clone(),
    }
}

fn ui_mark(mark: CoreMark) -> Mark {
    match mark {
        CoreMark::Off => Mark::Off,
        CoreMark::Included => Mark::Included,
        CoreMark::Excluded => Mark::Excluded,
    }
}

fn kind_key(kind: ValueKind) -> &'static str {
    match kind {
        ValueKind::Genre => "genre",
        ValueKind::Tag => "tag",
    }
}

/// The key of a value's pill in the list.
fn value_key(kind: ValueKind, value: &str) -> String {
    format!("value-{}-{value}", kind_key(kind))
}

/// The popover hung from the toolbar's `values` pill.
pub(super) fn panel(state: &State, scene: Scene) -> El {
    let look = scene.look;
    let Some(page) = state.page::<LibraryPage>() else {
        return col();
    };
    let shown = matching(&page.values, &page.value_search.text);
    let edit = input(look, "values-search", &page.value_search, tr!("library-values-find"))
        .autofocus()
        .on_input_key(search_key)
        .on_edit(|state: &mut State| -> &mut TextEdit {
            match state.page_mut::<LibraryPage>() {
                Some((page, _, _)) => &mut page.value_search,
                None => unreachable!("the values panel belongs to the library page"),
            }
        });
    let mut body = col()
        .w(380.)
        .gap(10.)
        .child(input_box(look, Some(&icons::SEARCH), edit, None));
    let chosen_now = chosen(&page.view);
    if !chosen_now.is_empty() {
        let mut line = row().flex_wrap().gap(6.);
        for (kind, value, core_mark) in chosen_now {
            let key = format!("chosen-{}-{value}", kind_key(kind));
            let label = value.clone();
            let pressed = value.clone();
            let released = value;
            line = line.child(
                filter_pill(look, key, label, ui_mark(core_mark))
                    .on_press(move |state: &mut State, _: &mut Tx| {
                        super::change(state, |view| cycle(view, kind, &pressed));
                    })
                    .on_secondary_press(move |state: &mut State, _: rune::PointerPress, _: &mut Tx| {
                        super::change(state, |view| set_off(view, kind, &released));
                    }),
            );
        }
        body = body.child(line);
    }
    let mut list = col().w_full().max_h(320.).gap(4.).scroll(ScrollSpec::default());
    if shown.is_empty() {
        list = list.child(phrase(
            look,
            theme::SM,
            look.ink_muted,
            tr!("library-values-none-match", search = page.value_search.text.trim()),
        ));
    } else {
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
                list = list.child(el().h(8.));
            }
            list = list.child(phrase(look, theme::XS, look.ink_muted, title));
            let mut pills = row().flex_wrap().gap(6.);
            for value in group {
                let highlighted = page.value_highlight == Some(index);
                let mut pill = filter_pill(
                    look,
                    value_key(kind, value),
                    value.clone(),
                    ui_mark(mark(&page.view, kind, value)),
                )
                .on_press({
                    let value = value.clone();
                    move |state: &mut State, _: &mut Tx| {
                        super::change(state, |view| cycle(view, kind, &value));
                    }
                })
                .on_secondary_press({
                    let value = value.clone();
                    move |state: &mut State, _: rune::PointerPress, _: &mut Tx| {
                        super::change(state, |view| set_off(view, kind, &value));
                    }
                });
                if highlighted {
                    pill = pill.outline(2., 1., look.brand);
                }
                pills = pills.child(pill);
                index += 1;
            }
            list = list.child(pills);
        }
    }
    body.child(list).child(phrase(
        look,
        theme::XS,
        look.ink_muted,
        tr!("library-values-hint-mouse"),
    ))
}

/// The search box's keys: Up and Down move the highlight through the shown pills and Enter
/// cycles the highlighted one, as the egui popover does.
fn search_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let step = match event.key {
        Key::Up => -1,
        Key::Down => 1,
        Key::Enter => 0,
        Key::Text(_) => {
            if let Some((page, _, _)) = state.page_mut::<LibraryPage>() {
                page.value_highlight = None;
            }
            return false;
        }
        _ => return false,
    };
    let Some((page, requests, _)) = state.page_mut::<LibraryPage>() else {
        return false;
    };
    let shown = matching(&page.values, &page.value_search.text);
    if step == 0 {
        if let Some((kind, value)) = page.value_highlight.and_then(|index| shown.get(index)).cloned() {
            page.change(requests, |view| cycle(view, kind, &value));
        }
        return true;
    }
    let len = shown.len();
    if len == 0 {
        return true;
    }
    let next = match page.value_highlight {
        Some(index) => ((index as i32 + step).rem_euclid(len as i32)) as usize,
        None if step > 0 => 0,
        None => len - 1,
    };
    page.value_highlight = Some(next);
    let (kind, value) = &shown[next];
    tx.scroll_into_view(value_key(*kind, value));
    true
}
