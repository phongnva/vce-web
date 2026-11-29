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
    #[serde(skip_deserializing, rename = "has_password", serialize_with = "serialize_is_some")]
    pub exam_password_hash: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SavedSessionRow {
    pub id: i64,
    pub exam_id: i64,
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
    // Password protection flags
    pub use_admin_password: bool,
    pub require_password_start_exam: bool,
    pub require_password_view_history: bool,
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

async fn run_migrations(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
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
            exam_password_hash TEXT,
            created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS exam_sessions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            exam_id INTEGER NOT NULL,
            exam_title TEXT NOT NULL,
            candidate_name TEXT NOT NULL,
            percent_complete INTEGER NOT NULL,
            elapsed_sec INTEGER NOT NULL,
            current_index INTEGER NOT NULL,
            training_mode INTEGER NOT NULL DEFAULT 0,
            state_json TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (exam_id) REFERENCES exams(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS exam_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            exam_id INTEGER,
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
            FOREIGN KEY (exam_id) REFERENCES exams(id) ON DELETE SET NULL
        );

        CREATE TABLE IF NOT EXISTS incorrect_questions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            candidate_name TEXT NOT NULL,
            exam_hash TEXT NOT NULL,
            question_id TEXT NOT NULL,
            wrong_count INTEGER NOT NULL DEFAULT 1,
            UNIQUE(candidate_name, exam_hash, question_id)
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

    // Ensure `enabled` column exists on pre-existing databases.
    let cols: Vec<(i64, String, String, i64, Option<String>, i64)> =
        sqlx::query_as("PRAGMA table_info(exams)")
            .fetch_all(pool)
            .await?;
    if !cols.iter().any(|c| c.1 == "enabled") {
        sqlx::query("ALTER TABLE exams ADD COLUMN enabled INTEGER NOT NULL DEFAULT 1")
            .execute(pool)
            .await?;
    }
    if !cols.iter().any(|c| c.1 == "exam_password_hash") {
        sqlx::query("ALTER TABLE exams ADD COLUMN exam_password_hash TEXT")
            .execute(pool)
            .await?;
    }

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

pub async fn delete_exam(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM exams WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn get_wrong_counts(
    pool: &SqlitePool,
    candidate_name: &str,
    exam_hash: &str,
) -> Result<HashMap<String, u32>, sqlx::Error> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT question_id, wrong_count FROM incorrect_questions WHERE candidate_name = ? AND exam_hash = ?",
    )
    .bind(candidate_name)
    .bind(exam_hash)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(q, c)| (q, c as u32)).collect())
}

pub async fn record_incorrect_questions(
    pool: &SqlitePool,
    candidate_name: &str,
    exam_hash: &str,
    question_ids: &[String],
) -> Result<(), sqlx::Error> {
    for qid in question_ids {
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
    Ok(())
}

pub async fn save_session(
    pool: &SqlitePool,
    session_id: Option<i64>,
    exam_title: &str,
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
            SET exam_title = ?, candidate_name = ?, percent_complete = ?, elapsed_sec = ?,
                current_index = ?, training_mode = ?, state_json = ?, updated_at = ?
            WHERE id = ?
            "#,
        )
        .bind(exam_title)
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
                exam_id, exam_title, candidate_name, percent_complete, elapsed_sec,
                current_index, training_mode, state_json, updated_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(state.exam_id)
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

pub async fn list_sessions(pool: &SqlitePool) -> Result<Vec<SavedSessionRow>, sqlx::Error> {
    sqlx::query_as::<_, SavedSessionRow>("SELECT * FROM exam_sessions ORDER BY id DESC")
        .fetch_all(pool)
        .await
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

pub async fn clear_sessions(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM exam_sessions").execute(pool).await?;
    Ok(())
}

pub async fn insert_history(
    pool: &SqlitePool,
    exam_id: i64,
    report: &ScoreReport,
    snapshot_json: Option<String>,
) -> Result<HistoryRow, sqlx::Error> {
    let now = Utc::now().to_rfc3339();
    let sections_json = serde_json::to_string(&report.sections).unwrap_or_else(|_| "[]".into());
    let not_finished = if report.incomplete_count > 0 { 1_i64 } else { 0_i64 };

    let res = sqlx::query(
        r#"
        INSERT INTO exam_history (
            exam_id, exam_name, exam_number, candidate_name, exam_datetime,
            elapsed_sec, passing_score, candidate_score, grade_passed, not_finished,
            sections_json, full_snapshot_json, incorrect_count, marked_count, incomplete_count
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(exam_id)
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

pub async fn list_history(pool: &SqlitePool) -> Result<Vec<HistoryRow>, sqlx::Error> {
    sqlx::query_as::<_, HistoryRow>("SELECT * FROM exam_history ORDER BY id DESC")
        .fetch_all(pool)
        .await
}

pub async fn get_history(pool: &SqlitePool, id: i64) -> Result<Option<HistoryRow>, sqlx::Error> {
    sqlx::query_as::<_, HistoryRow>("SELECT * FROM exam_history WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn clear_history(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM exam_history").execute(pool).await?;
    Ok(())
}

pub async fn get_history_export_records(
    pool: &SqlitePool,
) -> Result<Vec<HistoryExportRecord>, sqlx::Error> {
    let rows = list_history(pool).await?;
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
