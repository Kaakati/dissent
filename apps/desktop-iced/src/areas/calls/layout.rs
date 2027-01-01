//! Where the call's tiles go, and so which video streams are on screen at which width. Pure: the view draws what
//! [`plan`] returns, and the area feeds [`Plan::shown`] to `VideoHub::set_shown`, so a stream is decoded exactly when
//! its tile is drawn (`call-body.tsx` `fitTiles`, `screen-stage.tsx`, `dm-call-split.tsx`).

use iced::Size;

use crate::video::StreamKey;

/// The space between tiles (`gap-s-3`).
pub const TILE_GAP: f32 = 12.0;
/// Padding around the tile grid (`p-s-3`).
pub const GRID_PAD: f32 = 12.0;
/// A stage shorter than this gives the strip's room to the screen (`STRIP_MIN_STAGE`).
pub const STRIP_MIN_STAGE: f32 = 280.0;
/// The strip under a shared screen: `h-[clamp(72px,18%,132px)]`.
pub const STRIP_MIN: f32 = 72.0;
pub const STRIP_MAX: f32 = 132.0;
pub const STRIP_SHARE: f32 = 0.18;
/// Padding of the screen stage (`p-s-2`) and the gap between its screen and strip.
pub const STAGE_PAD: f32 = 8.0;

/// DM and group call split (`dm-call-split.tsx`).
pub const DEFAULT_SPLIT: f32 = 0.55;
pub const STAGE_MIN_PX: f32 = 180.0;
pub const CHAT_MIN_PX: f32 = 220.0;
pub const DIVIDER_PX: f32 = 8.0;
pub const KEY_STEP: f32 = 0.05;

/// The columns and tile size that fit `count` 16:9 tiles into `width` by `height` with the largest tiles.
pub fn fit_tiles(count: usize, width: f32, height: f32, gap: f32) -> (usize, f32, f32) {
    let mut best = (1, 0.0, 0.0);
    for cols in 1..=count.max(1) {
        let rows = count.div_ceil(cols).max(1);
        let by_width = (width - gap * (cols as f32 - 1.0)) / cols as f32;
        let by_height = ((height - gap * (rows as f32 - 1.0)) / rows as f32) * (16.0 / 9.0);
        let tile = by_width.min(by_height).max(0.0).floor();
        if tile > best.1 {
            best = (cols, tile, (tile * 9.0 / 16.0).floor());
        }
    }
    best
}

/// The share of the pane the stage may take in a pane `height` px tall: both sides keep their minimum, and a pane too
/// short for both gives the chat its minimum first.
pub fn split_bounds(height: f32) -> (f32, f32) {
    let usable = (height - DIVIDER_PX).max(1.0);
    let min = (STAGE_MIN_PX / usable).min(1.0);
    let max = min.max(1.0 - CHAT_MIN_PX / usable);
    (min.min(max), max)
}

pub fn clamp_split(split: f32, height: f32) -> f32 {
    let (min, max) = split_bounds(height);
    split.clamp(min, max)
}

/// The split with the divider's middle at `y` px from the pane's top.
pub fn split_at(y: f32, height: f32) -> f32 {
    clamp_split((y - DIVIDER_PX / 2.0) / (height - DIVIDER_PX).max(1.0), height)
}

/// One person on the stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub root_id: String,
    pub name: String,
    /// This device's own person. Their camera and screen are drawn from the engine's own previews, never decoded.
    pub me: bool,
    pub screen: bool,
}

/// How the stage is laid out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Everyone in an even grid (the default without a shared screen).
    #[default]
    Grid,
    /// One person's camera large, everyone else in a strip under it.
    Spotlight(String),
}

/// What the stage shows and how.
#[derive(Clone, Debug, PartialEq)]
pub enum Arrangement {
    /// Nothing is on screen (the call screen is elsewhere, the stage is collapsed or has no size yet).
    Hidden,
    /// Every person as a tile of `tile`, in `cols` columns.
    Grid { cols: usize, tile: Size },
    /// One big picture over a strip.
    Stage { main: Main, main_size: Size, strip: Vec<Strip>, strip_tile: Size },
}

/// The big picture of a stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Main {
    /// A shared screen, by its sharer's root id.
    Screen(String),
    /// A person's camera.
    Camera(String),
}

/// A tile in the strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Strip {
    /// Another shared screen; a press puts it on the stage.
    Screen(String),
    /// A person's tile.
    Person(String),
}

