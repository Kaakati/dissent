//! Screenshots of avatar decorations through the whole path: an upload the engine checks and seals, the shell's
//! decode, and the avatars that draw it (message rows, the member list, the user panel, the profile card, Settings'
//! picker). The shots show each piece's first frame. Engine-backed, so ignored:
//! `scripts/fwtest.sh dissent-desktop-iced lib --ignored decorations::shots::`. PNGs go to `target/ui-shots/decorations/`.

use std::path::PathBuf;
use std::time::Duration;

use crate::app::Message;
use crate::store::Route;
use crate::testing::{app_on, engine, pump, send, snapshot_png, until};
use crate::ui::decorations::Motion;
use crate::ui::AvatarSize;

fn out(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/decorations");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.png"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn decorated_avatars() {
    let (engine, mut rx, _dir) = engine("shot-decorations").await;
    engine.complete_first_run().expect("first run done");
    engine.set_display_name("Sami".into()).await.expect("name");
    engine.set_avatar_decoration(super::test_ring_gif(24, 160, 60)).await.expect("the engine takes the art");
    let s = engine.create_community("Book Club".into()).await.expect("community");
    let cid = s.id.parse().expect("id");
    let general = engine.community_view(cid).expect("view").channels.into_iter().find(|c| c.name == "general" && !c.voice).map(|c| c.id).expect("general");
    engine.send_message(cid, general.parse().expect("channel id"), "Saturday walk along the ridge, anyone?".into()).await.expect("send");
    let me = engine.me().root_id;

    let mut app = app_on(&engine).await;
    send(&mut app, Message::Navigate(Route::Server { community: s.id.clone(), channel: Some(general) })).await;
    let decoded = until(&mut app, &mut rx, Duration::from_secs(10), |a| {
        a.shell.images.decorations.used(Motion::Still) > 0 && a.shell.images.decorations.used(Motion::Moving) > 0 && a.store.community().is_some()
    })
    .await;
    assert!(decoded, "the shell decodes my decoration's still and its loop");
    let still = app.shell.images.decoration_of(&me, AvatarSize::Md).expect("rows draw the still");
    assert_eq!(still.frames().len(), 1);
    let moving = app.shell.images.decoration_of(&me, AvatarSize::Xl).expect("large avatars draw the loop");
    assert_eq!(moving.frames().len(), 24);
    pump(&mut app, &mut rx).await;
    snapshot_png(&app, 1600.0, 900.0, &out("iced-server"));

    send(&mut app, Message::People(crate::areas::people::Msg::ShowCard(Some(crate::areas::people::Card::member(me.clone(), Some(s.id.clone())))))).await;
    let _ = until(&mut app, &mut rx, Duration::from_secs(2), |_| false).await;
    snapshot_png(&app, 1600.0, 900.0, &out("iced-member-card"));
    send(&mut app, Message::People(crate::areas::people::Msg::ShowCard(None))).await;

    send(&mut app, Message::OpenSettings).await;
    let picker = until(&mut app, &mut rx, Duration::from_secs(10), |a| {
        a.settings.account.decorations.used(Motion::Moving) > 0 && a.settings.account.decorations.used(Motion::Still) > 0
    })
    .await;
    assert!(picker, "Settings decodes the preview's loop and the recent upload's tile");
    snapshot_png(&app, 1600.0, 900.0, &out("iced-settings"));
    engine.shutdown().await.expect("shutdown");
}
