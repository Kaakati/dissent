//! Replay rules for private channels. See `docs/design/11-private-channels.md`.

use crate::state::replay_with;
use crate::testutil::{event, on_channel, User};
use crate::{ChannelId, Dag, EventId, Hlc, Payload, Rejection, Role, SealedKind};

/// Who acts in a test.
#[derive(Clone, Copy)]
enum W {
    Owner,
    Alice,
    Bob,
    Mod,
}

fn at(wall_ms: u64) -> Hlc {
    Hlc {
        wall_ms,
        counter: 0,
    }
}

struct Fixture {
    owner: User,
    alice: User,
    bob: User,
    mod_: User,
    dag: Dag,
    last: Option<EventId>,
    channel: ChannelId,
    t: u64,
}

impl Fixture {
    /// The owner, with alice, bob and `mod_` joined, alice granted admin and `mod_` granted moderator,
    /// and a channel `secret` created by the owner.
    fn new() -> Self {
        let mut f = Fixture {
            owner: User::new(),
            alice: User::new(),
            bob: User::new(),
            mod_: User::new(),
            dag: Dag::new(),
            last: None,
            channel: ChannelId::CONTROL,
            t: 0,
        };
        for w in [W::Alice, W::Bob, W::Mod] {
            f.push(
                w,
                Payload::Join {
                    display_name: "member".into(),
                },
            );
        }
        let (alice, mod_) = (f.alice.id(), f.mod_.id());
        f.push(
            W::Owner,
            Payload::RoleGrant {
                user: alice,
                role: Role::Admin,
            },
        );
        f.push(
            W::Owner,
            Payload::RoleGrant {
                user: mod_,
                role: Role::Moderator,
            },
        );
        let create = f.push(
            W::Owner,
            Payload::ChannelCreate {
                name: "secret".into(),
            },
        );
        f.channel = ChannelId(create.0);
        f
    }

    fn user(&self, w: W) -> &User {
        match w {
            W::Owner => &self.owner,
            W::Alice => &self.alice,
            W::Bob => &self.bob,
            W::Mod => &self.mod_,
        }
    }

    fn next(&mut self) -> Hlc {
        self.t += 1;
        at(self.t)
    }

    /// Adds a control event by `who`, citing the last one, and returns its id.
    fn push(&mut self, who: W, payload: Payload) -> EventId {
        let hlc = self.next();
        let parents: Vec<EventId> = self.last.into_iter().collect();
        let ev = event(self.user(who), parents, hlc, payload);
        let id = ev.id;
        self.dag.insert(ev).unwrap();
        self.last = Some(id);
        id
    }

    /// Adds an event on the private channel by `who`, citing the last one, and returns its id.
    fn push_on_channel(&mut self, who: W, payload: Payload) -> EventId {
        let hlc = self.next();
        let parents: Vec<EventId> = self.last.into_iter().collect();
        let ev = on_channel(self.user(who), self.channel, parents, hlc, payload);
        let id = ev.id;
        self.dag.insert(ev).unwrap();
        self.last = Some(id);
        id
    }

    /// Sets the channel's access, by `who`.
    fn access(&mut self, who: W, private: bool, roles: Vec<Role>, members: Vec<dissent_identity::RootId>) -> EventId {
        let channel = self.channel;
        self.push(
            who,
            Payload::ChannelAccess {
                channel,
                private,
                roles,
                members,
            },
        )
    }

    /// An event on `channel` by `who`, citing the last one.
    fn push_on_channel_at(&mut self, who: W, channel: ChannelId, payload: Payload) -> EventId {
        let hlc = self.next();
        let parents: Vec<EventId> = self.last.into_iter().collect();
        let ev = on_channel(self.user(who), channel, parents, hlc, payload);
        let id = ev.id;
        self.dag.insert(ev).unwrap();
        self.last = Some(id);
        id
    }

