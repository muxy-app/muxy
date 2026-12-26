use std::{collections::HashMap, ops::Range};

use muxy_app_core::opener::Target;
use muxy_protocol::{LinkSpan, Run};
use muxy_ui::runtime::{Context, Task};
use muxy_ui::task::then;

use super::{
    pane::TerminalPane,
    selection::{self, Point},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Candidate {
    pub(crate) row: isize,
    pub(crate) columns: Range<u16>,
    pub(crate) text: String,
    pub(crate) around: Vec<Stretch>,
    pub(crate) wider: Vec<Stretch>,
}

pub(crate) type Span = (isize, Range<u16>);
pub(crate) type Stretch = (Vec<Span>, String);

impl Candidate {
    pub(crate) fn resolve(
        &self,
        resolve: impl Fn(&str) -> Option<Target>,
        confirmed: impl Fn(&Target) -> bool,
    ) -> Option<(Target, Vec<Span>)> {
        self.around
            .iter()
            .find_map(|(spans, text)| Some((resolve(text).filter(&confirmed)?, spans.clone())))
            .or_else(|| {
                resolve(&self.text).map(|target| (target, vec![(self.row, self.columns.clone())]))
            })
            .or_else(|| {
                self.wider
                    .iter()
                    .find_map(|(spans, text)| Some((resolve(text)?, spans.clone())))
            })
    }
}

#[derive(Default)]
pub(crate) struct Hover {
    pub(crate) candidate: Option<Candidate>,
    pub(crate) target: Option<Target>,
    pub(crate) spans: Vec<Span>,
    task: Option<Task<()>>,
}

pub(crate) fn detect(runs: &[Run], point: Point, links: &[LinkSpan]) -> Option<Candidate> {
    if let Some(span) = links
        .iter()
        .find(|span| (span.start..span.end).contains(&point.column))
    {
        return Some(Candidate {
            row: point.row,
            columns: span.start..span.end,
            text: span.uri.clone(),
            around: Vec::new(),
            wider: Vec::new(),
        });
    }
    let mut text = String::new();
    let mut mapping = Vec::new();
    for (columns, value) in selection::cells(runs) {
        let start = text.len();
        text.push_str(value);
        if text.len() > 65536 {
            return None;
        }
        mapping.push((start..text.len(), columns));
    }
    let byte = mapping
        .iter()
        .find(|(_, columns)| columns.contains(&point.column))?
        .0
        .start;
    let mut start = 0;
    while start < text.len() {
        let character = text[start..].chars().next()?;
        if character.is_whitespace() {
            start += character.len_utf8();
            continue;
        }
        let quoted = matches!(character, '\'' | '"');
        let body = start + if quoted { character.len_utf8() } else { 0 };
        let end = text[body..]
            .char_indices()
            .find(|(_, c)| {
                if quoted {
                    *c == character
                } else {
                    c.is_whitespace()
                }
            })
            .map_or(text.len(), |(offset, _)| body + offset);
        let pointed = word_links(&text[body..end])
            .into_iter()
            .map(|link| body + link.start..body + link.end)
            .find(|link| link.contains(&byte));
        if let Some(link) = pointed
            && link.len() <= muxy_protocol::MAX_LINK_URI
        {
            let first = mapping
                .iter()
                .find(|(bytes, _)| bytes.contains(&link.start))?
                .1
                .start;
            let last = mapping
                .iter()
                .rev()
                .find(|(bytes, _)| bytes.start < link.end)?
                .1
                .end;
            return Some(Candidate {
                row: point.row,
                columns: first..last,
                text: text[link].into(),
                around: Vec::new(),
                wider: Vec::new(),
            });
        }
        start = end
            + if quoted && end < text.len() {
                character.len_utf8()
            } else {
                0
            };
    }
    None
}

fn word_links(word: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(offset) = ["https://", "http://", "file://"]
        .into_iter()
        .filter_map(|scheme| word[from..].find(scheme))
        .min()
    {
        let start = from + offset;
        from = start + url_length(&word[start..]);
        found.push(start..from);
    }
    if found.is_empty() {
        found.push(trim(word));
    }
    found
}

fn url_length(text: &str) -> usize {
    let mut closers = Vec::new();
    let end = text.char_indices().find_map(|(index, character)| {
        match character {
            '"' | '<' | '>' | '`' => return Some(index),
            '(' => closers.push(')'),
            '[' => closers.push(']'),
            '{' => closers.push('}'),
            ')' | ']' | '}' => return (closers.pop() != Some(character)).then_some(index),
            _ => {}
        }
        None
    });
    text[..end.unwrap_or(text.len())]
        .trim_end_matches(['.', ',', ';', '!', '\''])
        .len()
}

const WIDER_ROWS: isize = 3;
const WIDER_WORDS: usize = 10;
const WIDER_LIMIT: usize = 128;
const WIDER_PAIRS: usize = 8;
const WIDER_AROUND: usize = 16;
const WIDER_TAIL: usize = 32;

pub(crate) fn widen<'a>(
    row: impl Fn(isize) -> Option<&'a [Run]>,
    width: u16,
    point: Point,
) -> (Vec<Stretch>, Vec<Stretch>) {
    let line = |index: isize| {
        let cells = selection::cells(row(index)?);
        let blank = |cell: &(Range<u16>, &str)| cell.1.trim().is_empty();
        let first = cells.iter().position(|cell| !blank(cell))?;
        let last = cells.iter().rposition(|cell| !blank(cell))?;
        let full = last + 1 == cells.len() && cells[last].0.end >= width;
        Some((index, cells[first..=last].to_vec(), full))
    };
    let Some(pointed) = line(point.row) else {
        return Default::default();
    };
    let mut lines = std::collections::VecDeque::from([pointed]);
    for distance in 1..=WIDER_ROWS {
        match point.row.checked_sub(distance).and_then(line) {
            Some(above) => lines.push_front(above),
            None => break,
        }
    }
    for distance in 1..=WIDER_ROWS {
        match point.row.checked_add(distance).and_then(line) {
            Some(below) => lines.push_back(below),
            None => break,
        }
    }
    let stretches = |tight: bool| {
        let mut text = String::new();
        let mut mapping = Vec::new();
        let mut broken_in_word = false;
        for (index, cells, full) in &lines {
            let continues_word = tight || (broken_in_word && cells[0].0.start == 0);
            if !text.is_empty() && !continues_word {
                text.push(' ');
            }
            for (columns, value) in cells {
                let start = text.len();
                text.push_str(value);
                mapping.push((start..text.len(), *index, columns.clone()));
            }
            broken_in_word = *full;
        }
        if text.len() > 65536 {
            return Default::default();
        }
        let Some(byte) = mapping
            .iter()
            .find(|(_, index, columns)| *index == point.row && columns.contains(&point.column))
            .map(|(bytes, ..)| bytes.start)
        else {
            return Default::default();
        };
        let locate = |bytes: Range<usize>| {
            let mut spans: Vec<Span> = Vec::new();
            for (cell, index, columns) in &mapping {
                if cell.start >= bytes.end || cell.end <= bytes.start {
                    continue;
                }
                match spans.last_mut() {
                    Some((last, covered)) if last == index => covered.end = columns.end,
                    _ => spans.push((*index, columns.clone())),
                }
            }
            (spans, text[bytes].to_owned())
        };
        let (around, all) = wider(&text, byte);
        (
            around.into_iter().map(locate).collect::<Vec<_>>(),
            all.into_iter().map(locate).collect::<Vec<_>>(),
        )
    };
    let spaced = stretches(false);
    let tight = if lines.len() > 1 {
        stretches(true)
    } else {
        Default::default()
    };
    (
        merge(spaced.0, tight.0, WIDER_AROUND),
        merge(spaced.1, tight.1, WIDER_LIMIT),
    )
}

