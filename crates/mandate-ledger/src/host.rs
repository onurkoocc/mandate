/// A side of a commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// The transaction is ready and not stored.
    BeforeCommit,
    /// The transaction is stored.
    AfterCommit,
}

/// What the ledger needs from outside.
pub trait Host {
    /// The time, in milliseconds since 1970. It is read while the ledger is
    /// locked for this writer.
    fn now(&self) -> i64;

    /// 32 bytes of the system's secure random source.
    fn random(&self) -> Option<[u8; 32]>;

    /// The Ed25519 public key of the ledger.
    fn public_key(&self) -> [u8; 32];

    /// The Ed25519 signature of RFC 8032 over the message. The same message
    /// has the same signature; the ledger checks its anchors by this.
    fn sign(&self, message: &[u8]) -> Option<[u8; 64]>;

    /// Called on both sides of every commit with the types of the events that
    /// it stores. `false` orders the process to stop there.
    fn commit(&self, moment: Moment, events: &[&str]) -> bool {
        let _ = (moment, events);
        true
    }
}