    /// A private-channel message by `who`, in the form a client writes.
    fn post(&mut self, who: W, text: &str) -> EventId {
        self.push_on_channel(
            who,
            Payload::PrivateSealed {
                kind: SealedKind::Message,
                generation: 0,
                ciphertext: text.as_bytes().to_vec(),
            },
        )
    }

    fn state(&self) -> crate::CommunityState {
        replay_with(self.owner.id(), &self.dag, &[])
    }

    fn rejection_of(&self, id: EventId) -> Option<Rejection> {
        self.state()
            .rejected
            .iter()
            .find(|(rejected, _)| *rejected == id)
            .map(|(_, why)| *why)
    }
}

#[test]
fn listed_members_and_admins_may_post_and_others_may_not() {
    let mut f = Fixture::new();
    let bob = f.bob.id();
    f.access(W::Owner, true, vec![], vec![bob]);
    let by_bob = f.post(W::Bob, "bob reads this");
    let by_alice = f.post(W::Alice, "an admin reads this");
    let by_mod = f.post(W::Mod, "not listed");
    assert_eq!(f.rejection_of(by_bob), None);
    assert_eq!(f.rejection_of(by_alice), None, "an admin reads every private channel");
    assert_eq!(f.rejection_of(by_mod), Some(Rejection::NoPermission));
}

#[test]
fn a_listed_role_opens_the_channel_to_its_holders() {
    let mut f = Fixture::new();
    f.access(W::Owner, true, vec![Role::Moderator], vec![]);
    let by_mod = f.post(W::Mod, "the moderators");
    assert_eq!(f.rejection_of(by_mod), None);
}

#[test]
fn only_an_owner_or_admin_may_change_access() {
    let mut f = Fixture::new();
    let refused = f.access(W::Mod, true, vec![], vec![]);
    assert_eq!(f.rejection_of(refused), Some(Rejection::NoPermission));
    assert!(!f.state().is_private(f.channel), "the refused change did not apply");
}

#[test]
fn a_plain_or_mls_message_in_a_private_channel_is_refused() {
    let mut f = Fixture::new();
    let bob = f.bob.id();
    f.access(W::Owner, true, vec![], vec![bob]);
    let plain = f.push_on_channel(
        W::Owner,
        Payload::Message {
            text: "in the clear".into(),
        },
    );
    let mls = f.push_on_channel(
        W::Owner,
        Payload::Sealed {
            epoch: 0,
            kind: SealedKind::Message,
            ciphertext: vec![1, 2, 3],
        },
    );
    assert_eq!(f.rejection_of(plain), Some(Rejection::NoPermission));
    assert_eq!(f.rejection_of(mls), Some(Rejection::NoPermission));
}

#[test]
fn a_plain_reply_or_edit_in_a_private_channel_is_refused() {
    let mut f = Fixture::new();
    let bob = f.bob.id();
    f.access(W::Owner, true, vec![], vec![bob]);
    let target = f.post(W::Bob, "hidden");
    let reply = f.push_on_channel(W::Bob, Payload::Reply { target, text: "in the clear".into() });
    assert_eq!(f.rejection_of(reply), Some(Rejection::NoPermission));
    let edit = f.push_on_channel(W::Bob, Payload::Edit { target, text: "in the clear".into() });
    assert_eq!(f.rejection_of(edit), Some(Rejection::NoPermission));
}

#[test]
fn a_private_message_in_a_public_channel_is_malformed() {
    let mut f = Fixture::new();
    let ev = f.post(W::Bob, "no access was ever set");
    assert_eq!(f.rejection_of(ev), Some(Rejection::Malformed));
}

#[test]
fn removing_a_reader_starts_a_new_key_generation() {
    let mut f = Fixture::new();
    let bob = f.bob.id();
    f.access(W::Owner, true, vec![], vec![bob]);
    assert_eq!(f.state().key_generation.get(&f.channel), None, "granting access starts no new key");
    let removed = f.access(W::Owner, true, vec![], vec![]);
    assert_eq!(f.rejection_of(removed), None);
    assert_eq!(f.state().key_generation.get(&f.channel), Some(&1));
    let after = f.post(W::Bob, "after the removal");
    assert_eq!(f.rejection_of(after), Some(Rejection::NoPermission));
}

