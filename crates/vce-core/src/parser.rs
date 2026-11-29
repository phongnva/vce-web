use crate::model::{
    CaseStudy, CaseStudyPage, ChoiceItem, ConnectNodeSpec, ConnectorTypeSpec, CorrectConnection,
    DraggableItem, DropZone, ExamPackage, ExamType, Exhibit, HotRegion, Question, QuestionKind,
    RectArea, Section, TreeNodeSpec,
};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use thiserror::Error;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

#[derive(Debug, Error)]
pub enum ParseError {
    #[error("Invalid ZIP/.vcex archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid JSON manifest: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Missing exam.json in .vcex package")]
    MissingManifest,
    #[error("Unsafe or invalid asset path: {0}")]
    UnsafeAssetPath(String),
    #[error("Validation error: {0}")]
    Validation(String),
}

/// Computes SHA-256 hex digest of exam package bytes.
pub fn compute_exam_hash(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Normalizes and validates an archive entry path to block path traversal.
pub fn sanitize_asset_name(raw: &str) -> Result<String, ParseError> {
    let normalized = raw.replace('\\', "/");
    let trimmed = normalized.trim_start_matches('/');
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.starts_with('/')
        || trimmed.contains(':')
    {
        return Err(ParseError::UnsafeAssetPath(raw.to_string()));
    }
    Ok(trimmed.to_string())
}

/// Parses either a `.vcex` ZIP archive (`exam.json` + `assets/*`) or a raw JSON `ExamPackage`.
pub fn parse_exam_bytes(
    bytes: &[u8],
) -> Result<(ExamPackage, HashMap<String, Vec<u8>>), ParseError> {
    // ZIP magic bytes: PK\x03\x04 or PK\x05\x06
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        let cursor = Cursor::new(bytes);
        let mut archive = ZipArchive::new(cursor)?;
        let mut manifest_bytes: Option<Vec<u8>> = None;
        let mut assets: HashMap<String, Vec<u8>> = HashMap::new();

        for i in 0..archive.len() {
            let mut file = archive.by_index(i)?;
            if file.is_dir() {
                continue;
            }
            let safe_name = sanitize_asset_name(file.name())?;
            let mut buf = Vec::with_capacity(file.size() as usize);
            file.read_to_end(&mut buf)?;

            if safe_name.eq_ignore_ascii_case("exam.json") {
                manifest_bytes = Some(buf);
            } else {
                let asset_key = safe_name
                    .strip_prefix("assets/")
                    .unwrap_or(&safe_name)
                    .to_string();
                assets.insert(asset_key, buf);
            }
        }

        let manifest = manifest_bytes.ok_or(ParseError::MissingManifest)?;
        let pkg: ExamPackage = serde_json::from_slice(&manifest)?;
        validate_exam(&pkg)?;
        Ok((pkg, assets))
    } else {
        let pkg: ExamPackage = serde_json::from_slice(bytes)?;
        validate_exam(&pkg)?;
        Ok((pkg, HashMap::new()))
    }
}

/// Validates structural invariants of an `ExamPackage`.
pub fn validate_exam(pkg: &ExamPackage) -> Result<(), ParseError> {
    if pkg.title.trim().is_empty() {
        return Err(ParseError::Validation("Exam title cannot be empty".into()));
    }
    if pkg.questions.is_empty() {
        return Err(ParseError::Validation(
            "Exam must contain at least one question".into(),
        ));
    }
    Ok(())
}

/// Packages an `ExamPackage` and asset map into a `.vcex` ZIP archive.
pub fn write_vcex_bytes(
    pkg: &ExamPackage,
    assets: &HashMap<String, Vec<u8>>,
) -> Result<Vec<u8>, ParseError> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("exam.json", opts)?;
        let json = serde_json::to_vec_pretty(pkg)?;
        zip.write_all(&json)?;

        for (name, data) in assets {
            let safe = sanitize_asset_name(name)?;
            let path = if safe.starts_with("assets/") {
                safe
            } else {
                format!("assets/{safe}")
            };
            zip.start_file(path, opts)?;
            zip.write_all(data)?;
        }
        zip.finish()?;
    }
    Ok(cursor.into_inner())
}

