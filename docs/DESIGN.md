# The cozy look

> The components are named here as the first app (egui, the last commit with it is `eb9dda66`) had them. The desktop has them in `crates/rune-shell/src/ui` and Android in `android/app/src/main/java/io/github/lgpy/tabbyfin/ui`, under their own names, with the same sizes, colours and behaviour.

How Tabbyfin looks: its principles, palette, type and shapes, the shared components every screen is built from, and the layout of the main screens. `theme::visuals` builds egui's colours from the same tokens, so egui's own widgets match the app's. When a screen settles something new, add it here.

## Principles

- **Warm, soft, quiet.** The mascot's lavender instead of neutral greys; large radii; soft shadows instead of hard outlines. Nothing shouts except the one main action.
- **One main action per view.** It's the only `brand` button. Everything else is `quiet` (a real alternative) or `subtle` (a way out or aside, under the panel).
- **Layers, not lines.** Three depths: the *backdrop* (the window), a *surface* raised off it, and *insets* sunk into the surface (fields, rows, codes). Depth is shown by fill and shadow; borders are 1 pt and close to the fill.
- **The mascot is part of the UI.** Where it appears it reacts to what's happening (watching the caret, eyes shut for a password, confused over an error), and the glow behind it lights the panel below. It appears on sign-in, restoring and the page states (loading, empty, failed) only, and the glow always goes with it; the player's loader over the video is the one mascot without a glow.
- **Both themes are designed, not derived.** Light is "a pale lilac morning", dark "a nightlight: deep plum, lit from behind the mascot". Each token has a value per theme, chosen by eye and checked for contrast.
- **Every widget reads its colours from `theme::tokens_of(ui)`.** No literal colours in views.
- **Views compose, widgets draw.** Anything another page could use lives in `widgets/` and in the component gallery, never as a helper private to one view.

## Layers

| Layer | What it is | Drawn by |
|---|---|---|
| Backdrop | Vertical gradient `backdrop_top` → `backdrop_bottom` over the whole window, plus an optional soft `glow` pooled behind the mascot | `widgets::backdrop::fill`, `backdrop::glow` (meshes; egui has no gradients) |
| Surface | A panel: `surface` fill, 1 pt `surface_border`, `radius_surface` (22), 28 pt padding, shadow offset 0/12, blur 40 in `surface_shadow` | `widgets::surface::frame(ui)` |
| Inset | Sunk into a surface: `inset` fill, `inset_hover` under the pointer, `radius_control` (12) | text fields (`theme::visuals`), `AvatarRow`, `code::show` |

The CentralPanel holding the sign-in screen is frameless (`Frame::NONE`) so the backdrop covers the window.

**Under the shell.** The signed-in window is on the same backdrop: the shell paints `backdrop::fill` over the whole window, and the bar and the page are frameless panels on it, with no fill and no separator of their own. Browsing pages have no glow, since the glow goes with the mascot. On a phone, where a page scrolls under its floating top row, it marks its top edge with `backdrop::scroll_edge`: a 1 pt `surface_border` hairline across the scroll area's top, drawn only once the page has scrolled (it comes in over the first 12 points), so a page at its top runs into the row with nothing between them. The hairline was picked over a 16 pt fade of the backdrop over the content, which read as a smudge over bright posters. Every page's main scroll area calls it (Home, item, library, search, both of Settings' columns); Spotlight's bar floats over the page, so a desktop page draws no line, and a page that isn't headed by a picture keeps clear of the bar with the first 76 points of its own scroll content, which go away with the page. Something that fades a picture into the page (an item's banner) fades into the gradient at its own height with `backdrop::fade_into`, not into a flat colour, which would leave a step.

## Colour tokens

`Look` in `crates/rune-shell/src/theme.rs` and in the Android app's `ui/Look.kt`, one per theme.

| Token | Light | Dark | Use |
|---|---|---|---|
| `backdrop_top` | `#fcfaff` | `#0e0b16` | window gradient, top |
| `backdrop_bottom` | `#eee6fa` | `#1d1633` | window gradient, bottom |
| `glow` | `#c396e7` @ 97 | `#c396e7` @ 77 | light behind the mascot, at its peak |
| `surface` | `#ffffff` | `#1a1526` | raised panel |
| `surface_border` | `#e8e0f4` | `#2c2440` | panel and inset outlines |
| `surface_shadow` | plum @ 26 | black @ 110 | panel shadow |
| `inset` | `#f8f5fc` | `#120e1b` | fields, rows, code |
| `inset_hover` | `#f0eaf9` | `#221b31` | hovered/focused inset, hovered icon circle |
| `ink` | `#1f182b` | `#f4f0fa` | text |
| `ink_muted` | `#605770` | `#a89fbb` | labels, subtitles, hints, icons at rest |
| `brand` | `#7b4fb0` | `#c396e7` | main action, focus ring |
| `brand_hover` | `#6a429e` | `#d2adf0` | main action hovered/pressed |
| `brand_foreground` | white | `#1d1230` | text on `brand` |
| `danger_action` | `#dc2626` | `#f87171` | a main action that deletes (`button::danger`) |
| `danger_action_hover` | `#b91c1c` | `#fca5a5` | the same hovered/pressed |
| `danger_action_foreground` | white | `#1d1230` | text on `danger_action` (4.8:1, 6.4:1) |
| `scrim` | `ink` @ 30 % | `backdrop_top` @ 60 % | the page under a dialog |
| `avatars[5]` | lavender, periwinkle, pink, mint, peach | same | initial circles, picked by a hash of the name |
| `avatar_foreground` | `#1d1230` | `#1d1230` | initial on the pastel |
| `danger` | `#ef4444` | `#f87171` | danger notice |
| `info` | `#06b6d4` | `#22d3ee` | info notice |
| `success` | `#22c55e` | `#4ade80` | success notice |
| `warning` | `#eab308` | `#facc15` | warning notice |

