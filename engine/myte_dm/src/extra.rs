//! Extra context: a long text that the session owner attaches to a round, for example the
//! record of a checkpoint that a debug agent examines. The engine does not put the text into
//! the context window of an agent. Agents read it in slices, through
//! [`KnifeTool`](crate::tools::KnifeTool). Templates read its size and outline as `extra`,
//! see [`crate::templating`].
//!
//! The text is markdown. Each ATX heading outside a fenced code block starts a
//! [`Section`]. The session owner sets the outline through its headings: it must fence
//! text that holds headings of its own, such as tool results.

use serde::Serialize;

/// The most sections that the rendered outline shows. The rest stay in the text.
pub const OUTLINE_MAX_SECTIONS: usize = 400;

/// The extra context of a round, split into lines. Line numbers are 1-based.
#[derive(Debug)]
pub struct ExtraContext {
    lines: Vec<String>,
    sections: Vec<Section>,
}

/// One heading of the extra context, and the lines it spans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Section {
    /// The heading level, 1 to 6.
    pub level: usize,
    pub title: String,
    /// The line of the heading.
    pub from: usize,
    /// The last line before the next heading of the same or a higher level.
    pub to: usize,
}

/// What templates read as `extra`.
#[derive(Debug, Serialize)]
pub struct ExtraSummary<'a> {
    /// The count of lines.
    pub lines: usize,
    pub bytes: usize,
    pub sections: &'a [Section],
    /// The sections as a markdown list, indented by level, with line ranges.
    pub outline: String,
}

/// A range of lines, cut by [`ExtraContext::cut`] or [`ExtraContext::find`].
#[derive(Debug, PartialEq, Eq)]
pub struct Cut {
    /// The numbered lines.
    pub text: String,
    /// The first line of the range.
    pub from: usize,
    /// The last line that the cut reached.
    pub to: usize,
    /// The last line of the asked range. Greater than `to` when the byte cap stopped the cut.
    pub end: usize,
    /// For [`ExtraContext::find`], the count of lines that matched in the reached range.
    pub matches: usize,
}

/// Why a cut could not start.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CutError {
    #[error("the extra context is empty")]
    Empty,
    #[error("line {from} is past the end: the extra context has {lines} lines")]
    PastEnd { from: usize, lines: usize },
    #[error("the range is reversed: `from` is {from}, `to` is {to}")]
    Reversed { from: usize, to: usize },
}

impl ExtraContext {
    pub fn new(text: &str) -> Self {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let sections = outline(&lines);
        Self { lines, sections }
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    pub fn summary(&self) -> ExtraSummary<'_> {
        ExtraSummary {
            lines: self.lines.len(),
            bytes: self.lines.iter().map(|line| line.len() + 1).sum(),
            sections: &self.sections,
            outline: self.render_outline(),
        }
    }

    fn render_outline(&self) -> String {
        let mut out = String::new();
        for section in self.sections.iter().take(OUTLINE_MAX_SECTIONS) {
            let indent = "  ".repeat(section.level.saturating_sub(1));
            out.push_str(&format!(
                "{indent}- {}-{}: {}\n",
                section.from, section.to, section.title
            ));
        }
        let rest = self.sections.len().saturating_sub(OUTLINE_MAX_SECTIONS);
        if rest > 0 {
            out.push_str(&format!("- ({rest} more sections)\n"));
        }
        out
    }

    /// The lines `from..=to` with line numbers, up to `cap` bytes. `None` bounds mean
    /// the first and the last line. The first line always goes in, even past the cap.
    pub fn cut(&self, from: Option<usize>, to: Option<usize>, cap: usize) -> Result<Cut, CutError> {
        self.walk(from, to, cap, |_| true)
    }

    /// The lines in `from..=to` that hold `needle`, case-insensitive, up to `cap` bytes.
    pub fn find(
        &self,
        needle: &str,
        from: Option<usize>,
        to: Option<usize>,
        cap: usize,
    ) -> Result<Cut, CutError> {
        let needle = needle.to_lowercase();
        self.walk(from, to, cap, |line| line.to_lowercase().contains(&needle))
    }

    fn walk(
        &self,
        from: Option<usize>,
        to: Option<usize>,
        cap: usize,
        keep: impl Fn(&str) -> bool,
    ) -> Result<Cut, CutError> {
        let lines = self.lines.len();
        if lines == 0 {
            return Err(CutError::Empty);
        }
        let from = from.unwrap_or(1).max(1);
        if from > lines {
            return Err(CutError::PastEnd { from, lines });
        }
        let end = to.unwrap_or(lines).min(lines);
        if end < from {
            return Err(CutError::Reversed { from, to: end });
        }

        let width = end.to_string().len();
        let mut text = String::new();
        let mut reached = from - 1;
        let mut matches = 0;
        for number in from..=end {
            let line = &self.lines[number - 1];
            if keep(line) {
                let numbered = format!("{number:>width$} | {line}\n");
                if !text.is_empty() && text.len() + numbered.len() > cap {
                    break;
                }
                text.push_str(&numbered);
                matches += 1;
            }
            reached = number;
        }
        Ok(Cut {
            text,
            from,
            to: reached,
            end,
            matches,
        })
    }
}

