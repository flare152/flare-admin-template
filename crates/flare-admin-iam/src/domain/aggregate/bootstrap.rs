//! Explicit first administrator initialization. Serving never seeds or repairs identities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Read-only admission: require an existing live platform_admin binding.
    Serve,
    /// Explicit one-shot creation of exactly one platform administrator.
    Command,
}
