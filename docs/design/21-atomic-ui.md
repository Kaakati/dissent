# 21. Atomic UI: the desktop app's component levels

Status: phase 1 done (the levels, the gallery and the rule test). Phase 2 moves each area onto them; phase 3 removes
the allowlist and the deprecated paths.

The native app (`apps/desktop-iced`, Iced 0.14) builds every screen from Brad Frost's Atomic Design levels. The kit
lives in `apps/desktop-iced/src/ui/`; feature code lives in `src/areas/` and `src/views/`.

## The levels

| Level | Where | What belongs there | May use |
|---|---|---|---|
| Foundations (tokens) | `ui/tokens.rs`, `ui/palette.rs`, `ui/fonts.rs`, `ui/icons.rs`, `ui/style.rs` | Sizes, spacing, radii, type scale, colours (and colour maths such as `oklch`, `hue_color`, `ON_HUE`), fonts, the icon set, iced style functions | nothing above |
| Atoms | `ui/atoms/` | One indivisible widget from plain values: `btn`, `btn_icon`, `icon_button` (`ButtonKind`), `input`, `text_area`, `toggle`, `checkbox`, `field_checkbox`, `radio`, `slider`, `progress`, `pill` (`Pill`), `Avatar` and `presence_dot` (`Presence`), `separator`, `scroll`, `tip`, text styles `title`, `heading`, `body`, `muted`, `overline`, `mono`, `lh` | foundations |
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

## Deprecated paths

These still compile so areas can move one at a time; each is a `pub use` of the new location:

| Old | New |
|---|---|
| `ui::modal::{btn, btn_icon, input}` | `ui::atoms::{btn, btn_icon, input}` |
| `ui::modal::{dialog, Dialog, Confirm, Layer}` | `ui::organisms::{dialog, Dialog, Confirm, Layer}` |
| `ui::modal::host` | `ui::templates::host` |
| `ui::avatar::*`, `ui::avatar::oklch` | `ui::atoms::avatar::*`, `ui::palette::oklch` |
| `ui::popover::{tip, TipPosition}` | `ui::atoms::{tip, TipPosition}` |
| `ui::popover::{popover, card}` | `ui::organisms::popover::{popover, card}` |
| `ui::toast::*` | `ui::organisms::toast::*` (card: `ui::molecules::toast_card`) |
| `ui::menu::*` | `ui::organisms::menu::*` (row: `ui::molecules::MenuRow`) |
| `ui::{pill, separator, scroll}` | `ui::atoms::{pill, separator, scroll}` |
| `ui::right_column` | `ui::organisms::right_column` |

Phase 3 deletes `ui/modal.rs`, `ui/avatar.rs`, `ui/popover.rs`, `ui/toast.rs`, `ui/menu.rs` and these re-exports.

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
   `checkbox(`, `toggler(`, `slider(`, `pick_list(`, `radio(`, `progress_bar(`, `tooltip(`, and inline styling
   `.style(|`, `.style(move |`, `Border {`, `Style {`. Method calls (`.radio(`), longer names (`icon_button(`) and
   return types (`-> Style {`) do not count, nor do calls through the kit: `atoms::checkbox(`, or a bare `checkbox(`
   in a file that imports `checkbox` from `crate::ui::atoms` (so import atoms by their own names, never aliased to
   dodge the count).
3. Literal colours (`colour`): every file except `ui/palette.rs` and `ui/tokens.rs` counts `Color::from_rgb*`,
   `Color {`, `Color::WHITE`, `Color::BLACK`.

Comment lines, inline `#[cfg(test)] mod x { .. }` blocks and `tests.rs`/`shots.rs`/`snapshot.rs`/`testing.rs` are not
counted.

Rules 2 and 3 start from an allowlist of today's offenders: `ui/atomic_allowlist/<group>.txt`, one file per area
(`areas-chat.txt`, ..., `views.txt`), lines `<rule> <path> <count>`. `pages_use_atoms_and_colours_come_from_the_palette`
fails when a file's count differs from its line (higher: you added raw code; lower: lower the line), when an unlisted
file has any, or when a listed file has none (remove the line). The list only shrinks. The failure message prints
today's counts for every file. `write_atomic_allowlist` (ignored) rewrites the files from scratch; use it only for a
large move, never to raise a count.

Phase 3: when every file is empty, delete `ui/atomic_allowlist/` and make both rules strict (no allowlist).

