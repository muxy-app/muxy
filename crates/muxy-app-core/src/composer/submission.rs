use super::ImageAttachment;
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageSubmissionStrategy {
    #[default]
    Clipboard,
    InlinePath,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SubmissionSegment {
    Text(String),
    LocalPath(String),
    CopiedImage { number: u64, filename: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubmissionSnapshot {
    pub text: String,
    pub revision: u64,
    pub selection: Option<Range<usize>>,
    pub file_paths: Vec<String>,
    pub image_attachments: Vec<ImageAttachment>,
    pub append_return: bool,
    pub image_strategy: ImageSubmissionStrategy,
    pub target_pane_ids: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubmissionPlan {
    pub revision: u64,
    pub selection: Option<Range<usize>>,
    pub segments: Vec<SubmissionSegment>,
    pub append_return: bool,
    pub image_strategy: ImageSubmissionStrategy,
    pub target_pane_ids: Vec<String>,
}

impl SubmissionPlan {
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }
}

pub fn sent_selection(text: &str, selection: Option<Range<usize>>) -> Option<Range<usize>> {
    let mut range =
        selection.filter(|range| !range.is_empty() && text.get(range.clone()).is_some())?;
    for placeholder in placeholder_ranges(text) {
        if placeholder.start < range.start && range.start < placeholder.end {
            range.start = placeholder.start;
        }
        if placeholder.start < range.end && range.end < placeholder.end {
            range.end = placeholder.end;
        }
    }
    (!text[range.clone()].trim().is_empty()).then_some(range)
}

fn placeholder_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut cursor = 0;
    while let Some(relative) = text[cursor..].find("[Image ") {
        let start = cursor + relative;
        let number = start + "[Image ".len();
        let Some(relative_end) = text[number..].find(']') else {
            break;
        };
        let end = number + relative_end;
        if text[number..end].parse::<u64>().is_ok() {
            ranges.push(start..end + 1);
        }
        cursor = end + 1;
    }
    ranges
}

pub fn plan_submission(snapshot: SubmissionSnapshot) -> SubmissionPlan {
    let selection = sent_selection(&snapshot.text, snapshot.selection.clone());
    let selected = selection.clone().map(|range| &snapshot.text[range]);
    let body = selected.unwrap_or(&snapshot.text);
    let body_is_blank = body.trim().is_empty();
    let mut segments = Vec::new();
    if selected.is_none() {
        let mut seen = HashSet::new();
        for path in &snapshot.file_paths {
            if !seen.insert(path) {
                continue;
            }
            if !segments.is_empty() {
                push_text(&mut segments, " ");
            }
            segments.push(SubmissionSegment::LocalPath(path.clone()));
        }
    }
    if !body_is_blank {
        if !segments.is_empty() {
            push_text(&mut segments, " ");
        }
        let images = snapshot
            .image_attachments
            .iter()
            .map(|attachment| (attachment.number, attachment.filename.as_str()))
            .collect::<BTreeMap<_, _>>();
        parse_body(body, &images, &mut segments);
    }
    SubmissionPlan {
        revision: snapshot.revision,
        selection,
        segments,
        append_return: snapshot.append_return,
        image_strategy: snapshot.image_strategy,
        target_pane_ids: snapshot.target_pane_ids,
    }
}

fn parse_body(body: &str, images: &BTreeMap<u64, &str>, segments: &mut Vec<SubmissionSegment>) {
    let mut cursor = 0;
    while let Some(relative) = body[cursor..].find("[Image ") {
        let start = cursor + relative;
        let number_start = start + "[Image ".len();
        let Some(relative_end) = body[number_start..].find(']') else {
            break;
        };
        let end = number_start + relative_end;
        let raw = &body[number_start..end];
        let Ok(number) = raw.parse::<u64>() else {
            push_text(segments, &body[cursor..=end]);
            cursor = end + 1;
            continue;
        };
        push_text(segments, &body[cursor..start]);
        if let Some(filename) = images.get(&number) {
            segments.push(SubmissionSegment::CopiedImage {
                number,
                filename: (*filename).to_owned(),
            });
        } else {
            push_text(segments, &body[start..=end]);
        }
        cursor = end + 1;
    }
    push_text(segments, &body[cursor..]);
}

fn push_text(segments: &mut Vec<SubmissionSegment>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(SubmissionSegment::Text(current)) = segments.last_mut() {
        current.push_str(text);
    } else {
        segments.push(SubmissionSegment::Text(text.to_owned()));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn snapshot(text: &str) -> SubmissionSnapshot {
        SubmissionSnapshot {
            text: text.to_owned(),
            revision: 7,
            selection: None,
            file_paths: Vec::new(),
            image_attachments: Vec::new(),
            append_return: true,
            image_strategy: ImageSubmissionStrategy::Clipboard,
            target_pane_ids: vec!["pane-a".to_owned()],
        }
    }

    #[test]
    fn a_selection_that_cuts_an_image_placeholder_sends_the_whole_image() {
        let text = "Look at [Image 1] please";
        let image = ImageAttachment {
            number: 1,
            filename: "AAAAAAAA-BBBB-4CCC-8DDD-EEEEEEEEEEEE.png".to_owned(),
        };
        for (selected, sent) in [(0..16, 0..17), (10..24, 8..24), (12..14, 8..17)] {
            let mut value = snapshot(text);
            value.selection = Some(selected);
            value.image_attachments = vec![image.clone()];
            let plan = plan_submission(value);
            assert_eq!(plan.selection, Some(sent));
            assert!(plan.segments.iter().any(|segment| matches!(
                segment,
                SubmissionSegment::CopiedImage { number: 1, .. }
            )));
        }
    }

    #[test]
    fn a_cursor_inside_an_image_placeholder_sends_the_whole_draft() {
        let mut value = snapshot("Look at [Image 1] please");
        value.selection = Some(12..12);
        value.file_paths = vec!["notes.md".to_owned()];
        let plan = plan_submission(value);
        assert_eq!(plan.selection, None);
        assert!(plan.segments.iter().any(
            |segment| matches!(segment, SubmissionSegment::Text(text) if text.contains("please"))
        ));
        assert!(plan.segments.iter().any(
            |segment| matches!(segment, SubmissionSegment::LocalPath(path) if path == "notes.md")
        ));
    }

    #[test]
    fn image_tokens_preserve_order_and_unknown_or_invalid_tokens_remain_literal() {
        let mut value = snapshot("a[Image 2]b[Image 9]c[Image x]d[Image 2]");
        value.image_attachments = vec![ImageAttachment {
            number: 2,
            filename: "AAAAAAAA-BBBB-4CCC-8DDD-EEEEEEEEEEEE.png".to_owned(),
        }];
        assert_eq!(
            plan_submission(value).segments,
            [
                SubmissionSegment::Text("a".to_owned()),
                SubmissionSegment::CopiedImage {
                    number: 2,
                    filename: "AAAAAAAA-BBBB-4CCC-8DDD-EEEEEEEEEEEE.png".to_owned(),
                },
                SubmissionSegment::Text("b[Image 9]c[Image x]d".to_owned()),
                SubmissionSegment::CopiedImage {
                    number: 2,
                    filename: "AAAAAAAA-BBBB-4CCC-8DDD-EEEEEEEEEEEE.png".to_owned(),
                },
            ]
        );
    }
}
