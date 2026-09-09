use std::sync::Arc;
use xiaozhou_admin::{
    AppState,
    config::{Config, bootstrap},
    router, scheduler,
};
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let config = Config::load()?;
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(16)
        .connect(&config.database_url)
        .await?;
    sqlx::migrate!().run(&pool).await?;
    bootstrap(&pool).await?;
    let state = AppState {
        pool,
        jwt: Arc::new(iam_core::Hs256AccessJwt::new(config.jwt_secret, 3600)),
    };
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let worker = tokio::spawn(scheduler::run(state.clone(), stop_rx));
    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    tracing::info!(address=%config.bind,"admin API ready");
    axum::serve(
        listener,
        router(state.clone()).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = tokio::signal::ctrl_c().await;
        let _ = stop_tx.send(true);
    })
    .await?;
    worker.await??;
    state.pool.close().await;
    Ok(())
}
