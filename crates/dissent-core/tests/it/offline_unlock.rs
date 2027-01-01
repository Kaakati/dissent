//! A member who was offline while messages were sent reads them once it is back. Messages sealed in the MLS form
//! (when not every member device supports history messages) and in the history form, across epoch changes, from
//! the author or from a third member, and with live messages arriving while the backlog syncs.

use crate::common::*;
use dissent_core::{test_support, ChannelId, CommunityId, Identity};
use std::time::Duration;

/// Messages in `channel` whose text starts with `prefix`, and how many of all messages are still locked.
fn tally(peer: &Peer, community: CommunityId, channel: ChannelId, prefix: &str) -> (usize, usize) {
    let items = peer.engine.channel_messages(community, channel, 100_000);
    let open = items.iter().filter(|m| m.text.starts_with(prefix)).count();
    let locked = items.iter().filter(|m| m.locked).count();
    (open, locked)
}

/// Waits until `peer` reads all `want` messages starting with `prefix` and shows none locked.
async fn reads_all(peer: &Peer, community: CommunityId, channel: ChannelId, prefix: &str, want: usize) {
    let deadline = std::time::Instant::now() + scaled(Duration::from_secs(60));
    loop {
        let (open, locked) = tally(peer, community, channel, prefix);
        if open == want && locked == 0 {
            return;
        }
        if std::time::Instant::now() >= deadline {
            let items = peer.engine.channel_messages(community, channel, 100_000);
            let stuck: Vec<String> = items
                .iter()
                .enumerate()
                .filter(|(_, m)| m.locked)
                .map(|(i, m)| format!("#{i}: {}", test_support::event_debug(&peer.engine, community, &m.id)))
                .collect();
            panic!(
                "{} reads {open} of {want} {prefix:?} messages and shows {locked} locked: {stuck:?}",
                peer.identity.root_id()
            );
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Alice and Bob in one community. With `mls_form`, Bob says he does not read history messages, so Alice seals
/// every message in the MLS form, as she does for an older member or while her readiness check is unanswered.
async fn pair(mls_form: bool) -> (Peer, Peer, CommunityId, ChannelId, u16) {
    let alice = peer("alice").await;
    let port = free_port();
    let bob = start_on(Identity::create(now()), scratch("bob"), port).await;
    bob.engine.set_display_name("bob".into()).await.expect("name");
    let id = rustaceans(&alice, &bob).await;
    let general = channel_id(&alice.engine, id, "general").expect("general");
    if mls_form {
        test_support::set_history_support(&bob.engine, false);
        let bob_device = bob.identity.device_id();
        eventually("alice sees bob's declaration", || {
            (test_support::history_declaration(&alice.engine, id, bob_device) == Some(false)).then_some(())
        })
        .await;
        mls_form_now(&alice, id).await;
    }
    alice.engine.send_message(id, general, "hello".into()).await.expect("send");
    wait_seen(&bob, id, general, "hello").await;
    (alice, bob, id, general, port)
}

/// Drops Alice's readiness answer and waits for her fresh check, which Bob answers with no.
async fn mls_form_now(alice: &Peer, id: CommunityId) {
    test_support::forget_history_ready(&alice.engine, id);
    eventually("alice seals in the MLS form", || {
        (!test_support::history_ready_now(&alice.engine, id)).then_some(())
    })
    .await;
}

async fn send(alice: &Peer, id: CommunityId, channel: ChannelId, text: String) {
    alice.engine.send_message(id, channel, text).await.expect("alice posts");
}

/// Bob is away while Alice sends more than the ratchet's out-of-order window. When he is back, Alice keeps
/// talking, so live messages reach him while the backlog syncs.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "networked"]
async fn a_long_mls_backlog_opens_with_live_messages_arriving() {
    bounded(async {
        let (alice, bob, id, general, port) = pair(true).await;
        let (bob_identity, bob_dir) = stop(bob).await;
        for i in 0..150 {
            send(&alice, id, general, format!("away-{i}")).await;
        }
        let bob = start_on(bob_identity, bob_dir, port).await;
        for i in 0..40 {
            send(&alice, id, general, format!("live-{i}")).await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        reads_all(&bob, id, general, "away-", 150).await;
        reads_all(&bob, id, general, "live-", 40).await;
        finish(vec![alice, bob]).await;
    })
    .await;
}

/// Bob is away across more epoch changes than the group keeps past epochs for, with a message at each.
async fn many_epochs_while_away(mls_form: bool) {
    let (alice, bob, id, general, port) = pair(mls_form).await;
    let (bob_identity, bob_dir) = stop(bob).await;
    for k in 0..12 {
        send(&alice, id, general, format!("epoch-{k}")).await;
        assert!(test_support::mls_self_update(&alice.engine, id).await, "alice commits");
    }
    send(&alice, id, general, "epoch-last".into()).await;
    let bob = start_on(bob_identity, bob_dir, port).await;
    reads_all(&bob, id, general, "epoch-", 13).await;
    finish(vec![alice, bob]).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "networked"]
async fn mls_messages_across_many_epochs_open_after_coming_back() {
    bounded(many_epochs_while_away(true)).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "networked"]
async fn history_messages_across_many_epochs_open_after_coming_back() {
    bounded(many_epochs_while_away(false)).await;
}

/// The author is gone by the time Bob is back, so Bob syncs the backlog and the commits from Carol.
async fn backlog_from_a_third_member(mls_form: bool) {
    let (alice, bob, id, general, port) = pair(mls_form).await;
    let carol = peer("carol").await;
    let invite = alice.engine.create_invite(id).await.expect("invite");
    join_ready(&alice, &carol, &invite).await;
    if mls_form {
        // Carol's support is on, but Bob's answer still holds Alice to the MLS form.
        mls_form_now(&alice, id).await;
    }
    alice.engine.send_message(id, general, "with-carol".into()).await.expect("send");
    wait_seen(&carol, id, general, "with-carol").await;
    wait_seen(&bob, id, general, "with-carol").await;
    let (bob_identity, bob_dir) = stop(bob).await;
    for k in 0..3 {
        send(&alice, id, general, format!("relayed-{k}")).await;
        assert!(test_support::mls_self_update(&alice.engine, id).await, "alice commits");
    }
    send(&alice, id, general, "relayed-last".into()).await;
    wait_seen(&carol, id, general, "relayed-last").await;
    let epoch = alice.engine.mls_epoch(id);
    eventually("carol is at alice's epoch", || (carol.engine.mls_epoch(id) == epoch).then_some(())).await;
    let (alice_identity, alice_dir) = stop(alice).await;
    let bob = start_on(bob_identity, bob_dir, port).await;
    reads_all(&bob, id, general, "relayed-", 4).await;
    let alice = start(alice_identity, alice_dir).await;
    finish(vec![alice, bob, carol]).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "networked"]
async fn an_mls_backlog_opens_from_a_third_member() {
    bounded(backlog_from_a_third_member(true)).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "networked"]
async fn a_history_backlog_opens_from_a_third_member() {
    bounded(backlog_from_a_third_member(false)).await;
}

/// Bob holds a message whose epoch his group dropped before he opened it: the events reached him only after more
/// commits than the window of past epochs. He asks Alice, its author, who resends the text to him alone. Carol, who
/// joined after it was sent, is refused it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "networked"]
async fn the_author_resends_a_message_past_the_window_but_not_to_a_later_joiner() {
    bounded(async {
        let (alice, bob, id, general, _) = pair(true).await;
        test_support::hold_unseal(&bob.engine, id, true);
        send(&alice, id, general, "old-message".into()).await;
        let old = alice
            .engine
            .channel_messages(id, general, 100)
            .into_iter()
            .find(|m| m.text == "old-message")
            .expect("alice holds her message")
            .id;
        eventually("bob stores the message", || {
            bob.engine.channel_messages(id, general, 100).iter().any(|m| m.id == old).then_some(())
        })
        .await;
        for _ in 0..(dissent_mls::PAST_EPOCHS + 3) {
            assert!(test_support::mls_self_update(&alice.engine, id).await, "alice commits");
        }
        let epoch = alice.engine.mls_epoch(id);
        eventually("bob is at alice's epoch", || (bob.engine.mls_epoch(id) == epoch).then_some(())).await;
        test_support::hold_unseal(&bob.engine, id, false);
        reads_all(&bob, id, general, "old-message", 1).await;

        let carol = peer("carol").await;
        let invite = alice.engine.create_invite(id).await.expect("invite");
        join_ready(&alice, &carol, &invite).await;
        let alice_device = alice.identity.device_id();
        let mut given = None;
        for _ in 0..50 {
            given = test_support::ask_late_text(&carol.engine, id, alice_device, &[&old]).await;
            if given.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        assert_eq!(given, Some(Vec::new()), "a message from before carol joined is not resent to her");
        let items = carol.engine.channel_messages(id, general, 100);
        let held = items.iter().find(|m| m.id == old).expect("carol holds the event");
        assert!(held.locked && held.before_join, "it stays locked as sent before she joined");
        finish(vec![alice, bob, carol]).await;
    })
    .await;
}

/// Id of the message in `channel` whose text is `text`, as `peer` holds it.
fn message_id(peer: &Peer, community: CommunityId, channel: ChannelId, text: &str) -> String {
    peer.engine
        .channel_messages(community, channel, 100)
        .into_iter()
        .find(|m| m.text == text)
        .expect("the message is held")
        .id
}

/// Asks `member` from `asker` for the committed text of `event` until it answers.
async fn vouched(asker: &Peer, community: CommunityId, member: &Peer, event: &str) -> Option<Vec<(String, String)>> {
    for _ in 0..50 {
        let given = test_support::ask_vouched_text(&asker.engine, community, member.identity.device_id(), &[event]).await;
        if given.is_some() {
            return given;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    None
}

/// Bob holds a message whose epoch his group dropped before he opened it, and Alice, its author, is offline. Carol,
/// who read it, gives him the text, which he checks against Alice's commitment: a forged text, or the real one under a
/// wrong salt, is refused. Dave, who joined after it was sent, gets nothing from Carol.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "networked"]
async fn a_member_resends_a_message_past_the_window_while_its_author_is_offline() {
    bounded(async {
        let (alice, bob, id, general, _) = pair(true).await;
        let carol = peer("carol").await;
        let invite = alice.engine.create_invite(id).await.expect("invite");
        join_ready(&alice, &carol, &invite).await;
        // Carol's support is on, but Bob's answer still holds Alice to the MLS form.
        mls_form_now(&alice, id).await;
        test_support::hold_unseal(&bob.engine, id, true);
        send(&alice, id, general, "vouched-message".into()).await;
        let old = message_id(&alice, id, general, "vouched-message");
        assert!(test_support::has_text_commitment(&alice.engine, id, &old), "alice commits to her text");
        wait_seen(&carol, id, general, "vouched-message").await;
        eventually("bob stores the message", || {
            bob.engine.channel_messages(id, general, 100).iter().any(|m| m.id == old).then_some(())
        })
        .await;
        for _ in 0..(dissent_mls::PAST_EPOCHS + 3) {
            assert!(test_support::mls_self_update(&alice.engine, id).await, "alice commits");
        }
        let epoch = alice.engine.mls_epoch(id);
        eventually("bob and carol are at alice's epoch", || {
            (bob.engine.mls_epoch(id) == epoch && carol.engine.mls_epoch(id) == epoch).then_some(())
        })
        .await;
        let dave = peer("dave").await;
        let invite = alice.engine.create_invite(id).await.expect("invite");
        join_ready(&alice, &dave, &invite).await;
        let (alice_identity, alice_dir) = stop(alice).await;

        assert!(!test_support::offer_forged_text(&bob.engine, id, &old, "forged"), "a forged text is refused");
        assert!(
            !test_support::offer_forged_text(&bob.engine, id, &old, "vouched-message"),
            "the real text under a salt that is not alice's is refused"
        );
        test_support::hold_unseal(&bob.engine, id, false);
        reads_all(&bob, id, general, "vouched-message", 1).await;

        eventually("dave holds the event", || {
            dave.engine.channel_messages(id, general, 100).iter().any(|m| m.id == old).then_some(())
        })
        .await;
        assert_eq!(vouched(&dave, id, &carol, &old).await, Some(Vec::new()), "carol gives a later joiner nothing");
        assert_eq!(
            vouched(&dave, id, &bob, &old).await,
            Some(Vec::new()),
            "nor does bob, who was given it and now could resend it"
        );
        let held = dave.engine.channel_messages(id, general, 100).into_iter().find(|m| m.id == old).expect("held");
        assert!(held.locked, "it stays locked for dave");
        let alice = start(alice_identity, alice_dir).await;
        finish(vec![alice, bob, carol, dave]).await;
    })
    .await;
}

/// Under `SinceJoin`, Bob reads a private channel and is offline while its readers change twice: Carol is removed,
/// then added back, and each change starts a key generation. Back online, he is given every generation he was a
/// reader in, not only the current one.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "networked"]
async fn a_private_reader_away_across_two_key_generations_reads_both() {
    bounded(async {
        let (alice, bob, id, _, port) = pair(false).await;
        let carol = peer("carol").await;
        let invite = alice.engine.create_invite(id).await.expect("invite");
        join_ready(&alice, &carol, &invite).await;
        alice
            .engine
            .set_history_visibility(id, dissent_core::HistorySetting::SinceJoin)
            .await
            .expect("since join");
        alice.engine.create_channel(id, "vault".into()).await.expect("vault");
        let vault = channel_id(&alice.engine, id, "vault").expect("vault listed");
        let (bob_root, carol_root) = (bob.identity.root_id(), carol.identity.root_id());
        alice
            .engine
            .set_channel_access(id, vault, true, vec![], vec![bob_root, carol_root])
            .await
            .expect("private for bob and carol");
        send(&alice, id, vault, "gen-0".into()).await;
        wait_seen(&bob, id, vault, "gen-0").await;

        let (bob_identity, bob_dir) = stop(bob).await;
        alice.engine.set_channel_access(id, vault, true, vec![], vec![bob_root]).await.expect("carol out");
        send(&alice, id, vault, "gen-1".into()).await;
        alice
            .engine
            .set_channel_access(id, vault, true, vec![], vec![bob_root, carol_root])
            .await
            .expect("carol back");
        send(&alice, id, vault, "gen-2".into()).await;

        let bob = start_on(bob_identity, bob_dir, port).await;
        reads_all(&bob, id, vault, "gen-", 3).await;
        finish(vec![alice, bob, carol]).await;
    })
    .await;
}

/// Bob leaves, Alice writes while he is out, and Bob joins again. The removal rotation keeps that message from him,
/// so Alice refuses to resend it, though his device was in the group before.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "networked"]
async fn the_author_refuses_a_message_sent_while_the_asker_was_out_of_the_community() {
    bounded(async {
        let (alice, bob, id, general, _) = pair(false).await;
        // Carol reads only the MLS form, so Alice keeps sealing in it while Bob is out.
        let carol = peer("carol").await;
        let invite = alice.engine.create_invite(id).await.expect("invite");
        join_ready(&alice, &carol, &invite).await;
        test_support::set_history_support(&carol.engine, false);
        let carol_device = carol.identity.device_id();
        eventually("alice sees carol's declaration", || {
            (test_support::history_declaration(&alice.engine, id, carol_device) == Some(false)).then_some(())
        })
        .await;

        let bob_root = bob.identity.root_id().to_string();
        let epoch_before = alice.engine.mls_epoch(id);
        bob.engine.leave_community(id).await.expect("bob leaves");
        eventually("alice sees bob has left", || {
            alice
                .engine
                .community_view(id)
                .ok()
                .filter(|v| !v.members.iter().any(|m| m.root_id == bob_root))
                .map(|_| ())
        })
        .await;
        eventually("the removal commit moves the epoch", || {
            (alice.engine.mls_epoch(id) != epoch_before).then_some(())
        })
        .await;
        mls_form_now(&alice, id).await;
        send(&alice, id, general, "while-out".into()).await;
        let out = alice
            .engine
            .channel_messages(id, general, 100)
            .into_iter()
            .find(|m| m.text == "while-out")
            .expect("alice holds her message")
            .id;

        let invite = alice.engine.create_invite(id).await.expect("invite");
        join_ready(&alice, &bob, &invite).await;
        eventually("bob holds the message from while he was out", || {
            bob.engine.channel_messages(id, general, 100).iter().any(|m| m.id == out).then_some(())
        })
        .await;
        let alice_device = alice.identity.device_id();
        let mut given = None;
        for _ in 0..50 {
            given = test_support::ask_late_text(&bob.engine, id, alice_device, &[&out]).await;
            if given.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        assert_eq!(given, Some(Vec::new()), "a message sent while bob was out is not resent to him");
        wait_seen(&carol, id, general, "while-out").await;
        let mut vouched = None;
        for _ in 0..50 {
            vouched = test_support::ask_vouched_text(&bob.engine, id, carol_device, &[&out]).await;
            if vouched.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        assert_eq!(vouched, Some(Vec::new()), "nor does another member who read it give it to him");
        let held = bob.engine.channel_messages(id, general, 100).into_iter().find(|m| m.id == out).expect("held");
        assert!(held.locked, "it stays locked for bob");
        finish(vec![alice, bob, carol]).await;
    })
    .await;
}
