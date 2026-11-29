# vce-web — VCE Web Simulator (Rust + Axum + SQLite)

A containerized, modern web-based practice exam simulator written in **Rust**, designed around the functional workflows of desktop VCE players using an open `.vcex` (ZIP + JSON + assets) exam package format.

## Project Structure

```text
vce-web/
├── Cargo.toml                  # Cargo workspace manifest
├── Cargo.lock                  # Locked dependency versions
├── Dockerfile                  # Multi-stage build (rust:1.92-bookworm -> debian:bookworm-slim)
├── docker-compose.yml          # Container runtime & persistent /data volume
├── .dockerignore
├── .gitignore
├── README.md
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
    └── vce-server/             # Axum HTTP server, SQLite repository, Argon2id admin guard
        ├── Cargo.toml
        ├── src/
        │   ├── main.rs         # Entrypoint, startup folder scan & sample exam seeding
        │   ├── db.rs           # sqlx SQLite (WAL) migrations & CRUD queries
        │   ├── auth.rs         # Argon2id password hashing & admin token store
        │   └── routes.rs       # REST API + rust-embed static asset serving
        └── static/             # Embedded Web UI (HTML5 + CSS + ES Modules + SVG)
            ├── index.html
            ├── styles.css
            └── app.js
```

## Key Features

- **9 Interactive Question Types**: Multiple Choice (single/multi-select, hotkeys, shuffle), Fill in the Blank, Select and Place (drag & drop onto diagrams), Point and Shoot (target reticle), Hot Area (interactive SVG zones), Create a Tree (3-state markers), Build List and Reorder, Drop and Connect (directed connectors), and Case Study with Exhibits.
- **5 Exam Modes + Training Mode**: Full exam, filter by sections, random N questions, range N..M, and questions answered incorrectly N+ times; plus instant feedback Training Mode.
- **Persistence & Reports**: SQLite (`vcesimulator.db`) storing exam list, saved/resumable sessions, history snapshots, incorrect-question stats, and settings; export reports to RTF, Print, CSV, XML, and JSON.
- **Classroom Administration**: Argon2id-protected admin password, lockable options (hide filenames/numbers, disable answer viewing/printing/history deletion, enforce timer).

## Quick Start (Local)

```bash
cargo test
cargo run --bin vce-server
```

Then open `http://localhost:8080`.

## Quick Start (Docker Compose)

```bash
mkdir -p data/exams
docker compose up -d --build
```

The service listens on port `8080` (`GET /healthz`) and persists `vcesimulator.db` and uploaded `.vcex` files in `./data`.