/// Generates a rich sample `.vcex` archive showcasing all 9 interactive question types + Exhibits + Case Study.
pub fn build_sample_vcex_bytes() -> Result<Vec<u8>, ParseError> {
    let pkg = build_sample_exam();
    let mut assets = HashMap::new();

    assets.insert(
        "network-diagram.svg".to_string(),
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="260" viewBox="0 0 600 260">
  <rect width="600" height="260" fill="#f8fafc" stroke="#cbd5e1" stroke-width="2" rx="8"/>
  <text x="20" y="28" font-family="sans-serif" font-size="14" font-weight="bold" fill="#0f172a">Edge Security Topology</text>
  <rect x="40" y="70" width="120" height="70" rx="8" fill="#dbeafe" stroke="#2563eb" stroke-width="2"/>
  <text x="100" y="102" text-anchor="middle" font-family="sans-serif" font-size="13" font-weight="bold" fill="#1e3a8a">Client Browser</text>
  <text x="100" y="122" text-anchor="middle" font-family="sans-serif" font-size="11" fill="#3b82f6">Port: ???</text>
  <rect x="240" y="70" width="120" height="70" rx="8" fill="#fee2e2" stroke="#dc2626" stroke-width="2"/>
  <text x="300" y="102" text-anchor="middle" font-family="sans-serif" font-size="13" font-weight="bold" fill="#7f1d1d">WAF / Firewall</text>
  <text x="300" y="122" text-anchor="middle" font-family="sans-serif" font-size="11" fill="#b91c1c">Inspect TLS</text>
  <rect x="440" y="70" width="120" height="70" rx="8" fill="#dcfce7" stroke="#16a34a" stroke-width="2"/>
  <text x="500" y="102" text-anchor="middle" font-family="sans-serif" font-size="13" font-weight="bold" fill="#14532d">Rust API</text>
  <text x="500" y="122" text-anchor="middle" font-family="sans-serif" font-size="11" fill="#15803d">Axum + SQLite</text>
  <line x1="160" y1="105" x2="240" y2="105" stroke="#475569" stroke-width="2.5"/>
  <line x1="360" y1="105" x2="440" y2="105" stroke="#475569" stroke-width="2.5"/>
  <text x="300" y="215" text-anchor="middle" font-family="sans-serif" font-size="12" fill="#475569">Drag protocols or click target zones as instructed</text>
</svg>"##
            .to_vec(),
    );

    assets.insert(
        "sap-diagram.svg".to_string(),
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="240" viewBox="0 0 600 240">
  <rect width="600" height="240" fill="#f8fafc" stroke="#cbd5e1" stroke-width="2" rx="8"/>
  <text x="20" y="28" font-family="sans-serif" font-size="14" font-weight="bold" fill="#0f172a">Assign the Protocol to Each Port Slot</text>
  <text x="70" y="80" font-family="sans-serif" font-size="13" font-weight="bold" fill="#1e293b">1. HTTPS Web Traffic (TCP 443):</text>
  <text x="70" y="160" font-family="sans-serif" font-size="13" font-weight="bold" fill="#1e293b">2. Secure Shell Admin (TCP 22):</text>
</svg>"##
            .to_vec(),
    );

    write_vcex_bytes(&pkg, &assets)
}

