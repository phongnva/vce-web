use crate::model::{ExamLaunchOptions, ExamMode, ExamPackage, ExamType, Question, QuestionKind};
use rand::seq::SliceRandom;
use std::collections::{HashMap, HashSet};

/// Filters and orders questions according to VCEPlayer's 5 Exam Modes and randomization options.
pub fn select_questions(
    pkg: &ExamPackage,
    options: &ExamLaunchOptions,
    wrong_counts: &HashMap<String, u32>,
) -> Vec<Question> {
    let mut selected: Vec<Question> = if pkg.exam_type == ExamType::CaseStudy {
        // Case study exams always run all questions in full mode, matching VCEPlayer behavior.
        pkg.questions.clone()
    } else {
        match &options.mode {
            ExamMode::All => pkg.questions.clone(),
            ExamMode::SelectedSections { section_ids } => {
                let allowed: HashSet<&str> = section_ids.iter().map(String::as_str).collect();
                pkg.questions
                    .iter()
                    .filter(|q| allowed.contains(q.section_id.as_str()))
                    .cloned()
                    .collect()
            }
            ExamMode::RandomCount { count } => {
                let mut pool = pkg.questions.clone();
                if options.randomize_questions {
                    let mut rng = rand::thread_rng();
                    pool.shuffle(&mut rng);
                }
                pool.into_iter().take(*count).collect()
            }
            ExamMode::QuestionRange { start, end } => {
                if pkg.questions.is_empty() || *start == 0 || *start > *end {
                    Vec::new()
                } else {
                    let from = start.saturating_sub(1).min(pkg.questions.len());
                    let to = (*end).min(pkg.questions.len());
                    pkg.questions[from..to].to_vec()
                }
            }
            ExamMode::IncorrectAtLeast { min_wrong_count } => pkg
                .questions
                .iter()
                .filter(|q| wrong_counts.get(&q.id).copied().unwrap_or(0) >= *min_wrong_count)
                .cloned()
                .collect(),
        }
    };

    // Apply question-order shuffling when requested (except QuestionRange unless explicitly toggled).
    if options.randomize_questions && !matches!(options.mode, ExamMode::RandomCount { .. }) {
        let mut rng = rand::thread_rng();
        selected.shuffle(&mut rng);
    }

    // Apply per-question choice shuffling where `allow_shuffle` is true.
    if options.randomize_choices {
        let mut rng = rand::thread_rng();
        for q in &mut selected {
            if let QuestionKind::MultipleChoice {
                choices,
                allow_shuffle: true,
                ..
            } = &mut q.kind
            {
                choices.shuffle(&mut rng);
            }
        }
    }

    selected
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::build_sample_exam;

    #[test]
    fn filters_by_section_and_range() {
        let pkg = build_sample_exam();
        let opts_sec = ExamLaunchOptions {
            candidate_name: "Tester".into(),
            mode: ExamMode::SelectedSections {
                section_ids: vec!["sec-core".into()],
            },
            training_mode: false,
            randomize_questions: false,
            randomize_choices: false,
            timer_on: true,
            custom_time_limit_minutes: None,
        };
        let sec_qs = select_questions(&pkg, &opts_sec, &HashMap::new());
        assert!(!sec_qs.is_empty());
        assert!(sec_qs.iter().all(|q| q.section_id == "sec-core"));

        let opts_range = ExamLaunchOptions {
            mode: ExamMode::QuestionRange { start: 2, end: 4 },
            ..opts_sec
        };
        let range_qs = select_questions(&pkg, &opts_range, &HashMap::new());
        assert_eq!(range_qs.len(), 3);
        assert_eq!(range_qs[0].id, pkg.questions[1].id);
    }

    #[test]
    fn filters_incorrect_questions() {
        let pkg = build_sample_exam();
        let mut wrongs = HashMap::new();
        wrongs.insert(pkg.questions[0].id.clone(), 2);
        wrongs.insert(pkg.questions[1].id.clone(), 1);
        let opts = ExamLaunchOptions {
            candidate_name: "Tester".into(),
            mode: ExamMode::IncorrectAtLeast { min_wrong_count: 2 },
            training_mode: false,
            randomize_questions: false,
            randomize_choices: false,
            timer_on: false,
            custom_time_limit_minutes: None,
        };
        let res = select_questions(&pkg, &opts, &wrongs);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id, pkg.questions[0].id);
    }
}
