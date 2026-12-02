use flare_admin::{
    AppState, config::Config, infrastructure::provisioning::bootstrap, router, scheduler,
};
use std::sync::Arc;
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::load()?;
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(16)
        .connect(&config.database_url)
        .await?;
    sqlx::migrate!().run(&pool).await?;
    bootstrap(&pool).await?;
    let state = AppState {
        deployment: config.deployment,
        captcha: flare_admin_iam::infrastructure::captcha::Captcha {
            pool: pool.clone(),
            secret: config.jwt_secret.clone(),
        },
        tasks: scheduler::registry(pool.clone())?,
        pool,
        jwt: Arc::new(flare_admin_kernel::Hs256AccessJwt::new(
            config.jwt_secret,
            3600,
        )),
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
        shutdown_signal().await;
        let _ = stop_tx.send(true);
    })
    .await?;
    worker.await??;
    state.pool.close().await;
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("install SIGTERM handler");
        tokio::select! {_=tokio::signal::ctrl_c()=>{},_=term.recv()=>{}}
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
