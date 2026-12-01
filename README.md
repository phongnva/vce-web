# Certificate Practice (`vce-web`)

A containerized web-based certification practice & exam simulator written in **Rust** (`Axum` + `SQLite` + `Argon2id`), supporting both `.vcex` (ZIP + JSON + assets) and `.json` exam packages, with a dedicated candidate portal (`/`) and separated administrator portal (`/admexam`).

## Project Structure

```text
vce-web/
├── Cargo.toml                  # Cargo workspace manifest
├── Cargo.lock                  # Locked dependency versions
├── Dockerfile                  # BuildKit-cached Rust build + Debian slim runtime (TZ=Asia/Ho_Chi_Minh)
├── docker-compose.yml          # vce-web + cloudflared tunnel, /data & /app/static mounts
├── .env.example                # Sample environment variables (OAuth, ADMIN_PASSWORD, Tunnel)
├── README.md
├── REA.md                      # Architecture, invariants & build/deploy runbook
├── USER_GUIDE.md               # Vietnamese user & administrator guide
├── sample_exams/               # Sample .json and .vcex exam packages
└── crates/
    ├── vce-core/               # Domain models, exam modes, scoring, parser & exports
    │   ├── Cargo.toml
    │   └── src/
    │       ├── lib.rs
    │       ├── model.rs        # ExamPackage, Section, CaseStudy, 9 QuestionKinds, ScoreReport
    │       ├── filter.rs       # 5 Exam Modes + randomization
    │       ├── scorer.rs       # Grading engine for all 9 question types
    │       ├── parser.rs       # .vcex (ZIP+JSON) & .json parser + built-in showcase generator
    │       └── export.rs       # CSV, XML, JSON, RTF exporters
    └── vce-server/             # Axum HTTP server, SQLite repository, Argon2id auth
        ├── Cargo.toml
        ├── src/
        │   ├── main.rs         # Entrypoint, startup folder scan & ADMIN_PASSWORD seeding
        │   ├── db.rs           # sqlx SQLite (WAL) migrations & CRUD queries
        │   ├── auth.rs         # Argon2id hashing, AdminTokenStore, OAuth PKCE & user session cookies
        │   ├── authz.rs        # Centralized exam authorization policy (public/login/restricted/VIP)
        │   └── routes.rs       # REST API, Google OAuth2 + STATIC_DIR / rust-embed asset serving
        └── static/             # Web UI (HTML5 + CSS + ES Modules + SVG)
            ├── index.html      # Candidate exam portal (/)
            ├── app.js
            ├── admin.html      # Administrator portal (/admexam)
            ├── admin.js
            └── styles.css
```

## Key Features

- **Separated Candidate & Admin Portals**:
  - **Candidate Portal (`/`)**: Supports **User Login** via **Google Sign-In (OAuth 2.0 + PKCE)**, fallback **Local Email/Password**, and **Admin Local bypass** (works even if Google OAuth is misconfigured or unreachable). Isolates Score History, Saved Sessions, and incorrect-question tracking per user.
  - **Admin Portal (`/admexam`)**: Supports **Google Sign-In** (authorized via `ADMIN_GOOGLE_EMAILS` or `role="admin"`) with **Argon2id Local Password fallback** (`ADMIN_PASSWORD`). Manage `.vcex`/`.json` uploads, `/data/exams` rescan, exam enable/disable, per-exam access (`public` / `login_required` / `restricted`), per-exam passwords, users (`user` / `vip` / `admin`, lock/unlock, local user creation), classroom options, and history/sessions.
- **Modern Exam Runner & Study Experience**:
  - **Clean UI & Themes**: Unified card/pill/modal styling (`Inter` font, 4 color schemes: Classic, Light, Dark, High Contrast) with bottom-right exam navigation ordered **`Show Answer`**, **`← Previous`**, **`Next →`** (and bottom-left utility buttons: `Review Items`, `Exhibits`, `Reset`, `Print Item`).
  - **9 Interactive Question Types**: Multiple Choice (single/multi-select, hotkeys, shuffle), Fill in the Blank, Select and Place, Point and Shoot, Hot Area, Create a Tree, Build List and Reorder, Drop and Connect, and Case Study with Exhibits.
  - **5 Exam Modes + Training Mode**: Full exam, filter by sections, random N questions, range N..M, and questions answered incorrectly N+ times. **Exam Mode** automatically randomizes questions/choices (with explanation choice-letter remapping); **Training Mode** provides VCE Player-style Show Answer (inline option coloring + yellow Answer/Explanation box) plus condensed keyword highlighting in the prompt (amber) and correct answers (green).
- **Persistence & Reports**: SQLite (`vcesimulator.db`) storing users, `user_sessions`, exams, saved/resumable sessions, history snapshots, incorrect-question stats, and settings; export reports to RTF, Print, CSV, XML, and JSON.

## Quick Start (Local)

```bash
cargo test
cargo run --bin vce-server
```

Then open `http://localhost:8080` (candidate) or `http://localhost:8080/admexam` (admin).

## Quick Start (Docker Compose)

1. Copy `.env.example` to `.env` and set `ADMIN_PASSWORD`, `PUBLIC_BASE_URL`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `ADMIN_GOOGLE_EMAILS` (comma-separated Google emails allowed on `/admexam`), and `CLOUDFLARE_TUNNEL_TOKEN` (if using Cloudflare Tunnel):
   ```bash
   cp .env.example .env
   mkdir -p data/exams
   docker compose up -d --build
   ```
   *(For Google Sign-In, set the Authorized Redirect URI in Google Cloud Console to `<PUBLIC_BASE_URL>/api/auth/google/callback`.)*
2. The service listens on port `8080` (`GET /healthz`), runs in `Asia/Ho_Chi_Minh` (`GMT+7`), persists `vcesimulator.db` and uploaded exams in `./data`, and mounts `./crates/vce-server/static` to `/app/static` (`STATIC_DIR`) so UI changes apply immediately without rebuilding the Rust image.
3. The `Dockerfile` uses BuildKit dependency pre-compilation and Cargo registry/git caches so Rust code changes only recompile workspace crates.
