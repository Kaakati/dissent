# 21. Atomic UI: the desktop app's component levels

Status: done. Every area and view builds from the kit, and the rule test is strict (no allowlist).

The native app (`apps/desktop-iced`, Iced 0.14) builds every screen from Brad Frost's Atomic Design levels. The kit
lives in `apps/desktop-iced/src/ui/`; feature code lives in `src/areas/` and `src/views/`.

## The levels

| Level | Where | What belongs there | May use |
|---|---|---|---|
| Foundations (tokens) | `ui/tokens.rs`, `ui/palette.rs`, `ui/fonts.rs`, `ui/icons.rs`, `ui/style.rs` | Sizes, spacing, radii, type scale, colours (and colour maths such as `oklch`, `hue_color`, `ON_HUE`), fonts, the icon set, iced style functions | nothing above |
| Atoms | `ui/atoms/` | One indivisible widget from plain values: `btn`, `btn_icon`, `icon_button` (`ButtonKind`), `input`, `text_area`, `toggle`, `checkbox`, `field_checkbox`, `radio`, `slider`, `progress`, `pill` (`Pill`), `Avatar` and `presence_dot` (`Presence`), `separator`, `scroll`, `tip`, `surface` (`Surface`), text: `label` (`Scale`, `Weight`, `Tone`, `Typeset`), `span`, `rich`, named styles `title`, `heading`, `body`, `muted`, `overline`, `mono`, `lh` | foundations |
| Molecules | `ui/molecules/` | A few atoms with one job: `form_field` (`Help`), `search_field`, `copy_field`, `callout` (`CalloutKind`), `empty_state`, `section_header`, `MenuRow` (+ `menu_header`, `menu_separator`, `Mark`), `toast_card` (`ToastKind`) | atoms, foundations |
| Organisms | `ui/organisms/` (generic) and the areas (feature ones) | A distinct section: `dialog`/`Dialog`, `Confirm`, `Layer`, the `menu` (state machine, context menu, dropdown), `popover` + `popover::card`, `Toasts`, `header_bar`, `right_column`, `card`, `server_card` (the deep-link dialog's and the chat invite card's). The lowest level that may know app data (the menu takes the engine's presence; `From<dissent_core::Presence> for atoms::Presence` lives in `organisms/mod.rs`) | molecules, atoms, foundations, `dissent_core` |
| Templates | `ui/templates/` | Layout skeletons with no content: `app_shell` (rail, sidebar, pane, right column, floating user panel), `host` (the app with dialog layers over it) | organisms and below |
| Pages | `areas/*/view.rs`, `views/*` | Each route or screen: fills templates and organisms with real data | everything |

Rules of thumb:

- Atoms and molecules take `&str`, numbers, `bool`, `Icon`, `&Icons`, messages and `Element`s. Never a `dissent_core`
  or `dissent_app` type: convert in the organism or page (as `Avatar::presence` takes anything `Into<Presence>`).
- An atom composes no other atom. If a widget needs two atoms it is a molecule.
- Literal sizes and colours belong in tokens. A one-off value used by a single widget may stay in that widget's file
  under `ui/`, with a comment; pages never write one.
- Add a component only when two areas need it (YAGNI). One-off pieces stay in their area as feature organisms.

## Removed paths

The old re-export modules (`ui::modal`, `ui::avatar`, `ui::popover`, `ui::toast`, `ui::menu`) and the root
shortcuts (`ui::{pill, separator, scroll, right_column}`) were removed in phase 3; the rule test in `atomic_rules` bans them.

## Adding a component

1. Pick the level by what it composes (above). Check the gallery first: it may exist already.
2. Write it in its own file under `ui/<level>/`, taking plain values; use `crate::ui::{tokens, style, fonts, icons}`
   and lower levels only (`use crate::ui::atoms::...`). Put a new size in `tokens.rs`, a new colour role in
   `palette.rs` (both modes), a new widget look in `style.rs`.
3. Re-export it from `ui/<level>/mod.rs`.
4. Show it in the gallery (`ui/gallery.rs`, `view`) in every state that matters, and look at the shot.
5. When moving an area onto it, copy the area's canonical drawing exactly, and compare that screen's shot before and
   after.

## The gallery

`ui/gallery.rs` renders every atom and molecule on one page, with the dialog, confirm, context menu, popover, toasts,
header bar and card live on it. Its simulator tests open and close each overlay like a user. Screenshots, both modes:

```
cargo test -p dissent-desktop-iced --lib gallery::screenshots -- --ignored
```

They land in `target/ui-shots/atomic/` (`atoms-dark`, `atoms-light` for the whole page; `menu`, `popover`, `dialog`,
`confirm` with that overlay open). `DISSENT_UI_SHOTS=<dir>` writes them elsewhere.

## The rule test

`ui/atomic_rules.rs` (a `#[cfg(test)]` module, run by `cargo test -p dissent-desktop-iced`) reads the crate's source:

1. `each_level_uses_only_the_levels_below_it`: atoms mention no `molecules`, `organisms`, `templates`, `dissent_core`,
   `dissent_app`; molecules no `organisms`, `templates` or those crates; organisms no `templates`; no level uses
   `crate::areas`, `crate::views` or `crate::app`. Strict from day one.
2. Raw widgets (`raw`): files in `areas/` and `views/` count calls to `button(`, `text_input(`, `text_editor(`,
   `checkbox(`, `toggler(`, `slider(`, `pick_list(`, `radio(`, `progress_bar(`, `tooltip(`, raw text (`text(`,
   `rich_text(`, `span(`, `Span::new(`, `Text::new(`), any `.style(`, `.font(`, `.text_size(`, a text size from the
   tokens (`.size(FS_..)`), and `Border {`, `Style {`. They also count every `iced::widget` item they name outside
   layout and widget-state types (`column`, `row`, `Space`, `stack`, `pin`, `container`, `scrollable`, `mouse_area`,
   `sensor`, `responsive`, `lazy`, `image`, `Id`, `operation`, paths such as `text_editor::Content`). Method calls
   (`.radio(`), longer names (`icon_button(`), function definitions (`fn text(`) and return types (`-> Style {`) do
   not count, nor do calls through the kit: `atoms::checkbox(`, or a bare `checkbox(` in a file that imports
   `checkbox` from `crate::ui::atoms` (so import atoms by their own names, never aliased to dodge the count).
   Text comes from the typography atoms (`label(t, Scale::..)` with `Typeset`'s `.weight(Weight::..)` and
   `.tone(Tone::..)`, or a named style such as `heading`, `muted`, `overline`); a container's look from
   `surface(content, Surface::..)`.
3. Literal colours (`colour`): every file except `ui/palette.rs` and `ui/tokens.rs` counts `Color::from_rgb*`,
   `Color {`, `Color::WHITE`, `Color::BLACK`.

Comment lines, inline `#[cfg(test)] mod x { .. }` blocks and `tests.rs`/`shots.rs`/`snapshot.rs`/`testing.rs` are not
counted.

Rules 2 and 3 are strict: any hit fails `pages_use_atoms_and_colours_come_from_the_palette`. When a screen needs a
look the kit doesn't have, add a variant to the atom or molecule (or a token to `ui/palette.rs`), give it a gallery
entry, and use it.

Phase 1 started from an allowlist of 655 raw widgets and 99 literal colours; phase 2 moved them all onto the kit.

## Pixel safety

A move must not change how a screen looks. Before and after, run the shots and compare:

```
cargo test -p dissent-desktop-iced --lib shots -- --ignored --skip net
```

(networked ones only through `scripts/fwtest.sh dissent-desktop-iced lib --ignored <filter>`). Shots land in
`target/ui-shots/`. Screens whose engines make fresh identities (calls, files, shell, some settings pages) differ run
to run in avatar hues and timestamps; compare those by eye, the rest byte for byte. Phase 1 left every deterministic
shot byte-identical. Where an area's local helper differs slightly from the shared component (a line height, a 1 px
padding), either keep the area's look by adding an option to the component, or accept the shared look deliberately
and say so in the commit.