fn merge(spaced: Vec<Stretch>, tight: Vec<Stretch>, limit: usize) -> Vec<Stretch> {
    let mut merged = Vec::new();
    let (mut spaced, mut tight) = (spaced.into_iter(), tight.into_iter());
    loop {
        let (first, second) = (spaced.next(), tight.next());
        if first.is_none() && second.is_none() {
            break;
        }
        for stretch in [first, second].into_iter().flatten() {
            if merged.len() < limit && !merged.contains(&stretch) {
                merged.push(stretch);
            }
        }
    }
    merged
}

fn wider(text: &str, byte: usize) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut open = None;
    for (index, character) in text.char_indices() {
        match (character.is_whitespace(), open) {
            (true, Some(start)) => {
                words.push(start..index);
                open = None;
            }
            (false, None) => open = Some(index),
            _ => {}
        }
    }
    if let Some(start) = open {
        words.push(start..text.len());
    }
    let Some(pointed) = words.iter().position(|word| word.contains(&byte)) else {
        return Default::default();
    };
    let after = (words.len() - 1 - pointed).min(WIDER_WORDS);
    let path = |range: &Range<usize>| {
        !range.is_empty()
            && range.len() <= muxy_protocol::MAX_LINK_URI
            && !text[range.clone()].contains("://")
    };
    let pairs = enclosed(text, byte);
    let mut stretches: Vec<_> = pairs
        .iter()
        .map(|(_, inner)| inner.clone())
        .filter(path)
        .collect();
    'words: for before in 0..=pointed {
        for after in 0..=after {
            if stretches.len() == WIDER_LIMIT {
                break 'words;
            }
            let start = words[pointed - before].start;
            let value = trim(&text[start..words[pointed + after].end]);
            let value = start + value.start..start + value.end;
            if path(&value) {
                stretches.push(value);
            }
        }
    }
    let holds_brackets = |stretch: &&Range<usize>| {
        pairs
            .iter()
            .any(|(pair, _)| stretch.start < pair.start && stretch.end > pair.end)
    };
    let mut around: Vec<_> = stretches.iter().filter(holds_brackets).cloned().collect();
    around.sort_by_key(Range::len);
    around.truncate(WIDER_AROUND);
    (around, stretches)
}

