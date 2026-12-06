#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("invalid object storage configuration")]
    Configuration,
    #[error("invalid object reference")]
    ObjectReference,
    #[error("invalid object length or range")]
    Length,
    #[error("object not found")]
    NotFound,
    #[error("object already exists")]
    AlreadyExists,
    #[error("object storage conflict")]
    Conflict,
    #[error("object integrity does not match")]
    Integrity,
    #[error("object storage request denied")]
    Denied,
    #[error("object storage unavailable")]
    Unavailable,
}