#[test]
fn a_change_that_only_adds_readers_keeps_the_generation() {
    let mut f = Fixture::new();
    let (bob, mod_) = (f.bob.id(), f.mod_.id());
    f.access(W::Owner, true, vec![], vec![bob]);
    f.access(W::Owner, true, vec![], vec![bob, mod_]);
    assert_eq!(f.state().key_generation.get(&f.channel).copied().unwrap_or(0), 0);
}

#[test]
fn adding_a_reader_under_since_join_starts_a_new_generation() {
    let mut f = Fixture::new();
    let (bob, mod_) = (f.bob.id(), f.mod_.id());
    f.push(W::Owner, Payload::HistoryVisibility { setting: crate::HistorySetting::SinceJoin });
    f.access(W::Owner, true, vec![], vec![bob]);
    assert_eq!(f.state().key_generation.get(&f.channel).copied().unwrap_or(0), 0, "the first grant starts no new key");
    f.access(W::Owner, true, vec![], vec![bob, mod_]);
    assert_eq!(f.state().key_generation.get(&f.channel), Some(&1), "the newcomer gets a generation of its own");
}

#[test]
fn each_generation_remembers_who_was_given_it() {
    let mut f = Fixture::new();
    let (bob, mod_) = (f.bob.id(), f.mod_.id());
    f.push(W::Owner, Payload::HistoryVisibility { setting: crate::HistorySetting::SinceJoin });
    f.access(W::Owner, true, vec![], vec![bob, mod_]);
    // Removing the moderator starts generation 1; adding them back under `SinceJoin` starts generation 2.
    f.access(W::Owner, true, vec![], vec![bob]);
    f.access(W::Owner, true, vec![], vec![bob, mod_]);
    assert_eq!(f.state().key_generation.get(&f.channel), Some(&2));
    let given = |g: u64, who| f.state().was_given_generation(f.channel, g, who);
    assert!(given(0, bob) && given(1, bob) && given(2, bob), "bob stayed a reader throughout");
    assert!(given(0, mod_) && !given(1, mod_) && given(2, mod_), "the moderator was not given the generation it was out of");
    assert!(!given(3, bob), "a generation that never started was given to no one");
}

#[test]
fn a_rejoin_starts_a_new_membership_and_a_ban_ends_it_until_the_next_join() {
    let mut f = Fixture::new();
    let bob = f.bob.id();
    let first = f.state().present_since(&bob).expect("bob is present");
    f.push(W::Bob, Payload::Join { display_name: "renamed".into() });
    assert_eq!(f.state().present_since(&bob), Some(first), "a Join while present keeps the start");
    f.push(W::Bob, Payload::Leave);
    assert_eq!(f.state().present_since(&bob), None, "out after leaving");
    f.push(W::Bob, Payload::Join { display_name: "back".into() });
    let again = f.state().present_since(&bob).expect("present after rejoining");
    assert!(again > first, "the rejoin starts a new membership");
    f.push(W::Owner, Payload::Ban { user: bob });
    assert_eq!(f.state().present_since(&bob), None, "out while banned");
    f.push(W::Owner, Payload::Unban { user: bob });
    assert_eq!(f.state().present_since(&bob), None, "an unban alone does not bring it back");
    assert_eq!(f.state().present_since(&f.owner.id()), Some(at(0)), "the owner is present from the genesis");
}

