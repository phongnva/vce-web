use crate::auth::{
    build_clear_session_cookie, build_session_cookie, extract_admin_token, extract_cookie,
    generate_pkce_pair, generate_random_token, hash_password, hash_session_token,
    verify_password, AdminTokenStore, OAuthStateStore, USER_SESSION_COOKIE,
};
use crate::authz::authorize_exam_access;
use crate::db::{
    self, AppOptions, ExamRecord, HistoryRow, SavedSessionRow, SessionState, UserRecord,
};
use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::fs;
use vce_core::export::{export_history_csv, export_history_xml, export_score_report_rtf};
use vce_core::filter::select_questions;
use vce_core::model::{
    CaseStudy, ExamLaunchOptions, ExamMode, ExamPackage, Question, QuestionKind, ScoreReport,
    Section, UserAnswer,
};
use vce_core::parser::{compute_exam_hash, parse_exam_bytes, sanitize_asset_name};
use vce_core::scorer::{grade_exam, is_answer_correct};

#[derive(RustEmbed)]
#[folder = "static/"]
struct StaticAssets;

#[derive(Clone, Default)]
pub struct GoogleOAuthConfig {
    pub client_id: String,
    pub client_secret: String,
    pub public_base_url: String,
    pub session_ttl_days: i64,
    pub admin_emails: HashSet<String>,
}

impl GoogleOAuthConfig {
    pub fn from_env() -> Self {
        let client_id = std::env::var("GOOGLE_CLIENT_ID")
            .unwrap_or_default()
            .trim()
            .to_string();
        let client_secret = std::env::var("GOOGLE_CLIENT_SECRET")
            .unwrap_or_default()
            .trim()
            .to_string();
        let public_base_url = std::env::var("PUBLIC_BASE_URL")
            .unwrap_or_else(|_| "http://localhost:8080".into())
            .trim()
            .trim_end_matches('/')
            .to_string();
        let session_ttl_days = std::env::var("USER_SESSION_TTL_DAYS")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|&d| d > 0)
            .unwrap_or(7);
        let admin_emails = std::env::var("ADMIN_GOOGLE_EMAILS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        Self {
            client_id,
            client_secret,
            public_base_url,
            session_ttl_days,
            admin_emails,
        }
    }

    pub fn is_admin_email(&self, email: &str) -> bool {
        self.admin_emails.contains(&email.trim().to_lowercase())
    }

    pub fn is_enabled(&self) -> bool {
        !self.client_id.is_empty() && !self.client_secret.is_empty()
    }

    pub fn is_https(&self) -> bool {
        self.public_base_url.starts_with("https://")
    }

    pub fn redirect_uri(&self) -> String {
        format!("{}/api/auth/google/callback", self.public_base_url)
    }
}

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub exams_dir: PathBuf,
    pub admin_tokens: AdminTokenStore,
    pub oauth_states: OAuthStateStore,
    pub http_client: reqwest::Client,
    pub oauth_config: GoogleOAuthConfig,
}

#[derive(Debug, Serialize)]
struct ApiErrorBody {
    error: String,
}

type ApiResult<T> = Result<T, (StatusCode, Json<ApiErrorBody>)>;

fn err_resp(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<ApiErrorBody>) {
    (status, Json(ApiErrorBody { error: msg.into() }))
}

async fn is_admin_token_valid(state: &AppState, headers: &HeaderMap) -> bool {
    let token = extract_admin_token(headers);
    if state.admin_tokens.is_valid(token.as_deref()).await {
        return true;
    }
    if let Some(user) = current_user(state, headers).await {
        if user.is_active && (user.role == "admin" || state.oauth_config.is_admin_email(&user.email)) {
            return true;
        }
    }
    false
}

async fn is_admin_authorized(state: &AppState, headers: &HeaderMap, opts: &AppOptions) -> bool {
    if !opts.use_admin_password {
        return true;
    }
    is_admin_token_valid(state, headers).await
}

async fn load_exam_package_from_record(
    rec: &ExamRecord,
) -> Result<(ExamPackage, HashMap<String, Vec<u8>>), (StatusCode, Json<ApiErrorBody>)> {
    let bytes = fs::read(&rec.file_path)
        .await
        .map_err(|e| err_resp(StatusCode::NOT_FOUND, format!("Cannot read exam file: {e}")))?;
    parse_exam_bytes(&bytes)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("Parse error: {e}")))
}

/// Strips ground-truth answer fields from a `Question` before sending to the exam runner.
fn redact_question_answers(q: &Question) -> Question {
    let mut cloned = q.clone();
    cloned.explanation_html.clear();
    cloned.kind = match &q.kind {
        QuestionKind::MultipleChoice {
            choices,
            multi_select,
            allow_shuffle,
            max_selections,
            ..
        } => QuestionKind::MultipleChoice {
            choices: choices.clone(),
            correct_ids: vec![],
            multi_select: *multi_select,
            allow_shuffle: *allow_shuffle,
            max_selections: *max_selections,
        },
        QuestionKind::FillInTheBlank { case_sensitive, .. } => QuestionKind::FillInTheBlank {
            accepted_answers: vec![],
            case_sensitive: *case_sensitive,
        },
        QuestionKind::SelectAndPlace {
            background_asset,
            width,
            height,
            draggables,
            dropzones,
            ..
        } => QuestionKind::SelectAndPlace {
            background_asset: background_asset.clone(),
            width: *width,
            height: *height,
            draggables: draggables.clone(),
            dropzones: dropzones.clone(),
            correct_mapping: HashMap::new(),
        },
        QuestionKind::PointAndShoot {
            background_asset,
            width,
            height,
            default_x,
            default_y,
            ..
        } => QuestionKind::PointAndShoot {
            background_asset: background_asset.clone(),
            width: *width,
            height: *height,
            default_x: *default_x,
            default_y: *default_y,
            target_rects: vec![],
        },
        QuestionKind::HotArea {
            background_asset,
            width,
            height,
            regions,
            ..
        } => QuestionKind::HotArea {
            background_asset: background_asset.clone(),
            width: *width,
            height: *height,
            regions: regions.clone(),
            correct_region_ids: vec![],
        },
        QuestionKind::CreateATree { nodes, choices, .. } => QuestionKind::CreateATree {
            nodes: nodes.clone(),
            choices: choices.clone(),
            correct_assignments: HashMap::new(),
        },
        QuestionKind::BuildListAndReorder { choices, .. } => QuestionKind::BuildListAndReorder {
            choices: choices.clone(),
            correct_order: vec![],
        },
        QuestionKind::DropAndConnect {
            width,
            height,
            nodes,
            connector_types,
            ..
        } => QuestionKind::DropAndConnect {
            width: *width,
            height: *height,
            nodes: nodes.clone(),
            connector_types: connector_types.clone(),
            correct_links: vec![],
        },
    };
    cloned
}

