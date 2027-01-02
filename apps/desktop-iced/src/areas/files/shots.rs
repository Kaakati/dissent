//! Screenshots of the files pages for comparing with the shipped design by eye (`target/ui-shots/files/`). They start
//! an engine for the shell, so they are networked: run them with
//! `scripts/fwtest.sh dissent-desktop-iced lib --ignored files::shots::`. The transfers are made up and put in the
//! area's state as if the engine had read them; nothing is downloaded.

use std::path::PathBuf;
use std::sync::Arc;

use dissent_core::TransferView;
use iced::Task;

use super::{Msg, Page};
use crate::app::{App, Message};
use crate::store::Route;
use crate::testing::{app_on, engine, send, snapshot_png};

fn out(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/files");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.png"))
}

fn shoot(app: &App, name: &str) {
    // `matches_image` keeps an existing `-wgpu` file when it differs, so the old shot goes first.
    let _ = std::fs::remove_file(out(&format!("{name}-wgpu")));
    snapshot_png(app, 1600.0, 900.0, &out(name));
}

#[allow(clippy::too_many_arguments)]
fn transfer(id: &str, name: &str, size: u64, direction: &str, state: &str, progress: f64, sources: usize, rate: u64) -> TransferView {
    TransferView {
        id: id.into(),
        message_id: format!("m-{id}"),
        direction: direction.into(),
        name: name.into(),
        size,
        state: state.into(),
        progress,
        peers: sources,
        started_ms: 0,
        local_path: None,
        error: None,
        rate_bps: rate,
        sources: Vec::new(),
        pieces: None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh dissent-desktop-iced lib --ignored files::shots::"]
async fn transfers_and_the_file_tracker() {
    let (engine, _rx, _dir) = engine("shot-files").await;
    engine.complete_first_run().expect("first run done");
    let s = engine.create_community("Riverside Makers".into()).await.expect("community");
    let mut app = app_on(&engine).await;
    send(&mut app, Message::Navigate(Route::Server { community: s.id.clone(), channel: None })).await;

    send(&mut app, Message::Files(Msg::Show(Some(Page::Transfers)))).await;
    let list = vec![
        transfer("a", "workshop-walkthrough.mp4", 86_400_000, "download", "active", 0.41, 3, 6_200_000),
        transfer("b", "saturday-photos.zip", 62_300_000, "upload", "active", 0.58, 1, 11_400_000),
        transfer("c", "shop-inventory.xlsx", 1_100_000, "download", "waiting", 0.0, 0, 0),
        transfer("d", "printer-profiles.zip", 4_000_000, "download", "done", 1.0, 1, 0),
    ];
    let (_, handle) = Task::<Msg>::none().abortable();
    let g = app.files.transfers.begin(handle);
    app.files.transfers.finish(g, Arc::new(list));
    shoot(&app, "iced-transfers");

    // Every state a row can be in: moving with its speed, stalled (no bytes for 40 s), paused, failed with its reason.
    let mut failed = transfer("f", "laser-rates.pdf", 2_400_000, "download", "failed", 0.2, 1, 0);
    failed.error = Some("Could not reach a device that has this file. Try again when the sender is online.".into());
    let list = vec![
        transfer("a", "workshop-walkthrough.mp4", 86_400_000, "download", "active", 0.41, 3, 6_200_000),
        transfer("s", "raw-footage.mov", 420_000_000, "download", "active", 0.63, 1, 0),
        transfer("p", "saturday-photos.zip", 62_300_000, "download", "paused", 0.3, 1, 0),
        transfer("c", "shop-inventory.xlsx", 1_100_000, "download", "waiting", 0.0, 0, 0),
        failed,
    ];
    let (_, handle) = Task::<Msg>::none().abortable();
    let g = app.files.transfers.begin(handle);
    app.files.transfers.finish(g, Arc::new(list));
    let now = super::now_ms();
    app.files.meters.ensure("s", now - 40_000, (420_000_000.0 * 0.63) as u64);
    app.files.meter_now = now;
    shoot(&app, "iced-transfers-states");

    send(&mut app, Message::Files(Msg::Show(Some(Page::Tracker { community: s.id.clone() })))).await;
    shoot(&app, "iced-files");

    // The add flow: a new category, then Add files with two real files checked against it.
    use super::adding::Msg as Add;
    send(&mut app, Message::Files(Msg::Add(Add::NewCategory))).await;
    send(&mut app, Message::Files(Msg::Add(Add::Name("Releases".into())))).await;
    send(&mut app, Message::Files(Msg::Add(Add::Tags("#stable #signed".into())))).await;
    shoot(&app, "iced-newcategory");
    send(&mut app, Message::Files(Msg::Add(Add::SaveCategory))).await;
    let files: Vec<PathBuf> = ["shop-inventory.xlsx", "printer-profiles.zip"].iter().map(|n| _dir.join(n)).collect();
    for (i, f) in files.iter().enumerate() {
        std::fs::write(f, vec![b'x'; 1000 * (i + 1)]).unwrap();
    }
    let found = engine.describe_paths(&files);
    send(&mut app, Message::Files(Msg::Add(Add::Described(found)))).await;
    shoot(&app, "iced-addfiles");
    send(&mut app, Message::Files(Msg::Add(Add::Submit))).await;
    shoot(&app, "iced-files-listed");
    // A listing's own page, opened from the table.
    let id = app.files.catalog().expect("catalog").listings[0].id.clone();
    send(&mut app, Message::Files(Msg::Filter(super::tracker::Change::Open(Some(id))))).await;
    shoot(&app, "iced-file-page");
    send(&mut app, Message::Files(Msg::Filter(super::tracker::Change::Open(None)))).await;

    send(&mut app, Message::Files(Msg::Show(Some(Page::Saved)))).await;
    shoot(&app, "iced-saved");

    // Two saved messages from a DM, read again as the page would after bookmarking them.
    for (i, text) in ["Bring the spare filament on Saturday, the PETG roll is almost out.", "Workshop notes: the laser cutter needs a new lens before next month."].iter().enumerate() {
        let m = dissent_core::MessageRef { community: None, channel: None, peer: Some("a".repeat(52)), message_id: format!("m{i}"), text: (*text).into(), author_name: "Maya".into(), ms: 1_700_000_000_000 + i as u64 * 60_000 };
        engine.add_bookmark(m).expect("bookmark");
    }
    send(&mut app, Message::Files(Msg::Show(None))).await;
    send(&mut app, Message::Files(Msg::Show(Some(Page::Saved)))).await;
    shoot(&app, "iced-saved-list");
    engine.shutdown().await.expect("shutdown");
}
