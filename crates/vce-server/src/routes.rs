use crate::auth::{extract_admin_token, hash_password, verify_password, AdminTokenStore};
use crate::db::{
    self, AppOptions, ExamRecord, HistoryRow, SavedSessionRow, SessionState,
};
use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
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

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub exams_dir: PathBuf,
    pub admin_tokens: AdminTokenStore,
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
    state.admin_tokens.is_valid(token.as_deref()).await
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

async fn get_exams(State(state): State<Arc<AppState>>, headers: HeaderMap) -> ApiResult<Json<Vec<ExamRecord>>> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let is_admin = is_admin_token_valid(&state, &headers).await;
    let mut exams = db::list_exams(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !is_admin {
        exams.retain(|e| e.enabled);
    }
    if opts.hide_filename_column && !is_admin {
        for e in &mut exams {
            e.file_path = "[hidden]".into();
        }
    }
    Ok(Json(exams))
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
    let mut rec = db::get_exam(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    if !rec.enabled && !is_admin {
        return Err(err_resp(StatusCode::FORBIDDEN, "This exam is currently disabled by administrator"));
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
    if opts.require_password_start_exam && opts.use_admin_password && !admin {
        return Err(err_resp(StatusCode::FORBIDDEN, "Administrator password required to start exam"));
    }

    let rec = db::get_exam(&state.pool, req.exam_id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    if !rec.enabled && !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "This exam is currently disabled by administrator"));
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

    let candidate_name = if launch.candidate_name.trim().is_empty() {
        opts.default_candidate_name.clone()
    } else {
        launch.candidate_name.trim().to_string()
    };

    let selected = if let Some(ref ids) = req.retake_question_ids {
        let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
        pkg.questions
            .iter()
            .filter(|q| wanted.contains(q.id.as_str()))
            .cloned()
            .collect()
    } else {
        let wrong_counts = db::get_wrong_counts(&state.pool, &candidate_name, &rec.exam_hash)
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

    let rec = db::get_exam(&state.pool, req.exam_id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    if !rec.enabled && !is_admin_token_valid(&state, &headers).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "This exam is currently disabled by administrator"));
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
    Json(req): Json<SaveSessionRequest>,
) -> ApiResult<Json<SavedSessionRow>> {
    let rec = db::get_exam(&state.pool, req.state.exam_id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Exam not found"))?;
    let row = db::save_session(&state.pool, req.session_id, &rec.title, &req.state)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(row))
}

async fn get_sessions(State(state): State<Arc<AppState>>) -> ApiResult<Json<Vec<SavedSessionRow>>> {
    let rows = db::list_sessions(&state.pool)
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
    Path(id): Path<i64>,
) -> ApiResult<Json<ResumeSessionResponse>> {
    let row = db::get_session(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Saved session not found"))?;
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
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    db::delete_session(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn clear_all_sessions(State(state): State<Arc<AppState>>) -> ApiResult<StatusCode> {
    db::clear_sessions(&state.pool)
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
    Json(req): Json<FinishExamRequest>,
) -> ApiResult<Json<FinishExamResponse>> {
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
    db::record_incorrect_questions(&state.pool, &req.candidate_name, &rec.exam_hash, &wrong_ids)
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
    let hist_row = db::insert_history(&state.pool, rec.id, &report, snapshot_json)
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
    if opts.require_password_view_history
        && opts.use_admin_password
        && !is_admin_authorized(&state, &headers, &opts).await
    {
        return Err(err_resp(StatusCode::FORBIDDEN, "Administrator password required to view history"));
    }

    let rows = db::list_history(&state.pool)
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
    if opts.require_password_view_history
        && opts.use_admin_password
        && !is_admin_authorized(&state, &headers, &opts).await
    {
        return Err(err_resp(StatusCode::FORBIDDEN, "Administrator password required"));
    }
    let row = db::get_history(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "History record not found"))?;
    Ok(Json(row))
}

async fn clear_all_history(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let (opts, _) = db::get_settings(&state.pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if opts.disable_delete_history && !is_admin_authorized(&state, &headers, &opts).await {
        return Err(err_resp(StatusCode::FORBIDDEN, "Clearing score history is disabled by administrator"));
    }
    db::clear_history(&state.pool)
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
    Query(q): Query<ExportQuery>,
) -> ApiResult<Response> {
    let records = db::get_history_export_records(&state.pool)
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
    Path(id): Path<i64>,
) -> ApiResult<Response> {
    let row = db::get_history(&state.pool, id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "History record not found"))?;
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
    let authorized = is_admin_token_valid(&state, &headers).await;
    Ok(Json(serde_json::json!({
        "protected": opts.use_admin_password,
        "authorized": authorized
    })))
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