fn enclosed(text: &str, byte: usize) -> Vec<(Range<usize>, Range<usize>)> {
    let mut open: Vec<(usize, char)> = Vec::new();
    let mut waiting = HashMap::<char, usize>::new();
    let mut pairs = Vec::new();
    for (index, character) in text.char_indices() {
        let opener = match character {
            '(' | '[' | '{' => {
                open.push((index, character));
                *waiting.entry(character).or_default() += 1;
                continue;
            }
            ')' => '(',
            ']' => '[',
            '}' => '{',
            '`' => '`',
            _ => continue,
        };
        if waiting.get(&opener).is_none_or(|&count| count == 0) {
            if character == '`' {
                open.push((index, character));
                *waiting.entry(character).or_default() += 1;
            }
            continue;
        }
        while let Some((start, found)) = open.pop() {
            *waiting.entry(found).or_default() -= 1;
            if found == opener {
                pairs.push(start + 1..index);
                break;
            }
        }
    }
    pairs
        .into_iter()
        .rev()
        .filter(|pair| pair.contains(&byte) && ends_word(&text[pair.end + 1..]))
        .take(WIDER_PAIRS)
        .map(|pair| {
            let inner = trim(&text[pair.clone()]);
            let inner = pair.start + inner.start..pair.start + inner.end;
            (pair, inner)
        })
        .filter(|(_, inner)| inner.contains(&byte))
        .collect()
}

fn ends_word(rest: &str) -> bool {
    rest.chars()
        .take_while(|character| !character.is_whitespace())
        .enumerate()
        .all(|(count, character)| {
            count < WIDER_TAIL && ".,;:!?\u{2026})]}>\"'`".contains(character)
        })
}

