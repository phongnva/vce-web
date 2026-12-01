# REA — `vce-web` (Certificate Practice) Architecture & Build Runbook

> Reference document for AI agents and developers (`@REA`). Summarizes the exact architecture, invariants, API contracts, UI rules, and fast build/test/deploy workflow for **Certificate Practice (`vce-web`)**.

---

## 1. Environment & Live Deployment

- **Local Workspace**: `D:\PhongNVA\Learning\vce-web` (Git branch: `dev`, remote: `https://github.com/phongnva/vce-web.git`)
- **Production Host**: `192.168.1.5` (user `phongnva`, app directory `~/vce-web`, SSH key `~/.ssh/id_ed25519`)
- **Public URLs (via Cloudflare Tunnel `vce-web-tunnel`)**:
  - Candidate Portal: `https://training.tpa-space.site/`
  - Admin Portal: `https://training.tpa-space.site/admexam`
  - Healthcheck: `GET /healthz` → `{"status":"ok"}`
- **Container Runtime**:
  - `vce-web` (`127.0.0.1:8080` → container `:8080`), timezone `TZ=Asia/Ho_Chi_Minh` (`GMT+7`)
  - Persistent volume: `./data:/data` (`vcesimulator.db` + `/data/exams/*.vcex|*.json`)
  - Live UI volume: `./crates/vce-server/static:/app/static:ro` with `STATIC_DIR=/app/static`
  - Secrets & auth config in `~/vce-web/.env` (never commit): `CLOUDFLARE_TUNNEL_TOKEN`, `ADMIN_PASSWORD`, `PUBLIC_BASE_URL`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `ADMIN_GOOGLE_EMAILS`, `USER_SESSION_TTL_DAYS`

---

## 2. Codebase Map

### `crates/vce-core` (Pure Rust Domain & Engine)
| File | Responsibility |
| :--- | :--- |
| `src/model.rs` | `ExamPackage`, `ExamType` (`standard` / `case_study`), `Section`, `CaseStudy`, 9 `QuestionKind` variants, `UserAnswer`, `ExamLaunchOptions`, `ExamMode`, `ScoreReport` |
| `src/parser.rs` | Parses `.vcex` (ZIP containing `exam.json` + `assets/`) and standalone `.json`; includes built-in showcase generator and unit test against `sample_exams/` |
| `src/filter.rs` | `select_questions()` implementing 5 `ExamMode`s (`All`, `SelectedSections`, `RandomCount`, `QuestionRange`, `IncorrectAtLeast`) + `randomize_questions` + `randomize_choices` |
| `src/scorer.rs` | `grade_exam()` & `is_answer_correct()` for all 9 question types |
| `src/export.rs` | Exports `HistoryExportRecord` to CSV, XML, JSON, and RTF |

### `crates/vce-server` (Axum HTTP Server + SQLite + Static UI)
| File | Responsibility |
| :--- | :--- |
| `src/main.rs` | Startup: initializes SQLite pool, seeds `ADMIN_PASSWORD` (Argon2id) if set, sets `use_admin_password=true` & `disable_edit_exam_list=true`, scans `EXAMS_DIR`, contains `server_endpoints_and_sqlite_lifecycle` integration test |
| `src/db.rs` | `sqlx` SQLite (WAL) schema, `PRAGMA table_info` migrations (`enabled`, `access_mode`, `exam_password_hash`, `user_id`), CRUD for `users`, `user_sessions`, `exams`, `exam_sessions`, `exam_history`, `user_incorrect_questions`, `app_settings` |
| `src/auth.rs` | `AdminTokenStore`, `OAuthStateStore` (PKCE), Argon2id password hashing/verification, SHA-256 `HttpOnly` user session cookie helpers |
| `src/authz.rs` | Centralized authorization policy (`authorize_exam_access`) — single place for future course/enrollment RBAC |
| `src/routes.rs` | Axum router, Google OAuth2 + local auth + admin user/access endpoints, `STATIC_DIR` disk-first asset serving with `rust-embed` fallback & `Cache-Control: no-store, must-revalidate` |
| `static/index.html` + `app.js` | Candidate portal (`/`) — User login modal (Google + Local + Admin Local fallback), exam list, Start modal, 9-type exam runner, VCE-style Show Answer + Training Mode keyword highlight, Score Report, user-scoped History/Sessions |
| `static/admin.html` + `admin.js` | Admin portal (`/admexam`) — Google OAuth (for `role="admin"` / `ADMIN_GOOGLE_EMAILS`) + Argon2id local fallback, upload/rescan/enable-disable/`access_mode`/per-exam password/rename/delete, User management (`role`: `user`/`vip`/`admin`, `is_active`, local user creation), Options, History/Sessions |
| `static/styles.css` | Shared themes (`classic`, `light`, `dark`, `contrast`), modern `Inter` card/pill/modal/Google-button styles, `.ans-correct` / `.ans-wrong` / `.vce-answer`, `.kw-q` / `.kw-a`, responsive `.exam-footer` |

