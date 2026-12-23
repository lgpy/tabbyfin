# Writing a page in the Rune shell

`crates/rune-shell` is the desktop app on [Rune](https://github.com/anomalyco/rune). What a
session does (playback, downloads, SyncPlay, casting) is `crates/engine`'s, what's pure is
`crates/core`'s, and the words are `crates/i18n`'s. This crate only draws and routes input. The
egui app in `crates/app/src/views` is the reference for what a page shows and does;
`docs/DESIGN.md` (from *Spotlight*) is the reference for how it looks. The Rune shell is desktop
only: skip egui's compact, phone and touch code.

## The pieces

- `screens.rs`: `State`, the whole app. Handlers get `&mut State`.
- `browse.rs`: `Browser`, a signed-in session: `services` (the engine) and the stack of pages.
- `browse/page.rs`: the `Page` trait, `Load`, `Requests` (`requests.spawn(async …)` gives a
  `Task` that cancels when dropped) and `Work` (what `poll` and `tick` get).
- `scene.rs`: `Scene`, what a view draws with: `look`, `pictures`, `services`, the window's size.
- `theme.rs`: `Look`, every colour and text size. Never write a colour in a page.
- `ui/`: the components. Look here before drawing anything; `browse/gallery.rs` shows them all.

## A page

Copy the shape of `browse/item.rs` (loads, shelves) or `browse/player.rs` (drives the engine).

- `new` starts the requests; `poll` takes what finished and returns whether it changed; `view` is
  a pure function of the page and must not start work. `refresh` asks again when the server's
  data changed, keeping what's shown.
- A failed request goes through `work.failed(error)`, which also ends an expired session. Show it
  with `failure(..)`, whose Retry calls `reload`.
- Handlers find the page again: `state.page_mut::<MyPage>()` gives the page, the requests and the
  services. In a menu's function or a virtual list, use `state.page::<MyPage>()`.
- Anything that can be walked with the arrows is in `sections()`, and its elements' keys are
  `place_key(Position { section, index })`. Rune's focus is the cursor.
- Give every dynamic sibling, and everything a test presses, a `.key(..)`.
- Pictures come from `ui::picture`/`item_card`; they load and cache themselves.
- A grid of many cards is a virtual list, as in `browse/library.rs`.

## Menus, dialogs, toasts

`State` has one of each kind of layer (`ui/layers.rs`): `toggle_menu(key, |state| entries)` hangs
a menu from the element keyed `key`, `toggle_panel` any view, `open_dialog(impl Dialog)` a dialog,
`toast(..)` a toast. A menu's function runs each frame, so it reads what's true now. Dialogs take
finished work in `Dialog::poll`.

## Words

`tr!("message-id")` from `tabbyfin_i18n`, checked at compile time against
`crates/i18n/i18n/en/tabbyfin.ftl`. The egui app's messages cover nearly everything: reuse them,
with the same arguments, and add none unless the UI really says something new.

## Checking

```sh
cargo fmt --all
cargo clippy -p tabbyfin-rune-shell --all-targets -- -D warnings
cargo test -p tabbyfin-rune-shell
```

Tests are headless. `browse/tests.rs` signs in to a `wiremock` server and drives pages with the
pointer and keyboard; `browse/player/tests.rs` uses the engine's `*_for_test` helpers.
`find(key)` only finds what the pointer can reach.

`cargo run -p tabbyfin-rune-shell --features snap -- --snap out.png --settle` draws the real app
to a picture (`--script steps.json` drives it first, `TABBYFIN_GALLERY=1` shows the components).