/// Builds the full in-memory sample `ExamPackage` covering all 9 VCE question types.
pub fn build_sample_exam() -> ExamPackage {
    ExamPackage {
        schema_version: "1.0".into(),
        exam_number: "VCE-RUST-101".into(),
        title: "VCE Web Simulator — Full Feature Showcase (9 Question Types)".into(),
        description: "Built-in interactive practice exam demonstrating all question types, exhibits, and scoring modes.".into(),
        exam_type: ExamType::Standard,
        passing_score: 700,
        time_limit_minutes: 30,
        created_at: "2026-11-29T00:00:00Z".into(),
        modified_at: "2026-11-29T00:00:00Z".into(),
        sections: vec![
            Section {
                id: "sec-core".into(),
                title: "1. Protocols & Fundamentals".into(),
            },
            Section {
                id: "sec-interactive".into(),
                title: "2. Visual & Interactive Labs".into(),
            },
            Section {
                id: "sec-arch".into(),
                title: "3. Architecture & Ordering".into(),
            },
        ],
        case_studies: vec![CaseStudy {
            id: "cs-edge".into(),
            title: "Case Study: Contoso Edge Deployment".into(),
            pages: vec![
                CaseStudyPage {
                    title: "Overview".into(),
                    body_html: "<p>You are migrating a legacy desktop simulator to a containerized Rust web service running on Debian Linux behind an edge firewall.</p>".into(),
                },
                CaseStudyPage {
                    title: "Requirements".into(),
                    body_html: "<ul><li>All traffic must be encrypted in transit via TLS.</li><li>Admin endpoints must require Argon2id authentication.</li></ul>".into(),
                },
            ],
            exhibits: vec![Exhibit {
                id: "ex-topo".into(),
                title: "Edge Network Topology".into(),
                image_asset: Some("network-diagram.svg".into()),
                caption: Some("Reference architecture for the containerized Rust backend.".into()),
            }],
        }],
        questions: vec![
            Question {
                id: "q-mc-single".into(),
                section_id: "sec-core".into(),
                case_study_id: Some("cs-edge".into()),
                prompt_html: "<p>Which Rust web framework powers the asynchronous HTTP API in this simulator?</p>".into(),
                instructions: Some("Select the single best answer.".into()),
                explanation_html: "<p><strong>Axum</strong> is built on Tokio and Hyper, providing ergonomic async routing with Tower middleware.</p>".into(),
                exhibits: vec![Exhibit {
                    id: "ex-1".into(),
                    title: "Architecture Diagram".into(),
                    image_asset: Some("network-diagram.svg".into()),
                    caption: Some("Look at the right-most service block.".into()),
                }],
                points: 1,
                kind: QuestionKind::MultipleChoice {
                    choices: vec![
                        ChoiceItem { id: "a".into(), text_html: "Django".into() },
                        ChoiceItem { id: "b".into(), text_html: "Axum".into() },
                        ChoiceItem { id: "c".into(), text_html: "Rails".into() },
                        ChoiceItem { id: "d".into(), text_html: "Spring Boot".into() },
                    ],
                    correct_ids: vec!["b".into()],
                    multi_select: false,
                    allow_shuffle: true,
                    max_selections: Some(1),
                },
            },
            Question {
                id: "q-mc-multi".into(),
                section_id: "sec-core".into(),
                case_study_id: None,
                prompt_html: "<p>Which TWO primitives provide strong password hashing and authenticated encryption for user-owned archives?</p>".into(),
                instructions: Some("Choose TWO answers.".into()),
                explanation_html: "<p>Argon2id derives keys safely from passwords, while AES-256-GCM provides confidentiality and integrity.</p>".into(),
                exhibits: vec![],
                points: 1,
                kind: QuestionKind::MultipleChoice {
                    choices: vec![
                        ChoiceItem { id: "a".into(), text_html: "Argon2id".into() },
                        ChoiceItem { id: "b".into(), text_html: "MD5".into() },
                        ChoiceItem { id: "c".into(), text_html: "AES-256-GCM".into() },
                        ChoiceItem { id: "d".into(), text_html: "ROT13".into() },
                    ],
                    correct_ids: vec!["a".into(), "c".into()],
                    multi_select: true,
                    allow_shuffle: false,
                    max_selections: Some(2),
                },
            },
            Question {
                id: "q-fib".into(),
                section_id: "sec-core".into(),
                case_study_id: None,
                prompt_html: "<p>What is the standard TCP port number used by HTTPS?</p>".into(),
                instructions: Some("Type the port number only.".into()),
                explanation_html: "<p>HTTPS uses TCP port <strong>443</strong> by default.</p>".into(),
                exhibits: vec![],
                points: 1,
                kind: QuestionKind::FillInTheBlank {
                    accepted_answers: vec!["443".into()],
                    case_sensitive: false,
                },
            },
            Question {
                id: "q-sap".into(),
                section_id: "sec-interactive".into(),
                case_study_id: None,
                prompt_html: "<p>Drag each protocol badge to its matching port slot on the diagram.</p>".into(),
                instructions: Some("Drag items from the right list into the dashed target boxes.".into()),
                explanation_html: "<p>TCP 443 corresponds to TLS/HTTPS and TCP 22 corresponds to SSH.</p>".into(),
                exhibits: vec![],
                points: 1,
                kind: QuestionKind::SelectAndPlace {
                    background_asset: "sap-diagram.svg".into(),
                    width: 600,
                    height: 240,
                    draggables: vec![
                        DraggableItem { id: "drag-tls".into(), label: "TLS / HTTPS".into() },
                        DraggableItem { id: "drag-ssh".into(), label: "SSH".into() },
                        DraggableItem { id: "drag-dns".into(), label: "DNS (UDP 53)".into() },
                    ],
                    dropzones: vec![
                        DropZone { id: "dz-1".into(), x: 350.0, y: 55.0, w: 180.0, h: 38.0, label: Some("Slot 1".into()) },
                        DropZone { id: "dz-2".into(), x: 350.0, y: 135.0, w: 180.0, h: 38.0, label: Some("Slot 2".into()) },
                    ],
                    correct_mapping: HashMap::from([
                        ("dz-1".into(), "drag-tls".into()),
                        ("dz-2".into(), "drag-ssh".into()),
                    ]),
                },
            },
            Question {
                id: "q-pas".into(),
                section_id: "sec-interactive".into(),
                case_study_id: None,
                prompt_html: "<p>Click directly on the <strong>WAF / Firewall</strong> box in the network topology diagram.</p>".into(),
                instructions: Some("Click inside the target component box to place the reticle.".into()),
                explanation_html: "<p>The WAF / Firewall sits in the middle between Client Browser and Rust API (x: 240..360, y: 70..140).</p>".into(),
                exhibits: vec![],
                points: 1,
                kind: QuestionKind::PointAndShoot {
                    background_asset: "network-diagram.svg".into(),
                    width: 600,
                    height: 260,
                    default_x: 30.0,
                    default_y: 30.0,
                    target_rects: vec![RectArea { x: 240.0, y: 70.0, w: 120.0, h: 70.0 }],
                },
            },
            Question {
                id: "q-hot".into(),
                section_id: "sec-interactive".into(),
                case_study_id: None,
                prompt_html: "<p>Select the hot region responsible for <strong>TLS Inspection</strong> in the topology.</p>".into(),
                instructions: Some("Click the highlighted interactive region(s) on the graphic.".into()),
                explanation_html: "<p>The WAF / Firewall region inspects incoming TLS traffic before forwarding to the Rust API.</p>".into(),
                exhibits: vec![],
                points: 1,
                kind: QuestionKind::HotArea {
                    background_asset: "network-diagram.svg".into(),
                    width: 600,
                    height: 260,
                    regions: vec![
                        HotRegion { id: "reg-client".into(), x: 40.0, y: 70.0, w: 120.0, h: 70.0, label: Some("Client".into()) },
                        HotRegion { id: "reg-fw".into(), x: 240.0, y: 70.0, w: 120.0, h: 70.0, label: Some("Firewall".into()) },
                        HotRegion { id: "reg-api".into(), x: 440.0, y: 70.0, w: 120.0, h: 70.0, label: Some("Rust API".into()) },
                    ],
                    correct_region_ids: vec!["reg-fw".into()],
                },
            },
            Question {
                id: "q-tree".into(),
                section_id: "sec-arch".into(),
                case_study_id: None,
                prompt_html: "<p>Populate the security control tree: assign <strong>Authentication</strong> under Access Control and <strong>Audit Logging</strong> under Observability.</p>".into(),
                instructions: Some("Blue square nodes accept items; red triangle nodes are structural headers.".into()),
                explanation_html: "<p>Authentication belongs to Access Control while Audit Logging belongs to Observability.</p>".into(),
                exhibits: vec![],
                points: 1,
                kind: QuestionKind::CreateATree {
                    nodes: vec![
                        TreeNodeSpec { id: "root".into(), parent_id: None, label: "Security Architecture".into(), accepts_items: false, max_items: 0 },
                        TreeNodeSpec { id: "node-l2-a".into(), parent_id: Some("root".into()), label: "Access Control".into(), accepts_items: true, max_items: 2 },
                        TreeNodeSpec { id: "node-l2-b".into(), parent_id: Some("root".into()), label: "Observability".into(), accepts_items: true, max_items: 2 },
                    ],
                    choices: vec![
                        DraggableItem { id: "ch-auth".into(), label: "Argon2id Authentication".into() },
                        DraggableItem { id: "ch-audit".into(), label: "Structured Audit Logging".into() },
                        DraggableItem { id: "ch-unused".into(), label: "Disable TLS".into() },
                    ],
                    correct_assignments: HashMap::from([
                        ("node-l2-a".into(), vec!["ch-auth".into()]),
                        ("node-l2-b".into(), vec!["ch-audit".into()]),
                    ]),
                },
            },
            Question {
                id: "q-build".into(),
                section_id: "sec-arch".into(),
                case_study_id: None,
                prompt_html: "<p>Build the ordered HTTP request lifecycle inside the server from first step to last.</p>".into(),
                instructions: Some("Move the 3 valid steps to the Answer List in execution order.".into()),
                explanation_html: "<p>A request passes TLS/TCP termination, then Tower/Axum middleware, then SQLite persistence.</p>".into(),
                exhibits: vec![],
                points: 1,
                kind: QuestionKind::BuildListAndReorder {
                    choices: vec![
                        DraggableItem { id: "step-3".into(), label: "3. Persist state to SQLite (sqlx)".into() },
                        DraggableItem { id: "step-1".into(), label: "1. Accept TCP/HTTP connection".into() },
                        DraggableItem { id: "step-2".into(), label: "2. Run Axum router & auth middleware".into() },
                        DraggableItem { id: "step-extra".into(), label: "Reboot host kernel".into() },
                    ],
                    correct_order: vec!["step-1".into(), "step-2".into(), "step-3".into()],
                },
            },
            Question {
                id: "q-dc".into(),
                section_id: "sec-arch".into(),
                case_study_id: None,
                prompt_html: "<p>Place all three components onto the canvas and connect <strong>Client -> Reverse Proxy (HTTPS)</strong> and <strong>Reverse Proxy -> Rust API (gRPC/HTTP)</strong>.</p>".into(),
                instructions: Some("Add nodes to canvas, click source node, Shift+Click target node, then pick a connector.".into()),
                explanation_html: "<p>Traffic flows Client -> Proxy via HTTPS, then Proxy -> Rust API internally.</p>".into(),
                exhibits: vec![],
                points: 1,
                kind: QuestionKind::DropAndConnect {
                    width: 600,
                    height: 250,
                    nodes: vec![
                        ConnectNodeSpec { id: "n-client".into(), label: "Client".into() },
                        ConnectNodeSpec { id: "n-proxy".into(), label: "Reverse Proxy".into() },
                        ConnectNodeSpec { id: "n-api".into(), label: "Rust API".into() },
                    ],
                    connector_types: vec![
                        ConnectorTypeSpec { id: "conn-https".into(), label: "HTTPS".into(), directed: true },
                        ConnectorTypeSpec { id: "conn-grpc".into(), label: "Internal HTTP/gRPC".into(), directed: true },
                    ],
                    correct_links: vec![
                        CorrectConnection { from_id: "n-client".into(), to_id: "n-proxy".into(), connector_id: "conn-https".into() },
                        CorrectConnection { from_id: "n-proxy".into(), to_id: "n-api".into(), connector_id: "conn-grpc".into() },
                    ],
                },
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_repo_sample_json_and_vcex_files() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sample_exams");
        let json_bytes = std::fs::read(root.join("sample_exam.json")).unwrap();
        let (pkg_json, assets_json) = parse_exam_bytes(&json_bytes).unwrap();
        assert_eq!(pkg_json.questions.len(), 5);
        assert!(assets_json.is_empty());

        let vcex_bytes = std::fs::read(root.join("sample_exam.vcex")).unwrap();
        let (pkg_vcex, assets_vcex) = parse_exam_bytes(&vcex_bytes).unwrap();
        assert_eq!(pkg_vcex.questions.len(), 5);
        assert!(assets_vcex.contains_key("cloud-arch.svg"));
        assert!(assets_vcex.contains_key("sap-slots.svg"));
    }
}
