mod auth;
mod authz;
mod db;
mod routes;

use crate::auth::{AdminTokenStore, OAuthStateStore};
use crate::routes::{build_router, scan_exams_directory, AppState, GoogleOAuthConfig};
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
        oauth_states: OAuthStateStore::default(),
        http_client: reqwest::Client::new(),
        oauth_config: GoogleOAuthConfig::from_env(),
    });

    let (mut opts, existing_hash) = db::get_settings(&state.pool).await?;
    if existing_hash.is_none() {
        if let Ok(pw) = std::env::var("ADMIN_PASSWORD") {
            let trimmed = pw.trim();
            if !trimmed.is_empty() {
                let hashed = auth::hash_password(trimmed)
                    .map_err(|e| format!("Failed to hash ADMIN_PASSWORD: {e}"))?;
                opts.use_admin_password = true;
                opts.disable_edit_exam_list = true;
                db::update_settings(&state.pool, &opts, Some(Some(hashed))).await?;
                tracing::info!("Initialized administrator password from ADMIN_PASSWORD");
            }
        }
    }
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
        let (mut opts, _) = db::get_settings(&pool).await.unwrap();
        let hash = auth::hash_password("secret-admin").unwrap();
        opts.use_admin_password = true;
        db::update_settings(&pool, &opts, Some(Some(hash)))
            .await
            .unwrap();

        let state = Arc::new(AppState {
            pool,
            exams_dir,
            admin_tokens: AdminTokenStore::default(),
            oauth_states: OAuthStateStore::default(),
            http_client: reqwest::Client::new(),
            oauth_config: GoogleOAuthConfig::default(),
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

        // 3. Unauthenticated scan must be rejected (403)
        let res = app
            .clone()
            .oneshot(Request::post("/api/exams/scan").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);

        // 4. Unlock admin & verify authorized scan succeeds (200)
        let unlock_res = app
            .clone()
            .oneshot(
                Request::post("/api/admin/unlock")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"password":"secret-admin"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unlock_res.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(unlock_res.into_body(), 1024 * 16)
            .await
            .unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
        let token = parsed["token"].as_str().unwrap().to_string();

        let scan_res = app
            .clone()
            .oneshot(
                Request::post("/api/exams/scan")
                    .header("x-admin-token", &token)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(scan_res.status(), StatusCode::OK);

        // 4b. Toggle exam disabled -> hidden from public list; re-enable -> visible again
        let disable_res = app
            .clone()
            .oneshot(
                Request::patch("/api/exams/1/enabled")
                    .header("x-admin-token", &token)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"enabled":false}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(disable_res.status(), StatusCode::OK);

        let public_list = app
            .clone()
            .oneshot(Request::get("/api/exams").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let pub_bytes = axum::body::to_bytes(public_list.into_body(), 1024 * 16)
            .await
            .unwrap();
        let pub_exams: Vec<serde_json::Value> = serde_json::from_slice(&pub_bytes).unwrap();
        assert!(pub_exams.is_empty());

        let admin_list = app
            .clone()
            .oneshot(
                Request::get("/api/exams")
                    .header("x-admin-token", &token)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let adm_bytes = axum::body::to_bytes(admin_list.into_body(), 1024 * 16)
            .await
            .unwrap();
        let adm_exams: Vec<serde_json::Value> = serde_json::from_slice(&adm_bytes).unwrap();
        assert_eq!(adm_exams.len(), 1);

        let reenable_res = app
            .clone()
            .oneshot(
                Request::patch("/api/exams/1/enabled")
                    .header("x-admin-token", &token)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"enabled":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reenable_res.status(), StatusCode::OK);

        // 4b-auth. Unauthenticated start must be rejected when require_user_login=true; Admin token bypasses it
        let unauth_start = app
            .clone()
            .oneshot(
                Request::post("/api/sessions/start")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"exam_id":1,"options":{"candidate_name":"Guest","mode":{"mode":"all"},"training_mode":false,"randomize_questions":false,"randomize_choices":false,"timer_on":true}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth_start.status(), StatusCode::FORBIDDEN);

        let admin_bypass_start = app
            .clone()
            .oneshot(
                Request::post("/api/sessions/start")
                    .header("x-admin-token", &token)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"exam_id":1,"options":{"candidate_name":"Admin","mode":{"mode":"all"},"training_mode":false,"randomize_questions":false,"randomize_choices":false,"timer_on":true}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(admin_bypass_start.status(), StatusCode::OK);

        // Register local fallback user -> extract session cookie -> verify /api/auth/me
        let reg_res = app
            .clone()
            .oneshot(
                Request::post("/api/auth/register")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"email":"learner@example.com","display_name":"Learner One","password":"password123"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reg_res.status(), StatusCode::CREATED);
        let set_cookie = reg_res
            .headers()
            .get("set-cookie")
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        let me_res = app
            .clone()
            .oneshot(
                Request::get("/api/auth/me")
                    .header("cookie", &set_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(me_res.status(), StatusCode::OK);
        let me_bytes = axum::body::to_bytes(me_res.into_body(), 1024 * 16).await.unwrap();
        let me_json: serde_json::Value = serde_json::from_slice(&me_bytes).unwrap();
        assert_eq!(me_json["authenticated"], true);
        assert_eq!(me_json["user"]["email"], "learner@example.com");

        // 4c. Per-exam password: set -> require on start -> wrong=403 -> right=200 -> clear(null)=200 without pass
        let set_pw_res = app
            .clone()
            .oneshot(
                Request::patch("/api/exams/1/password")
                    .header("x-admin-token", &token)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"password":"exam-secret"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(set_pw_res.status(), StatusCode::OK);
        let pw_body = axum::body::to_bytes(set_pw_res.into_body(), 1024 * 16).await.unwrap();
        let pw_json: serde_json::Value = serde_json::from_slice(&pw_body).unwrap();
        assert_eq!(pw_json["has_password"], true);

        let start_no_pw = app
            .clone()
            .oneshot(
                Request::post("/api/sessions/start")
                    .header("cookie", &set_cookie)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"exam_id":1,"options":{"candidate_name":"A","mode":{"mode":"all"},"training_mode":false,"randomize_questions":false,"randomize_choices":false,"timer_on":true}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(start_no_pw.status(), StatusCode::FORBIDDEN);

        let start_bad_pw = app
            .clone()
            .oneshot(
                Request::post("/api/sessions/start")
                    .header("cookie", &set_cookie)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"exam_id":1,"exam_password":"wrong","options":{"candidate_name":"A","mode":{"mode":"all"},"training_mode":false,"randomize_questions":false,"randomize_choices":false,"timer_on":true}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(start_bad_pw.status(), StatusCode::FORBIDDEN);

        let start_ok_pw = app
            .clone()
            .oneshot(
                Request::post("/api/sessions/start")
                    .header("cookie", &set_cookie)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"exam_id":1,"exam_password":"exam-secret","options":{"candidate_name":"A","mode":{"mode":"all"},"training_mode":false,"randomize_questions":false,"randomize_choices":false,"timer_on":true}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(start_ok_pw.status(), StatusCode::OK);

        let clear_pw_res = app
            .clone()
            .oneshot(
                Request::patch("/api/exams/1/password")
                    .header("x-admin-token", &token)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"password":null}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(clear_pw_res.status(), StatusCode::OK);
        let clr_body = axum::body::to_bytes(clear_pw_res.into_body(), 1024 * 16).await.unwrap();
        let clr_json: serde_json::Value = serde_json::from_slice(&clr_body).unwrap();
        assert_eq!(clr_json["has_password"], false);

        let start_after_clear = app
            .clone()
            .oneshot(
                Request::post("/api/sessions/start")
                    .header("cookie", &set_cookie)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"exam_id":1,"options":{"candidate_name":"A","mode":{"mode":"all"},"training_mode":false,"randomize_questions":false,"randomize_choices":false,"timer_on":true}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(start_after_clear.status(), StatusCode::OK);

        // 4d. Restricted access_mode -> regular user blocked (403) -> admin promotes to vip -> allowed (200)
        let set_restr = app
            .clone()
            .oneshot(
                Request::patch("/api/exams/1/access")
                    .header("x-admin-token", &token)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"access_mode":"restricted"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(set_restr.status(), StatusCode::OK);

        let user_blocked = app
            .clone()
            .oneshot(
                Request::post("/api/sessions/start")
                    .header("cookie", &set_cookie)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"exam_id":1,"options":{"candidate_name":"A","mode":{"mode":"all"},"training_mode":false,"randomize_questions":false,"randomize_choices":false,"timer_on":true}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(user_blocked.status(), StatusCode::FORBIDDEN);

        let promote_res = app
            .clone()
            .oneshot(
                Request::patch("/api/admin/users/1")
                    .header("x-admin-token", &token)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"role":"vip"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(promote_res.status(), StatusCode::OK);

        let vip_allowed = app
            .clone()
            .oneshot(
                Request::post("/api/sessions/start")
                    .header("cookie", &set_cookie)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"exam_id":1,"options":{"candidate_name":"A","mode":{"mode":"all"},"training_mode":false,"randomize_questions":false,"randomize_choices":false,"timer_on":true}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(vip_allowed.status(), StatusCode::OK);

        // Google OAuth fallback redirect when unconfigured (both / and /admexam)
        let google_unconf = app
            .clone()
            .oneshot(Request::get("/api/auth/google/login").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert!(google_unconf.status().is_redirection());
        assert_eq!(
            google_unconf.headers().get("location").unwrap().to_str().unwrap(),
            "/?auth_error=google_not_configured"
        );

        let google_admin_unconf = app
            .clone()
            .oneshot(
                Request::get("/api/auth/google/login?next=/admexam")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(google_admin_unconf.status().is_redirection());
        assert_eq!(
            google_admin_unconf.headers().get("location").unwrap().to_str().unwrap(),
            "/admexam?auth_error=google_not_configured"
        );

        // 4e. Admin OAuth RBAC: role="user" -> denied (oauth_denied=true), role="admin" -> allowed on /admexam
        let _ = app
            .clone()
            .oneshot(
                Request::patch("/api/admin/users/1")
                    .header("x-admin-token", &token)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"role":"user"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();

        let non_admin_st = app
            .clone()
            .oneshot(
                Request::get("/api/admin/status")
                    .header("cookie", &set_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(non_admin_st.status(), StatusCode::OK);
        let non_admin_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(non_admin_st.into_body(), 1024 * 16).await.unwrap(),
        )
        .unwrap();
        assert_eq!(non_admin_json["authorized"], false);
        assert_eq!(non_admin_json["oauth_denied"], true);

        let non_admin_users = app
            .clone()
            .oneshot(
                Request::get("/api/admin/users")
                    .header("cookie", &set_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(non_admin_users.status(), StatusCode::FORBIDDEN);

        let promote_admin_res = app
            .clone()
            .oneshot(
                Request::patch("/api/admin/users/1")
                    .header("x-admin-token", &token)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"role":"admin"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(promote_admin_res.status(), StatusCode::OK);

        let admin_st_ok = app
            .clone()
            .oneshot(
                Request::get("/api/admin/status")
                    .header("cookie", &set_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let admin_ok_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(admin_st_ok.into_body(), 1024 * 16).await.unwrap(),
        )
        .unwrap();
        assert_eq!(admin_ok_json["authorized"], true);
        assert_eq!(admin_ok_json["oauth_denied"], false);

        let admin_users_ok = app
            .clone()
            .oneshot(
                Request::get("/api/admin/users")
                    .header("cookie", &set_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(admin_users_ok.status(), StatusCode::OK);

        // 5. Root HTML & /admexcam served via rust-embed
        let res = app
            .clone()
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let admin_res = app
            .oneshot(Request::get("/admexam").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(admin_res.status(), StatusCode::OK);

        let _ = tokio::fs::remove_dir_all(&tmp).await;
    }
}
