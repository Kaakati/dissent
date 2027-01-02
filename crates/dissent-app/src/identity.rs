//! Identity flows that are more than one engine call: the recovery phrase out and in, linking this device to an
//! identity another device holds, and safety numbers. Each one saves the identity under the profile's vault before the
//! engine restarts on it, as the Tauri commands did.

use std::sync::Arc;

use dissent_core::{Engine, RootId};
use dissent_identity::{keystore, mnemonic, DeviceKey, Identity};

use crate::error::{now_ms, parse, Result};
use crate::Services;

/// Name shown for a device linked from this one, until the user renames it: the computer's name, or "New device".
pub fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|n| n.trim().chars().take(32).collect::<String>())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "New device".to_string())
}

/// The public side of the local identity. Never carries secret material.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct IdentityView {
    pub root_id: String,
    pub device_id: String,
    pub suffix: String,
    pub has_root: bool,
}

/// The identity as the account page shows it.
pub fn identity_view(services: &Services) -> IdentityView {
    let identity = services.identity();
    let root = identity.root_id();
    IdentityView {
        root_id: root.to_string(),
        device_id: identity.device_id().to_string(),
        suffix: root.suffix(),
        has_root: identity.root.is_some(),
    }
}

/// The recovery phrase of this identity's root key. A device that holds no root key has none to show.
pub fn export_phrase(services: &Services) -> Result<String> {
    let identity = services.identity();
    let root = identity.root.as_ref().ok_or("this device holds no root key, so it cannot export a phrase")?;
    Ok(mnemonic::export(root))
}

/// Replaces the local identity with the one a recovery phrase restores: the root certifies a fresh device key, the
/// identity is saved, and the engine restarts on it. An earlier identity's data comes back when it is restored again.
pub async fn import_phrase(services: &Arc<Services>, phrase: &str) -> Result<Engine> {
    let root = mnemonic::import(phrase)?;
    let device = DeviceKey::generate();
    let cert = root.certify(device.id(), now_ms()?);
    let identity = Identity { root: Some(root), device, cert, device_name: String::new() };
    keystore::save(&identity, &services.identity_path(), services.vault())?;
    brought_in(services.restart_engine(identity).await?)
}

/// An identity restored from its phrase or linked from another device is not a first run: its person already holds
/// the recovery phrase. Without this the first-run screen opened again on the restored identity (a fresh device has no
/// servers or contacts until history syncs), asking to save the phrase they had just typed in.
fn brought_in(engine: Engine) -> Result<Engine> {
    engine.complete_first_run()?;
    Ok(engine)
}

/// On a new device: starts linking and returns the request link to show or paste on a device that holds the root key.
/// A new call replaces the request in progress.
pub fn link_device_code(services: &Services) -> Result<String> {
    let request = dissent_core::start_device_link(&default_device_name())?;
    let link = request.link()?;
    *services.pending_link().lock().unwrap_or_else(|e| e.into_inner()) = Some(request);
    Ok(link)
}

/// On the new device: takes the grant, saves the linked identity, and restarts the engine on it.
pub async fn finish_device_link(services: &Arc<Services>, grant: &str) -> Result<Engine> {
    let request = services
        .pending_link()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .ok_or("no device link is in progress")?;
    let identity = request.finish(grant)?;
    keystore::save(&identity, &services.identity_path(), services.vault())?;
    brought_in(services.restart_engine(identity).await?)
}

/// The safety number for this identity and `user`: 12 groups of five digits, the same on both sides.
pub fn safety_number(services: &Services, user: &str) -> Result<String> {
    let them: RootId = parse("user id", user)?;
    Ok(dissent_identity::safety_number(&services.identity().root_id(), &them))
}

/// Whether a caller counts as verified on a ringing call: the safety number was compared, and the key has not changed
/// since.
pub fn caller_verified(engine: &Engine, from: &str) -> bool {
    from.parse::<RootId>().is_ok_and(|root| {
        let user = engine.user_profile(root);
        user.verified_ms.is_some() && user.key_changed_ms.is_none()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_name_is_short_and_never_empty() {
        let name = default_device_name();
        assert!(!name.is_empty() && name.chars().count() <= 32);
    }
}