---

## 3. Database Schema & Key Invariants

- **`users`**: `id`, `email` (UNIQUE), `display_name`, `avatar_url`, `password_hash` (`#[serde(skip_serializing)]`), `google_sub` (UNIQUE), `auth_provider` (`google`/`local`/`both`), `role` (`user`/`vip`/`admin`), `is_active`, `created_at`, `last_login_at`.
- **`user_sessions`**: `token_hash` (SHA-256 PK), `user_id`, `expires_at`, `created_at`.
- **`exams`**: `id`, `title`, `exam_number`, `file_path` (UNIQUE), `exam_hash`, `exam_type`, `passing_score`, `time_limit_minutes`, `sections_count`, `questions_count`, `loaded_by_scan`, `enabled` (`INTEGER DEFAULT 1`), `access_mode` (`TEXT DEFAULT 'login_required'`: `public` | `login_required` | `restricted`), `exam_password_hash` (`TEXT NULL`), `created_at`.
  - **API serialization**: `ExamRecord` NEVER exposes `exam_password_hash`; it serializes `has_password: bool` via `serialize_is_some`. `GET /api/exams` returns `ExamListItem` (`record` flattened + `can_access`, `access_reason`).
- **`exam_sessions`**: paused/resumable sessions (`user_id`, `state_json`, `percent_complete`, `elapsed_sec`, `updated_at` in UTC RFC3339).
- **`exam_history`**: completed attempts (`user_id`, `candidate_score`, `grade_passed`, `sections_json`, `full_snapshot_json`, `exam_datetime` in UTC RFC3339).
- **`user_incorrect_questions`**: per-user wrong counts `(user_id, exam_hash, question_id, wrong_count)`.
- **`app_settings`**: singleton row (`id = 1`) storing `options_json` (`AppOptions`) and `admin_password_hash`. **Important**: Any new field on `AppOptions` MUST have `#[serde(default = "...")]` so existing SQLite JSON deserializes without losing settings!

### Critical Code Invariants
1. **Argon2 argument order**: `auth::verify_password(password, hash)` — plaintext password FIRST, PHC hash SECOND.
2. **Route ordering in `routes.rs`**: `/admexam` and `/admexam/` MUST be registered BEFORE the `/{*path}` wildcard fallback.
3. **Auth & OAuth resilience**:
   - `is_admin_token_valid()` accepts valid `X-Admin-Token` / `Bearer` token (Admin Local fallback if Google OAuth fails) OR an active `vce_user_session` cookie whose user has `role == "admin"` or email in `ADMIN_GOOGLE_EMAILS`.
   - Google OAuth2 uses Authorization Code + PKCE (`PUBLIC_BASE_URL` = `https://training.tpa-space.site`), supports `?next=/admexam` or `/`, auto-promotes `ADMIN_GOOGLE_EMAILS` emails to `role="admin"`, and gracefully redirects to `<next>?auth_error=...` on any failure so users/admins can fall back to Local Login or Admin Local.
