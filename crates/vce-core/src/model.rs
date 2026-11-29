use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Exam type mirroring VCEPlayer's Standard vs Case Study exam distinction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExamType {
    #[default]
    Standard,
    CaseStudy,
}

/// Top-level open `.vcex` exam package manifest (`exam.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExamPackage {
    pub schema_version: String,
    pub exam_number: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub exam_type: ExamType,
    pub passing_score: u32,
    pub time_limit_minutes: u32,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub modified_at: String,
    #[serde(default)]
    pub sections: Vec<Section>,
    #[serde(default)]
    pub case_studies: Vec<CaseStudy>,
    pub questions: Vec<Question>,
}

/// Logical exam section / objective domain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    pub title: String,
}

/// Case study / testlet container with exhibits and multi-page scenario tabs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseStudy {
    pub id: String,
    pub title: String,
    pub pages: Vec<CaseStudyPage>,
    #[serde(default)]
    pub exhibits: Vec<Exhibit>,
}

/// Single tab/page within a case study.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseStudyPage {
    pub title: String,
    pub body_html: String,
}

/// Attached exhibit image or rich-text snippet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Exhibit {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub image_asset: Option<String>,
    #[serde(default)]
    pub caption: Option<String>,
}

/// A single question in an exam.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    pub section_id: String,
    #[serde(default)]
    pub case_study_id: Option<String>,
    pub prompt_html: String,
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub explanation_html: String,
    #[serde(default)]
    pub exhibits: Vec<Exhibit>,
    #[serde(default = "default_points")]
    pub points: u32,
    pub kind: QuestionKind,
}

fn default_points() -> u32 {
    1
}

/// All 9 interactive question types matching VCEPlayer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum QuestionKind {
    MultipleChoice {
        choices: Vec<ChoiceItem>,
        correct_ids: Vec<String>,
        multi_select: bool,
        #[serde(default = "default_true")]
        allow_shuffle: bool,
        #[serde(default)]
        max_selections: Option<usize>,
    },
    FillInTheBlank {
        accepted_answers: Vec<String>,
        #[serde(default)]
        case_sensitive: bool,
    },
    SelectAndPlace {
        background_asset: String,
        width: u32,
        height: u32,
        draggables: Vec<DraggableItem>,
        dropzones: Vec<DropZone>,
        /// Map of `dropzone_id -> expected draggable_id`.
        correct_mapping: HashMap<String, String>,
    },
    PointAndShoot {
        background_asset: String,
        width: u32,
        height: u32,
        default_x: f64,
        default_y: f64,
        /// Acceptable target rectangles (in image coordinate space).
        target_rects: Vec<RectArea>,
    },
    HotArea {
        background_asset: String,
        width: u32,
        height: u32,
        regions: Vec<HotRegion>,
        correct_region_ids: Vec<String>,
    },
    CreateATree {
        /// Left-pane tree nodes with 3 visual states: locked (red), target (blue), populated (green).
        nodes: Vec<TreeNodeSpec>,
        choices: Vec<DraggableItem>,
        /// Map of `node_id -> ordered list of expected choice_ids`.
        correct_assignments: HashMap<String, Vec<String>>,
    },
    BuildListAndReorder {
        choices: Vec<DraggableItem>,
        /// Ordered list of expected `choice_id`s.
        correct_order: Vec<String>,
    },
    DropAndConnect {
        width: u32,
        height: u32,
        nodes: Vec<ConnectNodeSpec>,
        connector_types: Vec<ConnectorTypeSpec>,
        correct_links: Vec<CorrectConnection>,
    },
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChoiceItem {
    pub id: String,
    pub text_html: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DraggableItem {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DropZone {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RectArea {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotRegion {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default)]
    pub label: Option<String>,
}

/// Tree node specification mirroring VCEPlayer's red triangle / blue square / green circle markers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreeNodeSpec {
    pub id: String,
    pub parent_id: Option<String>,
    pub label: String,
    /// `true` = blue square (accepts items); `false` = red triangle (locked structural node).
    pub accepts_items: bool,
    #[serde(default = "default_one")]
    pub max_items: usize,
}

fn default_one() -> usize {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectNodeSpec {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectorTypeSpec {
    pub id: String,
    pub label: String,
    #[serde(default = "default_true")]
    pub directed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CorrectConnection {
    pub from_id: String,
    pub to_id: String,
    pub connector_id: String,
}

/// Candidate's submitted answer for any of the question variants.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UserAnswer {
    MultipleChoice {
        selected_ids: Vec<String>,
    },
    FillInTheBlank {
        text: String,
    },
    SelectAndPlace {
        /// Map of `dropzone_id -> draggable_id`.
        placements: HashMap<String, String>,
    },
    PointAndShoot {
        x: f64,
        y: f64,
    },
    HotArea {
        selected_region_ids: Vec<String>,
    },
    CreateATree {
        /// Map of `node_id -> list of choice_ids`.
        assignments: HashMap<String, Vec<String>>,
    },
    BuildListAndReorder {
        ordered_ids: Vec<String>,
    },
    DropAndConnect {
        placed_nodes: HashMap<String, Point2D>,
        links: Vec<CorrectConnection>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2D {
    pub x: f64,
    pub y: f64,
}

/// Five exam selection modes from VCEPlayer's Start Exam dialog.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ExamMode {
    All,
    SelectedSections { section_ids: Vec<String> },
    RandomCount { count: usize },
    QuestionRange { start: usize, end: usize },
    IncorrectAtLeast { min_wrong_count: u32 },
}

/// Launch configuration sent when starting an exam session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExamLaunchOptions {
    pub candidate_name: String,
    pub mode: ExamMode,
    #[serde(default)]
    pub training_mode: bool,
    #[serde(default)]
    pub randomize_questions: bool,
    #[serde(default)]
    pub randomize_choices: bool,
    #[serde(default = "default_true")]
    pub timer_on: bool,
    #[serde(default)]
    pub custom_time_limit_minutes: Option<u32>,
}

/// Summary score report produced at exam end.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreReport {
    pub exam_title: String,
    pub exam_number: String,
    pub candidate_name: String,
    pub elapsed_sec: u64,
    pub passing_score: u32,
    pub candidate_score: u32,
    pub passed: bool,
    pub total_questions: usize,
    pub correct_count: usize,
    pub incorrect_count: usize,
    pub incomplete_count: usize,
    pub marked_count: usize,
    pub sections: Vec<SectionScore>,
    pub question_results: Vec<QuestionResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionScore {
    pub section_id: String,
    pub section_title: String,
    pub total_questions: usize,
    pub correct_count: usize,
    pub score_percent: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestionResult {
    pub question_id: String,
    pub section_id: String,
    pub is_correct: bool,
    pub is_incomplete: bool,
    pub is_marked: bool,
}