/// Scans `EXAMS_DIR` for `.vcex` and `.json` files and upserts them into SQLite.
pub async fn scan_exams_directory(state: &AppState) -> Result<usize, String> {
    let mut count = 0usize;
    let mut dir = fs::read_dir(&state.exams_dir)
        .await
        .map_err(|e| e.to_string())?;
    while let Ok(Some(entry)) = dir.next_entry().await {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext != "vcex" && ext != "json" {
            continue;
        }
        if let Ok(bytes) = fs::read(&path).await {
            if let Ok((pkg, _)) = parse_exam_bytes(&bytes) {
                let hash = compute_exam_hash(&bytes);
                let path_str = path.to_string_lossy().to_string();
                if db::upsert_exam(&state.pool, &pkg, &path_str, &hash, true)
                    .await
                    .is_ok()
                {
                    count += 1;
                }
            }
        }
    }
    Ok(count)
}

pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/api/exams", get(get_exams))
        .route("/api/exams/upload", post(upload_exam))
        .route("/api/exams/scan", post(rescan_exams))
        .route("/api/exams/{id}", patch(rename_exam).delete(remove_exam))
        .route("/api/exams/{id}/enabled", patch(toggle_exam_enabled))
        .route("/api/exams/{id}/access", patch(set_exam_access_handler))
        .route("/api/exams/{id}/password", patch(set_exam_password_handler))
        .route("/api/exams/{id}/details", get(get_exam_details))
        .route("/api/exams/{id}/assets/{*asset_path}", get(get_exam_asset))
        .route("/api/sessions/start", post(start_exam_session))
        .route("/api/sessions/check-answer", post(check_single_answer))
        .route("/api/sessions/save", post(save_exam_session))
        .route("/api/sessions/finish", post(finish_exam_session))
        .route("/api/sessions", get(get_sessions).delete(clear_all_sessions))
        .route("/api/sessions/{id}", get(get_single_session).delete(remove_session))
        .route("/api/history", get(get_history_list).delete(clear_all_history))
        .route("/api/history/export", get(export_history_handler))
        .route("/api/history/{id}", get(get_history_detail))
        .route("/api/history/{id}/rtf", get(export_history_rtf))
        .route("/api/settings", get(get_app_settings).put(update_app_settings))
        .route("/api/auth/me", get(auth_me))
        .route("/api/auth/google/login", get(google_login))
        .route("/api/auth/google/callback", get(google_callback))
        .route("/api/auth/login", post(local_login))
        .route("/api/auth/register", post(local_register))
        .route("/api/auth/logout", post(user_logout))
        .route("/api/admin/users", get(admin_list_users).post(admin_create_user))
        .route("/api/admin/users/{id}", patch(admin_update_user))
        .route("/api/admin/unlock", post(unlock_admin))
        .route("/api/admin/lock", post(lock_admin))
        .route("/api/admin/status", get(admin_status))
        .route("/admexam", get(serve_admin))
        .route("/admexam/", get(serve_admin))
        .route("/", get(serve_index))
        .route("/{*path}", get(serve_static))
        .with_state(state)
}

async fn healthz() -> impl IntoResponse {
    Json(serde_json::json!({ "status": "ok" }))
}

async fn current_user(state: &AppState, headers: &HeaderMap) -> Option<UserRecord> {
    let raw = extract_cookie(headers, USER_SESSION_COOKIE)?;
    let hash = hash_session_token(&raw);
    db::get_user_by_session_hash(&state.pool, &hash)
        .await
        .ok()
        .flatten()
}

#[derive(Serialize)]
struct ExamListItem {
    #[serde(flatten)]
    record: ExamRecord,
    can_access: bool,
    access_reason: Option<String>,
}

async fn get_exams(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<ExamListItem>>> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let is_admin = is_admin_token_valid(&state, &headers).await;
    let user = current_user(&state, &headers).await;
    let mut exams = db::list_exams(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !is_admin {
        exams.retain(|e| e.enabled);
    }
    let items = exams
        .into_iter()
        .map(|mut e| {
            let decision = authorize_exam_access(&e, user.as_ref(), is_admin, &opts);
            if opts.hide_filename_column && !is_admin {
                e.file_path = "[hidden]".into();
            }
            ExamListItem {
                record: e,
                can_access: decision.allowed,
                access_reason: decision.reason,
            }
        })
        .collect();
    Ok(Json(items))
}

async fn upload_exam(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> ApiResult<Json<ExamRecord>> {
    if !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Only administrator can add exams"));
    }

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e.to_string()))?
    {
        let file_name = field.file_name().unwrap_or("uploaded.vcex").to_string();
        let bytes = field
            .bytes()
            .await
            .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e.to_string()))?;
        let (pkg, _) = parse_exam_bytes(&bytes)
            .map_err(|e| err_resp(StatusCode::BAD_REQUEST, format!("Invalid exam file: {e}")))?;
        let hash = compute_exam_hash(&bytes);

        let safe_base = PathBuf::from(&file_name)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("{}.vcex", &hash[..12]));
        let dest = state.exams_dir.join(format!("{}_{}", &hash[..8], safe_base));
        fs::write(&dest, &bytes)
            .await
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        let rec = db::upsert_exam(&state.pool, &pkg, &dest.to_string_lossy(), &hash, false)
            .await
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        return Ok(Json(rec));
    }

    Err(err_resp(StatusCode::BAD_REQUEST, "No file uploaded"))
}

