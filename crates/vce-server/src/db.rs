use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{sqlite::SqliteConnectOptions, FromRow, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use vce_core::export::HistoryExportRecord;
use vce_core::model::{ExamPackage, Question, ScoreReport, UserAnswer};

fn serialize_is_some<S: serde::Serializer>(
    val: &Option<String>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_bool(val.is_some())
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ExamRecord {
    pub id: i64,
    pub title: String,
    pub exam_number: String,
    pub file_path: String,
    pub exam_hash: String,
    pub exam_type: String,
    pub passing_score: i64,
    pub time_limit_minutes: i64,
    pub sections_count: i64,
    pub questions_count: i64,
    pub loaded_by_scan: i64,
    pub enabled: bool,
    pub access_mode: String,
    #[serde(skip_deserializing, rename = "has_password", serialize_with = "serialize_is_some")]
    pub exam_password_hash: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct UserRecord {
    pub id: i64,
    pub email: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    #[serde(skip_serializing)]
    pub password_hash: Option<String>,
    #[serde(skip_serializing)]
    pub google_sub: Option<String>,
    pub auth_provider: String,
    pub role: String,
    pub is_active: bool,
    pub created_at: String,
    pub last_login_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SavedSessionRow {
    pub id: i64,
    pub exam_id: i64,
    pub user_id: Option<i64>,
    pub exam_title: String,
    pub candidate_name: String,
    pub percent_complete: i64,
    pub elapsed_sec: i64,
    pub current_index: i64,
    pub training_mode: i64,
    pub state_json: String,
    pub updated_at: String,
}

/// Full serialized runtime state of an active or paused/saved exam session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionState {
    pub exam_id: i64,
    #[serde(default)]
    pub user_id: Option<i64>,
    pub exam_hash: String,
    pub candidate_name: String,
    pub training_mode: bool,
    pub timer_on: bool,
    pub time_limit_sec: u64,
    pub elapsed_sec: u64,
    pub current_index: usize,
    pub questions: Vec<Question>,
    pub answers: HashMap<String, UserAnswer>,
    pub marked_ids: HashSet<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct HistoryRow {
    pub id: i64,
    pub exam_id: Option<i64>,
    pub user_id: Option<i64>,
    pub exam_name: String,
    pub exam_number: String,
    pub candidate_name: String,
    pub exam_datetime: String,
    pub elapsed_sec: i64,
    pub passing_score: i64,
    pub candidate_score: i64,
    pub grade_passed: i64,
    pub not_finished: i64,
    pub sections_json: String,
    pub full_snapshot_json: Option<String>,
    pub incorrect_count: i64,
    pub marked_count: i64,
    pub incomplete_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppOptions {
    pub randomize_questions: bool,
    pub randomize_choices: bool,
    pub enable_previous_and_review: bool,
    pub enable_show_answer: bool,
    pub enable_pause: bool,
    pub enable_view_answers: bool,
    pub enable_calculator: bool,
    pub font_size_px: u32,
    pub color_scheme: String,
    pub language: String,
    pub custom_translations: HashMap<String, HashMap<String, String>>,
    // Administrative / Classroom restrictions matching VCEPlayer Options -> Administrative tab
    pub hide_filename_column: bool,
    pub hide_real_exam_and_question_number: bool,
    pub disable_delete_history: bool,
    pub disable_edit_exam_list: bool,
    pub disable_select_exam_mode: bool,
    pub disable_timer_override: bool,
    pub disable_view_properties: bool,
    pub disable_print_report: bool,
    pub scan_folder_on_startup: bool,
    pub reset_candidate_name_each_exam: bool,
    pub default_candidate_name: String,
    // Password & User Login flags
    pub use_admin_password: bool,
    pub require_password_start_exam: bool,
    pub require_password_view_history: bool,
    #[serde(default = "default_true")]
    pub require_user_login: bool,
    #[serde(default = "default_true")]
    pub allow_local_user_login: bool,
}

impl Default for AppOptions {
    fn default() -> Self {
        Self {
            randomize_questions: false,
            randomize_choices: false,
            enable_previous_and_review: true,
            enable_show_answer: true,
            enable_pause: true,
            enable_view_answers: true,
            enable_calculator: true,
            font_size_px: 16,
            color_scheme: "classic".into(),
            language: "vi".into(),
            custom_translations: HashMap::new(),
            hide_filename_column: false,
            hide_real_exam_and_question_number: false,
            disable_delete_history: false,
            disable_edit_exam_list: true,
            disable_select_exam_mode: false,
            disable_timer_override: false,
            disable_view_properties: false,
            disable_print_report: false,
            scan_folder_on_startup: true,
            reset_candidate_name_each_exam: false,
            default_candidate_name: "Candidate".into(),
            use_admin_password: true,
            require_password_start_exam: false,
            require_password_view_history: false,
            require_user_login: true,
            allow_local_user_login: true,
        }
    }
}

/// Initializes SQLite connection pool with WAL mode and runs schema migrations.
pub async fn init_pool(database_url: &str) -> Result<SqlitePool, sqlx::Error> {
    let opts = SqliteConnectOptions::from_str(database_url)?
        .create_if_missing(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        .foreign_keys(true);
    let pool = SqlitePool::connect_with(opts).await?;
    run_migrations(&pool).await?;
    Ok(pool)
}

async fn ensure_column(
    pool: &SqlitePool,
    table: &str,
    col: &str,
    alter_sql: &str,
) -> Result<(), sqlx::Error> {
    let cols: Vec<(i64, String, String, i64, Option<String>, i64)> =
        sqlx::query_as(&format!("PRAGMA table_info({table})"))
            .fetch_all(pool)
            .await?;
    if !cols.iter().any(|c| c.1 == col) {
        sqlx::query(alter_sql).execute(pool).await?;
    }
    Ok(())
}

async fn run_migrations(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS users (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            email TEXT NOT NULL UNIQUE,
            display_name TEXT NOT NULL,
            avatar_url TEXT,
            password_hash TEXT,
            google_sub TEXT UNIQUE,
            auth_provider TEXT NOT NULL DEFAULT 'google',
            role TEXT NOT NULL DEFAULT 'user',
            is_active INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL,
            last_login_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS user_sessions (
            token_hash TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL,
            expires_at TEXT NOT NULL,
            created_at TEXT NOT NULL,
            FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS exams (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL,
            exam_number TEXT NOT NULL,
            file_path TEXT NOT NULL UNIQUE,
            exam_hash TEXT NOT NULL,
            exam_type TEXT NOT NULL,
            passing_score INTEGER NOT NULL,
            time_limit_minutes INTEGER NOT NULL,
            sections_count INTEGER NOT NULL,
            questions_count INTEGER NOT NULL,
            loaded_by_scan INTEGER NOT NULL DEFAULT 0,
            enabled INTEGER NOT NULL DEFAULT 1,
            access_mode TEXT NOT NULL DEFAULT 'login_required',
            exam_password_hash TEXT,
            created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS exam_sessions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            exam_id INTEGER NOT NULL,
            user_id INTEGER,
            exam_title TEXT NOT NULL,
            candidate_name TEXT NOT NULL,
            percent_complete INTEGER NOT NULL,
            elapsed_sec INTEGER NOT NULL,
            current_index INTEGER NOT NULL,
            training_mode INTEGER NOT NULL DEFAULT 0,
            state_json TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (exam_id) REFERENCES exams(id) ON DELETE CASCADE,
            FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS exam_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            exam_id INTEGER,
            user_id INTEGER,
            exam_name TEXT NOT NULL,
            exam_number TEXT NOT NULL,
            candidate_name TEXT NOT NULL,
            exam_datetime TEXT NOT NULL,
            elapsed_sec INTEGER NOT NULL,
            passing_score INTEGER NOT NULL,
            candidate_score INTEGER NOT NULL,
            grade_passed INTEGER NOT NULL,
            not_finished INTEGER NOT NULL DEFAULT 0,
            sections_json TEXT NOT NULL,
            full_snapshot_json TEXT,
            incorrect_count INTEGER NOT NULL DEFAULT 0,
            marked_count INTEGER NOT NULL DEFAULT 0,
            incomplete_count INTEGER NOT NULL DEFAULT 0,
            FOREIGN KEY (exam_id) REFERENCES exams(id) ON DELETE SET NULL,
            FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE SET NULL
        );

        CREATE TABLE IF NOT EXISTS incorrect_questions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            candidate_name TEXT NOT NULL,
            exam_hash TEXT NOT NULL,
            question_id TEXT NOT NULL,
            wrong_count INTEGER NOT NULL DEFAULT 1,
            UNIQUE(candidate_name, exam_hash, question_id)
        );

        CREATE TABLE IF NOT EXISTS user_incorrect_questions (
            user_id INTEGER NOT NULL,
            exam_hash TEXT NOT NULL,
            question_id TEXT NOT NULL,
            wrong_count INTEGER NOT NULL DEFAULT 1,
            PRIMARY KEY (user_id, exam_hash, question_id),
            FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS app_settings (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            options_json TEXT NOT NULL,
            admin_password_hash TEXT,
            updated_at TEXT NOT NULL
        );
        "#,
    )
    .execute(pool)
    .await?;

    ensure_column(pool, "exams", "enabled", "ALTER TABLE exams ADD COLUMN enabled INTEGER NOT NULL DEFAULT 1").await?;
    ensure_column(pool, "exams", "access_mode", "ALTER TABLE exams ADD COLUMN access_mode TEXT NOT NULL DEFAULT 'login_required'").await?;
    ensure_column(pool, "exams", "exam_password_hash", "ALTER TABLE exams ADD COLUMN exam_password_hash TEXT").await?;
    ensure_column(pool, "exam_sessions", "user_id", "ALTER TABLE exam_sessions ADD COLUMN user_id INTEGER REFERENCES users(id) ON DELETE CASCADE").await?;
    ensure_column(pool, "exam_history", "user_id", "ALTER TABLE exam_history ADD COLUMN user_id INTEGER REFERENCES users(id) ON DELETE SET NULL").await?;

    let existing: Option<(i64,)> = sqlx::query_as("SELECT id FROM app_settings WHERE id = 1")
        .fetch_optional(pool)
        .await?;
    if existing.is_none() {
        let default_json = serde_json::to_string(&AppOptions::default()).unwrap_or_default();
        sqlx::query(
            "INSERT INTO app_settings (id, options_json, admin_password_hash, updated_at) VALUES (1, ?, NULL, ?)",
        )
        .bind(default_json)
        .bind(Utc::now().to_rfc3339())
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub async fn upsert_exam(
    pool: &SqlitePool,
    pkg: &ExamPackage,
    file_path: &str,
    exam_hash: &str,
    loaded_by_scan: bool,
) -> Result<ExamRecord, sqlx::Error> {
    let now = Utc::now().to_rfc3339();
    let exam_type = match pkg.exam_type {
        vce_core::model::ExamType::Standard => "standard",
        vce_core::model::ExamType::CaseStudy => "case_study",
    };

    sqlx::query(
        r#"
        INSERT INTO exams (
            title, exam_number, file_path, exam_hash, exam_type,
            passing_score, time_limit_minutes, sections_count, questions_count,
            loaded_by_scan, enabled, created_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?)
        ON CONFLICT(file_path) DO UPDATE SET
            title = excluded.title,
            exam_number = excluded.exam_number,
            exam_hash = excluded.exam_hash,
            exam_type = excluded.exam_type,
            passing_score = excluded.passing_score,
            time_limit_minutes = excluded.time_limit_minutes,
            sections_count = excluded.sections_count,
            questions_count = excluded.questions_count
        "#,
    )
    .bind(&pkg.title)
    .bind(&pkg.exam_number)
    .bind(file_path)
    .bind(exam_hash)
    .bind(exam_type)
    .bind(i64::from(pkg.passing_score))
    .bind(i64::from(pkg.time_limit_minutes))
    .bind(pkg.sections.len() as i64)
    .bind(pkg.questions.len() as i64)
    .bind(if loaded_by_scan { 1_i64 } else { 0_i64 })
    .bind(&now)
    .execute(pool)
    .await?;

    sqlx::query_as::<_, ExamRecord>("SELECT * FROM exams WHERE file_path = ?")
        .bind(file_path)
        .fetch_one(pool)
        .await
}

pub async fn list_exams(pool: &SqlitePool) -> Result<Vec<ExamRecord>, sqlx::Error> {
    sqlx::query_as::<_, ExamRecord>("SELECT * FROM exams ORDER BY id DESC")
        .fetch_all(pool)
        .await
}

pub async fn get_exam(pool: &SqlitePool, id: i64) -> Result<Option<ExamRecord>, sqlx::Error> {
    sqlx::query_as::<_, ExamRecord>("SELECT * FROM exams WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn update_exam_title(
    pool: &SqlitePool,
    id: i64,
    title: &str,
) -> Result<Option<ExamRecord>, sqlx::Error> {
    sqlx::query("UPDATE exams SET title = ? WHERE id = ?")
        .bind(title)
        .bind(id)
        .execute(pool)
        .await?;
    get_exam(pool, id).await
}

pub async fn set_exam_enabled(
    pool: &SqlitePool,
    id: i64,
    enabled: bool,
) -> Result<Option<ExamRecord>, sqlx::Error> {
    sqlx::query("UPDATE exams SET enabled = ? WHERE id = ?")
        .bind(if enabled { 1_i64 } else { 0_i64 })
        .bind(id)
        .execute(pool)
        .await?;
    get_exam(pool, id).await
}

pub async fn set_exam_password(
    pool: &SqlitePool,
    id: i64,
    password_hash: Option<&str>,
) -> Result<Option<ExamRecord>, sqlx::Error> {
    sqlx::query("UPDATE exams SET exam_password_hash = ? WHERE id = ?")
        .bind(password_hash)
        .bind(id)
        .execute(pool)
        .await?;
    get_exam(pool, id).await
}

pub async fn set_exam_access_mode(
    pool: &SqlitePool,
    id: i64,
    access_mode: &str,
) -> Result<Option<ExamRecord>, sqlx::Error> {
    sqlx::query("UPDATE exams SET access_mode = ? WHERE id = ?")
        .bind(access_mode)
        .bind(id)
        .execute(pool)
        .await?;
    get_exam(pool, id).await
}

pub async fn upsert_google_user(
    pool: &SqlitePool,
    google_sub: &str,
    email: &str,
    display_name: &str,
    avatar_url: Option<&str>,
) -> Result<UserRecord, sqlx::Error> {
    let now = Utc::now().to_rfc3339();
    let email_norm = email.trim().to_lowercase();
    let name_clean = if display_name.trim().is_empty() {
        email_norm.split('@').next().unwrap_or("User").to_string()
    } else {
        display_name.trim().to_string()
    };

    // Match by google_sub first, then by email (to link an existing local account).
    let existing_by_sub: Option<UserRecord> =
        sqlx::query_as("SELECT * FROM users WHERE google_sub = ?")
            .bind(google_sub)
            .fetch_optional(pool)
            .await?;
    if let Some(u) = existing_by_sub {
        sqlx::query(
            "UPDATE users SET email = ?, display_name = ?, avatar_url = COALESCE(?, avatar_url), last_login_at = ? WHERE id = ?",
        )
        .bind(&email_norm)
        .bind(&name_clean)
        .bind(avatar_url)
        .bind(&now)
        .bind(u.id)
        .execute(pool)
        .await?;
        return get_user_by_id(pool, u.id).await.map(|o| o.unwrap());
    }

    let existing_by_email: Option<UserRecord> =
        sqlx::query_as("SELECT * FROM users WHERE email = ?")
            .bind(&email_norm)
            .fetch_optional(pool)
            .await?;
    if let Some(u) = existing_by_email {
        let next_provider = if u.password_hash.is_some() {
            "both"
        } else {
            "google"
        };
        sqlx::query(
            "UPDATE users SET google_sub = ?, display_name = ?, avatar_url = COALESCE(?, avatar_url), auth_provider = ?, last_login_at = ? WHERE id = ?",
        )
        .bind(google_sub)
        .bind(&name_clean)
        .bind(avatar_url)
        .bind(next_provider)
        .bind(&now)
        .bind(u.id)
        .execute(pool)
        .await?;
        return get_user_by_id(pool, u.id).await.map(|o| o.unwrap());
    }

    let res = sqlx::query(
        r#"
        INSERT INTO users (
            email, display_name, avatar_url, password_hash, google_sub,
            auth_provider, role, is_active, created_at, last_login_at
        ) VALUES (?, ?, ?, NULL, ?, 'google', 'user', 1, ?, ?)
        "#,
    )
    .bind(&email_norm)
    .bind(&name_clean)
    .bind(avatar_url)
    .bind(google_sub)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    get_user_by_id(pool, res.last_insert_rowid())
        .await
        .map(|o| o.unwrap())
}

pub async fn create_local_user(
    pool: &SqlitePool,
    email: &str,
    display_name: &str,
    password_hash: &str,
    role: &str,
) -> Result<UserRecord, sqlx::Error> {
    let now = Utc::now().to_rfc3339();
    let email_norm = email.trim().to_lowercase();
    let name_clean = if display_name.trim().is_empty() {
        email_norm.split('@').next().unwrap_or("User").to_string()
    } else {
        display_name.trim().to_string()
    };
    let res = sqlx::query(
        r#"
        INSERT INTO users (
            email, display_name, avatar_url, password_hash, google_sub,
            auth_provider, role, is_active, created_at, last_login_at
        ) VALUES (?, ?, NULL, ?, NULL, 'local', ?, 1, ?, ?)
        "#,
    )
    .bind(&email_norm)
    .bind(&name_clean)
    .bind(password_hash)
    .bind(role)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    get_user_by_id(pool, res.last_insert_rowid())
        .await
        .map(|o| o.unwrap())
}

pub async fn get_user_by_email(
    pool: &SqlitePool,
    email: &str,
) -> Result<Option<UserRecord>, sqlx::Error> {
    sqlx::query_as::<_, UserRecord>("SELECT * FROM users WHERE email = ?")
        .bind(email.trim().to_lowercase())
        .fetch_optional(pool)
        .await
}

pub async fn get_user_by_id(
    pool: &SqlitePool,
    id: i64,
) -> Result<Option<UserRecord>, sqlx::Error> {
    sqlx::query_as::<_, UserRecord>("SELECT * FROM users WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn touch_user_login(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET last_login_at = ? WHERE id = ?")
        .bind(Utc::now().to_rfc3339())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_users(pool: &SqlitePool) -> Result<Vec<UserRecord>, sqlx::Error> {
    sqlx::query_as::<_, UserRecord>("SELECT * FROM users ORDER BY id DESC")
        .fetch_all(pool)
        .await
}

pub async fn update_user_admin(
    pool: &SqlitePool,
    id: i64,
    role: Option<&str>,
    is_active: Option<bool>,
    password_hash: Option<&str>,
) -> Result<Option<UserRecord>, sqlx::Error> {
    if let Some(r) = role {
        sqlx::query("UPDATE users SET role = ? WHERE id = ?")
            .bind(r)
            .bind(id)
            .execute(pool)
            .await?;
    }
    if let Some(active) = is_active {
        sqlx::query("UPDATE users SET is_active = ? WHERE id = ?")
            .bind(if active { 1_i64 } else { 0_i64 })
            .bind(id)
            .execute(pool)
            .await?;
    }
    if let Some(pw_hash) = password_hash {
        sqlx::query(
            "UPDATE users SET password_hash = ?, auth_provider = CASE WHEN google_sub IS NOT NULL THEN 'both' ELSE 'local' END WHERE id = ?",
        )
        .bind(pw_hash)
        .bind(id)
        .execute(pool)
        .await?;
    }
    get_user_by_id(pool, id).await
}

pub async fn create_user_session(
    pool: &SqlitePool,
    token_hash: &str,
    user_id: i64,
    ttl_days: i64,
) -> Result<(), sqlx::Error> {
    let now = Utc::now();
    let expires = now + chrono::Duration::days(ttl_days.max(1));
    // Opportunistically prune expired sessions.
    sqlx::query("DELETE FROM user_sessions WHERE expires_at <= ?")
        .bind(now.to_rfc3339())
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO user_sessions (token_hash, user_id, expires_at, created_at) VALUES (?, ?, ?, ?)",
    )
    .bind(token_hash)
    .bind(user_id)
    .bind(expires.to_rfc3339())
    .bind(now.to_rfc3339())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_user_by_session_hash(
    pool: &SqlitePool,
    token_hash: &str,
) -> Result<Option<UserRecord>, sqlx::Error> {
    let now = Utc::now().to_rfc3339();
    sqlx::query_as::<_, UserRecord>(
        r#"
        SELECT u.*
        FROM user_sessions s
        JOIN users u ON u.id = s.user_id
        WHERE s.token_hash = ? AND s.expires_at > ?
        "#,
    )
    .bind(token_hash)
    .bind(now)
    .fetch_optional(pool)
    .await
}

pub async fn delete_user_session(pool: &SqlitePool, token_hash: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM user_sessions WHERE token_hash = ?")
        .bind(token_hash)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_exam(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM exams WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn get_wrong_counts(
    pool: &SqlitePool,
    user_id: Option<i64>,
    candidate_name: &str,
    exam_hash: &str,
) -> Result<HashMap<String, u32>, sqlx::Error> {
    let rows: Vec<(String, i64)> = if let Some(uid) = user_id {
        sqlx::query_as(
            "SELECT question_id, wrong_count FROM user_incorrect_questions WHERE user_id = ? AND exam_hash = ?",
        )
        .bind(uid)
        .bind(exam_hash)
        .fetch_all(pool)
        .await?
    } else {
        sqlx::query_as(
            "SELECT question_id, wrong_count FROM incorrect_questions WHERE candidate_name = ? AND exam_hash = ?",
        )
        .bind(candidate_name)
        .bind(exam_hash)
        .fetch_all(pool)
        .await?
    };
    Ok(rows.into_iter().map(|(q, c)| (q, c as u32)).collect())
}

pub async fn record_incorrect_questions(
    pool: &SqlitePool,
    user_id: Option<i64>,
    candidate_name: &str,
    exam_hash: &str,
    question_ids: &[String],
) -> Result<(), sqlx::Error> {
    for qid in question_ids {
        if let Some(uid) = user_id {
            sqlx::query(
                r#"
                INSERT INTO user_incorrect_questions (user_id, exam_hash, question_id, wrong_count)
                VALUES (?, ?, ?, 1)
                ON CONFLICT(user_id, exam_hash, question_id)
                DO UPDATE SET wrong_count = wrong_count + 1
                "#,
            )
            .bind(uid)
            .bind(exam_hash)
            .bind(qid)
            .execute(pool)
            .await?;
        } else {
            sqlx::query(
                r#"
                INSERT INTO incorrect_questions (candidate_name, exam_hash, question_id, wrong_count)
                VALUES (?, ?, ?, 1)
                ON CONFLICT(candidate_name, exam_hash, question_id)
                DO UPDATE SET wrong_count = wrong_count + 1
                "#,
            )
            .bind(candidate_name)
            .bind(exam_hash)
            .bind(qid)
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

pub async fn save_session(
    pool: &SqlitePool,
    session_id: Option<i64>,
    exam_title: &str,
    user_id: Option<i64>,
    state: &SessionState,
) -> Result<SavedSessionRow, sqlx::Error> {
    let total = state.questions.len().max(1);
    let answered = state
        .questions
        .iter()
        .filter(|q| !vce_core::scorer::is_answer_incomplete(state.answers.get(&q.id)))
        .count();
    let pct = ((answered * 100) / total) as i64;
    let state_json = serde_json::to_string(state).unwrap_or_default();
    let now = Utc::now().to_rfc3339();

    let id = if let Some(existing_id) = session_id {
        sqlx::query(
            r#"
            UPDATE exam_sessions
            SET exam_title = ?, user_id = COALESCE(?, user_id), candidate_name = ?, percent_complete = ?, elapsed_sec = ?,
                current_index = ?, training_mode = ?, state_json = ?, updated_at = ?
            WHERE id = ?
            "#,
        )
        .bind(exam_title)
        .bind(user_id)
        .bind(&state.candidate_name)
        .bind(pct)
        .bind(state.elapsed_sec as i64)
        .bind(state.current_index as i64)
        .bind(if state.training_mode { 1_i64 } else { 0_i64 })
        .bind(&state_json)
        .bind(&now)
        .bind(existing_id)
        .execute(pool)
        .await?;
        existing_id
    } else {
        let res = sqlx::query(
            r#"
            INSERT INTO exam_sessions (
                exam_id, user_id, exam_title, candidate_name, percent_complete, elapsed_sec,
                current_index, training_mode, state_json, updated_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(state.exam_id)
        .bind(user_id)
        .bind(exam_title)
        .bind(&state.candidate_name)
        .bind(pct)
        .bind(state.elapsed_sec as i64)
        .bind(state.current_index as i64)
        .bind(if state.training_mode { 1_i64 } else { 0_i64 })
        .bind(&state_json)
        .bind(&now)
        .execute(pool)
        .await?;
        res.last_insert_rowid()
    };

    sqlx::query_as::<_, SavedSessionRow>("SELECT * FROM exam_sessions WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
}

pub async fn list_sessions_for(
    pool: &SqlitePool,
    user_id: Option<i64>,
    is_admin: bool,
) -> Result<Vec<SavedSessionRow>, sqlx::Error> {
    if is_admin {
        sqlx::query_as::<_, SavedSessionRow>("SELECT * FROM exam_sessions ORDER BY id DESC")
            .fetch_all(pool)
            .await
    } else if let Some(uid) = user_id {
        sqlx::query_as::<_, SavedSessionRow>(
            "SELECT * FROM exam_sessions WHERE user_id = ? ORDER BY id DESC",
        )
        .bind(uid)
        .fetch_all(pool)
        .await
    } else {
        sqlx::query_as::<_, SavedSessionRow>(
            "SELECT * FROM exam_sessions WHERE user_id IS NULL ORDER BY id DESC",
        )
        .fetch_all(pool)
        .await
    }
}

pub async fn get_session(
    pool: &SqlitePool,
    id: i64,
) -> Result<Option<SavedSessionRow>, sqlx::Error> {
    sqlx::query_as::<_, SavedSessionRow>("SELECT * FROM exam_sessions WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn delete_session(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM exam_sessions WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn clear_sessions_for(
    pool: &SqlitePool,
    user_id: Option<i64>,
    is_admin: bool,
) -> Result<(), sqlx::Error> {
    if is_admin {
        sqlx::query("DELETE FROM exam_sessions").execute(pool).await?;
    } else if let Some(uid) = user_id {
        sqlx::query("DELETE FROM exam_sessions WHERE user_id = ?")
            .bind(uid)
            .execute(pool)
            .await?;
    } else {
        sqlx::query("DELETE FROM exam_sessions WHERE user_id IS NULL")
            .execute(pool)
            .await?;
    }
    Ok(())
}

pub async fn insert_history(
    pool: &SqlitePool,
    exam_id: i64,
    user_id: Option<i64>,
    report: &ScoreReport,
    snapshot_json: Option<String>,
) -> Result<HistoryRow, sqlx::Error> {
    let now = Utc::now().to_rfc3339();
    let sections_json = serde_json::to_string(&report.sections).unwrap_or_else(|_| "[]".into());
    let not_finished = if report.incomplete_count > 0 { 1_i64 } else { 0_i64 };

    let res = sqlx::query(
        r#"
        INSERT INTO exam_history (
            exam_id, user_id, exam_name, exam_number, candidate_name, exam_datetime,
            elapsed_sec, passing_score, candidate_score, grade_passed, not_finished,
            sections_json, full_snapshot_json, incorrect_count, marked_count, incomplete_count
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(exam_id)
    .bind(user_id)
    .bind(&report.exam_title)
    .bind(&report.exam_number)
    .bind(&report.candidate_name)
    .bind(&now)
    .bind(report.elapsed_sec as i64)
    .bind(i64::from(report.passing_score))
    .bind(i64::from(report.candidate_score))
    .bind(if report.passed { 1_i64 } else { 0_i64 })
    .bind(not_finished)
    .bind(&sections_json)
    .bind(snapshot_json)
    .bind(report.incorrect_count as i64)
    .bind(report.marked_count as i64)
    .bind(report.incomplete_count as i64)
    .execute(pool)
    .await?;

    let id = res.last_insert_rowid();
    sqlx::query_as::<_, HistoryRow>("SELECT * FROM exam_history WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
}

pub async fn list_history_for(
    pool: &SqlitePool,
    user_id: Option<i64>,
    is_admin: bool,
) -> Result<Vec<HistoryRow>, sqlx::Error> {
    if is_admin {
        sqlx::query_as::<_, HistoryRow>("SELECT * FROM exam_history ORDER BY id DESC")
            .fetch_all(pool)
            .await
    } else if let Some(uid) = user_id {
        sqlx::query_as::<_, HistoryRow>(
            "SELECT * FROM exam_history WHERE user_id = ? ORDER BY id DESC",
        )
        .bind(uid)
        .fetch_all(pool)
        .await
    } else {
        sqlx::query_as::<_, HistoryRow>(
            "SELECT * FROM exam_history WHERE user_id IS NULL ORDER BY id DESC",
        )
        .fetch_all(pool)
        .await
    }
}

pub async fn get_history(pool: &SqlitePool, id: i64) -> Result<Option<HistoryRow>, sqlx::Error> {
    sqlx::query_as::<_, HistoryRow>("SELECT * FROM exam_history WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn clear_history_for(
    pool: &SqlitePool,
    user_id: Option<i64>,
    is_admin: bool,
) -> Result<(), sqlx::Error> {
    if is_admin {
        sqlx::query("DELETE FROM exam_history").execute(pool).await?;
    } else if let Some(uid) = user_id {
        sqlx::query("DELETE FROM exam_history WHERE user_id = ?")
            .bind(uid)
            .execute(pool)
            .await?;
    } else {
        sqlx::query("DELETE FROM exam_history WHERE user_id IS NULL")
            .execute(pool)
            .await?;
    }
    Ok(())
}

pub async fn get_history_export_records_for(
    pool: &SqlitePool,
    user_id: Option<i64>,
    is_admin: bool,
) -> Result<Vec<HistoryExportRecord>, sqlx::Error> {
    let rows = list_history_for(pool, user_id, is_admin).await?;
    Ok(rows
        .into_iter()
        .map(|r| HistoryExportRecord {
            id: r.id,
            exam_name: r.exam_name,
            exam_number: r.exam_number,
            candidate_name: r.candidate_name,
            exam_datetime: r.exam_datetime,
            elapsed_sec: r.elapsed_sec,
            passing_score: r.passing_score,
            candidate_score: r.candidate_score,
            passed: r.grade_passed != 0,
            not_finished: r.not_finished != 0,
        })
        .collect())
}

pub async fn get_settings(pool: &SqlitePool) -> Result<(AppOptions, Option<String>), sqlx::Error> {
    let row: (String, Option<String>) =
        sqlx::query_as("SELECT options_json, admin_password_hash FROM app_settings WHERE id = 1")
            .fetch_one(pool)
            .await?;
    let opts: AppOptions = serde_json::from_str(&row.0).unwrap_or_default();
    Ok((opts, row.1))
}

pub async fn update_settings(
    pool: &SqlitePool,
    options: &AppOptions,
    new_password_hash: Option<Option<String>>,
) -> Result<(), sqlx::Error> {
    let json = serde_json::to_string(options).unwrap_or_default();
    let now = Utc::now().to_rfc3339();
    match new_password_hash {
        Some(hash_opt) => {
            sqlx::query(
                "UPDATE app_settings SET options_json = ?, admin_password_hash = ?, updated_at = ? WHERE id = 1",
            )
            .bind(json)
            .bind(hash_opt)
            .bind(now)
            .execute(pool)
            .await?;
        }
        None => {
            sqlx::query("UPDATE app_settings SET options_json = ?, updated_at = ? WHERE id = 1")
                .bind(json)
                .bind(now)
                .execute(pool)
                .await?;
        }
    }
    Ok(())
}
