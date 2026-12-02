//! Target IAM persistence: real staff bindings, code-owned permissions and tenant provisioning.
//! Identity reads and writes are owned by `identity`; no prototype repository or seed entry is exported.
pub mod overview;
pub mod pg;