/// The inputs of a layout.
#[derive(Clone, Debug)]
pub struct Input<'a> {
    pub people: &'a [Person],
    pub mode: &'a Mode,
    /// The sharer the viewer picked from the strip.
    pub picked: Option<&'a str>,
    pub strip_open: bool,
    /// The stage's size in logical pixels, from its sensor. `None` until it is laid out.
    pub stage: Option<Size>,
    /// Physical pixels per logical pixel of the window the stage is in.
    pub scale: f32,
    /// The stage is drawn: the call screen is open and the main window is visible.
    pub visible: bool,
    /// The stage is collapsed to a strip of avatars.
    pub compact: bool,
    /// The sharer whose screen is in the pop-out window; the stage shows a note in its place.
    pub popped: Option<&'a str>,
}

/// A layout, and the streams it shows with their physical widths.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub arrangement: Arrangement,
    /// Other people's streams, which the hub decodes.
    pub shown: Vec<(StreamKey, u32)>,
    /// Your own camera and screen, drawn from the engine's previews of your capture, which it makes this wide.
    pub own: Vec<(StreamKey, u32)>,
}

/// The sharers, others first, so a viewer's stage shows what someone else shares before their own.
pub fn sharers(people: &[Person]) -> Vec<&Person> {
    let mut out: Vec<&Person> = people.iter().filter(|p| p.screen && !p.me).collect();
    out.extend(people.iter().filter(|p| p.screen && p.me));
    out
}

/// The sharer on the stage: the one picked, while they still share, else the first.
pub fn main_sharer<'a>(people: &'a [Person], picked: Option<&str>) -> Option<&'a Person> {
    let all = sharers(people);
    all.iter().copied().find(|p| Some(p.root_id.as_str()) == picked).or_else(|| all.first().copied())
}

fn px(logical: f32, scale: f32) -> u32 {
    (logical * scale).round().max(1.0) as u32
}