Starting counts (phase 1): 655 raw, 99 colour.

| File | raw | colour |
|---|---|---|
| areas/calls/view.rs | 98 | 32 |
| areas/chat/view.rs | 62 | 9 |
| areas/chat/attachments.rs | 25 | 12 |
| areas/chat/rich.rs | 12 | |
| areas/dialogs/view.rs | 31 | 2 |
| areas/files/view.rs | 48 | 5 |
| areas/files/adding.rs | 23 | 1 |
| areas/onboarding/first_run.rs | 24 | 1 |
| areas/onboarding/gate.rs | 9 | |
| areas/onboarding/mod.rs | 4 | |
| areas/people/friends.rs | 32 | |
| areas/people/profile.rs | 23 | 13 |
| areas/people/dm_panel.rs | 16 | 3 |
| areas/people/group.rs | 13 | |
| areas/people/members.rs | 7 | |
| areas/people/look.rs | 6 | 8 |
| areas/people/switcher.rs | 4 | |
| areas/recovery/view.rs | 7 | |
| areas/server/view.rs | 60 | 2 |
| areas/settings/view.rs | 51 | 5 |
| areas/settings/parts.rs | 19 | 4 |
| areas/updates/view.rs | 5 | |
| views/parts.rs | 75 | 2 |
| views/mod.rs | 1 | |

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

## Phase 2 checklist

Five batches with no file overlap (each touches only its own areas and its own allowlist files). Line numbers are
as of phase 1. "->" names the component to use; "new" means add it to `ui/` first (only if two areas need it).

### Batch A: calls, recovery, updates (~142)

- `areas/calls/view.rs`: `badge` :48 and `live_badge` :60 -> Pill (new overlay/danger kinds); `round_style` :71 +
  `control` :112 -> new `IconButton` round toggle variant; `plain_style` :94 + `stage_button` :97 -> overlay icon
  button (shared with `people/dm_panel::banner_button`, coordinate with batch C: add it in A, use it in C later);
  encrypted pill :127 and `ok_pill` :181 -> `pill` (Success, with icon); `header_search` :152 -> `search_field`;
  `header_bar` :170 -> `organisms::header_bar` (it is the canonical copy); `success_button` :214 -> new
  `ButtonKind::Success`; `select_style` :226 -> new Select atom (also files, settings); `section_title` :227 and the
  `section` closure in `details` :1199 -> `overline`/`section_header`; `route_banner` :462 and the Tor note :398 ->
  `callout`; `tile_bg` :44 -> `palette::hue_color`; divider lines :176, :871, :1201 -> `separator`. 32 literal
  colours -> palette roles.
- `areas/recovery/view.rs`: `ui_text` :27, `error` :31, `heading` :55 -> `body`/`muted`; `warn` :37 ->
  `callout(Warn)`; `mono_input` :44 -> `copy_field` (canonical); `guardian_row` :96 with its rail pill :118 -> `pill`;
  ShieldAlert callout :236 -> `callout(Info)`; `progress_bar` :150 -> `progress`; checkboxes :257, :268 -> `checkbox`.
- `areas/updates/view.rs`: `lh` :56, `body` :60, `muted` :64 -> atoms; `release_notes` :68 + `dot` :85 -> new
  BulletList molecule (also `settings::parts::bullets`; agree one look with batch D).

### Batch B: chat, dialogs (~153; chat is shared with the `chat-scroll` work, wait for it to land)

- `areas/chat/view.rs`: `icon_btn_on` :56 -> `icon_button` (+ pressed state); `fill` :77 -> a `style::container`
  fn; `tip` :127 -> `atoms::tip`; `pair` :187 -> new AvatarGroup atom (also `views/parts::group_avatar`, batch E);
  `header` :204 -> `header_bar` + `search_field` (:276); update button :263 with `Color::from_rgba8(35,165,90,0.28)`
  -> palette role + `icon_button`; `empty_node` :375 -> `empty_state` (canonical); `divider` :486 -> new labelled
  separator; status note :787/:790 -> `callout` or `muted`.
- `areas/chat/attachments.rs`: `square` :122, `get` :138 -> `icon_button` variants; `chip` :377 -> new removable
  Chip; file-ext tile :194 -> new FileTypeTile (also files, batch E); progress :215 -> `progress`. 12 literal colours.