async fn rescan_exams(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> ApiResult<Json<serde_json::Value>> {
    if !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Only administrator can rescan exams"));
    }
    let count = scan_exams_directory(&state)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(serde_json::json!({ "scanned": count })))
}

#[derive(Deserialize)]
struct RenameBody {
    title: String,
}

async fn rename_exam(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<RenameBody>,
) -> ApiResult<Json<ExamRecord>> {
    if !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Only administrator can rename exams"));
    }
    let rec = db::update_exam_title(&state.pool, id, body.title.trim())
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    Ok(Json(rec))
}

async fn remove_exam(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    if !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Only administrator can remove exams"));
    }
    db::delete_exam(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ToggleEnabledBody {
    enabled: bool,
}

async fn toggle_exam_enabled(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<ToggleEnabledBody>,
) -> ApiResult<Json<ExamRecord>> {
    if !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Only administrator can enable or disable exams"));
    }
    let rec = db::set_exam_enabled(&state.pool, id, body.enabled)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    Ok(Json(rec))
}

#[derive(Deserialize)]
struct SetExamPasswordBody {
    password: Option<String>,
}

async fn set_exam_password_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<SetExamPasswordBody>,
) -> ApiResult<Json<ExamRecord>> {
    if !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Only administrator can set exam password"));
    }
    let trimmed = body
        .password
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let hash = match trimmed {
        Some(pw) => Some(
            crate::auth::hash_password(pw)
                .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?,
        ),
        None => None,
    };
    let rec = db::set_exam_password(&state.pool, id, hash.as_deref())
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    Ok(Json(rec))
}

#[derive(Deserialize)]
struct SetExamAccessBody {
    access_mode: String,
}

async fn set_exam_access_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<SetExamAccessBody>,
) -> ApiResult<Json<ExamRecord>> {
    if !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Only administrator can change exam access mode"));
    }
    let mode = match body.access_mode.trim() {
        "public" | "login_required" | "restricted" => body.access_mode.trim(),
        _ => return Err(err_resp(StatusCode::BAD_REQUEST, "Invalid access_mode")),
    };
    let rec = db::set_exam_access_mode(&state.pool, id, mode)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    Ok(Json(rec))
}

#[derive(Serialize)]
struct ExamDetailsResponse {
    record: ExamRecord,
    description: String,
    created_at: String,
    modified_at: String,
    sections: Vec<Section>,
    case_studies_count: usize,
}

async fn get_exam_details(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Json<ExamDetailsResponse>> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let is_admin = is_admin_token_valid(&state, &headers).await;
    let user = current_user(&state, &headers).await;
    let mut rec = db::get_exam(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    let decision = authorize_exam_access(&rec, user.as_ref(), is_admin, &opts);
    if !decision.allowed {
        return Err(err_resp(
            StatusCode::FORBIDDEN,
            decision.reason.unwrap_or_else(|| "Access denied".into()),
        ));
    }
    let (pkg, _) = load_exam_package_from_record(&rec).await?;
    if opts.hide_filename_column && !is_admin {
        rec.file_path = "[hidden]".into();
    }
    Ok(Json(ExamDetailsResponse {
        record: rec,
        description: pkg.description,
        created_at: pkg.created_at,
        modified_at: pkg.modified_at,
        sections: pkg.sections,
        case_studies_count: pkg.case_studies.len(),
    }))
}

async fn get_exam_asset(
    State(state): State<Arc<AppState>>,
    Path((id, asset_path)): Path<(i64, String)>,
) -> ApiResult<Response> {
    let safe_path = sanitize_asset_name(&asset_path)
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e.to_string()))?;
    let key = safe_path.strip_prefix("assets/").unwrap_or(&safe_path);

    let rec = db::get_exam(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    let (_, assets) = load_exam_package_from_record(&rec).await?;
    let data = assets
        .get(key)
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Asset not found"))?;

    let mime = mime_guess::from_path(key).first_or_octet_stream();
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime.as_ref())
        .body(Body::from(data.clone()))
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

#[derive(Deserialize)]
struct StartExamRequest {
    exam_id: i64,
    options: ExamLaunchOptions,
    /// Optional explicit question IDs (used for Retake Incorrect/Incomplete/Marked).
    retake_question_ids: Option<Vec<String>>,
    /// Optional per-exam password provided by candidate when exam has a password set.
    #[serde(default)]
    exam_password: Option<String>,
}

#[derive(Serialize)]
struct StartExamResponse {
    exam_id: i64,
    exam_title: String,
    exam_number: String,
    exam_hash: String,
    passing_score: u32,
    time_limit_sec: u64,
    timer_on: bool,
    training_mode: bool,
    candidate_name: String,
    sections: Vec<Section>,
    case_studies: Vec<CaseStudy>,
    questions: Vec<Question>,
}

