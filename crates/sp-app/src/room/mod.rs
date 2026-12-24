//! SoftPresenter Room's link with a main desk (PROTOCOL.md, slice 1): the picture description
//! both sides share (`wire`), the box's side (`follow`, with `remote::server`'s `/api/room`) and
//! the main desk's (`link`, `desk`).

pub mod desk;
pub mod follow;
pub mod link;
pub mod wire;

/// A box's id for its key's fingerprint: the first 16 bytes of the fingerprint's SHA-256, as a
/// UUID. The box says it in its welcome; the main desk works it out at attach.
pub fn box_id_of(fingerprint: &str) -> sp_model::Uuid {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(fingerprint.as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    sp_model::Uuid::from_bytes(bytes)
}