fn trim(text: &str) -> Range<usize> {
    let mut body = text.trim_start_matches(['(', '[', '<', '"', '\'', '`']);
    let start = text.len() - body.len();
    let punctuation = ['.', ',', ';', '!', '"', '\'', '>', '`'];
    body = body.trim_end_matches(punctuation);
    if !body.ends_with([')', ']', '}']) {
        return start..start + body.len();
    }
    let mut unopened = [('(', ')'), ('[', ']'), ('{', '}')].map(|(open, close)| {
        let closers = body.matches(close).count();
        (close, closers.saturating_sub(body.matches(open).count()))
    });
    loop {
        body = body.trim_end_matches(punctuation);
        let Some((_, count)) = unopened
            .iter_mut()
            .find(|(close, count)| *count > 0 && body.ends_with(*close))
        else {
            break;
        };
        *count -= 1;
        body = &body[..body.len() - 1];
    }
    start..start + body.len()
}

impl TerminalPane {
    fn link_at(&self, point: Point) -> Option<Candidate> {
        let grid = self.displayed_grid()?;
        let row = grid.history.len().checked_add_signed(point.row)?;
        let links = grid.content_links(row);
        let mut candidate = detect(grid.content_row(row)?, point, links)?;
        let explicit = links
            .iter()
            .any(|span| (span.start..span.end).contains(&point.column));
        if !explicit && !candidate.text.contains("://") {
            let history = grid.history.len();
            (candidate.around, candidate.wider) = widen(
                |row| grid.content_row(history.checked_add_signed(row)?),
                grid.size.cols,
                point,
            );
        }
        Some(candidate)
    }

    pub(super) fn resolve_hover(&mut self, point: Option<Point>, cx: &mut Context<Self>) {
        let candidate = point.and_then(|point| self.link_at(point));
        if self.link_hover.candidate == candidate {
            return;
        }
        self.link_hover = Hover {
            candidate: candidate.clone(),
            ..Hover::default()
        };
        cx.notify();
        let Some(candidate) = candidate else { return };
        if let Some(target) = Target::web_url(&candidate.text) {
            self.link_hover.target = Some(target);
            self.link_hover.spans = vec![(candidate.row, candidate.columns)];
            return;
        }
        let Some(context) = self.link_context() else {
            return;
        };
        if !context.server.is_local() {
            cx.emit(super::pane::PaneEvent::ResolveLink(candidate));
            return;
        }
        let wanted = candidate.clone();
        let Ok(result) = crate::opener::submit(move || {
            wanted.resolve(|text| crate::opener::resolve(text, &context), |_| true)
        }) else {
            return;
        };
        self.link_hover.task = Some(then(
            cx,
            async move { result.recv().await },
            move |pane, result, cx| {
                if let Ok(found) = result {
                    pane.link_resolved(&candidate, found, cx);
                }
            },
        ));
    }

    pub(crate) fn link_resolved(
        &mut self,
        candidate: &Candidate,
        found: Option<(Target, Vec<Span>)>,
        cx: &mut Context<Self>,
    ) {
        if self.link_hover.candidate.as_ref() == Some(candidate) {
            let (target, spans) = found.unzip();
            self.link_hover.target = target;
            self.link_hover.spans = spans.unwrap_or_default();
            cx.notify();
        }
    }

