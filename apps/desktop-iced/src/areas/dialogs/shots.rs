//! Screenshots of the dialogs and the first-run screens, for comparing them with the shipped design by eye. They write
//! PNGs under `target/ui-shots/` and are `#[ignore]`: the engine-free ones run with
//! `cargo test -p dissent-desktop-iced shots:: -- --ignored`, the networked ones only through
//! `scripts/fwtest.sh dissent-desktop-iced lib --ignored shots::net`.

use std::path::PathBuf;

use crate::app::Message;
use crate::areas::dialogs;
use crate::testing::*;

fn out(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/dialogs");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.png"))
}

fn shot(app: &crate::app::App, name: &str) {
    snapshot_png(app, 1600.0, 900.0, &out(name));
}

#[tokio::test]
#[ignore = "writes screenshots"]
async fn disclaimer_gate() {
    let mut app = test_app();
    let dir = std::env::temp_dir().join(format!("dissent-shot-disclaimer-{}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    send(&mut app, Message::Dialogs(dialogs::Msg::RequireDisclaimer { data_dir: dir.clone() })).await;
    shot(&app, "iced-disclaimer");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
#[ignore = "writes screenshots"]
async fn external_link() {
    let mut app = test_app();
    send(&mut app, Message::Dialogs(dialogs::Msg::OpenLink { href: "https://example.org/books/dune?ref=chat".into(), label: "https://example.org/books/dune?ref=chat".into() })).await;
    shot(&app, "iced-external");
    let mut app = test_app();
    send(&mut app, Message::Dialogs(dialogs::Msg::OpenLink { href: "https://evil.example/login".into(), label: "github.com".into() })).await;
    shot(&app, "iced-external-mismatch");
}

#[tokio::test]
#[ignore = "writes screenshots"]
async fn about() {
    let mut app = test_app();
    send(&mut app, Message::Dialogs(dialogs::Msg::ShowAbout)).await;
    shot(&app, "iced-about");
}

#[tokio::test]
#[ignore = "writes screenshots"]
async fn gate() {
    use crate::app::Phase;
    use crate::areas::onboarding::gate::Gate;
    let mut app = test_app();
    app.phase = Phase::Gate(Box::new(Gate::chooser(dissent_app::profile::ChooserInfo { choice: None, installed_profile: true })));
    shot(&app, "iced-chooser");
    let dir = std::env::temp_dir().join(format!("dissent-shot-gate-{}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    app.phase = Phase::Gate(Box::new(Gate::unlock(dir.clone())));
    shot(&app, "iced-unlock");
    app.phase = Phase::Gate(Box::new(Gate::failed("The profile folder could not be read.".into())));
    shot(&app, "iced-failed");
    let _ = std::fs::remove_dir_all(dir);
}

/// Puts `kind` on top of the dialog stack, as its update would once the answer came.
fn open(app: &mut crate::app::App, kind: dialogs::Kind) {
    app.dialogs.stack.push(dialogs::Dialog { id: 999, kind });
}

#[tokio::test]
#[ignore = "writes screenshots"]
async fn invite_and_contact() {
    let preview = dissent_core::InvitePreviewView {
        community: "c4f7x2mlkq9rustaceans".into(),
        name: "Rustaceans".into(),
        icon: None,
        icon_poster: None,
        banner: None,
        banner_poster: None,
        banner_preset: Some(6),
        description: "Systems programmers sharing crates, questions and the occasional crab.".into(),
        traits: vec![dissent_core::Trait { emoji: "🦀".into(), label: "Rust".into() }, dissent_core::Trait { emoji: "🛠".into(), label: "Tooling".into() }],
        member_count: 12,
        online_count: 3,
        created_ms: 1_767_300_000_000,
        invite: dissent_core::InviteStatus::Live,
        already_member: false,
        boost_level: 1,
        boost_hosts: 1,
    };
    let mut app = test_app();
    open(&mut app, dialogs::Kind::Invite { link: "dissent://invite/x".into(), preview: Some(Ok(std::sync::Arc::new(preview))), busy: false, error: None });
    shot(&app, "iced-invite");
    let mut app = test_app();
    open(
        &mut app,
        dialogs::Kind::Contact {
            link: "dissent://contact/x".into(),
            id: "rana-z6q1e8jd".into(),
            name: Some("Rana".into()),
            safety: Some("12345 67890 12345 67890 12345 67890 12345 67890 12345 67890 12345 67890".into()),
            is_contact: false,
            busy: false,
            error: None,
        },
    );
    shot(&app, "iced-contact");
}

mod net {
    use std::time::Duration;

    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "networked: run with scripts/fwtest.sh"]
    async fn first_run() {
        let (engine, mut rx, _dir) = engine("shot-first-run").await;
        let mut app = app_on(&engine).await;
        until(&mut app, &mut rx, Duration::from_secs(5), |a| a.first_run.is_open()).await;
        // Placeholder words, never a real phrase in a screenshot.
        let words = ["harbor", "velvet", "ocean", "pistol", "arctic", "gentle", "meadow", "ribbon", "canyon", "lunar", "orbit", "fabric", "timber", "violin", "elder", "copper", "saddle", "raven", "maple", "hollow", "quartz", "ember", "ladder", "pilot"];
        app.first_run.show_for_test(words.iter().map(|w| w.to_string()).collect());
        shot(&app, "iced-firstrun");
        send(&mut app, Message::FirstRun(crate::areas::onboarding::first_run::Msg::OpenRestore)).await;
        shot(&app, "iced-restore");
        engine.shutdown().await.expect("shutdown");
    }
}