/// The sections of `lines`, from ATX headings outside fenced code blocks.
fn outline(lines: &[String]) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    for (index, line) in lines.iter().enumerate() {
        let number = index + 1;
        let trimmed = line.trim_start();
        if let Some(run) = fence_run(trimmed) {
            match fence {
                None => fence = Some(run),
                Some((ch, len)) if run.0 == ch && run.1 >= len && is_bare_fence(trimmed) => {
                    fence = None
                }
                Some(_) => {}
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        let Some((level, title)) = heading(line) else {
            continue;
        };
        for open in sections.iter_mut().rev() {
            if open.to != 0 {
                continue;
            }
            if open.level >= level {
                open.to = number - 1;
            }
        }
        sections.push(Section {
            level,
            title,
            from: number,
            to: 0,
        });
    }
    for open in sections.iter_mut().filter(|section| section.to == 0) {
        open.to = lines.len();
    }
    sections
}

/// The fence char and the length of its run, when `line` opens or closes a code fence.
fn fence_run(line: &str) -> Option<(char, usize)> {
    let ch = line.chars().next().filter(|ch| *ch == '`' || *ch == '~')?;
    let len = line.chars().take_while(|c| *c == ch).count();
    (len >= 3).then_some((ch, len))
}

/// A closing fence holds only the fence chars.
fn is_bare_fence(line: &str) -> bool {
    let ch = line.chars().next().unwrap_or('`');
    line.trim_end().chars().all(|c| c == ch)
}

/// The level and the title of an ATX heading. At most three spaces of indent.
fn heading(line: &str) -> Option<(usize, String)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let level = rest.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let title = &rest[level..];
    if !(title.is_empty() || title.starts_with(' ') || title.starts_with('\t')) {
        return None;
    }
    let title = title.trim().trim_end_matches('#').trim_end();
    Some((level, title.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: &str = "\
# Patient
mode: edit
## Round 1
hello
```text
# not a heading
```
## Round 2 · failed
### Call search
````
```
## still fenced
```
````
boom
# Undone
## Round 3
";

    fn titles(extra: &ExtraContext) -> Vec<(usize, &str, usize, usize)> {
        (extra.sections().iter())
            .map(|s| (s.level, s.title.as_str(), s.from, s.to))
            .collect()
    }

    #[test]
    fn headings_outside_fences_make_the_outline() {
        let extra = ExtraContext::new(RECORD);
        assert_eq!(
            titles(&extra),
            [
                (1, "Patient", 1, 15),
                (2, "Round 1", 3, 7),
                (2, "Round 2 · failed", 8, 15),
                (3, "Call search", 9, 15),
                (1, "Undone", 16, 17),
                (2, "Round 3", 17, 17),
            ]
        );
        let outline = extra.summary().outline;
        assert!(outline.starts_with("- 1-15: Patient\n  - 3-7: Round 1\n"));
        assert!(outline.contains("    - 9-15: Call search\n"));
    }

    #[test]
    fn a_cut_numbers_its_lines_and_clamps_the_end() {
        let extra = ExtraContext::new("a\nb\nc");
        let cut = extra.cut(Some(2), Some(9), 1000).unwrap();
        assert_eq!(cut.text, "2 | b\n3 | c\n");
        assert_eq!((cut.from, cut.to, cut.end), (2, 3, 3));
    }

    #[test]
    fn the_cap_stops_a_cut_but_takes_the_first_line() {
        let extra = ExtraContext::new("aaaa\nbbbb\ncccc");
        let cut = extra.cut(None, None, 10).unwrap();
        assert_eq!(cut.text, "1 | aaaa\n");
        assert_eq!((cut.to, cut.end), (1, 3));
        let cut = extra.cut(None, None, 1).unwrap();
        assert_eq!(cut.to, 1);
    }

    #[test]
    fn find_keeps_matching_lines_only() {
        let extra = ExtraContext::new("Error one\nfine\nan error two\nfine");
        let cut = extra.find("ERROR", None, None, 1000).unwrap();
        assert_eq!(cut.text, "1 | Error one\n3 | an error two\n");
        assert_eq!((cut.matches, cut.to), (2, 4));
    }

    #[test]
    fn bad_ranges_fail() {
        let extra = ExtraContext::new("a\nb");
        assert_eq!(
            extra.cut(Some(3), None, 100),
            Err(CutError::PastEnd { from: 3, lines: 2 })
        );
        assert_eq!(
            extra.cut(Some(2), Some(1), 100),
            Err(CutError::Reversed { from: 2, to: 1 })
        );
        assert_eq!(
            ExtraContext::new("").cut(None, None, 100),
            Err(CutError::Empty)
        );
    }
}
