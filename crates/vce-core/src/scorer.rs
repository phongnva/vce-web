use crate::model::{
    CorrectConnection, ExamPackage, Question, QuestionKind, QuestionResult, ScoreReport,
    SectionScore, UserAnswer,
};
use std::collections::{HashMap, HashSet};

/// Evaluates whether a single user answer matches the question's ground truth.
pub fn is_answer_correct(question: &Question, answer: Option<&UserAnswer>) -> bool {
    let Some(ans) = answer else {
        return false;
    };

    match (&question.kind, ans) {
        (
            QuestionKind::MultipleChoice { correct_ids, .. },
            UserAnswer::MultipleChoice { selected_ids },
        ) => {
            let expected: HashSet<&str> = correct_ids.iter().map(String::as_str).collect();
            let actual: HashSet<&str> = selected_ids.iter().map(String::as_str).collect();
            !expected.is_empty() && expected == actual
        }
        (
            QuestionKind::FillInTheBlank {
                accepted_answers,
                case_sensitive,
            },
            UserAnswer::FillInTheBlank { text },
        ) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return false;
            }
            accepted_answers.iter().any(|acc| {
                if *case_sensitive {
                    trimmed == acc.trim()
                } else {
                    trimmed.eq_ignore_ascii_case(acc.trim())
                }
            })
        }
        (
            QuestionKind::SelectAndPlace {
                correct_mapping, ..
            },
            UserAnswer::SelectAndPlace { placements },
        ) => placements.len() == correct_mapping.len() && placements == correct_mapping,
        (
            QuestionKind::PointAndShoot { target_rects, .. },
            UserAnswer::PointAndShoot { x, y },
        ) => target_rects
            .iter()
            .any(|r| *x >= r.x && *x <= r.x + r.w && *y >= r.y && *y <= r.y + r.h),
        (
            QuestionKind::HotArea {
                correct_region_ids, ..
            },
            UserAnswer::HotArea {
                selected_region_ids,
            },
        ) => {
            let expected: HashSet<&str> = correct_region_ids.iter().map(String::as_str).collect();
            let actual: HashSet<&str> = selected_region_ids.iter().map(String::as_str).collect();
            !expected.is_empty() && expected == actual
        }
        (
            QuestionKind::CreateATree {
                correct_assignments,
                ..
            },
            UserAnswer::CreateATree { assignments },
        ) => {
            // Check every node with expected assignments matches as a set (or exact items).
            correct_assignments.iter().all(|(node_id, expected_items)| {
                let expected_set: HashSet<&str> =
                    expected_items.iter().map(String::as_str).collect();
                let actual_set: HashSet<&str> = assignments
                    .get(node_id)
                    .map(|v| v.iter().map(String::as_str).collect())
                    .unwrap_or_default();
                expected_set == actual_set
            }) && assignments.iter().all(|(node_id, actual_items)| {
                actual_items.is_empty() || correct_assignments.contains_key(node_id)
            })
        }
        (
            QuestionKind::BuildListAndReorder { correct_order, .. },
            UserAnswer::BuildListAndReorder { ordered_ids },
        ) => ordered_ids == correct_order,
        (
            QuestionKind::DropAndConnect {
                correct_links,
                connector_types,
                ..
            },
            UserAnswer::DropAndConnect { links, .. },
        ) => {
            let directed_map: HashMap<&str, bool> = connector_types
                .iter()
                .map(|c| (c.id.as_str(), c.directed))
                .collect();
            let normalize = |c: &CorrectConnection| -> (String, String, String) {
                let is_directed = directed_map
                    .get(c.connector_id.as_str())
                    .copied()
                    .unwrap_or(true);
                if is_directed || c.from_id <= c.to_id {
                    (c.from_id.clone(), c.to_id.clone(), c.connector_id.clone())
                } else {
                    (c.to_id.clone(), c.from_id.clone(), c.connector_id.clone())
                }
            };
            let expected: HashSet<_> = correct_links.iter().map(normalize).collect();
            let actual: HashSet<_> = links.iter().map(normalize).collect();
            !expected.is_empty() && expected == actual
        }
        _ => false,
    }
}

/// Returns `true` when an answer slot has no user interaction yet.
pub fn is_answer_incomplete(answer: Option<&UserAnswer>) -> bool {
    let Some(ans) = answer else {
        return true;
    };
    match ans {
        UserAnswer::MultipleChoice { selected_ids } => selected_ids.is_empty(),
        UserAnswer::FillInTheBlank { text } => text.trim().is_empty(),
        UserAnswer::SelectAndPlace { placements } => placements.is_empty(),
        UserAnswer::PointAndShoot { .. } => false,
        UserAnswer::HotArea {
            selected_region_ids,
        } => selected_region_ids.is_empty(),
        UserAnswer::CreateATree { assignments } => assignments.values().all(|v| v.is_empty()),
        UserAnswer::BuildListAndReorder { ordered_ids } => ordered_ids.is_empty(),
        UserAnswer::DropAndConnect { links, .. } => links.is_empty(),
    }
}