- `areas/chat/rich.rs`: `code_block` :228 is a feature organism; move its colours into the palette.
- `areas/dialogs/view.rs`: `muted` :22, `danger` :27, `lh` :17 -> atoms; danger box :63-82 -> `callout` (new Danger
  kind); mono address box :84-101 -> `copy_field`; `server_card` :153 -> `organisms::card` with a new ServerAvatar
  atom (:204, also dm_panel and views) and `presence_dot` (:166) and `pill` tags (:188); `contact` :227, `notice`
  :257 -> `copy_field`.

### Batch C: people, onboarding (~163)

- `areas/people/members.rs`: `right_column` :64 duplicates `organisms::right_column` -> delete and switch
  `dm_panel.rs:63` and `group.rs:220` to it; `titled_card` :49 -> `organisms::card` (titled option); role heading :95
  -> `section_header`; member rows :100 -> ListRow (new molecule: avatar, name, subtitle, trailing).
- `areas/people/friends.rs`: `right_card` :378 -> `right_column`; header + tabs :65-87 -> `header_bar` + new
  UnderlineTabs (also files, batch E); Add Friend button :70 -> `btn`; `section` :101 -> `section_header`; search
  :108 -> `input`; tip box :120 -> `callout`; divider :132 -> `separator`; `empty_tab` :140 -> `empty_state`;
  `round_button` :158, `small_button` :168, `accept_style` :172 -> `icon_button`/`btn`/`ButtonKind::Success`;
  `person_row` :182 -> ListRow; `share_yours` :274 and the contact dialog :391-409 -> `copy_field`; text box :291 ->
  `text_area`; `lh` :310.
- `areas/people/dm_panel.rs`: `list_row` :31 -> ListRow; `server_mark` :40 -> ServerAvatar; `banner_button` :53 ->
  overlay icon button; divider :158 -> `separator`.
- `areas/people/profile.rs`: `heading` :16 -> `overline`; `themed_button` :22, `action` :28, `card_action` :251 ->
  `btn` with a themed kind; copy icon :115 -> `icon_button`; `ink_text` :279. 13 literal colours.
- `areas/people/group.rs`: `warn` :157 -> `callout`/text style; wide copy button :196 -> `btn` full width.
- `areas/people/look.rs`: `card_style` :84 and `banner` :109 are profile-theme feature organisms; read colours from
  the palette. `areas/people/rows.rs:37` `banner_background` -> `palette::oklch`.
- `areas/people/switcher.rs`: 4 raw widgets.
- `areas/onboarding/mod.rs`: `callout` :86 -> `molecules::callout` (the canonical copy).
- `areas/onboarding/first_run.rs`: `panel` :639, `surface` :645, `surface_flat` :650 -> style fns; `bare_input` :655
  -> `input` (bare option); `step` :677 -> new Stepper if a second area needs one; phrase box :596 -> `text_area`;
  mnemonic Copy :538 -> `copy_field`; `lh` :634.
- `areas/onboarding/gate.rs`: `line` :419 -> `muted`/danger text; "Copy code" :358 -> `copy_field`.

### Batch D: settings, server (~142)

- `areas/settings/parts.rs` is a second kit: promote what two areas use. `block`/`blocks`/`page`/`choices` :13-52 ->
  new SettingsSection molecule; `heading` :58 -> `overline`; `hint` :63, `para` :68, `warn` :83, `error` :91,
  `strong` :96 -> text atoms; `panel_style` :73 -> `organisms::card`; `check` :101, `radio_row` :115, `radio_with`
  :125 -> `checkbox`/`radio` in a SettingRow molecule; `Kind` + `btn` :158, `btn_sm` :183, `danger_outline` :198 ->
  `btn` (add the small size and `DangerOutline`); `icon_btn` :210 -> `icon_button`; `field` :216 -> `input`; `code`
  :228 -> `mono`; `list` :245, `list_row` :250 -> ListRow; `bullets` :259 -> BulletList (with batch A);
  `select`/`select_box`/`select_style` :265-308 -> Select atom; `level_row` :321 -> SliderRow; `native_check` :343,
  `native_radio` :361 -> `style::checkbox`/`style::radio`.