async fn start_exam_session(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<StartExamRequest>,
) -> ApiResult<Json<StartExamResponse>> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let admin = is_admin_authorized(&state, &headers, &opts).await;
    let is_admin_tok = is_admin_token_valid(&state, &headers).await;
    let user = current_user(&state, &headers).await;
    if opts.require_password_start_exam && opts.use_admin_password && !admin {
        return Err(err_resp(StatusCode::FORBIDDEN, "Administrator password required to start exam"));
    }

    let rec = db::get_exam(&state.pool, req.exam_id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    let decision = authorize_exam_access(&rec, user.as_ref(), is_admin_tok, &opts);
    if !decision.allowed {
        return Err(err_resp(
            StatusCode::FORBIDDEN,
            decision.reason.unwrap_or_else(|| "Access denied".into()),
        ));
    }
    if let Some(ref hash) = rec.exam_password_hash {
        let provided = req.exam_password.as_deref().unwrap_or("");
        if provided.is_empty() {
            return Err(err_resp(StatusCode::FORBIDDEN, "Password required to start this exam"));
        }
        if !crate::auth::verify_password(provided, hash) {
            return Err(err_resp(StatusCode::FORBIDDEN, "Incorrect exam password"));
        }
    }
    let (pkg, _) = load_exam_package_from_record(&rec).await?;

    let mut launch = req.options;
    if opts.disable_select_exam_mode && !admin {
        launch.mode = ExamMode::All;
    }
    if opts.disable_timer_override && !admin {
        launch.timer_on = true;
        launch.custom_time_limit_minutes = None;
    }
    if opts.reset_candidate_name_each_exam && !admin {
        launch.candidate_name = opts.default_candidate_name.clone();
    }
    if !launch.training_mode {
        launch.randomize_questions = true;
        launch.randomize_choices = true;
    }
    if opts.randomize_questions {
        launch.randomize_questions = true;
    }
    if opts.randomize_choices {
        launch.randomize_choices = true;
    }

    let candidate_name = if let Some(ref u) = user {
        if launch.candidate_name.trim().is_empty() || launch.candidate_name.trim() == opts.default_candidate_name {
            u.display_name.clone()
        } else {
            launch.candidate_name.trim().to_string()
        }
    } else if launch.candidate_name.trim().is_empty() {
        opts.default_candidate_name.clone()
    } else {
        launch.candidate_name.trim().to_string()
    };

    let user_id = user.as_ref().map(|u| u.id);
    let selected = if let Some(ref ids) = req.retake_question_ids {
        let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
        pkg.questions
            .iter()
            .filter(|q| wanted.contains(q.id.as_str()))
            .cloned()
            .collect()
    } else {
        let wrong_counts = db::get_wrong_counts(&state.pool, user_id, &candidate_name, &rec.exam_hash)
            .await
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        select_questions(&pkg, &launch, &wrong_counts)
    };

    if selected.is_empty() {
        return Err(err_resp(StatusCode::BAD_REQUEST, "No questions matched the selected exam mode"));
    }

    let limit_min = launch
        .custom_time_limit_minutes
        .unwrap_or(pkg.time_limit_minutes);

    let redacted: Vec<Question> = selected.iter().map(redact_question_answers).collect();

    Ok(Json(StartExamResponse {
        exam_id: rec.id,
        exam_title: if opts.hide_real_exam_and_question_number && !admin {
            "Practice Examination".into()
        } else {
            pkg.title
        },
        exam_number: if opts.hide_real_exam_and_question_number && !admin {
            "---".into()
        } else {
            pkg.exam_number
        },
        exam_hash: rec.exam_hash,
        passing_score: pkg.passing_score,
        time_limit_sec: u64::from(limit_min) * 60,
        timer_on: launch.timer_on,
        training_mode: launch.training_mode,
        candidate_name,
        sections: pkg.sections,
        case_studies: pkg.case_studies,
        questions: redacted,
    }))
}

#[derive(Deserialize)]
struct CheckAnswerRequest {
    exam_id: i64,
    question_id: String,
    answer: Option<UserAnswer>,
}

#[derive(Serialize)]
struct CheckAnswerResponse {
    is_correct: bool,
    explanation_html: String,
    correct_question: Question,
}

async fn check_single_answer(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<CheckAnswerRequest>,
) -> ApiResult<Json<CheckAnswerResponse>> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !opts.enable_show_answer && !is_admin_authorized(&state, &headers, &opts).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Show Answer is disabled by administrator"));
    }

    let is_admin = is_admin_token_valid(&state, &headers).await;
    let user = current_user(&state, &headers).await;
    let rec = db::get_exam(&state.pool, req.exam_id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    let decision = authorize_exam_access(&rec, user.as_ref(), is_admin, &opts);
    if !decision.allowed {
        return Err(err_resp(
            StatusCode::FORBIDDEN,
            decision.reason.unwrap_or_else(|| "Access denied".into()),
        ));
    }
    let (pkg, _) = load_exam_package_from_record(&rec).await?;
    let q = pkg
        .questions
        .into_iter()
        .find(|item| item.id == req.question_id)
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Question not found"))?;

    let correct = is_answer_correct(&q, req.answer.as_ref());
    Ok(Json(CheckAnswerResponse {
        is_correct: correct,
        explanation_html: q.explanation_html.clone(),
        correct_question: q,
    }))
}

#[derive(Deserialize)]
struct SaveSessionRequest {
    session_id: Option<i64>,
    state: SessionState,
}

async fn save_exam_session(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(mut req): Json<SaveSessionRequest>,
) -> ApiResult<Json<SavedSessionRow>> {
    let is_admin = is_admin_token_valid(&state, &headers).await;
    let user = current_user(&state, &headers).await;
    let uid = user.as_ref().map(|u| u.id);
    if let Some(sid) = req.session_id {
        if let Some(existing) = db::get_session(&state.pool, sid)
            .await
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        {
            if !is_admin && existing.user_id != uid {
                return Err(err_resp(StatusCode::FORBIDDEN, "Not allowed to overwrite this session"));
            }
        }
    }
    req.state.user_id = uid;
    let rec = db::get_exam(&state.pool, req.state.exam_id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    let row = db::save_session(&state.pool, req.session_id, &rec.title, uid, &req.state)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(row))
}

async fn get_sessions(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<SavedSessionRow>>> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let is_admin = is_admin_token_valid(&state, &headers).await;
    let user = current_user(&state, &headers).await;
    if opts.require_user_login && user.is_none() && !is_admin {
        return Ok(Json(Vec::new()));
    }
    let rows = db::list_sessions_for(&state.pool, user.as_ref().map(|u| u.id), is_admin)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(rows))
}