/// Computes the full VCEPlayer-style ScoreReport (0..1000 scale, matching certification exams).
pub fn grade_exam(
    pkg: &ExamPackage,
    questions: &[Question],
    answers: &HashMap<String, UserAnswer>,
    marked_ids: &HashSet<String>,
    candidate_name: &str,
    elapsed_sec: u64,
) -> ScoreReport {
    let section_titles: HashMap<&str, &str> = pkg
        .sections
        .iter()
        .map(|s| (s.id.as_str(), s.title.as_str()))
        .collect();

    let mut total_points: u64 = 0;
    let mut earned_points: u64 = 0;
    let mut correct_count = 0usize;
    let mut incorrect_count = 0usize;
    let mut incomplete_count = 0usize;
    let mut marked_count = 0usize;

    let mut section_totals: HashMap<String, (usize, usize)> = HashMap::new();
    let mut question_results = Vec::with_capacity(questions.len());

    for q in questions {
        let ans = answers.get(&q.id);
        let is_incomplete = is_answer_incomplete(ans);
        let is_correct = !is_incomplete && is_answer_correct(q, ans);
        let is_marked = marked_ids.contains(&q.id);

        total_points += u64::from(q.points);
        if is_correct {
            earned_points += u64::from(q.points);
            correct_count += 1;
        } else {
            incorrect_count += 1;
        }
        if is_incomplete {
            incomplete_count += 1;
        }
        if is_marked {
            marked_count += 1;
        }

        let entry = section_totals.entry(q.section_id.clone()).or_insert((0, 0));
        entry.0 += 1;
        if is_correct {
            entry.1 += 1;
        }

        question_results.push(QuestionResult {
            question_id: q.id.clone(),
            section_id: q.section_id.clone(),
            is_correct,
            is_incomplete,
            is_marked,
        });
    }

    // Standard certification 1000-point scale (or 100 if passing_score <= 100).
    let scale = if pkg.passing_score <= 100 { 100 } else { 1000 };
    let candidate_score = if total_points == 0 {
        0
    } else {
        ((earned_points * scale) / total_points) as u32
    };

    let mut sections = Vec::new();
    for sec in &pkg.sections {
        if let Some((tot, corr)) = section_totals.get(&sec.id) {
            let pct = if *tot == 0 {
                0
            } else {
                ((*corr * 100) / *tot) as u32
            };
            sections.push(SectionScore {
                section_id: sec.id.clone(),
                section_title: (*section_titles.get(sec.id.as_str()).unwrap_or(&"General"))
                    .to_string(),
                total_questions: *tot,
                correct_count: *corr,
                score_percent: pct,
            });
        }
    }

    ScoreReport {
        exam_title: pkg.title.clone(),
        exam_number: pkg.exam_number.clone(),
        candidate_name: candidate_name.to_string(),
        elapsed_sec,
        passing_score: pkg.passing_score,
        candidate_score,
        passed: candidate_score >= pkg.passing_score,
        total_questions: questions.len(),
        correct_count,
        incorrect_count,
        incomplete_count,
        marked_count,
        sections,
        question_results,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Point2D;
    use crate::parser::build_sample_exam;

    #[test]
    fn grades_all_nine_question_types_accurately() {
        let pkg = build_sample_exam();
        let mut answers = HashMap::new();

        answers.insert(
            "q-mc-single".into(),
            UserAnswer::MultipleChoice {
                selected_ids: vec!["b".into()],
            },
        );
        answers.insert(
            "q-mc-multi".into(),
            UserAnswer::MultipleChoice {
                selected_ids: vec!["a".into(), "c".into()],
            },
        );
        answers.insert(
            "q-fib".into(),
            UserAnswer::FillInTheBlank {
                text: "443".into(),
            },
        );
        answers.insert(
            "q-sap".into(),
            UserAnswer::SelectAndPlace {
                placements: HashMap::from([
                    ("dz-1".into(), "drag-tls".into()),
                    ("dz-2".into(), "drag-ssh".into()),
                ]),
            },
        );
        answers.insert(
            "q-pas".into(),
            UserAnswer::PointAndShoot { x: 250.0, y: 120.0 },
        );
        answers.insert(
            "q-hot".into(),
            UserAnswer::HotArea {
                selected_region_ids: vec!["reg-fw".into()],
            },
        );
        answers.insert(
            "q-tree".into(),
            UserAnswer::CreateATree {
                assignments: HashMap::from([
                    ("node-l2-a".into(), vec!["ch-auth".into()]),
                    ("node-l2-b".into(), vec!["ch-audit".into()]),
                ]),
            },
        );
        answers.insert(
            "q-build".into(),
            UserAnswer::BuildListAndReorder {
                ordered_ids: vec!["step-1".into(), "step-2".into(), "step-3".into()],
            },
        );
        answers.insert(
            "q-dc".into(),
            UserAnswer::DropAndConnect {
                placed_nodes: HashMap::from([
                    ("n-client".into(), Point2D { x: 80.0, y: 120.0 }),
                    ("n-proxy".into(), Point2D { x: 260.0, y: 120.0 }),
                    ("n-api".into(), Point2D { x: 440.0, y: 120.0 }),
                ]),
                links: vec![
                    CorrectConnection {
                        from_id: "n-client".into(),
                        to_id: "n-proxy".into(),
                        connector_id: "conn-https".into(),
                    },
                    CorrectConnection {
                        from_id: "n-proxy".into(),
                        to_id: "n-api".into(),
                        connector_id: "conn-grpc".into(),
                    },
                ],
            },
        );

        let report = grade_exam(
            &pkg,
            &pkg.questions,
            &answers,
            &HashSet::new(),
            "PhongNVA",
            120,
        );
        assert_eq!(report.correct_count, pkg.questions.len());
        assert_eq!(report.candidate_score, 1000);
        assert!(report.passed);
    }
}
