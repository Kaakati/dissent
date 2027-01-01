//! Signed events. An event's id is the hash of its body, and its signature covers the id.

use crate::{Error, Hlc, Result};
use dissent_identity::{CommunityId, DeviceCert, DeviceId, DeviceKey, RootId, Signature};
use serde::{Deserialize, Serialize};

const ID_DOMAIN: &[u8] = b"dissent/event/v1";
const SIG_DOMAIN: &[u8] = b"dissent/event-sig/v1";

macro_rules! digest_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub struct $name(pub [u8; 32]);

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(&data_encoding::BASE32_NOPAD.encode(&self.0).to_lowercase())
            }
        }
        impl ::std::fmt::Debug for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                write!(f, "{}({})", stringify!($name), &self.to_string()[..8])
            }
        }
        impl ::std::str::FromStr for $name {
            type Err = $crate::Error;
            fn from_str(s: &str) -> $crate::Result<Self> {
                let bytes = data_encoding::BASE32_NOPAD
                    .decode(s.trim().to_ascii_uppercase().as_bytes())
                    .map_err(|e| $crate::Error::Encoding(e.to_string()))?;
                let arr: [u8; 32] = bytes
                    .try_into()
                    .map_err(|_| $crate::Error::Encoding("expected 32 bytes".into()))?;
                Ok(Self(arr))
            }
        }
    };
}

pub(crate) use digest_id;

digest_id!(
    EventId,
    "Hash of an event body. The event's address in the DAG."
);
digest_id!(
    ChannelId,
    "Channel address. `CONTROL` holds community-wide events. Any other id is the id of the `ChannelCreate` event that made the channel."
);

impl ChannelId {
    /// Home of community-wide events: roles, bans, handles and channel creation.
    pub const CONTROL: Self = Self([0; 32]);
}

impl EventId {
    /// Hash of the postcard encoding of `body`, under the event domain.
    pub fn of(body: &EventBody) -> Self {
        let mut h = blake3::Hasher::new();
        h.update(ID_DOMAIN);
        h.update(&postcard::to_allocvec(body).expect("EventBody always encodes"));
        Self(*h.finalize().as_bytes())
    }
}