`selection` is the text selected in a field, and `radius_lg` (12) is for cards and popups. Where something needs one flat colour for the page (egui's `panel_fill`, what a card's hover dims with) it's `backdrop_top`, the gradient's top end, not the lilac bottom: in dark the bottom end (`#1d1633`) is lighter than `surface` (`#1a1526`), so raised things would look sunk, and in light `inset_hover` rows and `surface_border` outlines disappear against it. The gradient's lilac end passes for text: `ink_muted` (card subtitles, shelf titles) is 5.6:1 on light `backdrop_bottom` and 6.9:1 on dark, `ink` 14:1 and 15:1. The focus ring (egui's `selection.stroke`) and the cursor rings are `brand`. The player stays dark over the video in either theme, with its colours in `theme::over_video`: it wears the dark palette, so it reads as the same app as the pages behind it. Its menus are the dark `surface` with a `surface_border` outline and `ink` (`MENU`, `MENU_BORDER`, `MENU_INK`), their rows hover in `inset_hover` (`MENU_INSET`, `ROW_HOVER`), the settings tabs sit on a sunk `inset` track (`TAB_TRACK`) with the chosen tab in `surface_border` (`MENU_INSET_HOVER`); text on the picture is `ink` and `ink_muted` (`FOREGROUND`, `MUTED_FOREGROUND`), and the bars' scrims, the floating labels and a phone's veil are the dark `backdrop_top` at their strengths, so the picture darkens toward plum rather than grey. The letterbox stays black. Its one accent is the dark `brand` (`over_video::BRAND`, with `BRAND_FOREGROUND` on it): the played part of the seek bar and the volume slider (each thumb a white dot, which stands out on bright and dark pictures alike; with *Volume above 100%* on in Settings, past the volume's 100 % mark the fill is the dark `warning` amber, `over_video::BOOST`, since the sound is boosted and may distort), the fill of a phone's volume and brightness pill, the playing track's tick, the chosen speed, the current chapter (its row tinted with `brand` at 16 % and its name in `brand`) and a prompt's main button (*Play now*, *Start over*). Its control bars' buttons are `RoundButton`s in `ink` over the video: no frame at rest, white at 16 % (`over_video::ROUND_HOVER`) under the pointer, and a button whose menu is open keeps that circle with its icon in `BRAND`. The top bar's title is `lg`, an episode's series and number beside it in a muted `sm`, and the clock is `sm`.

Light `brand` is deeper than the mascot's lavender so white text passes AA (5.9:1); dark uses the mascot's lavender itself with dark text. The status colours (`danger`, `info`, `success`, `warning`) are too pale for text on a light surface (green and cyan about 2.3:1 on white), so they tint a notice's box, outline and icon, and its text stays `ink`.

## Type

The app's text table (`theme::text`, scaled by the text-size setting):

| Style | Size | Use |
|---|---|---|
| `2xl` | 24 | surface title |
| `xl` | 20 | page and section titles: pages, Settings' sections, shelves |
| `lg` | 18 | icons inside fields |
| `base` | 16 | body, field text, button labels, row titles, surface subtitle |
| `sm` | 14 | field labels, waiting line, asides and subtle links |
| `xs` | 12 | row subtitles |
| monospace 36 | — | a code to read off (Quick Connect) |

Titles are `ink`; everything secondary is `ink_muted`. Get fonts with `text::font(ui, "<name>")`, not literal sizes (the code widget is the one fixed-size exception).

## Shape and spacing

- Radii: `radius_surface` 22 for panels, `radius_control` 12 for everything on them (fields, buttons, rows, insets, notices). Popups sit between: 16 for menus and toasts (`popup::RADIUS`), 10 for tooltips.
- Heights: buttons 42 (`button::COZY_HEIGHT`), avatar rows 56, code inset 76. Field margin 12 × 9.
- Panel padding 28. The sign-in column is 400 wide, centred horizontally and vertically (measured last frame, so a step change asks for one repaint to recentre; taller than the window, it scrolls and Tab scrolls the focused field into view).
- Vertical rhythm on a surface: named gaps in `widgets/surface.rs`, each a step of `theme::SPACE`. Use the name, not a number:

  | Gap | Value | Between |
  |---|---|---|
  | `GAP_HEADING` | `SPACE.xl` 24 | the heading and the step's content |
  | `GAP_GROUP` | `SPACE.lg` 16 | groups: a row list and what follows it, the last field and the main button, a code and its waiting line, the panel and the aside under it |
  | `GAP_FIELD` | `SPACE.md` 12 | field and field; a notice or waiting line and what follows it |
  | `GAP_ITEM` | `SPACE.sm` 8 | items of a list: row and row, stacked buttons |

  Inside a heading, the title sits `SPACE.xs` (4) above its subtitle; a field's label sits `SPACE.xxs` (2) above its field.

## Components

`mise run gallery` opens the desktop's (`crates/rune-shell/src/ui`) in a window, in both themes, with no server or account.

- **`surface::frame(ui)`** — the panel (`frame_of(tokens)` where there's no `Ui` yet). **`surface::heading(ui, title, subtitle)`** — centred `2xl` title over a `base` muted line; every panel starts with one. The title names the step ("Sign in to *server*", "Approve this sign-in", "Welcome back"); the subtitle says what to do or where you are. **`surface::heading_left(ui, title, Option<subtitle>)`** — the same against the left edge, for a surface that isn't a centred form (a dialog), the subtitle only when there's something to explain.
- **`surface::waiting(ui, line)`** — small spinner and a muted `sm` line, centred together. For a wait the user can't act on ("Waiting for approval…", "server is starting").
- **`field::label` + `field::single_line`** — muted `sm` label above a full-width `base` field. Hint text only while empty *and* unfocused (egui's hint next to the caret reads as typed text). **`field::with_trailing` + `field::trailing`** — an icon button inside the field's right end (show/hide password), named and tooltipped by its label: a `RoundButton` 28 across with the icon at `lg`. `field::trailing_button` and `trailing_center` give the same button for a caller that sets its focus (the search box's clear button skips it). **`field::with_leading` + `field::leading`** — an icon painted inside the field's left end (a search box's magnifier), in `ink_muted` at `lg`, with `leading_room` as the margin that keeps the text clear of it. Drawn after the field, which would cover it. **`field::search(ui, id, rect, text, hint, look)`** — the pill both search fields are: `inset` with a `surface_border` outline (2-point `brand` while it has the keyboard), the magnifier in its left end and a clear button in its right while there's text; `SEARCH_PAGE` is the search page's (640 × 52, 22-point magnifier, `lg`), `SEARCH_INLINE` Settings' (the menu's width × 42, 18, `base`). Escape, Tab and the query are the page's.
- **`button::brand`** — the main action, full width, `brand` fill. **`button::quiet`** — same size, outlined on the surface; **`button::quiet_danger`** is the same with its label in `danger`, for leaving or losing something that isn't the view's main action (*Leave group*). **`button::subtle`** — muted, underlined `sm` link with no frame, for asides under the panel ("Use another server", "Cancel"). Buttons take a `State`: `Ready`, `Disabled`, or `Loading` (disabled, spinner at the right end, label doesn't move). A view with several actions runs them through one helper so the running one loads and the others disable. `brand` and `quiet` also take a `Focus`: `Tab` (a Tab stop, pressed by Space or Enter, as on sign-in) or `Skip` (clicks only, `Sense::CLICK`), which dialogs use because their keys are their own (`widgets/dialog.rs`). **`button::danger`** — `brand`'s shape in `danger_action`, for a main action that deletes something. **`button::text(ui, label, enabled)`** — a small action written out in `brand` at `sm` with no frame, for a row of controls where a button would be one box too many (*Clear filters*); clicks only, dimmed while disabled. **`button::link(ui, label, size)`** — a link inside the text around it (an episode's series line, a Settings note): `label` then a › in `ink_muted` at the caller's size, underlined while the pointer is on it, and a `Link` named by `label` to AccessKit.
- **`dialog::show`** — a dialog: an `egui::Modal` in a surface frame over the page dimmed with `scrim`, `heading_left`, `GAP_GROUP` under it. **`dialog::buttons`** puts its buttons at the bottom right, `GAP_ITEM` apart: `dialog::main` (`brand`) or `dialog::danger`, then `dialog::cancel` (`quiet`), all `Focus::Skip` and as wide as their label plus room for the loading spinner (96 at least). A list in a dialog (*Add to playlist*) is inset rows: `inset` at rest, `inset_hover` on the row Enter would pick, with the focus ring inside it while the keyboard put it there.
- **`avatar::paint`** — a pastel circle with the name's initial; the colour is stable per name across launches.
- **`AvatarRow::new(names, title, subtitle, label)`** — avatar, title, muted subtitle, as one button named by `label`. Inset fill, `inset_hover` on hover/focus, the focus ring (inside) on focus or `.highlighted(true)` (a list that keeps its own keyboard). Several names overlap as 14-point avatars (up to three, each parted from the one under it by a ring of the row's fill) for a group. `.status(colour)` puts a dot before the subtitle. At the right end, `.remove(tooltip)` adds a ✕ (a second focus stop), or `.action(label)` a compact `brand` button (30 tall, radius 10, `brand_hover` with the row) that is part of the row: a click anywhere on it presses it. `.focus(Focus::Skip)` for clicks only. **`avatar_row::person(ui, name, aside)`** — a person in a list that isn't a list of buttons: a 14-point avatar, the name in `ink` at `base` and an optional `xs` muted aside ("you"), 36 tall, a `ListItem` to AccessKit.
- **`RoundButton`** (`round_button.rs`) — a round button holding an icon (`RoundButton::icon`) or a person's avatar (`RoundButton::avatar`, 4 points inside the circle): no frame at rest and the icon in `ink_muted`; under the pointer an `inset_hover` circle and `ink`. `.on(bool)` makes it a toggle (selected to AccessKit): on keeps the circle with the icon in `brand`. Disabled is dimmed `ink_muted` at 45 %. `.ringed(true)` (or egui's focus) puts `focus::ring` round it, a circle round the circle (round the avatar for an avatar). Named and tooltipped by its label; `.tooltip(text)` gives it a tooltip of its own (the player's, with the key), and `.colours(Colours)` paints it in the caller's colours instead of the theme's (the player's, over the video). Sizes: 40 with a 24-point icon (the top bar), 30/18 (the SyncPlay panel's toggles), 30/18 (a list's ↑ ↓ ✕ handles as well), 28/`lg` (a field's trailing button), 40/22 and 48/26 (the player's control bars). `round_button::glyph` centres an icon on its own bounds, which the icon font needs.
- **Over a picture** - the floating bar's and a hero's controls, `button::frost`: `surface` at 82 % with a `surface_border` outline, so bright art doesn't swallow them. **`button::frosted(ui, icon, label, ringed)`** — `OVER_PICTURE` (44) tall, 62 wide plus its label (`button::frosted_width` measures it for a row that lays itself out first), `radius_control`, 20-point icon, `base` label; `surface` under the pointer. **`button::frosted_round(ui, icon, label, size, icon_size, on, ringed)`** — a circle (40/24 in the bar, 44/20 as a hero's toggles), `surface` under the pointer, and with `Some(on)` a toggle that says so to AccessKit and while on is `inset_hover` with a `brand` outline and icon (`None` is a plain button). **`button::brand_note(ui, icon, label, note, ringed)`** — `brand` 44 tall, 64 wide plus its label, and `note` (a resume point's "1h 2m left", `xs` at 75 % of the label's colour) under the label, the two centred together. All clicks only, named and tooltipped by their label; `ringed` draws a page cursor's ring.
- **`MediaRow`** (`media_row.rs`) — an item in a list (a season's episodes, a playlist's entries, the open season's episodes on a series): `inset` at rest, `inset_hover` under the pointer or `.highlighted(true)` with the ring inside, `radius_control`, `media_row::GAP` (8) apart, 10 inside. The wide image (radius 6), the heading in `ink` at `base`, a muted `sm` line, up to three lines of `sm` overview in `ink_muted`, and a round Watched toggle (36/20) level with the heading. `.compact(true)` is a season's episode: a 160×90 image, two lines of overview and a 32/18 toggle, in `media_row::episode_columns` of at least 420, so a 12-episode season fits in about a window. `.handles(…)` adds a playlist's ↑ ↓ ✕ (`list_row::handles`, round, 30/18) before the toggle, shown only while the row is active; the text keeps their room either way, so it doesn't reflow on hover. **`media_row::season`** — a series' season as a row 84 tall (poster, name, a muted line, a chevron), in `season_columns` of at least 300; the open one keeps `inset_hover` with the shared `brand` bar (`list_row::open_bar`) and the chevron turned up in `brand`. A `Button` to AccessKit, selected while open. **`media_row::entry`** — a playlist's entry on Spotlight's page, 62 tall and `inset_hover` only while active: its place's number in a 44-wide column, its poster 36 × 50 (radius 6), the name at `base` over the year and genres in `xs`, the runtime at the right and the Watched toggle beside it, and the ↑ ↓ ✕ (`list_row::handles`, 30/18) on the row that's active, whose room is kept either way so the text never moves. **`media_row::chapter(ui, images, image, name, start, current, ChapterColours)`** is a row of the player's chapters menu: 8 round a 128 × 72 thumbnail (radius 6), radius 10, 2 apart; the name at `base` over its start at `sm`, centred on the thumbnail. The current one is tinted `ChapterColours::current` with its name in `ink_current`, a hovered row in `hover`; the colours are the caller's since it sits over the video.
- **`ListRow`** (`list_row.rs`) — a one-line row of a list, painted and click-only because its list keeps the keyboard: a leading slot (`Leading::Icon(icon, colour)` at `lg`, `Number(n)` in `xs` `ink_muted` or the `brand` `Playing` mark, the last two in a 36-wide slot), a truncated title in `ink`, an optional `sm` muted `.detail` at the right, and `.handles(…)`, the ↑ ↓ ✕ shown only while it's active. Regular is `base` and 24 taller than the line; `.compact()` is `sm`, 36 tall at the default size. `.sunk()` gives a row its own `inset` at `radius_control`, as the Add to playlist dialog's, 6 apart; a plain row sits in **`list_row::block`**, one `inset` with a `surface_border` outline and 4 points inside, as the SyncPlay queue's, with corners concentric with it. Either way it's `inset_hover` under the pointer or while `.highlighted`, and `.ringed` draws `focus::ring` inside; `.no_hover()` is for a list whose highlight already follows the pointer. **`list_row::handles`** draws the three buttons at 30/18, 2 apart, for `MediaRow` too. Role and AccessKit label are `.role` and `.label`. **`list_row::open_bar(ui, rect)`** is the `brand` bar marking a row as open or selected: 3 wide and round at that width, 60 % of the row's height, down its left edge. The open Settings section's entry and a series' open season both use it.
- **`pill`** (`pill.rs`) — a fully round pill, sunk. **`pill::tag(ui, name)`** is the small static one: `inset`, a `surface_border` outline, `xs` text in `ink_muted`, with `pill::tag_width` so a wrapping row can break before one that wouldn't fit. **`pill::icon_tag(ui, icon, name)`** is the same shape with an icon before the name (`xs` size + 2, in `ink_muted`), for a tag that says what kind of thing it names (a Settings section's store). **`pill::filter(ui, name, Mark, highlighted)`** is the regular clickable one, at least 28 tall in `sm`: `inset` with the outline off, `brand` with a tick included, `inset` with a `danger` outline, text and minus excluded; `focus::ring` outside it when highlighted, and its state is in its AccessKit name.
- **`tabs::bar(ui, tabs, current, Colours)`** — equal tabs across the width, each an icon (18) and a label at `sm`, on a sunk track 40 tall at radius 12, the open one lifted off it. **`stepper::row(ui, label, keys, value, moved, Colours)`** — a value changed a step at a time, 36 tall: the label at `sm`, optional keys in a muted `xs` aside, and at the right a pill 128 × 30 of − value +. The reset (↺) shows beside the pill only once `moved`, so a setting at rest offers nothing to undo. **`segmented::show(ui, labels, current, Colours)`** — one short choice of a few on a sunk track 32 tall, each as wide as its label plus an equal share of the rest, the chosen one a pill whose left and right edges glide to a new choice over `motion::PILL` (200 ms, the first draw in place), a label's ink turning as the pill comes under it. All three take their colours from the caller, since they sit over the video, and none takes keyboard focus. The player's settings menu is built from them.
- **`countdown_pill::show(ui, label, icon, fraction, Colours)`** — a button that counts down, 44 tall and fully round: the label in `base`, then a 28-wide ring round a 16-point icon, closing clockwise from the top as `fraction` goes to 1 (`countdown_pill::progress`), or no ring for `None`. The colours are the caller's. The player's skip button is one in `over_video::BRAND`, with `BRAND_FOREGROUND` on it, and so is the up-next card's *Play now*, its ring the time left before autoplay (no ring without autoplay). Takes no keyboard focus; a button to AccessKit, named by its label.
- **`prompt`** (`prompt.rs`) — the rest of the player's prompts, 44 tall and fully round like the countdown pill so the prompts in the player's corner read as one family. **`prompt::close(ui, label, Close)`** is a 44-point outlined circle holding an X, named and tooltipped by its label (the up-next card's dismiss control, "Cancel"). **`prompt::quiet(ui, label, Quiet)`** is an outlined pill (the queue panel's *Save as playlist*). **`prompt::note(ui, text, icon, label, Note)`** is a pill on the caller's frame holding `base` text and, inside its right end, a compact action 36 tall (the resume prompt, "Resumed from 12:04" with *Start over*). Colours are the caller's; nothing takes keyboard focus. **`popup::over_video_frame(margin)`** is the surface they and the player's menus sit on: `over_video::MENU` with a `MENU_BORDER` outline, `popup::RADIUS` and a dark shadow.
- **`badge`** (`badge.rs`) — **`badge::check(ui, rect)`** is a 16-wide `brand` circle with a tick centred by its glyph, 4 in from `rect`'s top right corner (a watched card). **`badge::dot(ui, colour)`** is an 8-wide status dot beside a heading's note, and **`badge::dot_at`** places one, 6 wide (`DOT_SMALL`) in a row's subtitle. **`badge::label(ui, name, fill, colour)`** is `xs` text on a pill, 2 above and below and 8 either side, fully round at any text size; its colours are the caller's since the player's labels sit on the video (`over_video::SURFACE_SUBTLE`). `badge::label_width` measures one for a bar.
- **Cards** (`card.rs`) — image-first, with no surface round them: the picture at radius 12 (`image::RADIUS`; a panel's 22 is too round for posters), the title in `ink` at `sm` and a muted `xs` line under it; `poster_scaled_wrapped` (a phone library grid's poster) lets the title wrap to two lines before its ellipsis and `placeholder_scaled_wrapped` matches its taller text block. The played badge (`badge::check`) and the cursor's ring (`focus::ring`, inside) are `brand`. The progress bar (`progress::paint`, which a hero's, a season's facts' and the Downloads rows' bars share: a round track with the fill over its first part, the colours the caller's) is a round bar 5 tall, 10 in from the image's sides and bottom: a frosted track (white at 27 %) filled with `over_video::BRAND` in both themes, since it sits on the picture, over a black wash up the image's bottom 48 (eased in, 43 % at the edge) so its length shows on bright pictures too. Home's play button (`card::play_button`, under the pointer) is a `brand` circle in the image's middle with a soft shadow (0 × 4, blur 16) and the arrow centred by its glyph; with the pointer on it, it grows 10 % and turns `brand_hover`. A person card without a picture is their `avatar::colour` pastel with the initials at `2xl` in `avatar_foreground`, so a cast member has the colour their avatar has anywhere else. **`card::person_round(ui, cache, person, diameter, selected)`** is a person as a circle: their photo in it (or their initials on that pastel), with the name at `sm` in `ink` and their role at `xs` in `ink_muted` centred under it, cut short to the cell's width; `card::person_round_flush` puts the face at the cell's left instead, so a phone's first face is flush with the page's margin and a name as wide as the cell stays on the page. The item page's cast is round faces 88 across; the phone's are 64.
- **`hero`** (`hero.rs`) — the top of a Spotlight page: the item's backdrop edge to edge under three veils (the window's colour at the hero's height at 90 % solid over the left 360 and clear by 780, `backdrop::wash` over the top 110 for the bar, `backdrop::fade_into` over the bottom 120-220 by page), the words at x 40 - an optional brand overline, the item's Logo art at most 2.2 × 44 tall and 360 wide (white logos drawn in `ink` in the light theme, measured as they load; coloured ones as they are) or the name at 44, the meta line (`sm` `ink_muted` with the ★ in `warning`), an optional tagline, the synopsis 520 wide, the caller's actions in a `HERO_ACTION` (44) row and a 300 × 4 progress bar under them. `Hero::new(item, height)` and the item pages' knobs — `.flow()`, `.words_top()`, `.name_size()`, `.words()`, `.name_text()` (the name as given words, an episode's "S4:E1 · Name", whose meta then leaves the label out), `.overline()`, `.overline_link()` (with a ›, its click in `Shown::overline`), `.tagline()`, `.overview_lines()` (0 for none), `.actions_at()` (the actions at a fixed height with the words stacked up from them, Home's), `.tail()`, `.plain_meta()` (the meta line without the runtime, a show's, whose runtime is an episode's), `.fade()`, `.progress()`, `.turning(from, since)` (the item the page turned from: its picture crossfades out over this one and the words rise and fade in, the new item's buttons clickable from the first frame), `.phone(side)` (a phone's 300-point band, words under it, actions 48 tall), `.phone_overlap(points)` (how far a phone's words start above the band's bottom: Home's 50, an item page's 70) and `.art(request)` (a picture of the page's own, an episode's still, in place of the item's backdrop) — with `.show(ui, images, actions)` handing the actions' `Ui` to the page and returning the hero's rectangle and the overline's response. `hero::picture` is the picture and veils alone, for a page laying out its own words (a person's). The name and its overline are AccessKit labels even when painted (the logo included). `hero::time_left` is a resume point's "1h 2m left", `hero::ends_note` when it will be over in the reader's own time ("ends 23:41", `localtime`), for a Play or Resume note, `hero::genres` a meta line's tail and `hero::language_name` a track's language in words.
- **`season_line::SeasonLine`** (`season_line.rs`) — a show's seasons as one line: a poster 64 × 96 each, 20 apart (a sideways row, as a shelf, when more seasons than the window holds), its name `xs` centred under it, the open one ringed `brand` and the others under a 35 % veil of `backdrop_top`; then the rule and the open season's `Facts` (its name at `2xl`, one `sm` muted line, its progress 4 tall and 420 wide). A poster is a button (selected while open); the page's cursor rings it. Its `Shown` hands back each poster's response and the clicked season. A window too narrow for the facts beside the rail puts them under it.
- **`episode_card::EpisodeCard`** (`episode_card.rs`) — an episode in a show's grid: its still 16:9 at `image::RADIUS`, "3. Name" at `base` with its length at the right in `xs`, and two lines of its synopsis in `sm` `ink_muted`; the episode to play next carries a `brand` ring and play disc and its progress, and a watched one the played badge. The card is a button (a click opens the episode) with the disc a button of its own ("Play 3. Name", a click plays it); spoiler protection keeps its still and synopsis. `episode_card::columns(width)` is how many fit (about 348 wide each, 24 apart), and `card_width` their size.
- **`shelf`** (`shelf.rs`) — a titled row of cards: the title `xl` in `ink` (a chevron after it in `ink_muted` when it leads to a page), and at the row's right end two `RoundButton` arrows, 32 across with 20-point icons, shown once the row overflows and dimmed at its end. The title row is the arrows' 32 tall. **`shelf::row(ui, id, gap, padding, cards)`** is the sideways row alone, without a title, for a phone's seasons and episodes (their names sit elsewhere).
- **`code::show`** — a code to read off: inset, 36 pt monospace split in two halves, copy button at the right end that turns into a check mark for 1.5 s.
- **`surface::notice(ui, Kind, text)`** — a message under the heading: a box tinted with the kind's colour at 10 %, a 1 pt outline in it, `radius_control`, 12 × 9 margin, then the kind's icon (the toasts' icons, `lg`) and the message in `ink` at `base`, wrapping under itself rather than under the icon. Kinds: `Danger` (something failed), `Info` (something to know), `Success` (something worked), `Warning` (something to weigh before going on). The icon names the kind to AccessKit ("Error", "Information", "Success", "Warning"), so the kind isn't told by colour alone.
- **`focus::ring(ui, rect, radius, Place)`** — the keyboard's ring, wherever the keyboard (egui focus or a page's cursor) sits on something: 2 pt `brand`, the same on every widget and page. `Place::Outside` for free-standing controls (bar buttons, selects, pills, the item page's actions): 2 pt clear of the control, with the control's radius plus the gap, so a circle gets a circle and a pill a pill. `Place::Inside` for rows and cards, on their own edge, since the lists and scroll areas they sit in would clip a ring outside them. **`focus::ring_widget(ui, &response)`** rings an egui `Button` or `TextEdit` on the theme's widget radius.
- **`label::muted`, `note`, `title`, `heading`, `overline`** — the text styles beyond body text, as `RichText`: `muted` is `sm` `ink_muted` (a waiting or empty line, a field's label, an aside), `note` `xs` `ink_muted` (a panel's status or hint), `title` `base` strong `ink` (a panel's or group's title), `heading` `xl` `ink` not strong (a page's section heading: a shelf's title, a list's heading), `overline` `xs` strong capitals in `ink_muted` (a heading over a menu's or a panel's section). Over the video (the player), recolour with `.color(…)`.
- **Popups** (`popup::PopupMenu`, `popup::panel`, tooltips, toasts) — a `surface` with its `surface_border` outline and `theme::popup_shadow`, the surface's shadow colour at 0 × 6 offset and 20 blur (a surface's is 12 and 40). **`popup::frame(tokens)`** is that frame without radius or margin. Menus: radius 16, 6 pt round the rows, the highlighted row an `inset_hover` pill concentric with the panel (radius 10), a danger row's highlight `danger` at 14 %, separators in `surface_border`. A `toggled` row carries its own checked or unchecked icon and is a `MenuItemCheckBox`; `stay_open_on_toggle` keeps a multi-select open after each pick, until Esc or a click outside. Tooltips are egui's `Frame::popup`, which `theme::visuals` gives the same frame at radius 10 with a 10 × 6 margin; dialogs set their own frame on the `Modal` so they don't take the tooltip's. **`popup::panel`** is a popup laid out like a small surface rather than a list of rows (the SyncPlay panel): the menus' frame and placement with `popup::PANEL_PAD` (16) inside. **`popup::panel_heading(ui, title, status, line)`** is its top: the title (`label::title` at `lg`) with an optional status dot and note at the right end, over a muted line saying what the panel is for. **`popup::panel_section(ui, title, height, right)`** is a section's overline `height` tall, with the caller's controls at the other end.
- **`toggle::switch(ui, &mut on, name)`** — an on/off switch, 40 × 22: a pill track sunk like an inset while off (`inset`, `surface_border` outline, `ink_muted` outline and `inset_hover` under the pointer) and filled with `brand` while on (`brand_hover` under the pointer), with a round knob 3 pt inside it, `ink_muted` off and `brand_foreground` on, so the state reads without colour too. The knob slides over egui's animation time (none with the animations setting off). Focusable: Space or Enter flips it, and `focus::ring` sits outside it. A `Switch` to AccessKit, named by the setting, with its state. Settings' flags are switches. **`toggle::row(ui, on, label, Focus, ringed)`** is the switch with its label across an inset row (`inset`, `inset_hover` on hover or while `ringed`, `radius_control`, 12 × 9 padding): the label in `ink` at `base` at the left, the track at the right, the whole row the target and one `Switch` to AccessKit. It doesn't flip itself, so the caller can refuse while busy; `Focus::Skip` keeps it out of egui's focus for a dialog that moves its own highlight (`ringed` then draws `focus::ring` inside it). The playlist dialog's sharing is one. A list that ticks several things (genres, tags) keeps `popup::row`'s ticks rather than switches.
- **`select::select` / `select::button`** — sunk like a field: `inset` fill, `surface_border` outline that darkens to `ink_muted` under the pointer, `radius_control`, the value in `ink` at `sm` and a muted caret; the keyboard gets `focus::ring` outside it. Its height is the caller's (32 by default, the toolbar's). Its list (`PopupMenu::over_anchor`) opens over the box rather than under it, at least as wide, with the chosen value's row lying on the box middle on middle and its label starting where the box shows the value, and the tick at the row's end; it doesn't slide in. A list long enough to filter or scroll hangs under the box as other menus do. Over the video it draws in the dark theme (`PopupMenu::dark`). **`select::frosted`** is the same box over a picture, frosted as `button::frost` (the item page's version picker, under its hero). **`select::toggling`** is the same control for a checkbox list: it stays open as rows are picked and keeps its row order until it closes.
- **`track_picker`** (`track_picker.rs`) — one select for two independent choices. Its opener is 340 × 40: the audio choice with `ICON_VOLUME_UP` on the left, a `surface_border` hairline, the subtitle choice with `ICON_SUBTITLES` on the right, and a muted caret at the far end; `radius_control`, `inset`, the field's outline, `focus::ring`, and a `ComboBox` to AccessKit named for the title (*Movie tracks*), its value naming both tracks (*Audio: …; Subtitles: …*) and its tooltip carrying both full values. Narrower than 340 it keeps a smaller inset, icon and font, and an unset track shows *Jellyfin* rather than *Jellyfin default*. Its panel is up to 470 wide, narrowing to the room beside an opener at the column's right edge rather than opening off the window: a `lg` heading over a muted help line, a `field::with_leading` search field with `ICON_SEARCH`, overline Audio and Subtitles column headings, and one row per language with those two `RoundButton`s. The chosen button is `brand`; the others are `ink` at 48 % (disabled ones dimmer still), and a row tints `brand` at 12 % for one chosen track and 22 % for both. Off's Audio button is disabled, and the keyboard lands on its Subtitles instead. The Jellyfin default row carries a muted line naming the server's own choices (both, or the one it knows), or says the server chooses per title only when neither is known. The rows scroll past 340 points under the fixed search field. With touch the panel is a `sheet::show_pinned`: heading, help, search, column titles and *Done* stay pinned and only the languages scroll; on the desktop *Done* sits under the list. Pressing a button returns the row and track without closing the panel; a *Done* button closes it, as do Esc, Back and a click outside. Up/Down walk the rows and scroll the highlight into view, Left/Right switch sides, and Enter/Space press only a row that's still visible; the caret keys stay the focused search field's, and Tab toggles between the field and the rows. The search field and *Done* keep a finger's 48-point target without drawing larger.
- **Toasts** (`toasts.rs`) — 340 wide in the bottom-right corner, 8 apart, each a popup surface with 14 pt padding: the kind's icon (20 pt, named to AccessKit like a notice's) on the first line, the title in `ink` at `base` over the text in `ink_muted` at `sm` (the text alone is in `ink`), and at the right end, centred on the toast, the action as a compact `brand` button (30 tall, radius 10) and a round close button that fills `inset_hover` on hover. Both buttons are `Sense::CLICK` only, so a toast never takes the keyboard from the player. A new toast slides in from the right by 16 pt as it fades in (`motion::TOAST_IN`); one whose time is up or whose close was clicked fades and slides out (`motion::TOAST_OUT`), takes no clicks while it goes, and its room then closes so the toasts above glide into place rather than jumping.
- **`mascot::watching(ui, rect, Watch, shadow)`** — the mascot reacting to the view: `look_at` (a caret or the thing being read), `eyes_shut`, `puzzled`. Its place is allocated first but it's painted last, so it follows this frame's caret. `mascot::loader` and `mascot::confused` remain for pages.
- **`state::spinner`, `empty`, `error`, `message`** — what a page shows instead of its content, centred in the space it has left. The page mascot (96) always sits in a small glow (`backdrop::glow`, radius 200, centred 18 below it). `spinner` is the loader; `empty` the confused mascot over a `base` `ink_muted` line 16 below; `error` the confused mascot over a danger `notice` at most 420 wide and a `brand` *Retry* (120 wide, `GAP_FIELD` under the notice), returning whether it was pressed; `message` a lone `base` `ink_muted` line (a note with nothing to retry). **`state::icon_message(ui, icon, message)`** is the compact one for a panel or a popover: the icon at 26 in a 48 `inset_hover` circle, the `sm` `ink_muted` line under it, `SPACE.sm` above and below each.

## Anatomy of a screen

The sign-in screen, as the template:

```
backdrop (gradient over the window)
  glow (centred a little below the mascot, radius 360)
  mascot (160, 16 gap above the panel, no shadow — it floats)
  surface
    heading: title / subtitle
    [notice]              — while something failed, or the warning of the unencrypted step
    [waiting line]        — while the server is starting
    step content          — rows, fields, code
    brand button          — the one main action
    [quiet button]        — the alternative
  aside under the panel   — subtle link, or a muted note ("Works with Jellyfin 10.11 or newer")
```

The restoring screen is the same backdrop and glow with only the mascot, so a launch that does need the form doesn't flash.

Settings is Spotlight's on the desktop and a tablet (below), and a list of its sections on a phone (under the phone's frame). A row too narrow for its control beside the words (a small tablet's column) puts the control under the text, at the right.

Integrations holds optional server plugins: their availability, access, setup and the preferences that change what each one does (LAPSE's auto-select and delay-reset switches in Subtitle sync; Intro Skipper's skip actions in Intro Skipper, which save to the device config like any This device row). A plugin's row is its state and, at the right, compact round buttons: the refresh that asks the server again and, for Intro Skipper, *Open Jellyfin*; the row saves nothing, so its tooltips name the actions rather than a config key.

The account section shows the user, server and address as one `AvatarRow` that isn't a button target, with the server's version under it.

Playback languages' three rows are one `track_picker` each: *Movie tracks*, *Series tracks* and *Anime tracks*. The opener shows both current choices at once, and the panel sets the two independently from one language list, so the section is three rows rather than six. The Jellyfin default row's second line is the server's own `UserConfiguration` preferences, already loaded for the Languages section, not a promise of the track a title will play.

The frame of a phone in portrait — a floating top row and dock (a desktop and a tablet lay out as *Spotlight*, below) — and the SyncPlay panel:

```
top row (floating over the page, 56 from the window's top)
  mascot (28 on a disc 40)  — on a tab; on a pushed page a Back disc 40 takes its place
  Search · SyncPlay · [Cast] · account
                           — round buttons 40/22 on `surface`, 8 apart; Settings is in the
                             account menu; Search opens the Search page, whose field takes the
                             keyboard
SyncPlay panel (popup::panel, 340 wide)
  heading: title (label::title at lg) [· status dot + note] / muted line
  not in a group:
    JOIN A GROUP           — overline
    AvatarRow per group    — members' avatars, name, "who · state", brand Join
    New group              — quiet beside groups, brand with none (groups icon + muted line above it)
  in a group:
    WATCHING · n           — avatar_row::person per member, "you" on the user
    QUEUE  [shuffle][repeat] — round toggles 30/18
    list_row::block        — compact ListRows: ▶ in brand or the place number, name; ↑ ↓ ✕ on
                             the active row, focus::ring on the keyboard's
    Leave group            — button::quiet_danger
```

On a phone in portrait (`layout::Size::Compact`, touch under 600 points wide) the page runs edge to edge under the frame, and the tabs live in a floating dock on a tab's own root page:

```
dock (8 above the gesture bar, 24 in from each side, 60 tall, radius 30)
  fill                     — frosted surface @ 82 %, surface_border outline, a soft shadow
                             (0 × 6, blur 24, black 27 %)
  tabs                     — the desktop bar's: Home, each library of the user's views,
                             Favorites; the open one a brand pill 48 tall with its icon and
                             name, the others an icon only in ink_muted, sharing the width.
                             Libraries that don't fit fold into a More tab before
                             Favorites, which opens a menu of them. A pushed page has no dock
                             (so it opens no tab); Back returns to the tab it came from
  both the dock and the top row slide away while the page scrolls down (0.2 s, cubic out;
  the row up, the dock down) and come back as it scrolls up or reaches its top; the soft
  keyboard hides the dock
```

The dock draws only on a tab root (Home, a library's own grid, Favorites), so pages keep room at their end for it there (`layout::page_end`, 0 on a pushed page); a pushed page (an item, a folder, Search, a person, Downloads, Settings) runs to the bottom with Back in the top row. Pages keep 16 from the sides there (`layout::side`). A page that isn't headed by a picture keeps the top row's 56 at the top of its own scroll content (`layout::bar_room`), so it goes away with the page; Settings' list and section pages instead have a solid 56-point top bar with Back, the page's title and the frame's buttons, a hairline under it, and the page clipped below it (`layout::solid_bar`; `bar_room` is 0, and the bar stays while the page scrolls). The dock's libraries are asked for again, backing off, when the server can't give them, so the tabs fill in once it answers. On Home and an item's page the picture runs up behind the top row, which darkens the top 110 (`backdrop::wash`).

Home leaves out *My Media* there, as the libraries are the dock's tabs.

The pages keep 16 from the sides there (`layout::side`); the item page and the player have their own layouts there (below). Touch targets are 48 at least: lists draw their rows that tall, and smaller controls keep their size and sense 48 round their centre.

Menus and popovers open as a bottom sheet with touch (`widgets/sheet.rs`), except the frame's (the account menu, SyncPlay, the dock's More), which drop down from their buttons as on the desktop, with the sheet's rows and at least 280 wide: a sheet from the bottom would seem to come from nowhere. The sheet: `surface` with its outline and the popup's shadow, `radius_surface` on its top corners only, at most 560 wide and centred, running under the gesture bar with its contents kept above it (or sitting on the soft keyboard). A 32 × 4 handle in `ink_muted` at half strength, then the title at `lg` in `ink`, then the rows: 56 tall, `base` text, 24-point icons, 16 inside an 8 margin, `inset_hover` while pressed, a chosen row's tick in `brand`, separators edge to edge. The page dims to black (59 % in the dark theme, 43 % in the light) as it rises (240 ms, eased out). It scrolls past 85 % of the screen's height; a tap on the page, Back, or a pull down on the handle or title past 30 % of its height (or a flick) closes it.

One main action per view holds here as elsewhere: with groups to join, each row's *Join* is the `brand` one and *New group* is `quiet`; with none, *New group* is `brand`.

The desktop player's settings menu (on a phone it is the full-screen screen described under the phone player, with the same tabs and rows):

```
popover (over_video, 340 wide, popup::RADIUS, 12 inside, hung from the gear whichever button opened it)
  Audio, top to bottom:
    Delay                  — stepper::row
    separator              — popup::separator_in
    audio tracks           — popup::row, 5 before they scroll, the playing one ticked in BRAND
  Subtitles:
    Second subtitle        — a row naming the track; its menu (over_video_frame, 6 inside) opens
                             beside it with the same rows
    separator
    Delay, Size, Position  — stepper::row, Delay with z x
    separator
    Search for subtitles…  — a popup::row with its icon
    separator
    subtitle tracks        — Off first, the playing one ticked
  General, one line each, 36 tall like a stepper's row: the label at sm with its keys, the
  control in the rest of the line
    Info  i                — Off and On, segmented::show at the right, as wide as a stepper's pill
    separator
    Deinterlace            — Off and On, the same
    separator
    Aspect  a              — select::button in the column a stepper's pill takes, its list over
                             the box as every select's (popup::over_anchor, over_video_frame)
    separator
    Sleep                  — stepper::row
    separator
    Speed  [ ]             — the same select for 0.5× to 2×, or the "Normal in SyncPlay" note at
                             the right in a group
  separator
  tabs::bar                — Audio · Subtitles · General (no Subtitles without any), at the bottom
```

The tab's main choice (the tracks, the speed) is the row nearest the tabs: the popover opens upward from the gear, so that is where the pointer arrives, and the least-used pickers — the second subtitle, the overlay's toggle — sit furthest up. The chapters menu shares its frame. The menu changes height between tabs: a new tab draws its pass again, since the popover hangs from the gear by its last height, and its rows drift in from the tab's side.

The player's prompts and chapters:

```
up-next card (popup::over_video_frame, 360 wide, 12 inside, bottom right)
  still                    — 336 × 168 (2:1 cover crop), radius 10, the next episode's
                             landscape image through spoiler protection
  top scrim                — black 70 % down to 0 over its top 86
  UP NEXT                  — label::overline, muted, 14 from the still's top left
  name                     — base, strong, under the overline
  bottom scrim             — 0 up to black 80 % over its bottom 96
  [Play now ◔] [Cancel ✕]  — countdown_pill (BRAND, its ring the time to autoplay) · prompt::close,
                             together at the still's bottom right, 12 from its edges
resume prompt              — prompt::note: "Resumed from 12:04" in base, Start over in BRAND
chapters menu (over_video_frame, 6 inside)
  rows                     — media_row::chapter: 8 round a 128 × 72 thumbnail (radius 6),
                             radius 10, 2 apart; name in base over its start in muted sm,
                             centred on the thumbnail; the current one tinted BRAND at 16 %
                             with its name in BRAND
```

The item page on a phone (`layout::Size::Compact`, `views/item/compact.rs`; a desktop's is Spotlight's, below) is Spotlight's page in the phone's frame: the item's picture in a band at the top, the words under it, one main action and More.

```
backdrop in a 300 band at its own shape, washed under the top row (0.8 over 110) and faded
  into the page over its bottom 140; an episode's still, or its series' backdrop, where its own
  backdrop is missing
words at the page's 16, overlapping the band's fade from 70 above its bottom:
  logo (260 × 84 at most; the name at 34 without one, two lines) · meta line (sm, ink_muted:
  year · runtime · rating · ★ score; a show's year · seasons); an episode has its show's name
  (xl, a chevron after it) over its own, opening the show
  Resume (or Play)      — brand_wide across the width less 58, 48 tall, radius_control; its left
                          part darker as far as it's watched (black 18 % dark, 24 % light); the
                          note at its right (xs, brand_foreground 80 %) says "2h 15m left · ends
                          22:24" (Resume) or "ends 23:41" (Play); a show's says "Resume S4:E1"
                          and the time left
  More                  — frosted round 44 (a finger's 48) beside it, 14 after Resume
tagline                — base, ink_muted, 1 line
synopsis               — base, ink, 4 lines (a show's 3), then More / Less in brand (sm, strong)
episodes               — on an episode's page: its season's shelf, started on it and it ringed
chapters               — the shelf of today
genres, studios, tags  — quiet pills, each group under its name
Cast & crew            — round faces 64 in 84-wide cells (10 apart), the name sm and part xs
                         centred under each on up to two lines; someone with two parts once
More like this         — posters 112, 10 apart, three across
extras                 — trailers and featurettes as landscape cards, last
```

A show's page is the same top for its series, then:

```
seasons               — posters 64 × 96, 12 apart, in a sideways row; the open one ringed brand
                        (2.5) with its name in brand, the others under a 35 % veil of
                        backdrop_top, names xs centred under them
the season's facts     — sm, ink_muted, its name being under its poster:
                        "2026 · 19 episodes · 1 under way, 18 to watch"
episodes              — one sideways shelf of stills 280 × 157.5 (radius 8), 14 apart, scrolled
                        so the next episode is first whatever the season; the next one ringed
                        brand (2) with a play disc 48; a tick on a watched one, a bar on one
                        under way, and a long press for its menu; under each "2. Name"
                        (base, one line) with its length (or time left, xs) at the right and
                        three lines of overview (sm, ink_muted); a tap opens it, the disc plays
then its genres and studios, Cast & crew and More like this, as a film's.
```

Item shelves start at the page margin and scroll to the screen edges.

More opens `widgets/sheet.rs`'s bottom sheet over the dimmed page: a handle, the item's name (lg, ink) with "year · runtime" (sm, ink_muted) at the right, then the actions in groups split by a 1 pt `surface_border` hairline across the sheet (8 above and below): playing it (From start, Shuffle, Trailer) and what it plays with (Audio and Subtitles, each with the track it starts with at the right, opening the tracks) | keeping track of it (Mark watched, Add to favorites, Add to playlist, a playlist's Edit and Delete) | the file (Download with its size at the right, of the version picked below, or how far it has come, Search subtitles, Sync subtitles, Media info) | the versions, where there's more than one. Rows are 54 tall: the icon 22 in `ink_muted` (brand while a toggle is on), the label base in `ink`, a note at the right (xs/sm, ink_muted). A toggle names its state (Mark unwatched, Remove from favorites). The sheet takes the keyboard as the menu it replaced did: its first row has the focus, arrows walk the rows, Enter picks, Esc closes. Swipe down, a tap above or Back closes it, and picking a row closes it and runs the action.

The player on a phone (touch, `views/player/phone.rs`), over the video edge to edge, the controls inside the safe area (the larger side inset on both sides, then 12), chosen over a centre cluster with the menus at the top and a labelled row under the seek bar:

```
veil                   - over_video::VEIL over the whole window, cutout band included, SCRIM
                         down from the top and SCRIM_STRONG up from the bottom
top                    — Back 44 · title (lg) over the episode line (sm, MUTED_FOREGROUND)
                         ……… [SyncPlay] [Transcoding] · PiP · Aspect ratio (lit while not Fit) ·
                         Chapters · Subtitles (a toggle, BRAND while on; a long press opens its
                         tracks) · Settings (tune), 44/24
middle                 — play/pause 72 on a SURFACE_SUBTLE disc; the 10-second skips 56 at
                         ±112; previous and next episode 48 at ±212 (closer on a narrow screen)
bottom                 — the clock (sm, a tap switches to the time left) and the speed badge,
                         over the seek bar in a 40 row across the safe area
skip pill              — at the safe area's right, above the clock, staying there whether
                         the controls show or not
up next                — in the skip pill's place, one row: a 72 × 41 still of the next
                         episode (radius 6), "Up next" over the name (160 wide), Play now and
                         the X close button, 8 inside, so it fits under the middle's buttons
full-screen settings  - the phone's settings are a separate full-window screen in MENU
                         (its veil and scrims cover the window under the cutout, while the
                         controls stay in the safe area): Back, "Playback settings" (xl) over
                         "title · episode line" (sm, muted) at the top, tabs down a left rail
                         216 wide on TAB_TRACK (Audio, Subtitles, General; the open one
                         MENU_INSET_HOVER, 52 tall), and the open tab's rows on a MENU_INSET
                         pane 18 radius with 24 inside (General's rows 60 tall, their controls
                         centred: speed, aspect ratio, deinterlace where mpv plays, sleep timer
                         and playback info, then VERSION when there are versions; a non-Fit
                         aspect shows as a badge over the seek bar's clock).
                         Opening it pauses playback and closes it (Back, Escape, the settings
                         button) resumes when it was playing; cutting the picture with the
                         settings open is an error.
chapters sheet         - an egui::Modal at the right, 360 wide and the full height, MENU with
                         MENU_BORDER, 16 radius on its left corners, 16 inside, SHEET_BACKDROP
                         over the whole window beside it: the title (lg) and a close button
                         36, then the chapters' rows
```

The library page (a phone's toolbar fits the sort, its order and Filters in one row at the top of its scroll, below):

```
toolbar (the top of the grid's scroll, 40 from the window's sides)
  Movies 48 items          — label::page_title at 34, the count (sm, ink_muted) on its baseline
  Progress · Rating · Genres and tags · Year · Resolution
                           — control pills 36 tall, inset, radius 18, a caret on those that
                             open a menu (a sheet with touch), brand while the filter is on;
                             from the left, wrapping in a narrow window
  Clear filters            — button::text: brand, only while something is filtered
  Sort [Name ▾] (↑)        — the sort pill and its order (RoundButton 36/20) at the right end
jump bar (right edge, while sorted by name)
  # A B …                  — ink_muted at 11; the first row's letter (by its first card's name,
                             past a leading article) brand at 13; an inset_hover pill in ink
                             under the pointer; each a Button "Jump to X", the current selected;
                             a drag along it shows the letter it's on in a brand circle 56
                             across, 24 left of the bar at the finger's height, the letter in
                             brand_foreground at 2xl
phone toolbar (layout::Size::Compact; the top of the grid's scroll)
  title                    — label::page_title at 34, the count (n items, sm, ink_muted) on
                             its baseline after it
  controls                 - one row fitting the width, 8 apart: the sort pill
                             (`select::pill_with_label`, `Sort: <choice>` at `sm`, at least
                             126 wide, truncating longer choices) and its order (RoundButton
                             36/20) at the left, Filters (at least 104 wide, caret, brand
                             while any filter is applied) at the right; inset, 36 tall,
                             radius 18
  Filters sheet            - rows with the current choice for Progress, Rating, Genres and
                             tags, Year and Resolution, then Clear filters (separated): a pick
                             opens that filter's choices as a sheet, Genres and tags its own
                             sheet, Clear filters clears them
phone grid                - posters between the 16-point sides, 12 apart, as many columns
                             in every sort (the letter bar takes the margin), titles on two lines
                             (`card::poster_scaled_wrapped`, 6 under the poster, 2 to the year)
                             and 24 under the last row; on a tab root the grid's viewport ends
                             above the dock's 68-point strip, with a 32-point fade into the
                             backdrop at its bottom edge
phone jump bar (the grid's right margin, while sorted by name)
  # A B …                  — ink_muted at 10, the first row's letter (by its first card's
                             name, past a leading article) brand at 11; the bar 16 wide in
                             the page's right margin, from the rows' top to the grid's bottom;
                             each a Button "Jump to X", the current selected; a drag along it
                             shows the letter it's on in a brand circle 56 across, 24 left of
                             the bar at the finger's height, the letter in brand_foreground
                             at 2xl
genres and tags popover (popup::panel, 380 wide; a sheet with touch)
  search                   — field::with_leading + field::leading, search icon in its left end
  chosen pills             — the ones picked so far
  GENRES / TAGS            — overlines over the pills
  pills                    — 12 inset, full radius: inset + surface_border off (inset_hover
                             under the pointer), brand + tick included, inset + danger outline,
                             danger text and minus excluded; focus::ring outside the highlighted
```

The Search page on a phone (`views/search.rs`) puts its field in the top row after Back, and the kind pills and results under it:

```
top row                    — Back, then the field across the rest: 48 tall, radius 24,
                             inset, a 2 pt brand outline while it has the keyboard, the
                             search icon in its left end and a clear button while it has text
kind pills                 — one row scrolling sideways: All, Films & shows, Episodes and
                             People, each with its count; inset 36 tall, brand while chosen,
                             the ones with nothing muted and taking no tap
Films & shows / Episodes / People
                           — a heading at xl, then:
                             films and shows as posters three across (110 wide, 14 apart),
                             episodes as stills 220 × 124 in a sideways row, people as round
                             faces 64 in 84-wide cells (0 apart) in a sideways row, their
                             names sm centred under them
empty                      — the recent searches as pills with Clear at their heading's
                             right, then Recently added as posters three across
```

Favorites on a phone (`views/favorites.rs`) keeps the desktop's page at the phone's metrics:

```
title                      — Favorites at 34, then "6 films · 4 shows" (sm, ink_muted) under it
a shelf per kind           — its title (xl, ink) with See all (sm, brand) at the right, then a
                             sideways row 12 below it: posters 112 wide or shows and episodes
                             as landscape cards 220 × 124, 12 apart; a tap opens the item, See
                             all opens that kind's favorites grid
```

On desktop and tablet the library's pills are the top of its scroll too, wrapping rather than scrolling.

A person on a phone (`views/person.rs`) is the desktop's page at the phone's size, headed by the film it was opened from:

```
band 220 tall              — the film or show whose cast the person was opened from (its series
                             for an episode; from Search, the first of their works with a
                             picture), cropped to cover, the page colour @ 55 % over it,
                             backdrop::wash over the top 110 and fading into the page over its
                             bottom 110 (hero::phone_picture)
portrait 110 × 165         — radius lg, a soft shadow (0 × 6, blur 20), overlapping the band's
                             bottom by 110 at the page's 16; their initials on their pastel
                             without one
beside it, 64 down         — the name at 26 (two lines, then …), 6 under it "Actor · Born 17
                             August 1943 in New York, USA" (sm muted, three lines)
biography                  — base, 20 under the portrait, five lines, then More (sm brand)
In your library · n        — a sideways shelf of posters 112 wide, 10 apart, three across
```

Downloads on a phone (`views/downloads.rs`) is the desktop's at the phone's size, each row's state on a line of its own:

```
title                      — Downloads at 34, "4 items · 9.6 GB on this device · 212 GB free"
                             (sm muted) and the 6-tall bar of the space they take
a row each, 12 apart       — surface, surface_border outline, radius lg, 100 tall: poster 51 × 76
                             (radius 6) at 12 in; the name (base) 14 down, the quality and
                             size (sm muted) at 38, and at 62 where it stands: On this device
                             in success with a tick (16), the transfer's bar (4 tall) with
                             "45% · 2 min" (xs muted) at its right, Paused or Waiting (sm
                             muted), or Couldn't finish in danger with a mark (16), the reason
                             in the row's tooltip
buttons                    — two round buttons 40/20 at the right, framed (inset with a
                             surface_border line, the icon in ink), a finger's 48 apart: Play
                             and Delete, Pause (Resume once paused) and Cancel, or Retry and
                             Remove
```

Settings on a phone (`views/settings.rs`) is a pushed page with no dock: its list of sections and each section's own page use a solid 56-point top bar with Back, the page's title and the frame's buttons, and start clipped below its hairline (below); each section opens on a page of its own:

```
the list
  title                    — Settings at 34, 16 above the field
  search field             — 44 tall, radius 22, the search icon in it and a clear button
                             while it has text; typing replaces the list with what it finds,
                             as section pages one after another
  per store                — its overline (xs muted), then its sections as rows at least 48 tall: icon
                             20 in brand at 12 in, the name (base, ink) wrapping from 42, a chevron in
                             ink_muted at the right, a hairline from the name's edge between
                             rows; inset_hover while pressed. Stores in order: This device,
                             Integrations, Jellyfin server
a section's page
  heading                  — the desktop's: an inset_hover disc 40 with the icon in brand, the
                             name at 2xl and the store as a pill, the store's line under it on a
                             store's first section; 20 under it the rows
  rows                     — straight on the backdrop, a hairline under each, 14 above and below
                             the text. Long names and descriptions wrap clear of the control.
                             Select pills can use the space beside short labels. Wide controls
                             that need more room go below the text, aligned right.
```

## Spotlight: the desktop layout

On desktop and tablet (anything not `layout::Size::Compact`) the app is laid out as *Spotlight*: pages lead with the item's own picture, edge to edge, and navigation floats over it. Colours, type, radii and the widgets stay the cozy ones. A phone in portrait has Spotlight's look in its own frame: the floating top row and dock above, and the pages below (`Home` in the phone's section).

### The desktop app since the refresh

The desktop app (`crates/rune-shell`) has its own arrangement of Spotlight, below; where it says nothing, and on a tablet, the rest of this section holds.

```
bar (over the page, its row 42 tall from y 21, 56 in from the window's sides)
  left                   - the mascot (42) on Home and on a tab's own page, else Back as a bare
                           arrow; then the tabs as plain words (base, 15 a side, no pill): the
                           open one ink and medium over a 3-tall brand line, the others
                           ink_muted. What doesn't fit folds into More, before Favorites. A
                           film's or a show's page has its library's tab open
  right                  - Search as a box 300 wide that opens the search page (a round button
                           under 1100 points, nothing on the search page itself), then SyncPlay,
                           Cast and the account, 42 each and 10 apart
  scrolled               - the page's top colour fades in behind it once the page is 16 down
```

**Colour from the poster**: a film's, a show's, a collection's and a playlist's page takes the hue most of its poster is (`theme::hue_of`, `Look::tinted`): backdrop, surfaces, words and brand, with the lightness of the usual tokens and the brand moved until its words read at 4.6:1. A grey poster leaves the page lavender. Every other page is lavender.

**A hero's picture** covers the right 84 % of the window, dim behind the words (38 % in the dark theme, 16 % in the light) and whole from 960 points on, and runs on under the section below it. No veil and no wash.

**Home**: the hero takes 52 % of the window's height (440 to 600) and shows five random picks that haven't been watched or started (`hero::unwatched`). Play and Details, both 52 tall, stay put as the picks change. At the right the five are stills 124 x 70 that show their pick; the one on show has a brand ring and its turn running along its foot, which holds where it is while the pointer or the cursor is on the hero and goes on from there. They shrink before they reach the buttons. *Continue Watching* is wide cards filling the row (five from 1600 points, four from 1150, three from 850, else two) with the title, the time left and the progress written on the picture. Latest Movies and Latest TV Shows are a full row each, nine posters across at 1920.

**An item's page**: Play or Resume on a line of its own, 52 tall; Resume is 340 wide or more, its watched part darker, with what's left and when it ends beside the word. Under it the other actions with their names, 44 tall, and More. Then:

```
chapters                 - one strip as wide as the page and 148 tall (40 without pictures), each
                           chapter as wide as it is long, the watched ones at 42 % and a brand
                           line where it was left; the name under it, its number where the name
                           has no room. Under 44 points a chapter on average it's the shelf of
                           cards
cast, more like this     - side by side from 1400 points, the posters 137 wide with the larger
                           share; else one under the other
```

**A show's page** leads with the episode to watch next: the show's logo or name small, "Up next, S1:E4" in brand, the episode's name at 46, its facts and overview, over its own still. The still gives way to the show's backdrop when it's narrower than 900 pixels or would give away an unwatched episode. With nothing next it leads with the show. The seasons are cards 330 wide: name, "3 of 6 watched", and a mark per episode (filled when watched, outlined for the next), or one bar past 40 episodes. The open season's episodes are a grid of cards near 284 wide (six across at 1920) with three lines of overview; the Watched toggle and the play disc show under the pointer.

**A library**: name (30), count, filters, sort and order in one row, the filters wrapping when there's no room; posters nine across at 1920. The letters run down the whole window, 30 in from its edge.

### Spotlight as first laid out

The bar floats; it takes no room:

```
bar (over the page, 76 tall, its contents centred at y 38, 32 from the window's sides)
  app icon (32)            — on Home; when there's somewhere to go back to, Back takes its place:
                             a frosted disc 40 with the back arrow (22) (`button::frosted_disc`)
  tabs (centred)           — one frosted pill (surface @ 82 %, surface_border, radius 21, 42 tall,
                             4 inside): Home, each library of the user's views in their order,
                             Favorites; each tab sm text with 16 a side, the open one a brand
                             pill (radius 17) with brand_foreground text; none open on Search,
                             a person, Settings or Downloads. The pill takes the room between
                             the left and right clusters less 16 a side; libraries that don't
                             fit collapse, from the end of their list, into a last More ▾ tab
                             before Favorites, which opens a popup::panel menu of the hidden
                             tabs with the open one ticked. Home and Favorites never collapse.
                             The keyboard reaches More and its menu; a tab's focus ring is the
                             bar's (`focus::ring`), and no tab's hit area reaches past the pill.
  Search · SyncPlay · [Cast] · account
                           — frosted round buttons 40/22 (SyncPlay brand while in a group),
                             the account the user's pastel avatar (20 radius)
  account menu             — popup::panel 276 wide under the avatar: avatar, name, server, a
                             separator, then Downloads (where there are downloads), Settings,
                             Switch user, Sign out as rows 40 tall with their icons
```

The bar is drawn over the page, so a page's picture runs up behind it; `backdrop::wash` darkens the picture's top 110 (0.8 → 0) so the bar reads. Scrolling down slides the bar up out of the window (the phone frame's timing, 0.2 s cubic out) once the page has scrolled 24 points down; a scroll up of more than 4 points brings it back, and so does the page's top. A page that fits the window has nowhere to scroll and never hides it. Nothing replaces the bar while it's away: no band, no frosted strip. A page that isn't headed by a picture takes its room for the bar (76 points) as the first points of its own scroll content, so the room goes away with the page rather than standing empty under a bar that has slid off. Search and Settings have no box in the bar any more; Search is a page, Settings and Downloads are in the account menu.

**The hero** (`widgets/hero.rs`) is the top of Home and of every item's page:

```
picture                — the item's backdrop covering the hero's rect, edge to edge
veil                   — backdrop colour at that height @ 90 %, solid over the left 360,
                         fading to clear by 780 (what the words sit on, on any picture)
top wash               — backdrop::wash over the top 110 (0.8 → 0), for the bar
bottom fade            — backdrop::fade_into over the bottom 120–220, into the page: 220 on Home,
                         200 on a film's, an episode's or a show's page, 140 on a
                         collection's and 120 on a playlist's
words at x 40:
  [overline]           — xs brand: CONTINUE WATCHING, COLLECTION, PLAYLIST, MOVIES · 48 FILMS
  name                 — the item's Logo image, at most 2.2 × 44 tall and 360 wide; white
                         logos (60 % of opaque pixels bright and grey) drawn in ink in the
                         light theme, coloured ones as they are; the name at 44 (48 on an
                         item's page) in ink where there's no logo. On a page's hero the
                         name sits at the bottom of a slot as tall as the tallest logo, so
                         the meta line is at the same height on every item
  meta                 — sm ink_muted: year · runtime · rating · ★ (warning) community
                         rating · genres
  [tagline]            — base ink_muted, one line
  overview             — base ink, 520 wide, 2 lines on Home, 3 on an item's page. On a
                         page's hero the actions sit under the room of a full tagline and
                         synopsis, so a shorter one leaves the gap above them and they're
                         in the same place on every item
  actions              — brand_note Play/Resume (on an item's page Play carries "ends 23:41"
                         and Resume "1h 2m left · ends 22:24" in xs at its right; Home's
                         Resume the time left) · frosted buttons (Details, Shuffle) or frosted round toggles
                         44 (From start, Watched, Favorite, Download, More; on = inset_hover,
                         brand ring and icon)
  [progress]           — 4 tall under the actions while there's a resume point
```

**Home** fits the window without scrolling where it can: the hero, *Continue Watching*, then Latest Movies and Latest TV Shows side by side. The hero's flow is the window's height less 570 (what goes under it), between 280 and 394 (330 at 900 tall), and it's 126 taller than its flow, its fade running under the row. It takes turns with up to five items, 10 s each: one just added (a film, then a show), one film or show not watched yet (a random pick of 15, `ItemFilter::IsUnplayed`), and round again; only items with a backdrop (their own or their show's), no specials (season 0) and never two of one show. Continue Watching and Next Up keep their row. No overline: it would move with the name's height (a logo's, or a name on two lines). The items waiting their turn have their backdrop and logo asked for while the first shows (`hero::preload`), so a turn never waits on a blurhash. Play (Resume with the time left when it's under way) and Details (a frosted round button 44/20, its name in the tooltip) 80 above the flow for every item, the words stacked up from them (`Hero::actions_at`), so the buttons stay put as the items change. A turn, the timer's or a bar's, crossfades the picture from the item it left and brings the new item's words in (`hero::turning`). At its bottom right, a bar per item (when there's more than one), level with the buttons' middle and their right edge 40 in from the window's: 10 × 5 each, 8 apart, the shown one 44 wide and filling with `over_video::BRAND` on the picture track as its turn runs, a frame each time the fill reaches the next physical pixel and no more (full while the turns wait, or with animations off), the others white at 59 % (92 % under the pointer). A bar is a button: a click, or Enter with the cursor on it (the bars follow Details in the cursor's first row), shows its item. The turns wait while the pointer is on the hero above its flow, the cursor is on its row, or the window is in the background. *Continue Watching* (what's under way, then the Next Up episodes) rises into its bottom edge at the flow as landscape cards 214 × 120, 18 apart (time left under each, "S4:E1 · 12m left" for an episode). 32 under it, the Latest band: Latest Movies in the left half and Latest TV Shows in the right, each a linked title over a row of posters at 0.9 (135 × 203), 18 apart, 40 in from the window's edge, a 48 gutter between the halves and no rule; each row fades into the page over its last 72 while it has more past it (`shelf::fade_end`), so the poster cut at the gutter reads as more to come rather than a crop; the cursor walks the band as one row. A shelf with nothing takes the whole band. A window too short scrolls. On a phone the rows stack. No *My Media* (the tabs are the libraries) and no Favorites (its own tab).

On a phone Home leads with the hero as a 300-point backdrop band across the top, at its own shape (cropped to cover) and faded into the page over its bottom 140 (`hero::phone`). The words sit under it, left-aligned at the page's 16 and overlapping the fade's last 50: the item's logo at most 260 × 84 (or its name at 34), the meta line (sm muted, the genres two at most) and the overview (base, 3 lines). Resume (Play when not started) lies across the width less 60, 48 tall, `radius_control`, `brand`, with the time left at its right (xs, `brand_foreground` at 80 %). How far it's been watched is the button's own fill: its left part darker (black at 18 % in the dark theme, 24 % in the light), with no separate progress bar. Details is a frosted round button 48 across beside it. The hero's turn bars are at the picture's end, across from the title: 10 × 5 each, 8 apart, the shown one 44 and filling with `over_video::BRAND` (the others white at 59 %, 92 % under the pointer, in the dark theme and `ink_muted` at 50 % in the light); one item has no bars. Then Continue Watching as landscape cards 220 × 124, 12 apart, and Latest Movies and Latest TV Shows stacked, each a sideways shelf of posters 112 wide, 12 apart.

**An item's page** (a film, an episode, a collection, a playlist) scrolls its sections one after another, nothing behind tabs:

```
hero 520 tall           — Back in the bar, the item's library tab open; a show's is the same
                          height with its words and actions in the same places
version picker          — under the hero, in its row, where the item has more than one version
chapters                — the shelf of today, at the page's 40 margin
Cast & crew             — round faces 88 across, 116 apart, name
                          sm and role xs centred under (the pastel initial where there's no
                          photo)
More like this          — posters 112 wide, 18 apart, as a shelf
extras, …               — the shelves of today, in the same order, at the page's 40 margin
```

The picture's right is the picture's alone: the meta line ends with the item's genres (three at most), and Play's note says when the item will be over in the reader's own time ("ends 23:41"), Resume's what's left and when that will be over ("1h 2m left · ends 22:24"). The tracks are More's *Media info*: a dialog 560 wide on the version the page shows, Video, Audio, Subtitles and File in a muted 96 column with a sm line per track beside it (`1080p · H264 · SDR · 23.976 fps · 8.2 Mb/s`, `English · 5.1 · AC3 · 640 kb/s · Default`, `MKV · 6.1 GB · 9.1 Mb/s`), and Close. An episode's name is its "S4:E1 · Name" (the meta line leaves the label out), and the series above it is the overline, a link to the series' page. A film's, an episode's, a show's, a collection's and a playlist's page each offer every action an item has: Play/Resume (with the time left), From start, Trailer, Watched, Favorite, Download and More as frosted round toggles, or as Play all and Shuffle written out for a collection or a playlist, which keeps More for its editing.

A collection is the same top (overline COLLECTION, "7 films · 1993–2023 · 15h 40m"), shorter: its hero is 360 tall and its films rise into the fade at 330, as posters 112 wide, 21 apart, in order and unnumbered. A playlist's hero is 280 tall (overline PLAYLIST, count and total, Play all, Shuffle, More), then a row per entry (`media_row::entry`): place number, poster 36 × 50, name over year and genres, runtime and the Watched toggle at the right, and the ↑ ↓ ✕ on the row that's active (its room kept either way); the active one on inset_hover.

**A person**: the hero is a film of theirs washed down further (the page colour @ 55 % over the usual veil; the plain backdrop when none of their films has a picture), the portrait 170 × 255 at the left with a soft shadow, beside it the name (44), "Actor · Born 17 August 1943 in New York, USA" (sm muted), the biography (5 lines, then More in brand), and *In your library · n* as posters under it.

**A show's page** fills the window; what doesn't fit carries on below:

```
hero 520 tall            — a film's: logo, year · rating · ★ score · seasons · genres, tagline, overview, Resume
                           S4:E1 (or Play S1:E1) with its notes, then a film's round toggles
                           (From start, Watched, Favorite, Download, More)
season line              — the seasons as posters 64 × 96, 20 apart, names (xs) centred under;
                           the open one ringed brand (2.5), the others under a 35 % veil of
                           backdrop_top; then a 1 pt rule, and the open season's facts filling
                           the rest: name (2xl), "2026 · 19 episodes · 7h 48m · 1 under way, 18 to watch" (sm muted), and its
                           progress (4 tall, 420 wide)
episodes                 — a grid five across the content width, 24 apart: still 16:9 (radius
                           lg), "n. Name" (base) with the length at the right (xs), two lines
                           of overview (sm muted); the one to play next ringed brand with a
                           brand play disc on it and its progress
```

A season's page is laid out the same way with that season open: it leads with its series' picture, logo and facts (`ItemData::series_item`), and rings the season in the line. The grid's column count follows the window rather than a fixed five: five across a 1920-point window's content (1840), three across a 1000-point one's (920), each card close to 348 wide so no strip of the page's width is left empty. A season's line has its facts under the posters where the two can't share the width, and under about 240 points left for them the two buttons go under the facts rather than cut its line to a word.

**A person**: the hero is a film of theirs washed down further (the page colour @ 55 % over the usual veil), the portrait 170 × 255 at the left with a soft shadow, beside it the name (44), "Actor · Born 17 August 1943 in New York, USA" (sm muted), the biography (5 lines, then More in brand), and *In your library · n* as posters under it.

**A library** (a tab): the library's name at 34 with the count in sm muted 12 after it, and nothing over them but the bar; under them the filters and the sort as one row of pills (inset, surface_border, radius 18, 36 tall; a caret on those that open a menu; brand while on): the filters from the left, wrapping in a narrow window, the sort and its order at the right end; then the poster grid (seven across at 1000 wide, 112 wide, 21 apart). The grid's scroll area is the window's width, so its scroll bar runs down the window's right edge, from under the bar's room; the letter bar sits just left of it, over the area. No strip round the controls.
The pills are each filter the library has (Progress, Rating, Genres and tags, Year, Resolution), each saying what it filters by while it's off and its choice in `brand` while it's on, and *Clear filters* after them only while something is filtered; then, at the right, the sort (which says its choice and is never `brand`) and its order button. The cursor walks them in that order, left to right. The grid's posters grow with the window (112 at 1000 points, up to half again at 1500 and wider) and the column count is the one that sits nearest that, so the posters fill the window's width at 1920 as they do at 1000 (ten across 1920 points rather than thirteen small ones or a strip of nothing). A library's *Favorites* grid (a shelf's *See all*) is this page with a favorites source, its progress and sort pills only.

**Favorites** (a tab): the title at 34, "6 films · 4 shows" under it, then a shelf per kind (Films as posters 112 wide, Shows as backdrops 214 × 120, Episodes as stills), each with *See all* (sm `brand`, at the right of its title row before the paging arrows), which opens that kind's favorites as a library grid. A kind with none has no shelf; with none at all the page says so under the mascot. The cards grow with the window as the library's do.

**Search** (the bar's Search button): a field 640 × 52 centred under the bar, radius 26, the search icon in it and Clear while it has text, focused on opening. Empty: the recent searches as pills and *Recently added*. Typing: a pill per kind with its count (All, Films & shows, Episodes, People; the chosen one brand) narrows the results, then *Films & shows* as posters, *Episodes* as stills, *People* as round faces 64 across, each a wrapping grid whose cards grow with the window. The field is `inset` with a 1 pt `surface_border` outline and 2 pt `brand` while it has the keyboard; the recent pills (`pill::control`, 36 tall) sit under its left edge with *Clear* at its right, and *Recently added* is a grid of posters. Enter keeps the term among the recent ones; Esc goes back a page.

**Downloads**: title at 34, "4 items · 9.6 GB on this device · 212 GB free" and a 6-tall bar of the space they take, then a surface row each (radius lg, 96 tall): poster 51 × 76, name, quality and size, and at the right "On this device" with a success tick, Play and Delete, or the progress, "45% · 2 min", Pause and Cancel (Resume instead of Pause once paused; Retry and Remove on a failure). A window wider than 1280 keeps the page in a centred column of that width.

**Settings** keeps its arrangement on the open look:

```
band                     — brand @ 12 % fading to clear over the top 260
title                    — "Settings" at 38, y 92, at the column's left edge; the search field
                           (pill, 42 tall) over the menu, as wide as it (24-256), level with
                           the title
menu (24-256, from y 164) - overline per store, then a row per section 42 tall: icon (18),
                           name (sm ink); the open one on inset_hover with a brand bar and a
                           brand icon; a 1 pt rule at x 276
content column           - the room right of the menu from x 316, up to 760 wide, no panels:
                           per section an icon disc (inset_hover circle 40, brand icon), the name (2xl), the
                           store as a pill, the store's line under it; then rows straight on the backdrop,
                           72 tall, name (base) over its description (sm muted, wrapped), the control at
                           the column's right edge (a pill select, or a switch 44 x 24), a 1 pt rule under each
```

Positions are from the left of the page's block: the whole window until the column reaches 760, then title, menu, column and search field (1116 together) centred as one block, with the brand wash still across the window. The column's scroll area runs on to the window's right edge, so its scroll bar sits there, clear of the rows' controls; its scroll leaves the floating bar where it is, since the title, search field and menu don't move and nothing would use the room. A window narrower than the column takes what it has. There is no Layout setting: Spotlight is the desktop layout.

## Behaviour

- **Focus.** Check focus by the focused widget's id (`ctx.memory(|m| m.focused())`), not `Response::has_focus`, which is false while the window lacks the OS's focus. Fields show focus as a 1 pt `brand` outline (as wide as the resting outline, so the field doesn't shrink on focus); everything else takes `focus::ring`.
- **Keyboard.** Enter in a field advances to the next field or runs the main action. A step that needs a field focuses it. The bar's tabs and buttons take Tab's place (`keys::Scope::Browse`); on a page with no cursor of its own (Settings, Downloads) Up, or Shift+Tab with nothing focused, moves into the bar, and Down or Esc comes back. A phone's account menu lists the saved accounts to switch between, as the phone's layout always has.
- **Busy.** Nothing awaits; while a request runs its button loads, the others and the fields are disabled, and the error clears.
- **Errors.** One message at a time, in a danger notice under the heading; the mascot looks confused while it shows.
- **Animations off.** The mascot holds its rest pose and jumps to its targets; nothing asks for repaints.
- **Motion today.** The Rune shell's times and curves are `ui/motion.rs`, Android's `ui/Motion.kt`. Pages and tabs change at once, with nothing fading: they change all day. A menu or a panel grows from 97 % out of the corner it hangs from over 160 ms and goes in 120; a dialog grows from its middle over 200 ms and goes in 150, its scrim with it; a panel opened by a shortcut is there at once. The floating bar fades over 200 ms as the page scrolls. A button sinks to 96 % while it's held. A shelf's arrow glides a page along in about 300 ms, and a second press on the way goes on from where the first was going. The player's bars fade in over 150 ms and out over 200. Its prompts, on Android too, fade in over 200 ms as they rise 12 pt and fade out over 150 where they are, taking no presses as they go. A toast slides in 16 pt from the right over 400 ms and goes back over 200; one that comes as the page changes is there at once, so the old page doesn't linger with it. With animations off the shelf jumps, what fades only fades, in 180 ms at most, and the hero turns at once and its bar stays full. The next entry is the egui app's, for what hasn't been carried over; where they differ, this one holds.
- **Motion** (`motion.rs`). What appears rises and fades in over `ENTER` (260 ms), an image fades in over `FADE`, a band unfolds over `UNFOLD`, and the player's controls fade in over `FADE` and out over `FADE_OUT` (200 ms) when their timer runs out, a turn mid-fade carrying on from the opacity drawn rather than jumping. A toast slides in from the right 16 pt over `TOAST_IN` (400 ms: the one animation past the 300 ms budget, a notice arriving while the eyes are elsewhere) and out over `TOAST_OUT`, its room closing like a band's; a hero's picture crossfades over `CROSSFADE` (400 ms) while its words enter; switching tabs fades the tab being left out over `TAB_OUT` (120 ms), drifting `TAB_SLIDE` (24 pt) away from the tab picked, before the new tab's page drifts in from that tab's side over `ENTER` (the tabs sit side by side, so the pages move across rather than rise), one after the other so two pages never overlap; the player's settings menu's rows drift in `MENU_TAB_SLIDE` (12 pt, the popover's margin) from the side of the tab picked as they fade in over `MENU_TAB` (200 ms), with nothing fading out first, since the popover's tabs are a control rather than pages; a segmented control's pill, the bar's open-tab pill and the settings menu's open tab glide over `PILL` (200 ms), a label's ink turning as the pill covers it (`glide_pill`, `pill_cover`). Things entering, leaving and moving on their own (the pill) use `ease_out_quint` (`progress`), a crossfade and a height that moves the page under it use `ease_in_out_cubic` (`moved`, `Room`), and nothing eases in. Each animation asks for frames only while it runs, so an idle page costs nothing, and with animations off each draws its end state at once and asks for nothing. A button (the bar's round ones and Back, a hero's, the brand and quiet ones, a round button) and a card's play disc sink to `PRESS_SCALE` (0.96) about their centre over `PRESS` (120 ms) while the pointer holds them, never for a key: `motion::sink` scales the shapes the button painted, so egui's own `Button` sinks the same way; a toggle's icon pops from 0.7 of its size over `POP` (260 ms). A page coming back on top (Back, the results closed) is drawn as it was on its first frame back (`motion::returning`): its entry, its shelves' stagger and its images' fades don't play again.
- **Accessibility.** Painted widgets give AccessKit a role and label (`widget_info`): rows are buttons named by the account, the code is a label with the code itself, the copy button says "Copy code"/"Copied".

## Testing

The desktop's headless UI tests are beside its pages in `crates/rune-shell`; hardware checks are in `docs/TESTING.md`. To look at a page without opening a window, see *Pictures without a window* in `dev/README.md`.

## The Android phone's own layout

A trial, on Android phones in portrait only: a tablet and a television keep the layouts above, and where this differs from what's said of a phone there, this holds.

- **Three places.** The dock has Home, Library and Search, as wide as they need, and the account as its avatar at the end (marked while in a SyncPlay group); offline, Downloads and the account. Library opens what it was last on; its shelves (each library, Favorites, Downloads) are pills across the top row, and the page has no title under them, its count between the sort and Filters. Off a tab the top row has Back at its start and an item's More at its end; Home and Search have none, and start under the status bar. SyncPlay and Cast are beside Play on an item's page; SyncPlay is in the account's sheet too.
- **Home** opens on a hero of up to five things not watched yet, picked at random by the server each time Home loads, less what's under way (`hero::unwatched`). They take turns as on the desktop, or by a swipe. It's 330 tall with its bars, its picture up under the status bar and faded into the page over its last 140, the lettering (64 tall at most) with four facts under it at the start and Play at the end; the rest of it opens the item's page. Under it *Continue Watching*, a row of landscape cards that play when tapped, then the latest shelves. *Search* lists the recent searches as rows to choose, and puts the kinds with nothing found last.
- **A page wears its poster** (`ui/Tint.kt`): the hue most of the poster is, in the place of lavender through the whole `Look`, with each token's lightness as it was and `brand` moved until its text is 4.6:1. A grey poster leaves the page as it is. The colours come in over 400 ms.
- **A show's page is its next episode**: its still, *Up next, S1:E2*, its name, Play. Each season is a strip with a tick an episode (filled watched, ringed next; one bar past 26), and the four episodes after the next are rows, with the rest behind *All n episodes*. Until something of it has been watched the page says what the show is; after that, that's under the episodes. Once all is watched there's no *Up next*.
- **A film's page** has its poster (196 × 294) over itself out of focus, its words centred, and *More like this* straight after the synopsis.
- **Sorting** is all in its sheet, on a tablet and a television too: each sort has an icon, the chosen one its order's arrow in place of a tick, and pressing it again turns the order round (*Random* shuffles again). The sheet stays open, and there's no order button beside the sort pill.