#[test]
fn a_generation_that_started_while_a_reader_was_out_is_not_given_to_it() {
    let mut f = Fixture::new();
    let (bob, mod_) = (f.bob.id(), f.mod_.id());
    f.push(W::Owner, Payload::HistoryVisibility { setting: crate::HistorySetting::SinceJoin });
    f.access(W::Owner, true, vec![], vec![bob, mod_]);
    f.push(W::Bob, Payload::Leave);
    // While bob is out, removing the moderator starts generation 1, and the access still lists bob.
    f.access(W::Owner, true, vec![], vec![bob]);
    f.push(W::Bob, Payload::Join { display_name: "back".into() });
    f.access(W::Owner, true, vec![], vec![bob, mod_]);
    let given = |g: u64| f.state().was_given_generation(f.channel, g, bob);
    assert!(!given(0), "generation 0 is from before the rejoin");
    assert!(!given(1), "generation 1 started while bob was out");
    assert!(given(2), "generation 2 started after the rejoin");
}

#[test]
fn a_reader_added_without_a_new_generation_is_given_the_current_one() {
    let mut f = Fixture::new();
    let (bob, mod_) = (f.bob.id(), f.mod_.id());
    f.access(W::Owner, true, vec![], vec![bob]);
    f.access(W::Owner, true, vec![], vec![bob, mod_]);
    assert!(f.state().was_given_generation(f.channel, 0, mod_));
}

#[test]
fn the_latest_access_change_wins() {
    let mut f = Fixture::new();
    f.access(W::Owner, true, vec![], vec![]);
    f.access(W::Owner, false, vec![], vec![]);
    let by_mod = f.post(W::Mod, "public again");
    assert_eq!(f.rejection_of(by_mod), Some(Rejection::Malformed), "a public channel takes no private messages");
    assert!(!f.state().is_private(f.channel));
}

#[test]
fn a_banned_listed_member_cannot_post() {
    let mut f = Fixture::new();
    let bob = f.bob.id();
    f.access(W::Owner, true, vec![], vec![bob]);
    f.push(W::Owner, Payload::Ban { user: bob });
    let by_bob = f.post(W::Bob, "banned");
    assert_eq!(f.rejection_of(by_bob), Some(Rejection::Banned));
}

#[test]
fn an_accepted_private_message_is_listed_like_any_sealed_message() {
    let mut f = Fixture::new();
    let bob = f.bob.id();
    f.access(W::Owner, true, vec![], vec![bob]);
    let msg = f.post(W::Bob, "listed");
    let st = f.state();
    let listed = st.messages.get(&f.channel).map(|m| m.iter().any(|v| v.id == msg)).unwrap_or(false);
    assert!(listed, "a private message has a view in its channel, with the text left out");
}

#[test]
fn every_message_kind_is_rate_limited_by_slowmode() {
    use crate::ChannelVisibility;
    let mut f = Fixture::new();
    let bob = f.bob.id();
    f.access(W::Owner, true, vec![], vec![bob]);
    let private = f.channel;
    // A public channel with the same 60 s slowmode, for the forms a public channel takes.
    let open_create = f.push(
        W::Owner,
        Payload::ChannelCreate {
            name: "open".into(),
        },
    );
    let open = ChannelId(open_create.0);
    for channel in [private, open] {
        f.push(
            W::Owner,
            Payload::ChannelUpdate {
                channel,
                name: None,
                slowmode_s: Some(60),
                visibility: None::<ChannelVisibility>,
                bitrate_kbps: None,
                user_limit: None,
                relay: None,
            },
        );
    }
    // Each form, on the channel it takes: the first post in the window is accepted, the second is refused.
    let forms: Vec<(&str, ChannelId, Payload)> = vec![
        (
            "private message",
            private,
            Payload::PrivateSealed {
                kind: SealedKind::Message,
                generation: 0,
                ciphertext: vec![1],
            },
        ),
        (
            "plain message",
            open,
            Payload::Message {
                text: "plain".into(),
            },
        ),
        (
            "sealed message",
            open,
            Payload::Sealed {
                epoch: 0,
                kind: SealedKind::Message,
                ciphertext: vec![1],
            },
        ),
        (
            "history message",
            open,
            Payload::Sealed {
                epoch: 0,
                kind: SealedKind::HistoryMessage,
                ciphertext: vec![1],
            },
        ),
    ];
    for (name, channel, payload) in forms {
        let first = f.push_on_channel_at(W::Bob, channel, payload.clone());
        assert_eq!(f.rejection_of(first), None, "{name}: the first post in the window is accepted");
        let second = f.push_on_channel_at(W::Bob, channel, payload);
        assert_eq!(f.rejection_of(second), Some(Rejection::Slowmode), "{name}: the second post waits out slowmode");
        // Let the window pass before the next form.
        f.t += 61_000;
    }
}