4. **Centralized Authorization (`authz::authorize_exam_access`)**:
   - Admin token → always allowed. Disabled exam or suspended user → denied. `public` → allowed. `restricted` → requires `vip`/`admin` role (future hook for `enrollments` / purchased courses). `login_required` → allowed when `!opts.require_user_login || user.is_some()`.
5. **Data isolation**:
   - `GET /api/sessions`, `GET /api/history`, exports, and single-record access are scoped to `user_id` for regular users; Admin sees all.
6. **Per-exam password (`PATCH /api/exams/{id}/password`)**:
   - Admin sends `{"password": "..."}` to set (Argon2id hashed) or `{"password": null}` / `""` to clear (`NULL`).
7. **Non-training randomization & Explanation remapping**:
   - In `start_exam_session`: when `!launch.training_mode` (Exam Mode), both `randomize_questions` and `randomize_choices` are forced `true`.
   - `app.js` `remapExplanationLetters()` remaps `Option A..F` references in `explanation_html` to shuffled display letters while preserving English `"A"` articles, `Control A`, `Q&A`, and `.kw-chip-*`.
8. **Frontend rules**:
   - Public `/` MUST NOT show `File` column in `#exam-table` or `File:` in `Exam Properties` modal.
   - Exam footer `.footer-right` order: `Show Answer`, `← Previous`, `Next →`.
   - `app.js` and `admin.js` format all UTC timestamps to `Asia/Ho_Chi_Minh` (`GMT+7`) using `formatDateTime()`.
   - **Cache-busting**: Always bump `?v=YYYYMMDD...` on `<link>` and `<script>` tags in `index.html` / `admin.html` whenever `styles.css`, `app.js`, or `admin.js` changes.

---

## 4. Build, Test & Deploy Workflow

### Case A: UI-only changes (`crates/vce-server/static/*`) — **< 1 second, no rebuild**
Because `docker-compose.yml` mounts `./crates/vce-server/static:/app/static:ro` with `STATIC_DIR=/app/static`:
1. Bump `?v=...` in `index.html` / `admin.html` if JS/CSS changed.
2. Copy updated static files directly to `192.168.1.5`:
   ```powershell
   scp -i "$env:USERPROFILE\.ssh\id_ed25519" -o IdentitiesOnly=yes `
     crates\vce-server\static\* phongnva@192.168.1.5:~/vce-web/crates/vce-server/static/
   ```
3. Verify live URLs in browser (0 console/network errors).

### Case B: Rust code changes (`crates/vce-core/*` or `crates/vce-server/src/*`)
> Note: On Windows, `cargo test` may fail if `dlltool.exe` is missing from PATH. Always run `cargo test` inside the Linux Docker builder on `192.168.1.5`!

`Dockerfile` pre-compiles third-party dependencies in a cached layer and uses BuildKit `--mount=type=cache` for Cargo registry/git, so Rust edits only recompile `vce-core`/`vce-server`:
1. `scp` modified Rust files (and `Dockerfile` / `docker-compose.yml` if changed) to `~/vce-web/...`.
2. Run tests + rebuild + restart on `192.168.1.5`:
   ```bash
   cd ~/vce-web
   sudo docker build --target builder -t vce-web-builder .
   sudo docker run --rm -v ~/vce-web/sample_exams:/app/sample_exams vce-web-builder cargo test
   sudo docker compose up -d --build vce-web
   ```
   *(Mounting `sample_exams` is required for `parser::tests::parses_repo_sample_json_and_vcex_files`.)*
3. Verify `sudo docker exec vce-web date` (`+07`), `GET /healthz`, and browser E2E checks.
4. Commit and push to `origin/dev` (never commit `.env`, `data/`, or `*.db`).
