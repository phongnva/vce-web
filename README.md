# Certificate Practice (`vce-web`)

A containerized web-based certification practice & exam simulator written in **Rust** (`Axum` + `SQLite` + `Argon2id`), supporting both `.vcex` (ZIP + JSON + assets) and `.json` exam packages, with a dedicated candidate portal (`/`) and separated administrator portal (`/admexam`).

## Project Structure

```text
vce-web/
├── Cargo.toml                  # Cargo workspace manifest
├── Cargo.lock                  # Locked dependency versions
├── Dockerfile                  # BuildKit-cached Rust build + Debian slim runtime (TZ=Asia/Ho_Chi_Minh)
├── docker-compose.yml          # vce-web + cloudflared tunnel, /data & /app/static mounts
├── .env.example                # Sample environment variables (CLOUDFLARE_TUNNEL_TOKEN, ADMIN_PASSWORD)
├── README.md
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
        │   ├── auth.rs         # Argon2id password hashing & admin token store
        │   └── routes.rs       # REST API + STATIC_DIR / rust-embed asset serving
        └── static/             # Web UI (HTML5 + CSS + ES Modules + SVG)
            ├── index.html      # Candidate exam portal (/)
            ├── app.js
            ├── admin.html      # Administrator portal (/admexam)
            ├── admin.js
            └── styles.css
```

## Key Features

- **Separated Candidate & Admin Portals**:
  - **Candidate Portal (`/`)**: Clean interface showing only enabled exams (no file paths or admin controls exposed), Score History, Saved Sessions, and multi-language switcher (`vi`, `en`, `de`, `fr`, `ru`).
  - **Admin Portal (`/admexam`)**: Argon2id-protected portal to upload `.vcex`/`.json` exams, rescan `/data/exams`, **enable/disable** exams on the public list, set or clear **per-exam passwords** (hashed with Argon2id; `null` = open access), rename/delete exams, configure classroom restrictions, and manage history/sessions.
- **9 Interactive Question Types**: Multiple Choice (single/multi-select, hotkeys, shuffle), Fill in the Blank, Select and Place, Point and Shoot, Hot Area, Create a Tree, Build List and Reorder, Drop and Connect, and Case Study with Exhibits.
- **5 Exam Modes + Training Mode**: Full exam, filter by sections, random N questions, range N..M, and questions answered incorrectly N+ times. **Exam Mode** (when Training Mode is off) automatically randomizes question order and eligible choices; **Training Mode** provides instant feedback and follows global randomization settings.
- **Persistence & Reports**: SQLite (`vcesimulator.db`) storing exams, saved/resumable sessions, history snapshots, incorrect-question stats, and settings; export reports to RTF, Print, CSV, XML, and JSON.

## Quick Start (Local)

```bash
cargo test
cargo run --bin vce-server
```

Then open `http://localhost:8080` (candidate) or `http://localhost:8080/admexam` (admin).

## Quick Start (Docker Compose)

1. Copy `.env.example` to `.env` and set `ADMIN_PASSWORD` (and `CLOUDFLARE_TUNNEL_TOKEN` if using Cloudflare Tunnel):
   ```bash
   cp .env.example .env
   mkdir -p data/exams
   docker compose up -d --build
   ```
2. The service listens on port `8080` (`GET /healthz`), runs in `Asia/Ho_Chi_Minh` (`GMT+7`), persists `vcesimulator.db` and uploaded exams in `./data`, and mounts `./crates/vce-server/static` to `/app/static` (`STATIC_DIR`) so UI changes apply immediately without rebuilding the Rust image.
3. The `Dockerfile` uses BuildKit dependency pre-compilation and Cargo registry/git caches so Rust code changes only recompile workspace crates.
