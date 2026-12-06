[package]
name = "flare-admin-@@name@@"
version = "0.1.0"
edition = "2024"
license = "MIT"

[dependencies]
flare-admin-kernel = { path = "../../crates/flare-admin-kernel" }
flare-admin-http = { path = "../../crates/flare-admin-http" }
axum.workspace = true
serde_json.workspace = true
async-trait.workspace = true
serde.workspace = true
sqlx.workspace = true

[dev-dependencies]
tokio = { version = "1", features = ["macros", "rt"] }
