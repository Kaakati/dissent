//! Replay rules for poll votes, which travel in the MLS carrier. See `docs/design/22-polls.md`.

use crate::state::replay;
use crate::testutil::{on_channel, User};
use crate::{carry_mls, ChannelId, Dag, Event, EventId, Hlc, Payload, Rejection, SealedKind};

fn push(evs: &mut Vec<Event>, u: &User, chan: ChannelId, payload: Payload) -> EventId {
    let parents = evs.last().map(|e| vec![e.id]).unwrap_or_default();
    let hlc = Hlc {
        wall_ms: evs.len() as u64,
        counter: 0,
    };
    let ev = on_channel(u, chan, parents, hlc, payload);
    let id = ev.id;
    evs.push(ev);
    id
}

fn dag_of(evs: &[Event]) -> Dag {
    let mut dag = Dag::new();
    for ev in evs {
        dag.insert(ev.clone()).unwrap();
    }
    dag
}

fn vote(target: EventId) -> Payload {
    carry_mls(SealedKind::Vote { target }, 0, b"sealed choices".to_vec()).unwrap()
}

#[test]
fn a_carried_vote_replays_as_a_sealed_vote_and_needs_a_live_poll() {
    let (owner, voter) = (User::new(), User::new());
    let mut evs = Vec::new();
    let general = ChannelId(push(&mut evs, &owner, ChannelId::CONTROL, Payload::ChannelCreate { name: "g".into() }).0);
    let poll = push(&mut evs, &owner, general, Payload::Message { text: "lunch?".into() });
    let ok = push(&mut evs, &voter, general, vote(poll));
    let missing = push(&mut evs, &voter, general, vote(EventId([9; 32])));
    push(&mut evs, &owner, general, Payload::Delete { target: poll });
    let after_delete = push(&mut evs, &voter, general, vote(poll));

    let st = replay(owner.id(), &dag_of(&evs));
    let rejected: Vec<EventId> = st.rejected.iter().map(|(id, _)| *id).collect();
    assert!(!rejected.contains(&ok), "{:?}", st.rejected);
    assert!(rejected.contains(&missing));
    assert!(rejected.contains(&after_delete));
    // A vote is not a message: the channel still lists only the poll.
    assert_eq!(st.messages[&general].len(), 1);
}

#[test]
fn the_carrier_keeps_the_kind_and_epoch_and_an_older_reader_sees_a_carrier() {
    let target = EventId([3; 32]);
    let carried = carry_mls(SealedKind::Vote { target }, 7, vec![1, 2, 3]).unwrap();
    // What an older client decodes: a sealed control payload filed under the carrier generation, so it finds no key.
    assert!(matches!(carried, Payload::SealedControl { generation: crate::CARRIER_GENERATION, .. }));
    let owner = User::new();
    let ev = on_channel(&owner, ChannelId([1; 32]), vec![], Hlc::default(), carried);
    let opened = crate::open_event(&ev, &[]).unwrap();
    assert_eq!(
        opened.body.payload,
        Payload::Sealed { epoch: 7, kind: SealedKind::Vote { target }, ciphertext: vec![1, 2, 3] }
    );
}

#[test]
fn a_vote_in_the_plain_sealed_form_is_checked_the_same_way() {
    // Nothing writes this form, but replay must not treat it differently from the carried one.
    let (owner, voter) = (User::new(), User::new());
    let mut evs = Vec::new();
    let general = ChannelId(push(&mut evs, &owner, ChannelId::CONTROL, Payload::ChannelCreate { name: "g".into() }).0);
    let bad = push(
        &mut evs,
        &voter,
        general,
        Payload::Sealed { epoch: 0, kind: SealedKind::Vote { target: EventId([5; 32]) }, ciphertext: vec![] },
    );
    let st = replay(owner.id(), &dag_of(&evs));
    assert!(st.rejected.iter().any(|(id, why)| *id == bad && *why != Rejection::Locked));
}
