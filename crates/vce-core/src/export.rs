use crate::model::ScoreReport;
use serde::{Deserialize, Serialize};

/// Persisted history record suitable for CSV/XML/JSON/RTF export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryExportRecord {
    pub id: i64,
    pub exam_name: String,
    pub exam_number: String,
    pub candidate_name: String,
    pub exam_datetime: String,
    pub elapsed_sec: i64,
    pub passing_score: i64,
    pub candidate_score: i64,
    pub passed: bool,
    pub not_finished: bool,
}

fn escape_csv(val: &str) -> String {
    if val.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", val.replace('"', "\"\""))
    } else {
        val.to_string()
    }
}

fn escape_xml(val: &str) -> String {
    val.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Exports history records as RFC 4180 CSV.
pub fn export_history_csv(records: &[HistoryExportRecord]) -> String {
    let mut out = String::from(
        "id,exam_name,exam_number,candidate_name,exam_datetime,elapsed_sec,passing_score,candidate_score,passed,not_finished\n",
    );
    for r in records {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}\n",
            r.id,
            escape_csv(&r.exam_name),
            escape_csv(&r.exam_number),
            escape_csv(&r.candidate_name),
            escape_csv(&r.exam_datetime),
            r.elapsed_sec,
            r.passing_score,
            r.candidate_score,
            r.passed,
            r.not_finished
        ));
    }
    out
}

/// Exports history records as XML.
pub fn export_history_xml(records: &[HistoryExportRecord]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<history>\n");
    for r in records {
        out.push_str(&format!(
            "  <record id=\"{}\">\n    <exam_name>{}</exam_name>\n    <exam_number>{}</exam_number>\n    <candidate_name>{}</candidate_name>\n    <exam_datetime>{}</exam_datetime>\n    <elapsed_sec>{}</elapsed_sec>\n    <passing_score>{}</passing_score>\n    <candidate_score>{}</candidate_score>\n    <passed>{}</passed>\n    <not_finished>{}</not_finished>\n  </record>\n",
            r.id,
            escape_xml(&r.exam_name),
            escape_xml(&r.exam_number),
            escape_xml(&r.candidate_name),
            escape_xml(&r.exam_datetime),
            r.elapsed_sec,
            r.passing_score,
            r.candidate_score,
            r.passed,
            r.not_finished
        ));
    }
    out.push_str("</history>\n");
    out
}

/// Exports a single score report as RTF (matching VCEPlayer's RTF Score Report export).
pub fn export_score_report_rtf(report: &ScoreReport) -> String {
    let grade = if report.passed { "PASS" } else { "FAIL" };
    let mut rtf = String::from(
        r"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}}\fs22 \b Examination Score Report \b0\par\par ",
    );
    rtf.push_str(&format!(
        r"\b Exam:\b0  {} ({})\par \b Candidate:\b0  {}\par \b Score:\b0  {} / Passing: {} (\b {}\b0 )\par \b Correct:\b0  {}/{} | \b Elapsed:\b0  {}s\par\par ",
        report.exam_title,
        report.exam_number,
        report.candidate_name,
        report.candidate_score,
        report.passing_score,
        grade,
        report.correct_count,
        report.total_questions,
        report.elapsed_sec
    ));
    if !report.sections.is_empty() {
        rtf.push_str(r"\b Section Breakdown:\b0\par ");
        for sec in &report.sections {
            rtf.push_str(&format!(
                r"- {}: {}% ({}/{})\par ",
                sec.section_title, sec.score_percent, sec.correct_count, sec.total_questions
            ));
        }
    }
    rtf.push('}');
    rtf
}
