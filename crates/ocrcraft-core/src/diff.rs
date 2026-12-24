use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffTag {
    Equal,
    Insert,
    Delete,
    Replace,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffHunk {
    pub tag: DiffTag,
    pub left_line: Option<usize>,
    pub right_line: Option<usize>,
    pub left_text: String,
    pub right_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffSummary {
    pub equal_lines: usize,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub changed_lines: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffReport {
    pub left_label: String,
    pub right_label: String,
    pub similarity_percent: f64,
    pub summary: DiffSummary,
    pub hunks: Vec<DiffHunk>,
    pub unified_diff: String,
}

pub fn compare_texts(
    left_text: &str,
    right_text: &str,
    left_label: &str,
    right_label: &str,
) -> DiffReport {
    let left_lines: Vec<&str> = left_text.lines().collect();
    let right_lines: Vec<&str> = right_text.lines().collect();
    let max_len = left_lines.len().max(right_lines.len());

    let mut hunks = Vec::with_capacity(max_len);
    let mut equal_lines = 0usize;
    let mut added_lines = 0usize;
    let mut removed_lines = 0usize;
    let mut changed_lines = 0usize;
    let mut unified = Vec::new();
    unified.push(format!("--- {left_label}"));
    unified.push(format!("+++ {right_label}"));

    for i in 0..max_len {
        match (left_lines.get(i), right_lines.get(i)) {
            (Some(&l), Some(&r)) if l == r => {
                equal_lines += 1;
                hunks.push(DiffHunk {
                    tag: DiffTag::Equal,
                    left_line: Some(i + 1),
                    right_line: Some(i + 1),
                    left_text: l.to_string(),
                    right_text: r.to_string(),
                });
                unified.push(format!(" {l}"));
            }
            (Some(&l), Some(&r)) => {
                changed_lines += 1;
                hunks.push(DiffHunk {
                    tag: DiffTag::Replace,
                    left_line: Some(i + 1),
                    right_line: Some(i + 1),
                    left_text: l.to_string(),
                    right_text: r.to_string(),
                });
                unified.push(format!("-{l}"));
                unified.push(format!("+{r}"));
            }
            (Some(&l), None) => {
                removed_lines += 1;
                hunks.push(DiffHunk {
                    tag: DiffTag::Delete,
                    left_line: Some(i + 1),
                    right_line: None,
                    left_text: l.to_string(),
                    right_text: String::new(),
                });
                unified.push(format!("-{l}"));
            }
            (None, Some(&r)) => {
                added_lines += 1;
                hunks.push(DiffHunk {
                    tag: DiffTag::Insert,
                    left_line: None,
                    right_line: Some(i + 1),
                    left_text: String::new(),
                    right_text: r.to_string(),
                });
                unified.push(format!("+{r}"));
            }
            (None, None) => {}
        }
    }

    let similarity_percent = if max_len == 0 {
        100.0
    } else {
        ((equal_lines as f64 / max_len as f64) * 10000.0).round() / 100.0
    };

    DiffReport {
        left_label: left_label.to_string(),
        right_label: right_label.to_string(),
        similarity_percent,
        summary: DiffSummary {
            equal_lines,
            added_lines,
            removed_lines,
            changed_lines,
        },
        hunks,
        unified_diff: unified.join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_documents_report_100_percent() {
        let rep = compare_texts("line 1\nline 2", "line 1\nline 2", "A", "B");
        assert!((rep.similarity_percent - 100.0).abs() < f64::EPSILON);
        assert_eq!(rep.summary.equal_lines, 2);
        assert_eq!(rep.summary.changed_lines, 0);
    }

    #[test]
    fn modified_and_added_lines_are_classified() {
        let rep = compare_texts("alpha\nbeta", "alpha\nBETA\ngamma", "Old", "New");
        assert_eq!(rep.summary.equal_lines, 1);
        assert_eq!(rep.summary.changed_lines, 1);
        assert_eq!(rep.summary.added_lines, 1);
        assert!(rep.unified_diff.contains("-beta"));
        assert!(rep.unified_diff.contains("+BETA"));
        assert!(rep.unified_diff.contains("+gamma"));
    }
}
