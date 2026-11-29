mod auth;
mod db;
mod routes;

use crate::auth::AdminTokenStore;
use crate::routes::{build_router, scan_exams_directory, AppState};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::fs;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use vce_core::parser::build_sample_vcex_bytes;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "vce_server=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let bind_addr: SocketAddr = std::env::var("BIND_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:8080".into())
        .parse()?;
    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "sqlite://data/vcesimulator.db?mode=rwc".into());
    let exams_dir = PathBuf::from(std::env::var("EXAMS_DIR").unwrap_or_else(|_| "data/exams".into()));

    if let Some(parent) = database_url
        .strip_prefix("sqlite://")
        .and_then(|s| s.split('?').next())
        .and_then(|p| std::path::Path::new(p).parent())
    {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).await?;
        }
    }
    fs::create_dir_all(&exams_dir).await?;

    // Seed built-in showcase exam if exams directory is empty.
    let mut entries = fs::read_dir(&exams_dir).await?;
    if entries.next_entry().await?.is_none() {
        let sample_bytes = build_sample_vcex_bytes()?;
        let sample_path = exams_dir.join("VCE-RUST-101_Showcase.vcex");
        fs::write(&sample_path, sample_bytes).await?;
        tracing::info!("Seeded sample exam at {}", sample_path.display());
    }

    let pool = db::init_pool(&database_url).await?;
    let state = Arc::new(AppState {
        pool,
        exams_dir,
        admin_tokens: AdminTokenStore::default(),
    });

    let (opts, _) = db::get_settings(&state.pool).await?;
    if opts.scan_folder_on_startup {
        let scanned = scan_exams_directory(&state).await.unwrap_or(0);
        tracing::info!("Startup scan indexed {scanned} exam package(s)");
    }

    let app = build_router(state)
        .layer(CompressionLayer::new())
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http());

    tracing::info!("VCE Web Simulator listening on http://{bind_addr}");
    let listener = tokio::net::TcpListener::bind(bind_addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    #[tokio::test]
    async fn server_endpoints_and_sqlite_lifecycle() {
        let tmp = std::env::temp_dir().join(format!("vce_test_{}", uuid::Uuid::new_v4()));
        let exams_dir = tmp.join("exams");
        tokio::fs::create_dir_all(&exams_dir).await.unwrap();
        let sample_path = exams_dir.join("sample.vcex");
        tokio::fs::write(&sample_path, build_sample_vcex_bytes().unwrap())
            .await
            .unwrap();

        let db_url = format!("sqlite://{}/test.db?mode=rwc", tmp.display());
        let pool = db::init_pool(&db_url).await.unwrap();
        let state = Arc::new(AppState {
            pool,
            exams_dir,
            admin_tokens: AdminTokenStore::default(),
        });
        assert_eq!(scan_exams_directory(&state).await.unwrap(), 1);

        let app = build_router(state);

        // 1. Healthz
        let res = app
            .clone()
            .oneshot(Request::get("/healthz").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        // 2. List exams
        let res = app
            .clone()
            .oneshot(Request::get("/api/exams").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        // 3. Root HTML served via rust-embed
        let res = app
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let _ = tokio::fs::remove_dir_all(&tmp).await;
    }
}