    pub(crate) fn link_context(&self) -> Option<muxy_app_core::opener::OpenContext> {
        let mut context = self.open_context.clone()?;
        if let Some(directory) = self.directory() {
            context.directory = directory;
        }
        Some(context)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn run(text: &str, width: u16) -> Run {
        Run {
            text: text.into(),
            width,
            style: muxy_protocol::Style::default(),
        }
    }

    #[test]
    fn detection_trims_punctuation_but_keeps_balanced_urls_and_file_locations() {
        for (text, expected) in [
            ("https://example.com/a?b=1.", "https://example.com/a?b=1"),
            ("(https://example.com/a_(b)).", "https://example.com/a_(b)"),
            ("'https://example.com',", "https://example.com"),
            ("url=https://example.com/a,", "https://example.com/a"),
            ("/etc/hosts", "/etc/hosts"),
            ("src/main.rs:12:3", "src/main.rs:12:3"),
            ("\"/tmp/my file.rs\"", "/tmp/my file.rs"),
            ("file:///tmp/my%20file.rs", "file:///tmp/my%20file.rs"),
            (
                "Fetch(https://example.com/files.md)",
                "https://example.com/files.md",
            ),
            (
                "Fetch(https://example.com/a_(b))",
                "https://example.com/a_(b)",
            ),
            ("[docs](https://example.com/a)", "https://example.com/a"),
            (
                "[https://example.com/a](https://example.com/b)",
                "https://example.com/a",
            ),
            (
                "[https://example.com/a](https://example.com/b)",
                "https://example.com/b",
            ),
            ("see[https://example.com/a]", "https://example.com/a"),
            ("{https://example.com/a}", "https://example.com/a"),
            ("(https://example.com/a.)", "https://example.com/a"),
            ("(https://example.com/a): see", "https://example.com/a"),
            ("`https://example.com/a`", "https://example.com/a"),
            (
                "<a href=\"https://example.com/a\">docs</a>",
                "https://example.com/a",
            ),
            ("Read(file:///tmp/a.rs)", "file:///tmp/a.rs"),
            ("http://[::1]:80/a?b=[c]", "http://[::1]:80/a?b=[c]"),
            (
                "https://example.com/?to=https://example.org/a",
                "https://example.com/?to=https://example.org/a",
            ),
            ("`src/main.rs`", "src/main.rs"),
            ("(src/main.rs.)", "src/main.rs"),
        ] {
            let byte = text.find(expected).unwrap();
            let candidate = detect(
                &[run(text, u16::try_from(text.len()).unwrap())],
                Point {
                    row: -1,
                    column: u16::try_from(byte + 2).unwrap(),
                },
                &[],
            )
            .unwrap();
            assert_eq!(candidate.text, expected, "{text}");
            assert_eq!(
                candidate.columns,
                u16::try_from(byte).unwrap()..u16::try_from(byte + expected.len()).unwrap()
            );
            assert_eq!(candidate.row, -1);
        }
    }

    fn found(rows: &[&str], width: u16, point: Point, file: &str) -> Option<(u32, Vec<Span>)> {
        opened(rows, width, point, &[file]).map(|(_, line, spans)| (line, spans))
    }

    fn opened(
        rows: &[&str],
        width: u16,
        point: Point,
        files: &[&str],
    ) -> Option<(String, u32, Vec<Span>)> {
        let rows: Vec<_> = rows
            .iter()
            .map(|text| [run(text, u16::try_from(text.len()).unwrap())])
            .collect();
        let row = |index: isize| Some(rows.get(usize::try_from(index).ok()?)?.as_slice());
        let mut candidate = detect(row(point.row)?, point, &[])?;
        (candidate.around, candidate.wider) = widen(row, width, point);
        let (target, spans) = candidate.resolve(
            |text| {
                Target::file(text, std::path::Path::new("/"), None, |path| {
                    files.iter().any(|file| path == std::path::Path::new(file))
                })
            },
            |_| true,
        )?;
        let Target::File(location) = target else {
            return None;
        };
        let path = location.path.to_string_lossy().into_owned();
        Some((path, location.line.unwrap_or(0), spans))
    }

    #[test]
    fn a_path_wins_over_the_bracketed_part_of_it_that_is_also_a_file() {
        for (path, columns) in [
            ("/tmp/report(draft copy)", &[4, 14, 16, 20, 22, 25][..]),
            ("/tmp/report (draft)", &[4, 14, 17, 21]),
        ] {
            let text = format!("see {path} now");
            let end = 4 + u16::try_from(path.len()).unwrap();
            let files = [path, "/draft copy", "/copy", "/draft"];
            for &column in columns {
                assert_eq!(
                    opened(&[&text], 80, Point { row: 0, column }, &files),
                    Some((path.into(), 0, vec![(0, 4..end)])),
                    "{text} column {column}"
                );
            }
        }
    }

    #[test]
    fn a_path_with_spaces_is_found_by_taking_in_the_words_around_it() {
        let text = "see /tmp/my dir/a b.rs:3, then";
        for column in [5, 12, 16, 19] {
            assert_eq!(
                found(&[text], 80, Point { row: 0, column }, "/tmp/my dir/a b.rs"),
                Some((3, vec![(0, 4..24)])),
                "column {column}"
            );
        }
    }

    #[test]
    fn a_path_is_followed_onto_the_rows_it_runs_over() {
        let wrapped = ["", "  /tmp/my dir/a", "  b c.rs:3 end", "", "c.rs"];
        for (row, column) in [(1, 4), (1, 10), (2, 2), (2, 5)] {
            assert_eq!(
                found(&wrapped, 80, Point { row, column }, "/tmp/my dir/a b c.rs"),
                Some((3, vec![(1, 2..15), (2, 2..10)])),
                "a break at a space, row {row} column {column}"
            );
        }
        let cut = ["see /tmp/l", "ong name.r", "s here"];
        for (row, column) in [(0, 6), (1, 1), (1, 6), (2, 0)] {
            assert_eq!(
                found(&cut, 10, Point { row, column }, "/tmp/long name.rs"),
                Some((0, vec![(0, 4..10), (1, 0..10), (2, 0..1)])),
                "a break inside a word, row {row} column {column}"
            );
        }
        let indented = ["  File: /tmp/dir/Presentation", "  s/over view.html"];
        for (row, column) in [(0, 10), (1, 3), (1, 9)] {
            assert_eq!(
                found(
                    &indented,
                    29,
                    Point { row, column },
                    "/tmp/dir/Presentations/over view.html"
                ),
                Some((0, vec![(0, 8..29), (1, 2..18)])),
                "a break inside a word of indented text, row {row} column {column}"
            );
        }
        assert_eq!(
            found(
                &wrapped,
                80,
                Point { row: 4, column: 1 },
                "/tmp/my dir/a b c.rs"
            ),
            None,
            "an empty row ends it"
        );
    }

    #[test]
    fn a_path_is_found_inside_the_brackets_or_backticks_around_it() {
        for (text, path) in [
            ("Read(src/main.rs)", "src/main.rs"),
            ("[main](src/main.rs)", "src/main.rs"),
            ("`src/main.rs`", "src/main.rs"),
            ("in:`src/main.rs`.", "src/main.rs"),
            ("see Read(src/main.rs), then more", "src/main.rs"),
            ("Read(\"src/main.rs\")", "src/main.rs"),
            ("Read(src/my dir/a.rs)", "src/my dir/a.rs"),
            ("app/(shop)/page.tsx", "app/(shop)/page.tsx"),
            ("Update(app/(shop)/page.tsx)", "app/(shop)/page.tsx"),
            ("Read(app/[id]/page.tsx)", "app/[id]/page.tsx"),
            ("a] b} Read(src/main.rs)", "src/main.rs"),
            ("([{ Read(src/main.rs)", "src/main.rs"),
            ("{[(x} Read(src/main.rs)", "src/main.rs"),
        ] {
            let start = u16::try_from(text.find(path).unwrap()).unwrap();
            let end = start + u16::try_from(path.len()).unwrap();
            for column in [start, start + 5, end - 1] {
                assert_eq!(
                    found(&[text], 80, Point { row: 0, column }, &format!("/{path}")),
                    Some((0, vec![(0, start..end)])),
                    "{text} column {column}"
                );
            }
        }
        assert_eq!(
            found(
                &["Read(src/main.rs:3)"],
                80,
                Point { row: 0, column: 8 },
                "/src/main.rs"
            ),
            Some((3, vec![(0, 5..18)]))
        );
        assert_eq!(
            found(
                &["Read(/tmp/di", "r/a.rs)"],
                12,
                Point { row: 1, column: 2 },
                "/tmp/dir/a.rs"
            ),
            Some((0, vec![(0, 5..12), (1, 0..6)]))
        );
        for (text, column, file) in [
            ("Read(src/main.rs)", 1, "/src/main.rs"),
            ("Read(src/main.rs)", 4, "/src/main.rs"),
            ("Read(src/main.rs)", 16, "/src/main.rs"),
            ("My (old)/notes.txt", 5, "/old"),
        ] {
            assert_eq!(
                found(&[text], 80, Point { row: 0, column }, file),
                None,
                "{text} column {column}"
            );
        }
    }

    #[test]
    fn the_longer_path_is_found_around_its_bracketed_part_wherever_it_runs() {
        for (rows, width, point, path, spans) in [
            (
                &["at /tmp/my big dir/report[draft copy].txt, then"][..],
                80,
                Point { row: 0, column: 34 },
                "/tmp/my big dir/report[draft copy].txt",
                vec![(0, 3..41)],
            ),
            (
                &["Read(/tmp/report{draft copy})"],
                80,
                Point { row: 0, column: 19 },
                "/tmp/report{draft copy}",
                vec![(0, 5..28)],
            ),
            (
                &["ls:", "/tmp/a b c/report(draft copy)"],
                80,
                Point { row: 1, column: 19 },
                "/tmp/a b c/report(draft copy)",
                vec![(1, 0..29)],
            ),
            (
                &["  /tmp/report(draft", "  copy) end"],
                80,
                Point { row: 0, column: 15 },
                "/tmp/report(draft copy)",
                vec![(0, 2..19), (1, 2..7)],
            ),
            (
                &["see /tmp/report(dr", "aft copy)"],
                18,
                Point { row: 1, column: 1 },
                "/tmp/report(draft copy)",
                vec![(0, 4..18), (1, 0..9)],
            ),
        ] {
            let files = [path, "/draft copy", "/aft copy)", "/aft copy"];
            assert_eq!(
                opened(rows, width, point, &files),
                Some((path.into(), 0, spans)),
                "{rows:?}"
            );
        }
    }

    #[test]
    fn an_unconfirmed_longer_path_does_not_replace_the_bracketed_part() {
        let rows = [run("/tmp/log Read(my file.rs)", 25)];
        let point = Point { row: 0, column: 15 };
        let mut candidate = detect(&rows, point, &[]).unwrap();
        (candidate.around, candidate.wider) = widen(|row| (row == 0).then_some(&rows), 80, point);
        let guess = |text: &str| {
            Target::file(text, std::path::Path::new("/"), None, |path| {
                path.starts_with("/tmp") || path == std::path::Path::new("/my file.rs")
            })
        };
        let spans = |confirmed: bool| {
            candidate
                .resolve(guess, |_| confirmed)
                .map(|(_, spans)| spans)
        };
        assert_eq!(spans(false), Some(vec![(0, 14..24)]));
        assert_eq!(spans(true), Some(vec![(0, 0..25)]));
    }

    #[test]
    fn detection_respects_server_cell_widths_and_prefers_explicit_links() {
        let runs = [
            run("界", 2),
            run("e\u{301}", 1),
            run(" https://example.com", 20),
        ];
        let point = Point { row: 0, column: 5 };
        assert_eq!(detect(&runs, point, &[]).unwrap().columns, 4..23);
        let links = [LinkSpan {
            start: 0,
            end: 10,
            uri: "https://osc.test".into(),
        }];
        assert_eq!(
            detect(&runs, point, &links).unwrap().text,
            "https://osc.test"
        );
        assert!(detect(&runs, Point { row: 0, column: 3 }, &[]).is_none());
    }
}
