use anyhow::Context;
use axum::Router;
use quantify::db::{self, AppState};
use quantify::routes;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::{env, net::SocketAddr, path::PathBuf};
use tokio::net::TcpListener;
use tower_http::{services::ServeDir, trace::TraceLayer};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "quantify=debug,tower_http=info,axum::rejection=trace".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let bind_addr = env::var("APP_BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".to_string());
    let database_url =
        env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite:data/quantify.db".to_string());
    let upload_dir =
        PathBuf::from(env::var("UPLOAD_DIR").unwrap_or_else(|_| "data/uploads".into()));
    let configured_secret = env::var("APP_SECRET_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty());
    let secure_cookies = env_flag("APP_SECURE_COOKIES");
    let demo_data = env_flag("SEED_DEMO_DATA");

    let secret_key = match configured_secret {
        Some(key) => key,
        None if secure_cookies => {
            anyhow::bail!(
                "APP_SECRET_KEY es obligatoria cuando APP_SECURE_COOKIES=true (deploy con TLS). \
                 Generá una con `uuidgen` o `openssl rand -hex 32` y configurala en el entorno."
            );
        }
        None => {
            let key = uuid::Uuid::new_v4().to_string();
            tracing::warn!(
                "APP_SECRET_KEY no configurada — se usará una clave efímera. \
                 Los tokens CSRF se invalidarán en cada reinicio. \
                 Para deploy estable: APP_SECRET_KEY=<clave-aleatoria-larga>"
            );
            key
        }
    };

    tokio::fs::create_dir_all(&upload_dir)
        .await
        .with_context(|| format!("creating upload directory {}", upload_dir.display()))?;

    if let Some(path) = database_url.strip_prefix("sqlite:") {
        if let Some(parent) = std::path::Path::new(path).parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .with_context(|| format!("creating database directory {}", parent.display()))?;
        }
    }

    let connect_options = SqliteConnectOptions::from_str(&database_url)?
        .create_if_missing(true)
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(10)
        .connect_with(connect_options)
        .await
        .with_context(|| format!("connecting to database {database_url}"))?;

    db::migrate(&pool).await?;
    db::run_startup_seeds(&pool, demo_data, db::env_password("SEED_ADMIN_PASSWORD")).await?;

    let state = Arc::new(AppState {
        pool,
        upload_dir,
        secret_key,
        secure_cookies,
        trust_proxy: env_flag("APP_TRUST_PROXY"),
        login_attempts: Arc::new(Mutex::new(HashMap::new())),
    });
    let app = Router::new()
        .nest("/api", routes::api_router(state))
        .fallback_service(ServeDir::new("static").append_index_html_on_directories(true))
        .layer(TraceLayer::new_for_http());

    let addr: SocketAddr = bind_addr.parse().context("invalid APP_BIND_ADDR")?;
    let listener = TcpListener::bind(addr).await?;
    tracing::info!("Quantify listening on http://{addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;

    Ok(())
}

fn env_flag(name: &str) -> bool {
    env::var(name)
        .map(|v| v.trim().eq_ignore_ascii_case("true") || v.trim() == "1")
        .unwrap_or(false)
}