#[derive(Serialize)]
struct ResumeSessionResponse {
    session: SavedSessionRow,
    exam_title: String,
    exam_number: String,
    passing_score: u32,
    sections: Vec<Section>,
    case_studies: Vec<CaseStudy>,
    state: SessionState,
}

async fn get_single_session(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Json<ResumeSessionResponse>> {
    let is_admin = is_admin_token_valid(&state, &headers).await;
    let user = current_user(&state, &headers).await;
    let uid = user.as_ref().map(|u| u.id);
    let row = db::get_session(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Saved session not found"))?;
    if !is_admin && row.user_id != uid {
        return Err(err_resp(StatusCode::FORBIDDEN, "Access denied to this saved session"));
    }
    let session_state: SessionState = serde_json::from_str(&row.state_json)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let rec = db::get_exam(&state.pool, row.exam_id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    let (pkg, _) = load_exam_package_from_record(&rec).await?;

    Ok(Json(ResumeSessionResponse {
        session: row,
        exam_title: pkg.title,
        exam_number: pkg.exam_number,
        passing_score: pkg.passing_score,
        sections: pkg.sections,
        case_studies: pkg.case_studies,
        state: session_state,
    }))
}

async fn remove_session(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    let is_admin = is_admin_token_valid(&state, &headers).await;
    let user = current_user(&state, &headers).await;
    let uid = user.as_ref().map(|u| u.id);
    if let Some(row) = db::get_session(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    {
        if !is_admin && row.user_id != uid {
            return Err(err_resp(StatusCode::FORBIDDEN, "Not allowed to delete this session"));
        }
    }
    db::delete_session(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn clear_all_sessions(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let is_admin = is_admin_token_valid(&state, &headers).await;
    let user = current_user(&state, &headers).await;
    db::clear_sessions_for(&state.pool, user.as_ref().map(|u| u.id), is_admin)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct FinishExamRequest {
    exam_id: i64,
    saved_session_id: Option<i64>,
    candidate_name: String,
    elapsed_sec: u64,
    question_ids: Vec<String>,
    answers: HashMap<String, UserAnswer>,
    marked_ids: HashSet<String>,
}

#[derive(Serialize, Deserialize)]
pub struct HistorySnapshot {
    pub report: ScoreReport,
    pub questions: Vec<Question>,
    pub answers: HashMap<String, UserAnswer>,
    pub marked_ids: HashSet<String>,
    pub case_studies: Vec<CaseStudy>,
}

#[derive(Serialize)]
struct FinishExamResponse {
    history_id: i64,
    snapshot: HistorySnapshot,
}

async fn finish_exam_session(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<FinishExamRequest>,
) -> ApiResult<Json<FinishExamResponse>> {
    let user = current_user(&state, &headers).await;
    let uid = user.as_ref().map(|u| u.id);
    let rec = db::get_exam(&state.pool, req.exam_id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    let (pkg, _) = load_exam_package_from_record(&rec).await?;

    let q_map: HashMap<&str, &Question> =
        pkg.questions.iter().map(|q| (q.id.as_str(), q)).collect();
    let ordered_questions: Vec<Question> = req
        .question_ids
        .iter()
        .filter_map(|id| q_map.get(id.as_str()).map(|q| (*q).clone()))
        .collect();

    let report = grade_exam(
        &pkg,
        &ordered_questions,
        &req.answers,
        &req.marked_ids,
        &req.candidate_name,
        req.elapsed_sec,
    );

    let wrong_ids: Vec<String> = report
        .question_results
        .iter()
        .filter(|r| !r.is_correct && !r.is_incomplete)
        .map(|r| r.question_id.clone())
        .collect();
    db::record_incorrect_questions(&state.pool, uid, &req.candidate_name, &rec.exam_hash, &wrong_ids)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let snapshot = HistorySnapshot {
        report: report.clone(),
        questions: ordered_questions,
        answers: req.answers,
        marked_ids: req.marked_ids,
        case_studies: pkg.case_studies,
    };
    let snapshot_json = serde_json::to_string(&snapshot).ok();
    let hist_row = db::insert_history(&state.pool, rec.id, uid, &report, snapshot_json)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if let Some(sid) = req.saved_session_id {
        let _ = db::delete_session(&state.pool, sid).await;
    }

    Ok(Json(FinishExamResponse {
        history_id: hist_row.id,
        snapshot,
    }))
}

async fn get_history_list(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<HistoryRow>>> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let is_admin = is_admin_token_valid(&state, &headers).await;
    if opts.require_password_view_history
        && opts.use_admin_password
        && !is_admin_authorized(&state, &headers, &opts).await
    {
        return Err(err_resp(StatusCode::FORBIDDEN, "Administrator password required to view history"));
    }
    let user = current_user(&state, &headers).await;
    if opts.require_user_login && user.is_none() && !is_admin {
        return Err(err_resp(StatusCode::FORBIDDEN, "Vui lòng đăng nhập để xem lịch sử thi"));
    }

    let rows = db::list_history_for(&state.pool, user.as_ref().map(|u| u.id), is_admin)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(rows))
}

async fn get_history_detail(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Json<HistoryRow>> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let is_admin = is_admin_token_valid(&state, &headers).await;
    if opts.require_password_view_history
        && opts.use_admin_password
        && !is_admin_authorized(&state, &headers, &opts).await
    {
        return Err(err_resp(StatusCode::FORBIDDEN, "Administrator password required"));
    }
    let user = current_user(&state, &headers).await;
    let row = db::get_history(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "History record not found"))?;
    if !is_admin && row.user_id != user.as_ref().map(|u| u.id) {
        return Err(err_resp(StatusCode::FORBIDDEN, "Access denied to this history record"));
    }
    Ok(Json(row))
}

async fn clear_all_history(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let is_admin = is_admin_token_valid(&state, &headers).await;
    if opts.disable_delete_history && !is_admin_authorized(&state, &headers, &opts).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Clearing score history is disabled by administrator"));
    }
    let user = current_user(&state, &headers).await;
    db::clear_history_for(&state.pool, user.as_ref().map(|u| u.id), is_admin)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ExportQuery {
    format: Option<String>,
}

async fn export_history_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<ExportQuery>,
) -> ApiResult<Response> {
    let is_admin = is_admin_token_valid(&state, &headers).await;
    let user = current_user(&state, &headers).await;
    let records = db::get_history_export_records_for(&state.pool, user.as_ref().map(|u| u.id), is_admin)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let fmt = q.format.as_deref().unwrap_or("csv").to_ascii_lowercase();
    let (content_type, ext, body) = match fmt.as_str() {
        "xml" => ("application/xml; charset=utf-8", "xml", export_history_xml(&records)),
        "json" => (
            "application/json; charset=utf-8",
            "json",
            serde_json::to_string_pretty(&records).unwrap_or_else(|_| "[]".into()),
        ),
        _ => ("text/csv; charset=utf-8", "csv", export_history_csv(&records)),
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"vce_history.{ext}\""),
        )
        .body(Body::from(body))
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn export_history_rtf(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Response> {
    let is_admin = is_admin_token_valid(&state, &headers).await;
    let user = current_user(&state, &headers).await;
    let row = db::get_history(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "History record not found"))?;
    if !is_admin && row.user_id != user.as_ref().map(|u| u.id) {
        return Err(err_resp(StatusCode::FORBIDDEN, "Access denied to this history record"));
    }
    let snap_str = row
        .full_snapshot_json
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "No snapshot saved for this record"))?;
    let snap: HistorySnapshot = serde_json::from_str(&snap_str)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let rtf = export_score_report_rtf(&snap.report);

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/rtf")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"Score_Report_{id}.rtf\""),
        )
        .body(Body::from(rtf))
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn get_app_settings(State(state): State<Arc<AppState>>) -> ApiResult<Json<AppOptions>> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(opts))
}