/// What a sealed payload is. Targets are in clear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SealedKind {
    Message,
    Reply { target: EventId },
    Edit { target: EventId },
    /// A reaction. The emoji is in the sealed bytes, so only members see which one.
    React { target: EventId },
    /// Removes the author's reaction. The emoji is in the sealed bytes.
    Unreact { target: EventId },
    /// A plain message whose text is sealed under the history key of its epoch, so a member who joins
    /// later can read it when the server's history setting allows. Appended, see `docs/design/05`.
    HistoryMessage,
    /// A vote on the poll `target`. The chosen answers are in the sealed bytes, so only members see them. Only ever
    /// written inside a carrier (`control::carry_mls`, or `carry_private` in a private channel), so an older client
    /// shows it as locked. Appended, see `docs/design/22-polls.md`.
    Vote { target: EventId },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Role {
    Admin,
    Moderator,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Payload {
    ChannelCreate {
        name: String,
    },
    /// A channel for voice calls. Checked and stored like `ChannelCreate`, and listed as voice.
    VoiceChannelCreate {
        name: String,
    },
    Message {
        text: String,
    },
    Edit {
        target: EventId,
        text: String,
    },
    Delete {
        target: EventId,
    },
    RoleGrant {
        user: RootId,
        role: Role,
    },
    RoleRevoke {
        user: RootId,
        role: Role,
    },
    Ban {
        user: RootId,
    },
    Unban {
        user: RootId,
    },
    HandleClaim {
        handle: String,
    },
    /// Join or update display name. Re-sending updates the name.
    Join {
        display_name: String,
    },
    Leave,
    /// Move the community membership to a new root. Must be authored by the new root.
    KeyRotation(dissent_identity::KeyRotation),
    /// Revoke one device of the author's root. Takes effect for later events from that device.
    DeviceRevoke(dissent_identity::DeviceRevocation),
    /// Message content sealed under the community's MLS group. The kind and any target stay in
    /// clear, so permission checks need no key. Only the text is ciphertext.
    Sealed {
        /// MLS epoch the ciphertext was made in.
        epoch: u64,
        kind: SealedKind,
        ciphertext: Vec<u8>,
    },
    /// Reply to a live message in the same channel.
    Reply {
        target: EventId,
        text: String,
    },
    /// Add a reaction. `emoji` is validated by `crate::emoji::normalize_emoji`.
    React {
        target: EventId,
        emoji: String,
    },
    /// Remove a reaction. A no-op if the author has not reacted with `emoji`.
    Unreact {
        target: EventId,
        emoji: String,
    },
    /// Sets the relay servers members use for this community. Admins and the owner only. The
    /// latest by HLC wins. See `relay::valid_relays` for the limits.
    SetRelays { relays: Vec<String> },
    /// Joins as a storage member: it keeps and serves the community's ciphertext, mirrors blobs and
    /// serves as an inbox. It is never added to the MLS group, so it cannot read messages, and it
    /// cannot post. Appended, so the encoding of earlier variants is unchanged.
    JoinAsStorage { display_name: String },
    /// Rotates the community secret after bans. `generation` is the previous one plus one, and
    /// `covers` are the banned roots this rotation answers. `sealed` is the new 32-byte secret,
    /// encrypted under the group after the removal commits, so a removed device cannot open it.
    SecretRotation {
        generation: u64,
        covers: Vec<RootId>,
        sealed: Vec<u8>,
    },
    /// A control payload sealed under the community secret of `generation`. The kind and every
    /// field are inside `ciphertext`, so only a member holding that generation's secret can replay
    /// it. Appended, so the encoding of earlier variants is unchanged. See `control`.
    SealedControl {
        generation: u64,
        ciphertext: Vec<u8>,
    },
    /// Changes a channel's settings. A field left `None` stays as it is. Owner and admin only.
    /// `slowmode_s` and the voice fields are checked against the channel's kind. Appended, see
    /// `control`.
    ChannelUpdate {
        channel: ChannelId,
        name: Option<String>,
        slowmode_s: Option<u32>,
        visibility: Option<ChannelVisibility>,
        bitrate_kbps: Option<u32>,
        user_limit: Option<u32>,
        /// A relay from the community's `SetRelays`, or empty for automatic.
        relay: Option<String>,
    },
    /// Deletes a channel and its messages. Owner and admin only. Appended, see `control`.
    ChannelDelete { channel: ChannelId },
    /// Creates an invite. Its link carries `invite_id`, and it admits no one after `expires_ms`
    /// when that is set. Appended, see `control`.
    InviteCreate {
        invite_id: [u8; 16],
        expires_ms: Option<u64>,
    },
    /// Stops new joins through an invite. Members already in the community stay. Owner and admin
    /// only. Appended, see `control`.
    InviteRevoke { invite_id: [u8; 16] },
    /// Joins through an invite made with `InviteCreate`. Refused once the invite is revoked or
    /// expired, so every member refuses it the same way. Appended, see `control`.
    JoinVia {
        display_name: String,
        invite_id: [u8; 16],
    },
    /// Sets or clears the author's profile picture. Sealed under the community secret, so only
    /// members see the picture's key. Only the author can change their own picture, so there is
    /// no permission to check beyond the author. Appended, see `control` and `picture`.
    ProfileUpdate { avatar: Option<crate::picture::Picture> },
    /// Sets or clears the community's icon. Owner and admin only. Sealed, like `ProfileUpdate`.
    /// Appended, see `control` and `picture`.
    CommunityIconSet { avatar: Option<crate::picture::Picture> },
    /// A control payload sealed under the encryption key of MLS epoch `epoch`, exported from the
    /// community's MLS group. Only devices that were members in that epoch hold the key, so storage
    /// members and everyone removed since cannot open it. `tag` is a keyed hash over the header and
    /// ciphertext, under the epoch's write key. A storage member checks it without being able to
    /// decrypt, and drops events without a valid tag. Appended, see `control`.
    MemberSealedControl {
        epoch: u64,
        ciphertext: Vec<u8>,
        tag: [u8; 32],
    },
    /// Turns member-only control on or off. Owner only. While on, members author control events in
    /// the `MemberSealedControl` form. Appended, see `control`.
    MemberOnlyControl { on: bool },
    /// Which past control content a new member is given keys for. Owner and admin only. Appended,
    /// see `control`.
    HistoryVisibility { setting: HistorySetting },
    /// Renames the community. Owner only. The name is trimmed and at most
    /// `state::MAX_COMMUNITY_NAME_CHARS` characters. The latest by HLC wins over the genesis name.
    /// Sealed under the community secret, never the epoch key, so an invite holder can check it. A
    /// client that predates it rejects it as forged. Appended, see `control`.
    CommunityRename { name: String },
    /// Sets or clears the community's banner: one of the preset gradients, or a 16:9 picture under
    /// `picture::MAX_BANNER_BYTES`. Owner and admin only, like `CommunityIconSet`. Sealed, so a
    /// client that predates it rejects it as forged. Appended, see `control`.
    CommunityBannerSet { banner: Option<crate::picture::Banner> },
    /// Sets the community's description and traits, as Server Settings' Server Profile shows them.
    /// Owner and admin only. See `state::valid_profile` for the caps, which replay enforces by
    /// rejecting the event. Sealed, like the banner. Appended, see `control`.
    CommunityProfileSet {
        description: String,
        traits: Vec<Trait>,
    },
    /// Who may read a channel, and whether it is private. Owner and admin only, on the control channel.
    /// The latest accepted per channel wins. Sealed under the community secret, so a client that predates
    /// it rejects it as forged. A change that removes a reader starts a new key generation for the channel.
    /// Appended, see `control` and `docs/design/11-private-channels.md`.
    ChannelAccess {
        channel: ChannelId,
        private: bool,
        roles: Vec<Role>,
        members: Vec<RootId>,
    },
    /// A message in a private channel, as replay sees it. The kind and generation are clear, so replay checks
    /// permission without a key. The text is sealed under the channel key of `generation`. It is only ever
    /// written inside a carrier (`control::carry_private`), never as an outer payload, so an older client
    /// shows it as locked. Appended.
    PrivateSealed {
        kind: SealedKind,
        generation: u64,
        ciphertext: Vec<u8>,
    },
    /// Sets or clears the author's profile banner: a preset gradient or a 16:9 picture, with the
    /// same caps as a community banner. Only the author sets their own, as for `ProfileUpdate`, which
    /// stays as it is. Sealed, so a client that predates it rejects it as forged. Appended, see
    /// `control` and `picture`.
    ProfileBannerSet { banner: Option<crate::picture::Banner> },
    /// Creates a private channel and sets its access in one event, so no peer sees the channel without
    /// its access. Owner and admin only. Carried: see `control::carry_sealed`. Appended.
    ChannelCreatePrivate {
        name: String,
        roles: Vec<Role>,
        members: Vec<RootId>,
    },
    /// Sets or clears the community's animated icon. Owner and admin only, like `CommunityIconSet`,
    /// which it supersedes when it is the newer of the two. Sealed, so a client that predates it
    /// rejects it as forged and shows the still icon, or none. Appended, see `control` and `picture`.
    CommunityIconAnimated { icon: Option<crate::picture::AnimatedIcon> },
    /// The relays the author hosts for this community: at most four https URLs, as for `SetRelays`.
    /// An empty list withdraws. Any member who is a person may send it, for themselves. The latest by
    /// HLC per author wins. Each member's app verifies the relays itself before counting the author
    /// as a host (`docs/design/12-boosts.md`). Sealed, so a client that predates it rejects it as
    /// forged. Appended, see `control`.
    RelayHostSet { relays: Vec<String> },
    /// Whether members, and not only admins and the owner, may publish `RelayHostSet` in this
    /// community. Off by default; the latest by HLC wins. Admin and owner only. Sealed, so a client that
    /// predates it rejects it as forged. Appended. See `docs/design/12-boosts.md`.
    MembersHostRelays { on: bool },
    /// The order the server lists its text channels and its voice channels in, top first. Owner and admin
    /// only, on the control channel. The latest by HLC wins. Replay ignores an id that is not a live channel
    /// of that kind, and lists the channels left out after the listed ones, in creation order. See
    /// `state::CommunityState::channel_order`. Carried: see `control::carry_sealed`. Appended, see
    /// `docs/design/02-communities-and-dms.md`, "Channel order".
    ChannelOrder {
        text: Vec<ChannelId>,
        voice: Vec<ChannelId>,
    },
    /// Whether the community's seeders may forward its voice calls, as volunteers do. Off by default;
    /// the latest by HLC wins. Owner only, on the control channel. Carried: see `control::carry_sealed`.
    /// Appended. See `docs/design/13-forwarded-calls.md`, phase 4.
    SeederForwardsCalls { on: bool },
    /// An admin's grant to `root` to hold the community as storage (a seeder), or its withdrawal when
    /// `granted` is false. The latest by HLC per root wins. Admin and owner only, on the control
    /// channel. Phase 1 records and shows grants; a storage join does not need one yet. Carried: see
    /// `control::carry_sealed`. Appended. See `docs/design/05-encrypted-servers.md`, "Storage joins".
    StorageGrant { root: RootId, granted: bool },
    /// Whether the authoring device reads history messages (`SealedKind::HistoryMessage`), as its answer to the
    /// `HistorySupport` probe would say. A joiner sends it right after its join, so members that did not admit
    /// it can count it without asking. Any member device may send it, for itself only: it is keyed by the
    /// event's device. The latest by HLC per device wins. Carried: see `control::carry_sealed`. Appended. See
    /// `docs/design/05-encrypted-servers.md`, "Restarts and joins".
    HistorySupport { supported: bool },
    /// The server's whole channel layout, top first: channels outside any category, and categories holding
    /// channels of either kind. It replaces the layout before it, and the latest by HLC wins. While one is
    /// accepted it decides the order, and `ChannelOrder` is only for clients from before layouts. Owner and
    /// admin only, on the control channel. See `state::CommunityState::channel_layout` for how ids that are not
    /// live channels and channels left out are handled, and `state::valid_layout` for the caps. Carried: see
    /// `control::carry_sealed`. Appended. See `docs/design/02-communities-and-dms.md`, "Channel categories".
    ChannelLayout { entries: Vec<LayoutEntry> },
    /// A custom role. Its id is this event's id. Needs `MANAGE_ROLES`; the role must sit below the author and
    /// carry only bits the author holds. On the control channel. Carried. Appended. See
    /// `docs/design/14-file-tracker.md`, "Phase 0".
    RoleCreate { spec: crate::roles::RoleSpec },
    /// Replaces a custom role's spec. The latest by HLC wins. Rules as for `RoleCreate`. Carried. Appended.
    RoleUpdate { role: crate::roles::RoleId, spec: crate::roles::RoleSpec },
    /// Deletes a custom role for good, and every assignment of it. Carried. Appended.
    RoleDelete { role: crate::roles::RoleId },
    /// Gives `user` a custom role, or takes it away when `on` is false. The latest by HLC per user and role
    /// wins. Carried. Appended.
    RoleAssign { user: RootId, role: crate::roles::RoleId, on: bool },
    /// Marks `root` as a bot, with a name, or unmarks it when `on` is false. Needs `MANAGE_BOTS`. The latest by
    /// HLC per root wins. Carried. Appended.
    BotRegister { root: RootId, name: String, on: bool },
    /// Whether replay honors custom roles' bits on the kinds released clients know. Owner only; the latest by
    /// HLC wins; off until set. Carried. Appended.
    CustomRolePerms { on: bool },
    /// Makes a file category (`category: None`; its id is this event's id) or replaces one's spec. Needs
    /// `MANAGE_FILES`. `inner` holds the name, icon, allowed types, default tags and download rules under the files
    /// key. On the control channel. Carried. Appended. See `docs/design/14-file-tracker.md`.
    FileCategorySet {
        category: Option<crate::tracker::CategoryId>,
        add: crate::tracker::AddSpec,
        visible: Option<crate::tracker::ReaderSpec>,
        inner: crate::tracker::FilesSealed,
    },
    /// Deletes a file category and its listings. Needs `MANAGE_FILES`. Carried. Appended.
    FileCategoryDelete { category: crate::tracker::CategoryId },
    /// Lists a file in a category, for whoever its `AddSpec` admits. `blob` is the ciphertext hash and size, in clear
    /// for an everyone-visible category and `None` for a restricted one. Carried. Appended.
    FileListing {
        category: crate::tracker::CategoryId,
        blob: Option<([u8; 32], u64)>,
        inner: crate::tracker::FilesSealed,
    },
    /// Replaces a listing's tags and description. The lister or `MANAGE_FILES`. Carried. Appended.
    FileListingUpdate { listing: EventId, inner: crate::tracker::FilesSealed },
    /// Removes a listing. The lister or `MANAGE_FILES`. Carried. Appended.
    FileListingRemove { listing: EventId },
    /// A downloader's credit to the seeders of one finished download. It does not name the file: `tag` is a keyed
    /// hash only the downloader can link to the listing, so the same download counts once. Carried. Appended.
    FileReceipt { tag: [u8; 16], credits: Vec<(RootId, u64)> },
    /// The server's reputation rules. Needs `MANAGE_FILES`; the latest by HLC wins. Carried. Appended.
    ReputationRulesSet { rules: crate::tracker::ReputationRules },
    /// Clears a member's reputation, while the rules let admins reset. Needs `MANAGE_FILES`. Carried. Appended.
    ReputationReset { root: RootId },
    /// Sets or clears the author's profile colours. Only the author sets their own, and the latest by HLC
    /// wins. Carried, so an older client shows it as locked. Appended, see `core::profile_themes`.
    ProfileThemeSet { theme: Option<crate::picture::ProfileTheme> },
    /// Sets or clears the author's avatar decoration: a built-in id or an uploaded picture. Only the author sets
    /// their own, as for `ProfileBannerSet`. The latest by HLC wins. Carried: see `control::carry_sealed`, so an older
    /// client shows it as locked and draws no decoration. Appended, see `picture::Decoration`.
    AvatarDecorationSet { decoration: Option<crate::picture::Decoration> },
    /// The largest file members may share in this server, in plaintext bytes, from `MIN_FILE_SIZE_LIMIT` to
    /// `MAX_FILE_SIZE_LIMIT`. Needs `MANAGE_SERVER`; the latest by HLC wins. Each sender's app keeps to it, and a
    /// receiver does not fetch a larger file on arrival. Carried, so an older client shows it as locked and keeps its
    /// own 10 GiB cap. Appended.
    ServerFileSizeLimit { bytes: u64 },
}

/// One entry of a channel layout: a channel outside any category, or a category. Appended only: the variant
/// order is the wire tag, as for `Payload`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutEntry {
    Channel(ChannelId),
    Category(LayoutCategory),
}

