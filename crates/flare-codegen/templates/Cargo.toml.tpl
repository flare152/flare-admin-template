[package]
name = "flare-@@name@@"
version = "0.1.0"
edition = "2024"
license = "MIT"

[dependencies]
flare-kernel = { path = "../flare-kernel" }
flare-persistence = { path = "../flare-persistence" }
async-trait.workspace = true
serde.workspace = true
sqlx.workspace = true