- `areas/settings/view.rs`: `search_style` :54 -> `style::input::search`/`search_field`; `nav` :64 (rows :87, "YOU"
  header :72) -> new NavRow + `section_header`; `close_style` :99 + `close` :110 -> `icon_button` + new Kbd atom;
  `page_heading` :154 -> `title`; `loading` :160, `needs_app` :165 -> `empty_state`; `record_row` :368,
  `address_row` :379, `link_code` :665, Copy buttons :300, :640 -> `copy_field`; `deco_tile` :394, `tile_style` :404,
  `banner_upload_tile` :416 -> SelectableTile; `preset_swatch` :432, `colour_swatch` :445 -> Swatch (also server);
  `threshold_style` :590 -> SegmentedControl; `sensitivity_slider` :1117 -> `slider`; keybind rows :1138 -> Kbd +
  SettingRow; `status_grid` :1215; checkbox :831 -> `checkbox`.
- `areas/server/view.rs`: `label` :28, `muted` :32, `title` :36, `sm_muted` :1061 -> text atoms; `btn` :40 -> `btn`;
  `icon_btn` :44 -> `icon_button` + `tip`; `input` :49 -> `input`; `field` :53 -> `form_field`; `card` :57 ->
  `organisms::card`; `pill` :61 -> `pill`; `rgb` + `swatch` :65-69 -> palette + Swatch; `unsaved_bar` :85 -> new
  Banner; `shell` :107, `nav_item` :130, `nav_head` :134 -> a SettingsLayout template shared with settings;
  `loading` :148 -> `empty_state`; `member_row` :387 -> ListRow; togglers :300, :495, :528, :790, :996 -> `toggle`;
  checkboxes :541, :591, :751, :764 -> `checkbox`; copy rows :636, :1041 -> `copy_field`; `text_box` :1066 ->
  `text_area`; `wide_btn` :1079 -> `btn`; divider :830 -> `separator`; headings :347, :656 -> `section_header`.

### Batch E: views (shell), files (~155)

- `views/parts.rs`: `surface` :30, `tile_style` :139 -> style fns; `rail_item` :148 with its ringed count badge ->
  `pill` + a rail organism; `server_tile` :171 -> ServerAvatar; `group_avatar` :196 -> AvatarGroup (with batch B);
  `sidebar_frame` :259, `floating_panel` :271 -> organisms; `row_content` :286, `nav_row` :290, `nav_row_with` :312
  -> NavRow; transfers badge :297 -> `pill(AccentTint)`; `column_top` :326 -> `header_bar` (left padding differs:
  add an option); `section_head` :331 -> `section_header` (the canonical copy); `ghost_icon` :345 -> `icon_button`
  (Ghost); `count_pill` :349 -> `pill`; `unread_dot` :407, `stack_dot` :466 -> an UnreadMark atom;
  `conversation_row` :415 -> ListRow; `category_row` :553 -> `section_header` (collapsible); `voice_card` :586,
  `status_card` :709 -> `organisms::card`; `split_button` :763 -> SplitButton; `device_panel` :814, `user_panel` :837
  stay feature organisms.
- `views/mod.rs`: `centered` :17 -> `empty_state` or a template.
- `areas/files/view.rs`: `small` :14, `ghost` :18, `primary` :22 -> `btn`; `tip_below` :27 -> `tip`; `head` :32 ->
  `overline`; `muted` :36 -> `muted`; error strip :46 -> Banner; `page_header` :63 -> `header_bar`; `header_tab` :70
  -> UnderlineTabs (with batch C); `thin_bar` :194 -> `progress` (canonical); `round_action` :205 -> round
  `icon_button`; `outline` :225 -> `btn` (pressed); `saved_row` :362 -> ListRow; sort headers :472; checkboxes :407
  -> `checkbox`; `SEGMENT_COLORS` :244 -> palette.
- `areas/files/adding.rs`: `label` :584 -> `overline`; `field` :588 -> `form_field` (canonical); `hint` :592 ->
  `muted`; `select_style` :596 -> Select; `file_row` :608 -> ListRow (checkable) + FileTypeTile; `chip` :637 -> Chip;
  `small_input` :654 -> `input` (small).

New shared components the batches will need (add once, in the first batch that needs it, and tell the others):
ButtonKind::Success and a small size; round/overlay/toggle `icon_button` variants; Select; ListRow; ServerAvatar;
AvatarGroup; FileTypeTile; UnderlineTabs; BulletList; Banner; Kbd; Swatch; NavRow; SettingRow; SettingsLayout
template. A batch that adds a component edits `ui/` files: announce it so two batches do not add the same one.
