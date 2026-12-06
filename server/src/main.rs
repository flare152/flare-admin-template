use flare_admin::{
    AppState,
    bootstrap::Command,
    bootstrap::config::Config,
    bootstrap::initial::provisioning::{self, bootstrap},
    bootstrap::initial::schema,
    bootstrap::wire::{files, scheduler},
    router,
};
use flare_admin_kernel::api::persistence::runtime_connect_options;
use std::sync::Arc;
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let command = flare_admin::bootstrap::parse(std::env::args().skip(1))?;
    if command == Command::Help {
        println!(
            "{}\nDefault role: all. Worker exposes /health and /ready only.\ninitialize requires DATABASE_URL for an isolated migrate login and a NEW empty database; one target schema/catalog transaction, no old migration/adoption. A completed exact initialization can be safely checked again. Serving only validates initialization and an existing real platform_admin; it never creates or repairs accounts.\nbootstrap requires DATABASE_URL and the initial schema/catalog (it never initializes). It explicitly creates one platform administrator with a real binding and a transactional RoleBundle intent. BOOTSTRAP_USERNAME defaults to platform_admin. BOOTSTRAP_PASSWORD is used when set and never echoed; otherwise a generated password is returned only by the winning creation. It creates no tenant or application.\ndb-roles prints cluster role SQL for an administrator, never connects and carries no password. The API, worker, reader and migrator are different logins.",
            flare_admin::bootstrap::USAGE
        );
        return Ok(());
    }
    if let Command::DbRoles(logins) = &command {
        print!(
            "{}",
            flare_admin::bootstrap::initial::db_roles::render(logins)
        );
        return Ok(());
    }
    dotenvy::dotenv().ok();
    let file_backend = files::Backend::from_env()?;
    let iam = flare_admin::bootstrap::wire::iam::host()?;
    if command == Command::Bootstrap {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect_with(runtime_connect_options(&std::env::var("DATABASE_URL")?)?)
            .await?;
        schema::validate_with_files(&pool, &iam.catalog, file_backend).await?;
        let _id_lease = flare_admin_iam::api::initialize(pool.clone()).await?;
        // An explicit administrative bootstrap also follows the directory synchronizer.
        // A matching directory is a SELECT-only no-op, not a second seed or implicit grant.
        let connection = pool.acquire().await?;
        flare_admin_iam::api::permission_catalog::sync(connection, &iam.catalog).await?;
        let report = provisioning::provision(&pool, &iam, provisioning::Mode::Command).await;
        pool.close().await;
        println!("{}", report?.to_json());
        return Ok(());
    }
    if command == Command::Initialize {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&std::env::var("DATABASE_URL")?)
            .await
            .map_err(|_| anyhow::anyhow!("Platform initializer database unavailable"))?;
        let connection = pool.acquire().await?;
        let result = schema::initialize_with_files(connection, &iam.catalog, file_backend).await;
        pool.close().await;
        let created = result?;
        println!(
            "{}",
            serde_json::json!({"schema":"flare.platform.initialization/v1","created":created})
        );
        return Ok(());
    }
    let Command::Serve(role) = command else {
        unreachable!()
    };
    let mut config = Config::load()?;
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let pools = flare_admin::bootstrap::wire::pools::RuntimePools::connect(
        role,
        &config.database_url,
        std::env::var("FLARE_PLATFORM_WORKER_DATABASE_URL")
            .ok()
            .as_deref(),
        std::env::var("FLARE_PLATFORM_READER_DATABASE_URL")
            .ok()
            .as_deref(),
    )
    .await?;
    let pool = pools.primary.clone();
    schema::validate_with_files(&pool, &iam.catalog, file_backend).await?;
    let _id_lease = flare_admin_iam::api::initialize(pool.clone()).await?;
    bootstrap(&pool).await?;
    let file_bytes = file_backend.connect().await?;
    let state = AppState {
        trusted_proxies: config.trusted_proxies,
        deployment: config.deployment,
        captcha: config.captcha.clone(),
        tasks: scheduler::registry_with_files(
            pool.clone(),
            iam.clone(),
            config.iam_keys.clone(),
            &file_bytes,
        )?,
        file_bytes,
        pool,
        staff_keys: config.staff_keys.clone(),
        iam,
        credential_sources: Vec::new(),
    };
    // A registered handler without its seed row (or a row without a handler) stops startup.
    flare_admin_kernel::api::scheduler::infrastructure::verify_registered(
        &mut *state.pool.acquire().await?,
        &state.tasks,
    )
    .await
    .map_err(|error| anyhow::anyhow!("{error}"))?;
    let mut background = state.clone();
    if let Some(worker_pool) = &pools.worker {
        background.pool = worker_pool.clone();
        background.tasks = scheduler::registry_with_files(
            worker_pool.clone(),
            state.iam.clone(),
            config.iam_keys.clone(),
            &state.file_bytes,
        )?;
    }
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    let mut services = tokio::task::JoinSet::new();
    if role.runs_worker() {
        if background.staff_keys.mail.is_some() {
            let mail = flare_admin_http::iam::mail::owner(&background)
                .map_err(|_| anyhow::anyhow!("staff mail owner unavailable"))?;
            let relay = config
                .smtp
                .take()
                .ok_or_else(|| anyhow::anyhow!("staff mail requires FLARE_STAFF_SMTP_HOST"))?;
            let delivery = flare_admin_iam::api::SmtpDelivery::new(relay)
                .map_err(|_| anyhow::anyhow!("staff SMTP configuration is invalid"))?;
            let stop = stop_rx.clone();
            services.spawn(async move {
                (
                    "staff-mail",
                    mail.run(Arc::new(delivery), stop)
                        .await
                        .map_err(anyhow::Error::from),
                )
            });
        }
        let worker_state = background.clone();
        let worker_stop = stop_rx.clone();
        services.spawn(async move {
            (
                "worker",
                scheduler::run(worker_state, worker_stop)
                    .await
                    .map_err(anyhow::Error::from),
            )
        });
    }
    let routes = if role.runs_api() {
        let reader = pools.reader.clone().ok_or_else(|| {
            anyhow::anyhow!("serving the API requires FLARE_PLATFORM_READER_DATABASE_URL")
        })?;
        router(state.clone(), reader)
    } else {
        flare_admin::probes().with_state(state.clone())
    };
    tracing::info!(address=%config.bind, ?role, "platform control ready");
    services.spawn(async move {
        let result = axum::serve(
            listener,
            routes.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(flare_admin::bootstrap::stopped(stop_rx))
        .await;
        ("http", result.map_err(anyhow::Error::from))
    });
    let result = flare_admin::bootstrap::supervise(
        services,
        stop_tx,
        shutdown_signal(),
        std::time::Duration::from_secs(35),
    )
    .await;
    let pool_closed = pools.close().await;
    result?;
    pool_closed?;
    Ok(())
}

async fn shutdown_signal() -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {result=tokio::signal::ctrl_c()=>result?,_=term.recv()=>{}}
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await?;
    }
    Ok(())
}