#[derive(Deserialize)]
struct UpdateSettingsRequest {
    options: AppOptions,
    new_admin_password: Option<String>,
}

async fn update_app_settings(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<UpdateSettingsRequest>,
) -> ApiResult<Json<AppOptions>> {
    if !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Administrator authentication required"));
    }

    let hash_update = if req.options.use_admin_password {
        if let Some(pw) = req.new_admin_password.filter(|s| !s.is_empty()) {
            let h = hash_password(&pw)
                .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            Some(Some(h))
        } else {
            None
        }
    } else {
        Some(None)
    };

    db::update_settings(&state.pool, &req.options, hash_update)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(req.options))
}

#[derive(Deserialize)]
struct UnlockRequest {
    password: String,
}

async fn unlock_admin(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UnlockRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let (_opts, hash_opt) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let Some(hash) = hash_opt else {
        return Err(err_resp(
            StatusCode::FORBIDDEN,
            "Administrator password is not configured (set ADMIN_PASSWORD env var)",
        ));
    };
    if !verify_password(&req.password, &hash) {
        return Err(err_resp(StatusCode::UNAUTHORIZED, "Invalid administrator password"));
    }
    let token = state.admin_tokens.issue().await;
    Ok(Json(serde_json::json!({ "token": token })))
}

async fn lock_admin(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> StatusCode {
    if let Some(tok) = extract_admin_token(&headers) {
        state.admin_tokens.revoke(&tok).await;
    }
    StatusCode::NO_CONTENT
}

async fn admin_status(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> ApiResult<Json<serde_json::Value>> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let user = current_user(&state, &headers).await;
    let authorized = is_admin_token_valid(&state, &headers).await;
    Ok(Json(serde_json::json!({
        "protected": opts.use_admin_password,
        "authorized": authorized,
        "google_enabled": state.oauth_config.is_enabled(),
        "user": user,
        "oauth_denied": !authorized && user.is_some(),
    })))
}

async fn issue_user_session_cookie(state: &AppState, user_id: i64) -> Result<String, String> {
    let raw = generate_random_token(32);
    let hash = hash_session_token(&raw);
    db::create_user_session(&state.pool, &hash, user_id, state.oauth_config.session_ttl_days)
        .await
        .map_err(|e| e.to_string())?;
    Ok(build_session_cookie(
        &raw,
        state.oauth_config.session_ttl_days * 86400,
        state.oauth_config.is_https(),
    ))
}

async fn auth_me(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> ApiResult<Json<serde_json::Value>> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let user = current_user(&state, &headers).await;
    let admin_authorized = is_admin_token_valid(&state, &headers).await;
    Ok(Json(serde_json::json!({
        "authenticated": user.is_some(),
        "user": user,
        "admin_authorized": admin_authorized,
        "google_enabled": state.oauth_config.is_enabled(),
        "allow_local_user_login": opts.allow_local_user_login,
        "require_user_login": opts.require_user_login,
    })))
}

#[derive(Deserialize)]
struct GoogleLoginQuery {
    next: Option<String>,
}

fn sanitize_next_path(next: Option<&str>) -> String {
    match next.map(str::trim) {
        Some("/admexam") | Some("/admexam/") => "/admexam".into(),
        _ => "/".into(),
    }
}

async fn google_login(
    State(state): State<Arc<AppState>>,
    Query(q): Query<GoogleLoginQuery>,
) -> Response {
    let redirect_to = sanitize_next_path(q.next.as_deref());
    if !state.oauth_config.is_enabled() {
        return Redirect::to(&format!("{redirect_to}?auth_error=google_not_configured")).into_response();
    }
    let (verifier, challenge) = generate_pkce_pair();
    let oauth_state = state.oauth_states.create(verifier, redirect_to.clone()).await;
    let redirect_uri = state.oauth_config.redirect_uri();

    let url = reqwest::Url::parse_with_params(
        "https://accounts.google.com/o/oauth2/v2/auth",
        &[
            ("client_id", state.oauth_config.client_id.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("response_type", "code"),
            ("scope", "openid email profile"),
            ("state", oauth_state.as_str()),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("prompt", "select_account"),
        ],
    );

    match url {
        Ok(u) => Redirect::to(u.as_str()).into_response(),
        Err(_) => Redirect::to(&format!("{redirect_to}?auth_error=oauth_url_error")).into_response(),
    }
}

#[derive(Deserialize)]
struct GoogleCallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct GoogleTokenResponse {
    access_token: String,
}

#[derive(Deserialize)]
struct GoogleUserInfo {
    sub: String,
    email: Option<String>,
    email_verified: Option<bool>,
    name: Option<String>,
    picture: Option<String>,
}

async fn google_callback(
    State(state): State<Arc<AppState>>,
    Query(q): Query<GoogleCallbackQuery>,
) -> Response {
    if !state.oauth_config.is_enabled() {
        return Redirect::to("/?auth_error=google_not_configured").into_response();
    }
    if q.error.is_some() {
        return Redirect::to("/?auth_error=oauth_cancelled").into_response();
    }
    let (Some(code), Some(state_tok)) = (q.code, q.state) else {
        return Redirect::to("/?auth_error=oauth_missing_params").into_response();
    };
    let Some(pending) = state.oauth_states.take(&state_tok).await else {
        return Redirect::to("/?auth_error=oauth_invalid_state").into_response();
    };
    let next_path = pending.redirect_to.as_str();

    let redirect_uri = state.oauth_config.redirect_uri();
    let token_res = state
        .http_client
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", state.oauth_config.client_id.as_str()),
            ("client_secret", state.oauth_config.client_secret.as_str()),
            ("code", code.as_str()),
            ("code_verifier", pending.pkce_verifier.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await;

    let token_body: GoogleTokenResponse = match token_res {
        Ok(resp) if resp.status().is_success() => match resp.json().await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("Google token JSON parse failed: {e}");
                return Redirect::to(&format!("{next_path}?auth_error=oauth_token_failed")).into_response();
            }
        },
        Ok(resp) => {
            tracing::warn!("Google token exchange failed with status {}", resp.status());
            return Redirect::to(&format!("{next_path}?auth_error=oauth_token_failed")).into_response();
        }
        Err(e) => {
            tracing::warn!("Google token request error: {e}");
            return Redirect::to(&format!("{next_path}?auth_error=oauth_unreachable")).into_response();
        }
    };

    let info_res = state
        .http_client
        .get("https://openidconnect.googleapis.com/v1/userinfo")
        .bearer_auth(&token_body.access_token)
        .send()
        .await;

    let userinfo: GoogleUserInfo = match info_res {
        Ok(resp) if resp.status().is_success() => match resp.json().await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("Google userinfo parse failed: {e}");
                return Redirect::to(&format!("{next_path}?auth_error=oauth_userinfo_failed")).into_response();
            }
        },
        Ok(resp) => {
            tracing::warn!("Google userinfo status {}", resp.status());
            return Redirect::to(&format!("{next_path}?auth_error=oauth_userinfo_failed")).into_response();
        }
        Err(e) => {
            tracing::warn!("Google userinfo network error: {e}");
            return Redirect::to(&format!("{next_path}?auth_error=oauth_unreachable")).into_response();
        }
    };

    let Some(email) = userinfo.email.filter(|e| !e.trim().is_empty()) else {
        return Redirect::to(&format!("{next_path}?auth_error=email_missing")).into_response();
    };
    if !userinfo.email_verified.unwrap_or(false) {
        return Redirect::to(&format!("{next_path}?auth_error=email_not_verified")).into_response();
    }

    let mut user = match db::upsert_google_user(
        &state.pool,
        &userinfo.sub,
        &email,
        userinfo.name.as_deref().unwrap_or(""),
        userinfo.picture.as_deref(),
    )
    .await
    {
        Ok(u) => u,
        Err(e) => {
            tracing::error!("Failed to upsert Google user: {e}");
            return Redirect::to(&format!("{next_path}?auth_error=db_error")).into_response();
        }
    };

    if state.oauth_config.is_admin_email(&user.email) && user.role != "admin" {
        if let Ok(Some(updated)) = db::update_user_admin(&state.pool, user.id, Some("admin"), None, None).await {
            user = updated;
        }
    }

    if !user.is_active {
        return Redirect::to(&format!("{next_path}?auth_error=account_suspended")).into_response();
    }

    let cookie = match issue_user_session_cookie(&state, user.id).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("Failed to create user session: {e}");
            return Redirect::to(&format!("{next_path}?auth_error=session_error")).into_response();
        }
    };

    Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, next_path)
        .header(header::SET_COOKIE, cookie)
        .body(Body::empty())
        .unwrap_or_else(|_| Redirect::to(next_path).into_response())
}

