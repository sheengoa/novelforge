#[derive(Debug, Clone, PartialEq)]
pub struct ChapterInput {
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QualityThresholds {
    pub expected_chapters: Option<usize>,
    pub min_chars: usize,
    pub max_chars: usize,
    pub max_paragraph_chars: usize,
    pub duplicate_prefix_similarity: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QualityFinding {
    pub code: String,
    pub chapter_index: Option<usize>,
    pub message: String,
    pub blocking: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QualityReport {
    pub chapter_lengths: Vec<usize>,
    pub findings: Vec<QualityFinding>,
}

impl QualityReport {
    pub fn has_blocking_errors(&self) -> bool {
        self.findings.iter().any(|finding| finding.blocking)
    }
}

pub fn check_chapters(chapters: &[ChapterInput], thresholds: QualityThresholds) -> QualityReport {
    let mut findings = Vec::new();
    if let Some(expected) = thresholds.expected_chapters {
        if chapters.len() != expected {
            findings.push(QualityFinding {
                code: "chapter_count".to_owned(),
                chapter_index: None,
                message: format!("expected={expected} actual={}", chapters.len()),
                blocking: true,
            });
        }
    }

    let mut bodies = Vec::new();
    let mut chapter_lengths = Vec::new();
    for (index, chapter) in chapters.iter().enumerate() {
        let normalized = normalize(&chapter.text);
        let char_count = normalized.chars().count();
        chapter_lengths.push(char_count);
        bodies.push(normalized);

        if char_count < thresholds.min_chars || char_count > thresholds.max_chars {
            findings.push(QualityFinding {
                code: "chapter_length_out_of_range".to_owned(),
                chapter_index: Some(index),
                message: format!(
                    "chars={char_count} min={} max={}",
                    thresholds.min_chars, thresholds.max_chars
                ),
                blocking: true,
            });
        }

        if chapter
            .text
            .split("\n\n")
            .map(|paragraph| paragraph.trim().chars().count())
            .any(|count| count > thresholds.max_paragraph_chars)
        {
            findings.push(QualityFinding {
                code: "long_paragraphs".to_owned(),
                chapter_index: Some(index),
                message: format!("max={}", thresholds.max_paragraph_chars),
                blocking: true,
            });
        }

        if has_english_sequence(&chapter.text) {
            findings.push(QualityFinding {
                code: "english_sequences".to_owned(),
                chapter_index: Some(index),
                message: "contains long English sequence".to_owned(),
                blocking: true,
            });
        }
    }

    for left in 0..bodies.len() {
        for right in (left + 1)..bodies.len() {
            if bodies[left]
                .chars()
                .count()
                .min(bodies[right].chars().count())
                < 500
            {
                continue;
            }
            let similarity = prefix_similarity(&bodies[left], &bodies[right]);
            if similarity >= thresholds.duplicate_prefix_similarity {
                findings.push(QualityFinding {
                    code: "chapter_similarity_too_high".to_owned(),
                    chapter_index: Some(right),
                    message: format!("chapter_a={} similarity={similarity:.3}", left + 1),
                    blocking: true,
                });
            }
        }
    }

    QualityReport {
        chapter_lengths,
        findings,
    }
}

fn normalize(value: &str) -> String {
    value.chars().filter(|ch| !ch.is_whitespace()).collect()
}

fn has_english_sequence(value: &str) -> bool {
    let mut run = 0usize;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric()
            || matches!(
                ch,
                ' ' | '_' | ',' | '.' | ';' | ':' | '!' | '?' | '(' | ')' | '\'' | '"' | '-'
            )
        {
            run += 1;
            if run >= 25 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

fn prefix_similarity(left: &str, right: &str) -> f32 {
    let min = left.chars().count().min(right.chars().count());
    let max = left.chars().count().max(right.chars().count());
    if min == 0 || max == 0 {
        return 0.0;
    }

    let same = left
        .chars()
        .zip(right.chars())
        .take_while(|(left, right)| left == right)
        .count();
    same as f32 / max as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_short_chapter() {
        let report = check_chapters(
            &[ChapterInput {
                title: "第 1 章".to_owned(),
                text: "太短。".to_owned(),
            }],
            QualityThresholds {
                expected_chapters: Some(1),
                min_chars: 7_000,
                max_chars: 10_000,
                max_paragraph_chars: 180,
                duplicate_prefix_similarity: 0.92,
            },
        );

        assert!(report.has_blocking_errors());
        assert!(report
            .findings
            .iter()
            .any(|finding| finding.code == "chapter_length_out_of_range"));
    }

    #[test]
    fn detects_repeated_chapters() {
        let repeated =
            "夜雨落在山门前，少年背着断剑登上石阶。\n\n他压住丹田里的火种，听见台下有人嘲笑。"
                .repeat(20);
        let report = check_chapters(
            &[
                ChapterInput {
                    title: "第 1 章".to_owned(),
                    text: repeated.to_owned(),
                },
                ChapterInput {
                    title: "第 2 章".to_owned(),
                    text: repeated.to_owned(),
                },
            ],
            QualityThresholds {
                expected_chapters: Some(2),
                min_chars: 1,
                max_chars: 1_000,
                max_paragraph_chars: 180,
                duplicate_prefix_similarity: 0.92,
            },
        );

        assert!(report
            .findings
            .iter()
            .any(|finding| finding.code == "chapter_similarity_too_high"));
    }

    #[test]
    fn ignores_similarity_for_short_samples() {
        let report = check_chapters(
            &[
                ChapterInput {
                    title: "第 1 章".to_owned(),
                    text: "夜雨落在山门前。".to_owned(),
                },
                ChapterInput {
                    title: "第 2 章".to_owned(),
                    text: "夜雨落在山门前。".to_owned(),
                },
            ],
            QualityThresholds {
                expected_chapters: Some(2),
                min_chars: 1,
                max_chars: 1_000,
                max_paragraph_chars: 180,
                duplicate_prefix_similarity: 0.92,
            },
        );

        assert!(!report
            .findings
            .iter()
            .any(|finding| finding.code == "chapter_similarity_too_high"));
    }
}