/// A category in a channel layout. `id` is random, made when the category is first placed, and stays the same
/// across layouts, so a rename or a move keeps it. `collapsed` is how it starts for someone who never opened
/// or closed it. `channels` are top first, of either kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutCategory {
    pub id: [u8; 16],
    pub name: String,
    pub collapsed: bool,
    pub channels: Vec<ChannelId>,
}

/// One of a community's traits: an optional emoji (empty when there is none) and a short label. See
/// `Payload::CommunityProfileSet`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trait {
    pub emoji: String,
    pub label: String,
}

/// How much control history a member who joins later can read. See `Payload::HistoryVisibility`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HistorySetting {
    /// Every epoch's keys go to a new member. The default, as before.
    #[default]
    All,
    /// A new member gets keys from the epoch it joins in, and nothing older.
    SinceJoin,
}

/// Who may read a channel without a warning. Default is for everyone who can view the channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelVisibility {
    #[default]
    Default,
    /// Messages and attachments are blurred until someone clicks to reveal them.
    Spoiler,
    /// Viewers confirm their age once before they see the channel.
    AgeRestricted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventBody {
    pub community: CommunityId,
    pub channel: ChannelId,
    pub author: RootId,
    pub device: DeviceId,
    /// Sorted and deduplicated.
    pub parents: Vec<EventId>,
    pub hlc: Hlc,
    pub payload: Payload,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub body: EventBody,
    pub id: EventId,
    pub sig: Signature,
}