#[derive(Deserialize)]
struct LocalLoginBody {
    email: String,
    password: String,
}

async fn local_login(
    State(state): State<Arc<AppState>>,
    Json(body): Json<LocalLoginBody>,
) -> ApiResult<Response> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !opts.allow_local_user_login {
        return Err(err_resp(StatusCode::FORBIDDEN, "Local user login is disabled by administrator"));
    }
    let user = db::get_user_by_email(&state.pool, &body.email)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::UNAUTHORIZED, "Email hoặc mật khẩu không đúng"))?;

    let Some(ref hash) = user.password_hash else {
        return Err(err_resp(
            StatusCode::UNAUTHORIZED,
            "Tài khoản này đăng nhập bằng Google",
        ));
    };
    if !verify_password(&body.password, hash) {
        return Err(err_resp(StatusCode::UNAUTHORIZED, "Email hoặc mật khẩu không đúng"));
    }
    if !user.is_active {
        return Err(err_resp(StatusCode::FORBIDDEN, "Tài khoản đã bị khóa bởi quản trị viên"));
    }
    let _ = db::touch_user_login(&state.pool, user.id).await;
    let cookie = issue_user_session_cookie(&state, user.id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let body_json = serde_json::to_string(&serde_json::json!({ "user": user }))
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::SET_COOKIE, cookie)
        .body(Body::from(body_json))
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

