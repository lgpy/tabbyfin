//! The component gallery: every component of [`crate::ui`], live, on one page. Opened in a build
//! with the `snap` feature by `TABBYFIN_GALLERY=1`, with no server or account.

use rune::{El, TextEdit, Tx, col, el, row};
use tabbyfin_core::layout::SPOTLIGHT_BAR_H;
use tabbyfin_engine::toast::{Kind, Toast};

use super::{Page, Requests, Work};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::*;

pub struct GalleryPage {
    pub on: bool,
    pub volume: f32,
    pub delay: i32,
    pub choice: usize,
    pub tab: usize,
    pub mark: Mark,
    pub words: TextEdit,
    pub order: Vec<&'static str>,
    pub ticked: [bool; 3],
    pub sort: usize,
    /// Drawn as over a video.
    pub dark: bool,
}

impl GalleryPage {
    pub fn new() -> Self {
        Self {
            on: true,
            volume: 0.6,
            delay: 0,
            choice: 1,
            tab: 0,
            mark: Mark::Off,
            words: TextEdit::default(),
            order: vec!["First Movie", "Second Movie", "Pilot"],
            ticked: [true, false, false],
            sort: 0,
            dark: false,
        }
    }
}

fn on(act: impl Fn(&mut GalleryPage) + 'static) -> impl Fn(&mut State) + 'static {
    move |state| {
        if let Some((page, _, _)) = state.page_mut::<GalleryPage>() {
            act(page);
        }
    }
}

const SORTS: [&str; 3] = ["Name", "Date added", "Rating"];

fn sorts(state: &State) -> Vec<Entry> {
    let Some(page) = state.page::<GalleryPage>() else {
        return Vec::new();
    };
    let choices = SORTS.iter().enumerate().map(|(index, name)| {
        let pick = on(move |page| page.sort = index);
        Entry::Item(Item::new(format!("sort-{index}"), *name, move |state, _| pick(state)).checked(page.sort == index))
    });
    choices.collect()
}

fn item_menu(state: &State) -> Vec<Entry> {
    let ticked = state.page::<GalleryPage>().map(|page| page.ticked).unwrap_or_default();
    let mut entries = vec![
        Entry::Item(
            Item::new("play", "Play", |_, _| {})
                .icon(&icons::PLAY_ARROW)
                .note("1h 2m"),
        ),
        Entry::Item(
            Item::new("queue", "Add to queue", |_, _| {})
                .icon(&icons::QUEUE_MUSIC)
                .disabled(true),
        ),
        Entry::Separator,
        Entry::Heading("Shown".into()),
    ];
    entries.extend(
        ["Films", "Shows", "Music"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                let flip = on(move |page| page.ticked[index] = !page.ticked[index]);
                Entry::Item(
                    Item::new(format!("tick-{index}"), name, move |state, _| flip(state))
                        .checked(ticked[index])
                        .stays(),
                )
            }),
    );
    entries.push(Entry::Separator);
    entries.push(Entry::Item(
        Item::new("delete", "Delete download", |state, _| {
            state.open_dialog(
                Confirm::new(
                    "Delete the download?",
                    "The file goes from this device. It stays on the server.",
                    "Delete",
                    |state, _| state.toast(Toast::success("Deleted")),
                )
                .danger(),
            );
        })
        .icon(&icons::DELETE)
        .detail("1.4 GB on this device")
        .danger(),
    ));
    entries
}

fn group(look: Look, title: &str, children: impl IntoIterator<Item = El>) -> El {
    surface(look)
        .w_full()
        .gap(14.)
        .child(phrase(look, theme::SM, look.ink_muted, title))
        .children(children)
}

fn line(children: impl IntoIterator<Item = El>) -> El {
    row().flex_wrap().gap(12.).items_center().children(children)
}

impl Page for GalleryPage {
    fn loading(&self) -> bool {
        false
    }

    fn reload(&mut self, _: &Requests) {}

    fn poll(&mut self, _: &mut Work) -> bool {
        false
    }