impl Event {
    /// Sort and dedup parents, compute the id, and sign it with `device`.
    /// `body.device` must equal `device.id()`; otherwise [`Event::verify`] fails.
    pub fn sign(mut body: EventBody, device: &DeviceKey) -> Self {
        body.parents.sort_unstable();
        body.parents.dedup();
        debug_assert_eq!(body.device, device.id());
        let id = EventId::of(&body);
        let sig = device.sign(&sig_msg(&id));
        Self { body, id, sig }
    }

    /// Check the id, parent canonical form, the device certificate, and the signature.
    pub fn verify(&self, cert: &DeviceCert) -> Result<()> {
        if EventId::of(&self.body) != self.id {
            return Err(Error::IdMismatch);
        }
        if self.body.parents.windows(2).any(|w| w[0] >= w[1]) {
            return Err(Error::NonCanonical("parents must be sorted and unique"));
        }
        cert.verify()?;
        if cert.device != self.body.device {
            return Err(Error::DeviceMismatch);
        }
        if cert.root != self.body.author {
            return Err(Error::AuthorMismatch);
        }
        self.body.device.verify(&sig_msg(&self.id), &self.sig)?;
        Ok(())
    }
}

fn sig_msg(id: &EventId) -> Vec<u8> {
    [SIG_DOMAIN, id.0.as_slice()].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{event, User};

    #[test]
    fn sign_verify_and_canonical_parents() {
        let u = User::new();
        let a = EventId([1; 32]);
        let b = EventId([2; 32]);
        let ev = event(
            &u,
            vec![b, a, b],
            Hlc {
                wall_ms: 1,
                counter: 0,
            },
            msg("hi"),
        );
        assert_eq!(ev.body.parents, vec![a, b]);
        ev.verify(&u.cert).unwrap();
    }

    #[test]
    fn tampering_is_detected() {
        let u = User::new();
        let ev = event(&u, vec![], Hlc::default(), msg("hi"));

        let mut body_changed = ev.clone();
        body_changed.body.payload = msg("bye");
        assert!(matches!(
            body_changed.verify(&u.cert),
            Err(Error::IdMismatch)
        ));

        let mut sig_flipped = ev.clone();
        sig_flipped.sig.0[0] ^= 1;
        assert!(matches!(
            sig_flipped.verify(&u.cert),
            Err(Error::Identity(_))
        ));

        // Same device, certified by a different root: author mismatch.
        let other = User::new();
        let rogue_cert = other.root.certify(u.device.id(), 0);
        assert!(matches!(ev.verify(&rogue_cert), Err(Error::AuthorMismatch)));

        // Valid cert for some other device: device mismatch.
        assert!(matches!(ev.verify(&other.cert), Err(Error::DeviceMismatch)));

        let mut wrong_device = ev.clone();
        wrong_device.body.device = other.device.id();
        wrong_device.id = EventId::of(&wrong_device.body);
        assert!(matches!(
            wrong_device.verify(&u.cert),
            Err(Error::DeviceMismatch)
        ));
    }

    #[test]
    fn id_stable_across_postcard_roundtrip() {
        let u = User::new();
        let ev = event(
            &u,
            vec![EventId([9; 32])],
            Hlc {
                wall_ms: 5,
                counter: 2,
            },
            msg("x"),
        );
        let bytes = postcard::to_allocvec(&ev).unwrap();
        let back: Event = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(back, ev);
        assert_eq!(EventId::of(&back.body), back.id);
        back.verify(&u.cert).unwrap();
    }

    #[test]
    fn ids_display_and_parse() {
        let id = EventId([7; 32]);
        let s = id.to_string();
        assert_eq!(s.len(), 52);
        assert_eq!(s.parse::<EventId>().unwrap(), id);
        assert_eq!(
            ChannelId::CONTROL.to_string().parse::<ChannelId>().unwrap(),
            ChannelId::CONTROL
        );
        assert!("short".parse::<EventId>().is_err());
    }

    fn msg(t: &str) -> Payload {
        Payload::Message { text: t.into() }
    }
}