#[derive(Deserialize)]
struct LocalRegisterBody {
    email: String,
    display_name: String,
    password: String,
}

async fn local_register(
    State(state): State<Arc<AppState>>,
    Json(body): Json<LocalRegisterBody>,
) -> ApiResult<Response> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !opts.allow_local_user_login {
        return Err(err_resp(StatusCode::FORBIDDEN, "Local user registration is disabled by administrator"));
    }
    let email = body.email.trim().to_lowercase();
    if !email.contains('@') || email.len() < 5 {
        return Err(err_resp(StatusCode::BAD_REQUEST, "Email không hợp lệ"));
    }
    if body.password.len() < 6 {
        return Err(err_resp(StatusCode::BAD_REQUEST, "Mật khẩu phải tối thiểu 6 ký tự"));
    }
    if db::get_user_by_email(&state.pool, &email)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .is_some()
    {
        return Err(err_resp(StatusCode::CONFLICT, "Email này đã được đăng ký"));
    }
    let pw_hash = hash_password(&body.password)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let user = db::create_local_user(&state.pool, &email, &body.display_name, &pw_hash, "user")
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let cookie = issue_user_session_cookie(&state, user.id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let body_json = serde_json::to_string(&serde_json::json!({ "user": user }))
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Response::builder()
        .status(StatusCode::CREATED)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::SET_COOKIE, cookie)
        .body(Body::from(body_json))
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn user_logout(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if let Some(raw) = extract_cookie(&headers, USER_SESSION_COOKIE) {
        let _ = db::delete_user_session(&state.pool, &hash_session_token(&raw)).await;
    }
    let clear = build_clear_session_cookie(state.oauth_config.is_https());
    Response::builder()
        .status(StatusCode::NO_CONTENT)
        .header(header::SET_COOKIE, clear)
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::NO_CONTENT.into_response())
}

async fn admin_list_users(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<UserRecord>>> {
    if !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Administrator authentication required"));
    }
    let users = db::list_users(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(users))
}

#[derive(Deserialize)]
struct AdminCreateUserBody {
    email: String,
    display_name: String,
    password: String,
    #[serde(default)]
    role: Option<String>,
}

async fn admin_create_user(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<AdminCreateUserBody>,
) -> ApiResult<Json<UserRecord>> {
    if !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Administrator authentication required"));
    }
    let email = body.email.trim().to_lowercase();
    if !email.contains('@') {
        return Err(err_resp(StatusCode::BAD_REQUEST, "Email không hợp lệ"));
    }
    if body.password.len() < 6 {
        return Err(err_resp(StatusCode::BAD_REQUEST, "Mật khẩu tối thiểu 6 ký tự"));
    }
    let role = match body.role.as_deref().unwrap_or("user") {
        "vip" => "vip",
        "admin" => "admin",
        _ => "user",
    };
    let pw_hash = hash_password(&body.password)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let user = db::create_local_user(&state.pool, &email, &body.display_name, &pw_hash, role)
        .await
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(user))
}

#[derive(Deserialize)]
struct AdminUpdateUserBody {
    role: Option<String>,
    is_active: Option<bool>,
    password: Option<String>,
}

async fn admin_update_user(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<AdminUpdateUserBody>,
) -> ApiResult<Json<UserRecord>> {
    if !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Administrator authentication required"));
    }
    let role_opt = match body.role.as_deref() {
        Some("user") => Some("user"),
        Some("vip") => Some("vip"),
        Some("admin") => Some("admin"),
        Some(_) => return Err(err_resp(StatusCode::BAD_REQUEST, "Invalid role")),
        None => None,
    };
    let pw_hash = match body.password.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(pw) => Some(hash_password(pw).map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?),
        None => None,
    };
    let user = db::update_user_admin(&state.pool, id, role_opt, body.is_active, pw_hash.as_deref())
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "User not found"))?;
    Ok(Json(user))
}

async fn serve_index() -> impl IntoResponse {
    serve_asset_file("index.html").await
}

async fn serve_admin() -> impl IntoResponse {
    serve_asset_file("admin.html").await
}

async fn serve_static(Path(path): Path<String>) -> impl IntoResponse {
    let clean = path.trim_start_matches('/');
    if clean.is_empty() {
        return serve_asset_file("index.html").await;
    }
    serve_asset_file(clean).await
}

async fn serve_asset_file(path: &str) -> Response {
    let clean = path.trim_start_matches('/');
    let safe_rel = if clean.is_empty() || clean.contains("..") || clean.contains('\\') {
        "index.html"
    } else {
        clean
    };

    if let Ok(dir) = std::env::var("STATIC_DIR") {
        let base = std::path::Path::new(&dir);
        let candidate = base.join(safe_rel);
        let target = if candidate.is_file() {
            Some(candidate)
        } else {
            let fallback = base.join("index.html");
            fallback.is_file().then_some(fallback)
        };
        if let Some(fs_path) = target {
            if let Ok(bytes) = tokio::fs::read(&fs_path).await {
                let mime = mime_guess::from_path(&fs_path).first_or_octet_stream();
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, mime.as_ref())
                    .header(header::CACHE_CONTROL, "no-store, must-revalidate")
                    .body(Body::from(bytes))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
        }
    }

    let asset = StaticAssets::get(safe_rel).or_else(|| StaticAssets::get("index.html"));
    match asset {
        Some(file) => {
            let mime = mime_guess::from_path(safe_rel).first_or_octet_stream();
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime.as_ref())
                .header(header::CACHE_CONTROL, "no-store, must-revalidate")
                .body(Body::from(file.data.into_owned()))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