#[test]
fn the_history_form_is_refused_in_a_private_channel() {
    let mut f = Fixture::new();
    let bob = f.bob.id();
    f.access(W::Owner, true, vec![], vec![bob]);
    let history = f.push_on_channel(
        W::Bob,
        Payload::PrivateSealed {
            kind: SealedKind::HistoryMessage,
            generation: 0,
            ciphertext: vec![1],
        },
    );
    assert_eq!(f.rejection_of(history), Some(Rejection::Malformed));
}

#[test]
fn the_carried_access_is_applied_only_with_the_secret_of_its_generation() {
    let mut f = Fixture::new();
    let (bob, mod_) = (f.bob.id(), f.mod_.id());
    let (old, current) = ([3u8; 32], [7u8; 32]);

    // The plain form, as events written before the carrier are. Replay reads it as it always did.
    f.access(W::Owner, true, vec![], vec![bob]);
    let plain = f.state();
    assert!(plain.can_read(f.channel, bob));
    assert!(!plain.can_read(f.channel, mod_));

    // The carried form: the same change, sealed under generation 2 and carried. Its body is the seal,
    // as the community writes it. Only the current secret opens it.
    let hlc = f.next();
    let base = event(
        f.user(W::Owner),
        f.last.into_iter().collect(),
        hlc,
        Payload::ChannelAccess {
            channel: f.channel,
            private: true,
            roles: vec![],
            members: vec![mod_],
        },
    );
    let sealed = crate::seal(&current, 2, &base.body).expect("sealed");
    let carried = crate::carry_sealed(&sealed).expect("carried");
    let carried_event = event(f.user(W::Owner), base.body.parents.clone(), base.body.hlc, carried);
    f.dag.insert(carried_event).expect("insert");

    // A holder of the current secret applies it, and the later change replaces the plain one.
    let with_current = replay_with(f.owner.id(), &f.dag, &[(2, current)]);
    assert!(with_current.is_private(f.channel));
    assert!(with_current.can_read(f.channel, mod_));
    assert!(!with_current.can_read(f.channel, bob), "the carried change replaces the plain one");

    // Someone with no secret, or only an older one such as a banned member's, applies nothing: the
    // channel's access stays as the plain change left it.
    for ring in [vec![], vec![(1, old)]] {
        let without = replay_with(f.owner.id(), &f.dag, &ring);
        assert!(without.can_read(f.channel, bob), "the plain change still stands");
        assert!(!without.can_read(f.channel, mod_), "the carried change is not visible without the secret");
    }
}

#[test]
fn a_channel_created_in_one_event_is_private_from_its_first_state() {
    let mut f = Fixture::new();
    let bob = f.bob.id();
    let created = f.push(
        W::Owner,
        Payload::ChannelCreatePrivate {
            name: "vault".into(),
            roles: vec![],
            members: vec![bob],
        },
    );
    assert_eq!(f.rejection_of(created), None);
    let channel = ChannelId(created.0);
    let state = f.state();
    assert!(state.is_private(channel), "private as soon as it exists");
    assert!(state.can_read(channel, bob));
    assert_eq!(state.key_generation.get(&channel), None, "creation starts no new key");
}

#[test]
fn only_an_owner_or_admin_creates_a_private_channel_in_one_event() {
    let mut f = Fixture::new();
    let refused = f.push(
        W::Bob,
        Payload::ChannelCreatePrivate {
            name: "vault".into(),
            roles: vec![],
            members: vec![],
        },
    );
    assert_eq!(f.rejection_of(refused), Some(Rejection::NoPermission));
}
