//! Text commitments: what lets a member other than the author resend a channel message's text, and the reader check
//! that the text is the author's. The author draws a random salt, seals it in the MLS plaintext after the text, and
//! puts `blake3(b"dissent/reseal-commit/v1" || salt || text)` in the cleartext header of the signed event
//! (`attachments::SealedHeader`). Only those who open the message learn the salt, so the commitment hides even a
//! short text from anyone who holds just the event. A member that opened the message keeps the salt with the text,
//! and a reader it resends both to recomputes the commitment the author signed. See
//! `docs/design/18-reseal-on-request.md`, "Answers from any member".
//!
//! Both additions are invisible to older clients: the plaintext still starts with the postcard text, and the header
//! still starts with the manifest, and postcard ignores the bytes after a value it decoded.

use serde::{Deserialize, Serialize};

/// Domain of the commitment hash.
const COMMIT_DOMAIN: &[u8] = b"dissent/reseal-commit/v1";

/// The author's secret for one message's commitment. It travels only inside the sealed plaintext, and in answers to
/// readers the author's rule would also serve.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TextSalt(pub [u8; 32]);

impl TextSalt {
    pub(crate) fn random() -> Self {
        Self(rand::random())
    }
}

/// A message text's commitment, as the signed event carries it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct TextCommitment(pub [u8; 32]);

impl TextCommitment {
    pub(crate) fn of(salt: &TextSalt, text: &str) -> Self {
        let mut h = blake3::Hasher::new();
        h.update(COMMIT_DOMAIN);
        h.update(&salt.0);
        h.update(text.as_bytes());
        Self(*h.finalize().as_bytes())
    }

    /// Whether `text` under `salt` is what the author committed to. Compared in constant time.
    pub(crate) fn opens(&self, salt: &TextSalt, text: &str) -> bool {
        blake3::Hash::from(self.0) == blake3::Hash::from(Self::of(salt, text).0)
    }
}

/// What follows the text in a committed plaintext. Appended fields go after `salt`.
#[derive(Serialize, Deserialize)]
struct PlainTail {
    salt: TextSalt,
}

/// The plaintext sealed for `text`: the postcard text, then the salt.
pub(crate) fn plaintext(text: &str, salt: &TextSalt) -> postcard::Result<Vec<u8>> {
    let mut out = postcard::to_allocvec(text)?;
    out.extend(postcard::to_allocvec(&PlainTail { salt: *salt })?);
    Ok(out)
}

/// The text of an opened plaintext, and its salt when the author added one. `None` when it is not a text.
pub(crate) fn open_plaintext(bytes: &[u8]) -> Option<(String, Option<TextSalt>)> {
    let (text, rest) = postcard::take_from_bytes::<String>(bytes).ok()?;
    let salt = postcard::from_bytes::<PlainTail>(rest).ok().map(|t| t.salt);
    Some((text, salt))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commitment_opens_only_with_its_salt_and_text() {
        let salt = TextSalt([7; 32]);
        let c = TextCommitment::of(&salt, "yes");
        assert!(c.opens(&salt, "yes"));
        assert!(!c.opens(&salt, "no"), "another text");
        assert!(!c.opens(&TextSalt([8; 32]), "yes"), "another salt");
        assert_ne!(c, TextCommitment::of(&TextSalt([8; 32]), "yes"), "the salt hides the text");
    }

    #[test]
    fn an_older_reader_decodes_the_text_of_a_committed_plaintext() {
        let salt = TextSalt([3; 32]);
        let bytes = plaintext("hello", &salt).unwrap();
        assert_eq!(postcard::from_bytes::<String>(&bytes).unwrap(), "hello", "as a release before the salt reads it");
        assert_eq!(open_plaintext(&bytes), Some(("hello".to_string(), Some(salt))));
    }

    #[test]
    fn a_plaintext_without_a_salt_still_opens() {
        let bytes = postcard::to_allocvec("old").unwrap();
        assert_eq!(open_plaintext(&bytes), Some(("old".to_string(), None)));
        assert_eq!(open_plaintext(&[0xff]), None);
    }
}