    fn view(&self, state: &State, scene: Scene) -> El {
        let look = if self.dark { scene.look.over_video() } else { scene.look };
        let buttons = group(
            look,
            "Buttons",
            [
                line([
                    Button::brand("brand", "Resume")
                        .icon(&icons::PLAY_ARROW)
                        .note("1h 2m left")
                        .height(44.)
                        .build(look)
                        .on_press(on(|page| page.dark = !page.dark)),
                    Button::brand("plain", "Sign in").build(look),
                    Button::quiet("quiet", "Quick Connect").build(look),
                    Button::danger("danger", "Delete").icon(&icons::DELETE).build(look),
                    Button::quiet_danger("leave", "Leave group").build(look),
                    Button::frosted("frosted", "Trailer").icon(&icons::MOVIE).build(look),
                ]),
                line([
                    Button::brand("off", "Disabled").ready(Ready::Disabled).build(look),
                    Button::brand("loading", "Signing in").ready(Ready::Loading).build(look),
                    Button::brand("compact", "Join").compact().build(look),
                    Button::text("text", "Clear filters").build(look),
                    Button::link("link", "Use another server").build(look),
                    Round::new("round", &icons::SEARCH, "Search").build(look),
                    Round::new("round-on", &icons::SHUFFLE, "Shuffle")
                        .on(self.on)
                        .build(look),
                    Round::new("round-frosted", &icons::FAVORITE_OUTLINE, "Favorite")
                        .size(44., 20.)
                        .frosted()
                        .on(self.on)
                        .build(look)
                        .on_press(on(|page| page.on = !page.on)),
                    Round::new("round-off", &icons::SKIP_NEXT, "Next")
                        .disabled(true)
                        .build(look),
                ]),
            ],
        );
        let edit =
            input(look, "words", &self.words, "Search films and shows").on_edit(|state: &mut State| match state
                .page_mut::<GalleryPage>(
            ) {
                Some((page, _, _)) => &mut page.words,
                None => unreachable!("the gallery is the open page"),
            });
        let values = group(
            look,
            "Values",
            [
                line([
                    switch(look, "switch", "Autoplay", self.on).on_press(on(|page| page.on = !page.on)),
                    segmented(
                        look,
                        "theme",
                        "Theme",
                        ["System", "Light", "Dark"].map(String::from),
                        self.choice,
                        |state, index, _| on(move |page| page.choice = index)(state),
                    ),
                    select(look, "select", "Speed", "1.25×").w(140.),
                    pill(
                        look,
                        "sort",
                        format!("Sort: {}", SORTS[self.sort]),
                        state.popup_open("sort"),
                    )
                    .on_press(|state: &mut State| state.toggle_menu("sort", sorts)),
                    filter_pill(look, "filter", "Drama", self.mark).on_press(on(|page| {
                        page.mark = match page.mark {
                            Mark::Off => Mark::Included,
                            Mark::Included => Mark::Excluded,
                            Mark::Excluded => Mark::Off,
                        };
                    })),
                    tag(look, Some(&icons::DNS), "On the server"),
                ]),
                toggle_row(look, "row-switch", "Only this playlist's owner can edit it", self.on)
                    .on_press(on(|page| page.on = !page.on)),
                stepper(
                    look,
                    "delay",
                    "Delay",
                    format!("{:+.1} s", f64::from(self.delay) / 10.),
                    self.delay != 0,
                    |state, step, _| {
                        on(move |page| {
                            page.delay = match step {
                                Step::Down => page.delay - 1,
                                Step::Up => page.delay + 1,
                                Step::Reset => 0,
                            };
                        })(state);
                    },
                ),
                Slider::new("volume", "Volume", self.volume)
                    .words(format!("{:.0} %", self.volume * 100.))
                    .on_slide(|state, value, _, _| on(move |page| page.volume = value)(state))
                    .build(look)
                    .w(260.),
                tabs(
                    look,
                    "tabs",
                    [
                        (&icons::AUDIOTRACK, "Audio".into()),
                        (&icons::SUBTITLES, "Subtitles".into()),
                        (&icons::TUNE, "General".into()),
                    ],
                    self.tab,
                    |state, index, _| on(move |page| page.tab = index)(state),
                ),
                search_box(look, "words", edit, !self.words.text.is_empty(), |state, _| {
                    on(|page| page.words = TextEdit::default())(state);
                }),
            ],
        );
        let entries = self.order.iter().enumerate().map(|(index, name)| {
            let key = format!("entry-{index}");
            let moves = handles(
                look,
                &key,
                index > 0,
                index + 1 < self.order.len(),
                format!("Remove {name}"),
                move |state, by, _| {
                    on(move |page| match by {
                        0 => drop(page.order.remove(index)),
                        by => page.order.swap(index, index.saturating_add_signed(by as isize)),
                    })(state);
                },
            );
            list_row(
                look,
                key,
                Some(number_slot(look, index + 1, index == 0)),
                *name,
                None,
                Some(moves),
            )
        });
        let rows = group(
            look,
            "Rows",
            [
                account_row(
                    look,
                    "account-row",
                    "Ana",
                    "http://jellyfin.example",
                    "Ana on Living room",
                    Some(
                        Round::new("forget", &icons::CLOSE, "Forget Ana")
                            .size(32., 18.)
                            .build(look),
                    ),
                ),
                list_block(look, entries.collect::<Vec<_>>()),
                setting_row(
                    look,
                    "autoplay",
                    "Play the next episode",
                    Some("Starts it when one ends, after a countdown.".into()),
                    switch(look, "autoplay", "Play the next episode", self.on),
                ),
            ],
        );
        let statuses = group(
            look,
            "Status",
            [
                line([
                    spinner(look.brand, 32.),
                    mascot::loader(look, mascot::PAGE),
                    mascot::confused(look, mascot::PAGE),
                    mascot::watching(
                        look,
                        mascot::PAGE,
                        mascot::Watch {
                            look_at: Some([200., 80.]),
                            ..Default::default()
                        },
                    ),
                    waiting(look, "Waiting for approval…"),
                    countdown(look.brand, &icons::PLAY_ARROW, 0.35),
                    status_dot(look.success),
                    avatar(look, "Ana", 40.),
                    avatar(look, "Rui", 40.),
                ]),
                notice(
                    look,
                    Kind::Error,
                    "The server didn't answer. Check the address and try again.",
                ),
                notice(look, Kind::Info, "This address isn't encrypted."),
                el().w_full()
                    .h(180.)
                    .child(icon_message(look, "nothing", &icons::MOVIE, "Nothing here yet")),
                el().w_full()
                    .h(160.)
                    .child(error(look, "failed", "Couldn't reach the server", |_, _| {})),
            ],
        );
        let layers = group(
            look,
            "Layers",
            [line([
                menu_anchor(Button::quiet("menu", "Menu (or right-click)").build(look), item_menu)
                    .on_press(|state: &mut State| state.toggle_menu("menu", item_menu)),
                Button::quiet("dialog-open", "Dialog")
                    .build(look)
                    .on_press(|state: &mut State| {
                        state.open_dialog(Confirm::new(
                            "Leave the group?",
                            "The others go on watching.",
                            "Leave",
                            |_, _| {},
                        ));
                    }),
                Button::quiet("toast", "Toast")
                    .build(look)
                    .on_press(|state: &mut State| {
                        state.toast(Toast::info("Copied to the clipboard"));
                        state.toast(Toast::error("The server is out of reach").title("Couldn't download Pilot"));
                    }),
                Button::quiet("panel", "Panel")
                    .build(look)
                    .on_press(|state: &mut State, _: &mut Tx| {
                        state.toggle_panel("panel", |_, scene| {
                            col()
                                .w(300.)
                                .gap(8.)
                                .child(section_title(scene.look, "Watch together"))
                                .child(waiting(scene.look, "Looking for groups"))
                        });
                    }),
            ])],
        );
        let column = |children: [El; 2]| col().grow(1.).flex_basis(0.).gap(24.).children(children);
        col()
            .w_full()
            .shrink_by(0.)
            .pt(SPOTLIGHT_BAR_H + 16.)
            .pb(32.)
            .px(SIDE)
            .gap(24.)
            .child(buttons)
            .child(
                row()
                    .w_full()
                    .gap(24.)
                    .items_start()
                    .child(column([values, layers]))
                    .child(column([rows, statuses])),
            )
    }
}

#[cfg(test)]
pub(super) mod tests;
