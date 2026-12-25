mod ai;
mod api;
mod comms;
mod config;
mod db;
mod error;
mod models;
mod prospecting;
mod tools;

use crate::{ai::AiRouter, api::{build_router, AppState}, config::Config};
use std::time::Duration;
use tokio::net::TcpListener;
use tower_http::{cors::CorsLayer, timeout::TimeoutLayer, trace::TraceLayer};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,elo_core=info")))
        .with(tracing_subscriber::fmt::layer().json())
        .init();

    let config = Config::from_env();
    tracing::info!(
        bind_addr = %config.bind_addr,
        simulation_mode = config.simulation_mode,
        auto_send_enabled = config.auto_send_enabled,
        "iniciando elo-core"
    );

    let pool = db::connect_pool(&config.database_url, config.db_max_connections).await?;
    let applied = db::run_migrations(&pool, &config.migrations_dir).await?;
    tracing::info!(migrations_applied = applied, "migrações verificadas");

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);

    if config.worker_enabled {
        let worker_pool = pool.clone();
        let worker_cfg = config.clone();
        tokio::spawn(async move {
            comms::run_background_worker(worker_pool, worker_cfg, shutdown_rx).await;
        });
    }

    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let ai = AiRouter::new(config.clone());
    let state = AppState {
        pool,
        config: config.clone(),
        ai,
        http,
    };

    let app = build_router(state)
        .layer(TraceLayer::new_for_http())
        .layer(TimeoutLayer::with_status_code(
            axum::http::StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(60),
        ))
        .layer(CorsLayer::permissive());

    let listener = TcpListener::bind(&config.bind_addr).await?;
    tracing::info!(addr = %config.bind_addr, "elo-core HTTP escutando");

    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            let _ = shutdown_tx.send(true);
            tracing::info!("sinal de desligamento recebido");
        })
        .await?;

    Ok(())
}
