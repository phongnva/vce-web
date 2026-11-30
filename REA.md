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
  - Secrets in `~/vce-web/.env` (never commit): `CLOUDFLARE_TUNNEL_TOKEN`, `ADMIN_PASSWORD`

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
| `src/db.rs` | `sqlx` SQLite (WAL) schema, `PRAGMA table_info` migrations (`enabled`, `exam_password_hash`), CRUD for `exams`, `exam_sessions`, `exam_history`, `incorrect_questions`, `app_settings` |
| `src/auth.rs` | `AdminTokenStore` (in-memory UUID tokens) + `hash_password(pw)` + `verify_password(password, hash)` |
| `src/routes.rs` | Axum router, REST handlers, `STATIC_DIR` disk-first asset serving with `rust-embed` fallback & `Cache-Control: no-store, must-revalidate` |
| `static/index.html` + `app.js` | Candidate portal (`/`) — exam list, Start modal, 9-type exam runner, VCE-style Show Answer, Score Report, History/Sessions |
| `static/admin.html` + `admin.js` | Admin portal (`/admexam`) — Argon2id login, upload/rescan/enable-disable/per-exam password/rename/delete, Options, History/Sessions |
| `static/styles.css` | Shared themes (`classic`, `light`, `dark`, `high-contrast`), exam & modal styles, `.ans-correct` / `.ans-wrong` / `.vce-answer` |

---

## 3. Database Schema & Key Invariants

- **`exams`**: `id`, `title`, `exam_number`, `file_path` (UNIQUE), `exam_hash`, `exam_type`, `passing_score`, `time_limit_minutes`, `sections_count`, `questions_count`, `loaded_by_scan`, `enabled` (`INTEGER DEFAULT 1`), `exam_password_hash` (`TEXT NULL`), `created_at`.
  - **API serialization**: `ExamRecord` NEVER exposes `exam_password_hash`; it serializes `has_password: bool` via `serialize_is_some`.
- **`exam_sessions`**: paused/resumable sessions (`state_json`, `percent_complete`, `elapsed_sec`, `updated_at` in UTC RFC3339).
- **`exam_history`**: completed attempts (`candidate_score`, `grade_passed`, `sections_json`, `full_snapshot_json`, `exam_datetime` in UTC RFC3339).
- **`app_settings`**: singleton row (`id = 1`) storing `options_json` (`AppOptions`) and `admin_password_hash`.

### Critical Code Invariants
1. **Argon2 argument order**: `auth::verify_password(password, hash)` — plaintext password FIRST, PHC hash SECOND.
2. **Route ordering in `routes.rs`**: `/admexam` and `/admexam/` MUST be registered BEFORE the `/{*path}` wildcard fallback.
3. **Auth helpers**:
   - `is_admin_token_valid()` strictly checks `X-Admin-Token` / `Bearer` token (always required for admin mutations: upload, scan, rename, delete, enable/disable, set exam password).
   - `is_admin_authorized()` additionally checks `opts.use_admin_password`.
4. **Exam visibility & access**:
   - Public `GET /api/exams` filters out `enabled == false`; admin token sees all exams.
   - Disabled exams return `403` on `GET /api/exams/{id}/details` and `POST /api/sessions/start` for non-admin callers.
5. **Per-exam password (`PATCH /api/exams/{id}/password`)**:
   - Admin sends `{"password": "..."}` to set (Argon2id hashed) or `{"password": null}` / `""` to clear (`NULL`).
   - `POST /api/sessions/start` checks `exam_password` whenever `rec.exam_password_hash` is `Some(...)`.
6. **Non-training randomization**:
   - In `start_exam_session`: when `!launch.training_mode` (Exam Mode), both `randomize_questions` and `randomize_choices` are forced `true`.
7. **Frontend rules**:
   - Public `/` MUST NOT show `File` column in `#exam-table` or `File:` in `Exam Properties` modal, and MUST NOT expose admin buttons.
   - `app.js` and `admin.js` format all UTC timestamps to `Asia/Ho_Chi_Minh` (`GMT+7`) using `formatDateTime()` (`Intl.DateTimeFormat("sv-SE", { timeZone: "Asia/Ho_Chi_Minh", ... })`).
   - **Cache-busting**: Always bump `?v=YYYYMMDD...` on `<link>` and `<script>` tags in `index.html` / `admin.html` whenever `styles.css`, `app.js`, or `admin.js` changes (Cloudflare caches static extensions by default unless bypassed/busted).
   - **VCE Player Show Answer**: `POST /api/sessions/check-answer` already returns `correct_question`. `showAnswerNow()` highlights `.choice-item` with `.ans-correct` (green) / `.ans-wrong` (red) and renders `#feedback-box.vce-answer` (yellow) with `Answer: ...` and `Explanation:`.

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
