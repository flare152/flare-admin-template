[package]
name = "flare-admin-@@name@@"
version = "0.1.0"
edition = "2024"
license = "MIT"

[dependencies]
flare-admin-kernel = { path = "../flare-admin-kernel", features = ["sqlx"] }
async-trait.workspace = true
serde.workspace = true
sqlx.workspace = true
