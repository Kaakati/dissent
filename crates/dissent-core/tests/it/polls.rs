//! Polls in a server channel and in a DM: votes, changed votes, several answers, the author ending a poll early, and
//! no vote once it closed. Loopback only; run through `scripts/fwtest.sh dissent-core it --ignored polls::`.

use crate::common::*;
use dissent_core::{Engine, PollDraft, PollView};
use dissent_identity::RootId;

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_millis() as u64
}

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

fn draft(question: &str, answers: &[&str], multi: bool) -> PollDraft {
    PollDraft {
        question: question.into(),
        answers: answers.iter().map(|a| a.to_string()).collect(),
        multi,
        duration_ms: DAY_MS,
    }
}

/// The votes on each answer of `poll`.
fn counts(poll: &PollView) -> Vec<usize> {
    poll.answers.iter().map(|a| a.votes).collect()
}

fn channel_poll(engine: &Engine, community: dissent_core::CommunityId, channel: dissent_core::ChannelId, id: &str) -> Option<PollView> {
    engine.channel_messages(community, channel, 50).into_iter().find(|m| m.id == id)?.poll
}

fn dm_poll(engine: &Engine, peer: RootId, id: &str) -> Option<PollView> {
    engine.dm_messages(peer, 50).into_iter().find(|m| m.id == id)?.poll
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn a_channel_poll_counts_votes_on_both_sides_and_closes_when_ended() {
    bounded(async {
        let alice = peer("alice").await;
        let bob = peer("bob").await;
        let community = rustaceans(&alice, &bob).await;
        let general = channel_id(&alice.engine, community, "general").expect("general channel");

        let posted = alice
            .engine
            .send_poll(community, general, draft("Lunch?", &["Pizza", "Sushi", "Tacos"], false))
            .await
            .expect("alice asks");
        assert_eq!(posted.text, "Lunch?", "the question is the message text");
        let poll = posted.poll.as_ref().expect("the sent message is a poll");
        assert_eq!((poll.answers.len(), poll.multi, poll.voters), (3, false, 0));
        let id: dissent_core::EventId = posted.id.parse().expect("id");

        let seen = eventually("bob sees the poll", || channel_poll(&bob.engine, community, general, &posted.id)).await;
        assert_eq!(seen.question, "Lunch?");

        // Bob votes, then changes his mind: only the latest counts.
        bob.engine.vote_poll(community, general, id, vec![0]).await.expect("bob votes");
        bob.engine.vote_poll(community, general, id, vec![1]).await.expect("bob changes his vote");
        alice.engine.vote_poll(community, general, id, vec![1]).await.expect("alice votes");
        for (name, engine) in [("alice", &alice.engine), ("bob", &bob.engine)] {
            let p = eventually(&format!("{name} counts two votes for Sushi"), || {
                channel_poll(engine, community, general, &posted.id).filter(|p| counts(p) == [0, 2, 0])
            })
            .await;
            assert!(p.answers[1].mine && p.voters == 2, "{name}: {p:?}");
        }

        // A single-answer poll refuses two answers.
        assert!(bob.engine.vote_poll(community, general, id, vec![0, 2]).await.is_err());
        // Only the author ends it.
        assert!(bob.engine.end_poll(community, general, id).await.is_err());
        alice.engine.end_poll(community, general, id).await.expect("alice ends it");
        let closed = eventually("bob sees the poll closed", || {
            channel_poll(&bob.engine, community, general, &posted.id).filter(|p| p.ended_ms.is_some())
        })
        .await;
        assert!(closed.closed(now_ms()));
        assert_eq!(counts(&closed), [0, 2, 0], "ending keeps the votes");
        assert!(bob.engine.vote_poll(community, general, id, vec![2]).await.is_err(), "no vote once it closed");

        finish(vec![alice, bob]).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn a_dm_poll_takes_several_answers_and_a_withdrawn_vote() {
    bounded(async {
        let alice = peer("alice").await;
        let bob = peer("bob").await;
        rustaceans(&alice, &bob).await;
        let (alice_root, bob_root) = (alice.identity.root_id(), bob.identity.root_id());

        let posted = alice
            .engine
            .dm_send_poll(bob_root, draft("Which days?", &["Mon", "Tue", "Wed"], true))
            .await
            .expect("alice asks");
        eventually("bob sees the poll", || dm_poll(&bob.engine, alice_root, &posted.id)).await;

        bob.engine.dm_vote_poll(alice_root, &posted.id, vec![0, 2]).await.expect("bob picks two days");
        alice.engine.dm_vote_poll(bob_root, &posted.id, vec![2]).await.expect("alice votes");
        for (name, engine, other) in [("alice", &alice.engine, bob_root), ("bob", &bob.engine, alice_root)] {
            eventually(&format!("{name} counts the votes"), || {
                dm_poll(engine, other, &posted.id).filter(|p| counts(p) == [1, 0, 2] && p.voters == 2)
            })
            .await;
        }

        // Bob withdraws his vote.
        bob.engine.dm_vote_poll(alice_root, &posted.id, vec![]).await.expect("bob withdraws");
        eventually("alice sees one voter left", || {
            dm_poll(&alice.engine, bob_root, &posted.id).filter(|p| counts(p) == [0, 0, 1] && p.voters == 1)
        })
        .await;

        alice.engine.dm_end_poll(bob_root, &posted.id).await.expect("alice ends it");
        eventually("bob sees it closed", || {
            dm_poll(&bob.engine, alice_root, &posted.id).filter(|p| p.ended_ms.is_some())
        })
        .await;
        assert!(bob.engine.dm_vote_poll(alice_root, &posted.id, vec![1]).await.is_err(), "no vote once it closed");
        let item = bob.engine.dm_messages(alice_root, 50).into_iter().find(|m| m.id == posted.id).expect("poll");
        assert_eq!(item.text, "Which days?");

        finish(vec![alice, bob]).await;
    })
    .await;
}