pub fn plan(input: &Input<'_>) -> Plan {
    let hidden = Plan { arrangement: Arrangement::Hidden, shown: Vec::new(), own: Vec::new() };
    let Some(stage) = input.stage.filter(|s| s.width >= 1.0 && s.height >= 1.0) else { return hidden };
    if !input.visible || input.compact || input.people.is_empty() {
        return hidden;
    }
    let scale = if input.scale > 0.0 { input.scale } else { 1.0 };
    let mut own = Vec::new();
    let mut camera = |p: &Person, width: f32, shown: &mut Vec<(StreamKey, u32)>| {
        let to = if p.me { &mut own } else { shown };
        to.push((StreamKey::camera(&p.root_id), px(width, scale)));
    };
    let main_sharer = main_sharer(input.people, input.picked);
    let spotlight = match input.mode {
        Mode::Spotlight(root) => input.people.iter().find(|p| p.root_id == *root),
        Mode::Grid => None,
    };
    if main_sharer.is_none() && spotlight.is_none() {
        let (cols, w, h) = fit_tiles(input.people.len(), stage.width - 2.0 * GRID_PAD, stage.height - 2.0 * GRID_PAD, TILE_GAP);
        let mut shown = Vec::new();
        if w >= 1.0 {
            for p in input.people {
                camera(p, w, &mut shown);
            }
        }
        return Plan { arrangement: Arrangement::Grid { cols, tile: Size::new(w, h) }, shown, own };
    }

    let inner = Size::new((stage.width - 2.0 * STAGE_PAD).max(0.0), (stage.height - 2.0 * STAGE_PAD).max(0.0));
    let strip_h = if input.strip_open && stage.height >= STRIP_MIN_STAGE { (inner.height * STRIP_SHARE).clamp(STRIP_MIN, STRIP_MAX) } else { 0.0 };
    let main_size = Size::new(inner.width, if strip_h > 0.0 { (inner.height - strip_h - STAGE_PAD).max(0.0) } else { inner.height });
    let strip_tile = Size::new((strip_h * 16.0 / 9.0).floor(), strip_h);
    let mut shown = Vec::new();
    let mut screens_of_mine = Vec::new();
    let (main, mut strip) = match main_sharer {
        Some(sharer) => {
            if sharer.me {
                screens_of_mine.push((StreamKey::screen(&sharer.root_id), px(main_size.width, scale)));
            } else if input.popped != Some(sharer.root_id.as_str()) {
                shown.push((StreamKey::screen(&sharer.root_id), px(main_size.width, scale)));
            }
            let others = sharers(input.people).into_iter().filter(|p| p.root_id != sharer.root_id).map(|p| Strip::Screen(p.root_id.clone()));
            (Main::Screen(sharer.root_id.clone()), others.collect::<Vec<_>>())
        }
        None => {
            let p = spotlight.expect("a spotlight when no one shares");
            camera(p, main_size.width, &mut shown);
            (Main::Camera(p.root_id.clone()), Vec::new())
        }
    };
    let spotlit = match &main {
        Main::Camera(root) => Some(root.as_str()),
        Main::Screen(_) => None,
    };
    strip.extend(input.people.iter().filter(|p| Some(p.root_id.as_str()) != spotlit).map(|p| Strip::Person(p.root_id.clone())));
    if strip_h > 0.0 {
        for item in &strip {
            match item {
                Strip::Screen(root) => {
                    let sharer = input.people.iter().find(|p| p.root_id == *root);
                    if sharer.is_some_and(|p| p.me) {
                        screens_of_mine.push((StreamKey::screen(root), px(strip_tile.width, scale)));
                    } else if sharer.is_some() && input.popped != Some(root.as_str()) {
                        shown.push((StreamKey::screen(root), px(strip_tile.width, scale)));
                    }
                }
                Strip::Person(root) => {
                    if let Some(p) = input.people.iter().find(|p| p.root_id == *root) {
                        camera(p, strip_tile.width, &mut shown);
                    }
                }
            }
        }
    } else {
        strip.clear();
    }
    own.extend(screens_of_mine);
    Plan { arrangement: Arrangement::Stage { main, main_size, strip, strip_tile }, shown, own }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(root: &str, me: bool, screen: bool) -> Person {
        Person { root_id: root.into(), name: root.to_uppercase(), me, screen }
    }

    fn input<'a>(people: &'a [Person], mode: &'a Mode) -> Input<'a> {
        Input {
            people,
            mode,
            picked: None,
            strip_open: true,
            stage: Some(Size::new(1000.0, 600.0)),
            scale: 1.0,
            visible: true,
            compact: false,
            popped: None,
        }
    }

    fn keys(plan: &Plan) -> Vec<(String, bool, u32)> {
        let mut out: Vec<_> = plan.shown.iter().map(|(k, w)| (k.root_id.clone(), k.screen, *w)).collect();
        out.sort();
        out
    }

    #[test]
    fn fit_tiles_matches_the_web_ui() {
        // One tile in a wide box is limited by the height.
        assert_eq!(fit_tiles(1, 1600.0, 450.0, 12.0), (1, 800.0, 450.0));
        // Four tiles in a 16:9 box go two by two.
        let (cols, w, _) = fit_tiles(4, 1612.0, 912.0, 12.0);
        assert_eq!(cols, 2);
        assert_eq!(w, 800.0);
        // Three tiles in a very wide box go in one row.
        assert_eq!(fit_tiles(3, 3000.0, 300.0, 12.0).0, 3);
        assert_eq!(fit_tiles(0, 100.0, 100.0, 12.0).0, 1);
    }

    #[test]
    fn split_bounds_keep_both_minimums() {
        let (min, max) = split_bounds(808.0);
        assert!((min - 0.225).abs() < 1e-4);
        assert!((max - 0.725).abs() < 1e-4);
        assert_eq!(clamp_split(0.99, 808.0), max);
        assert_eq!(clamp_split(0.0, 808.0), min);
        // Too short for both: the stage keeps nothing beyond its minimum share.
        let (min, max) = split_bounds(300.0);
        assert!(min <= max);
        assert!((split_at(404.0 + 4.0, 808.0) - 0.505).abs() < 0.01);
    }

    #[test]
    fn the_grid_shows_every_remote_camera_at_its_tile_width_and_never_your_own() {
        let people = [person("me", true, false), person("a", false, false), person("b", false, false)];
        let mode = Mode::Grid;
        let mut i = input(&people, &mode);
        i.scale = 2.0;
        let plan = plan(&i);
        let Arrangement::Grid { tile, .. } = plan.arrangement else { panic!("a grid") };
        let w = (tile.width * 2.0).round() as u32;
        assert_eq!(keys(&plan), vec![("a".into(), false, w), ("b".into(), false, w)]);
    }

    #[test]
    fn nothing_is_shown_when_the_stage_is_not_on_screen_or_collapsed() {
        let people = [person("me", true, false), person("a", false, true)];
        let mode = Mode::Grid;
        let mut i = input(&people, &mode);
        i.visible = false;
        assert!(plan(&i).shown.is_empty());
        i.visible = true;
        i.compact = true;
        assert!(plan(&i).shown.is_empty());
        i.compact = false;
        i.stage = None;
        assert!(plan(&i).shown.is_empty(), "no size yet, no decoders");
    }

    #[test]
    fn a_share_takes_the_stage_and_the_others_are_a_strip() {
        let people = [person("me", true, false), person("a", false, true), person("b", false, false)];
        let mode = Mode::Grid;
        let plan = plan(&input(&people, &mode));
        let Arrangement::Stage { main, main_size, strip, strip_tile } = &plan.arrangement else { panic!("a stage") };
        assert_eq!(*main, Main::Screen("a".into()));
        assert_eq!(strip.len(), 3, "everyone, the sharer included, is in the strip");
        let shown = keys(&plan);
        assert!(shown.contains(&("a".into(), true, main_size.width.round() as u32)));
        assert!(shown.contains(&("a".into(), false, strip_tile.width as u32)));
        assert!(shown.contains(&("b".into(), false, strip_tile.width as u32)));
        assert_eq!(shown.len(), 3);
    }

    #[test]
    fn a_second_sharer_waits_in_the_strip_until_picked() {
        let people = [person("me", true, false), person("a", false, true), person("b", false, true)];
        let mode = Mode::Grid;
        let mut i = input(&people, &mode);
        let first = plan(&i);
        assert!(matches!(&first.arrangement, Arrangement::Stage { main: Main::Screen(r), .. } if r == "a"));
        i.picked = Some("b");
        let second = plan(&i);
        let Arrangement::Stage { main, strip, .. } = &second.arrangement else { panic!() };
        assert_eq!(*main, Main::Screen("b".into()));
        assert_eq!(strip[0], Strip::Screen("a".into()), "the first moves to the strip");
    }

    #[test]
    fn your_own_share_is_never_decoded() {
        let people = [person("me", true, true), person("a", false, false)];
        let mode = Mode::Grid;
        let plan = plan(&input(&people, &mode));
        assert!(matches!(&plan.arrangement, Arrangement::Stage { main: Main::Screen(r), .. } if r == "me"));
        assert!(plan.shown.iter().all(|(k, _)| k.root_id != "me"));
    }

    #[test]
    fn your_own_tiles_report_their_physical_widths_for_the_self_previews() {
        let people = [person("me", true, true), person("a", false, false)];
        let mode = Mode::Grid;
        let mut i = input(&people, &mode);
        i.scale = 2.0;
        let plan = plan(&i);
        let Arrangement::Stage { main_size, strip_tile, .. } = plan.arrangement else { panic!("a stage") };
        let mut own: Vec<_> = plan.own.iter().map(|(k, w)| (k.root_id.as_str(), k.screen, *w)).collect();
        own.sort();
        let (main, strip) = ((main_size.width * 2.0).round() as u32, (strip_tile.width * 2.0).round() as u32);
        assert_eq!(own, vec![("me", false, strip), ("me", true, main)], "your share on the stage, your camera in the strip");

        let grid = [person("me", true, false), person("a", false, false)];
        let plan = super::plan(&input(&grid, &mode));
        let Arrangement::Grid { tile, .. } = plan.arrangement else { panic!("a grid") };
        assert_eq!(plan.own, vec![(StreamKey::camera("me"), tile.width.round() as u32)]);
    }

    #[test]
    fn a_popped_out_screen_is_not_decoded_on_the_stage() {
        let people = [person("me", true, false), person("a", false, true)];
        let mode = Mode::Grid;
        let mut i = input(&people, &mode);
        i.popped = Some("a");
        assert!(plan(&i).shown.iter().all(|(k, _)| !k.screen));
    }

    #[test]
    fn a_short_stage_or_a_closed_strip_shows_only_the_screen() {
        let people = [person("me", true, false), person("a", false, true), person("b", false, false)];
        let mode = Mode::Grid;
        let mut i = input(&people, &mode);
        i.strip_open = false;
        assert_eq!(keys(&plan(&i)), vec![("a".into(), true, 984)]);
        i.strip_open = true;
        i.stage = Some(Size::new(1000.0, 200.0));
        assert_eq!(plan(&i).shown.len(), 1);
    }

    #[test]
    fn a_spotlight_shows_one_camera_large() {
        let people = [person("me", true, false), person("a", false, false), person("b", false, false)];
        let mode = Mode::Spotlight("b".into());
        let plan = plan(&input(&people, &mode));
        let Arrangement::Stage { main, main_size, strip, strip_tile } = &plan.arrangement else { panic!() };
        assert_eq!(*main, Main::Camera("b".into()));
        assert_eq!(strip, &vec![Strip::Person("me".into()), Strip::Person("a".into())]);
        let shown = keys(&plan);
        assert_eq!(shown, vec![("a".into(), false, strip_tile.width as u32), ("b".into(), false, main_size.width.round() as u32)]);
    }

    #[test]
    fn a_spotlight_on_someone_who_left_falls_back_to_the_grid() {
        let people = [person("me", true, false), person("a", false, false)];
        let mode = Mode::Spotlight("gone".into());
        assert!(matches!(plan(&input(&people, &mode)).arrangement, Arrangement::Grid { .. }));
    }
}
