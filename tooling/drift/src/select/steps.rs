//! Which step definition a scenario's step matches, without a regular
//! expression library: a definition matches a step that holds its
//! literal text in order. It may match more steps than cucumber does,
//! which only selects a case that could have been left out.

use std::collections::BTreeMap;

/// The literal text of one step definition.
#[derive(Debug, Default)]
pub(super) struct Pattern {
    /// The literal runs, in order.
    chunks: Vec<String>,
    /// Whether the first run starts the step.
    start: bool,
    /// Whether the last run ends it.
    end: bool,
}

impl Pattern {
    pub(super) fn matches(&self, step: &str) -> bool {
        let mut chunks = self.chunks.as_slice();
        let mut rest = step;
        if self.start
            && let Some((first, later)) = chunks.split_first()
        {
            let Some(after) = rest.strip_prefix(first.as_str()) else {
                return false;
            };
            (chunks, rest) = (later, after);
            if later.is_empty() {
                return !self.end || rest.is_empty();
            }
        }
        if self.end
            && let Some((last, earlier)) = chunks.split_last()
        {
            let Some(before) = rest.strip_suffix(last.as_str()) else {
                return false;
            };
            (chunks, rest) = (earlier, before);
        }
        chunks.iter().all(|chunk| {
            rest.find(chunk.as_str())
                .map(|at| rest = &rest[at + chunk.len()..])
                .is_some()
        })
    }
}

/// The definitions of a step file: the strings of its `given`, `when`
/// and `then` attributes.
pub(super) fn patterns(source: &str) -> Vec<Pattern> {
    ["#[given(", "#[when(", "#[then("]
        .iter()
        .flat_map(|open| source.split(open).skip(1))
        .filter_map(definition)
        .collect()
}

/// The definition an attribute's arguments start with.
fn definition(args: &str) -> Option<Pattern> {
    let args = args.trim_start();
    let (kind, args) = ["regex", "expr"]
        .into_iter()
        .find_map(|kind| {
            let rest = args.strip_prefix(kind)?.trim_start().strip_prefix('=')?;
            Some((kind, rest.trim_start()))
        })
        .unwrap_or(("literal", args));
    let text = string(args)?;
    Some(match kind {
        "regex" => regex(&text),
        "expr" => expression(&text),
        _ => Pattern {
            chunks: vec![text],
            start: true,
            end: true,
        },
    })
}

/// The value of the Rust string literal `from` starts with.
fn string(from: &str) -> Option<String> {
    if let Some(raw) = from.strip_prefix('r') {
        let body = raw.trim_start_matches('#');
        let close = format!("\"{}", &raw[..raw.len() - body.len()]);
        let body = body.strip_prefix('"')?;
        return body.find(&close).map(|end| body[..end].to_owned());
    }
    let mut chars = from.strip_prefix('"')?.chars().peekable();
    let mut value = String::new();
    loop {
        match chars.next()? {
            '"' => return Some(value),
            '\\' => match chars.next()? {
                // A line continuation skips the next line's indent.
                '\n' => while chars.next_if(|c| c.is_whitespace()).is_some() {},
                'n' => value.push('\n'),
                other => value.push(other),
            },
            other => value.push(other),
        }
    }
}

/// The literal runs of a regular expression.
fn regex(text: &str) -> Pattern {
    let start = text.starts_with('^');
    let text = text.strip_prefix('^').unwrap_or(text);
    let end = text.ends_with('$') && !text.ends_with("\\$");
    let text = if end { &text[..text.len() - 1] } else { text };
    let mut chars = text.chars();
    let mut chunks = vec![String::new()];
    let mut depth = 0_usize;
    let mut class = false;
    while let Some(c) = chars.next() {
        let literal = match c {
            '\\' => chars.next().filter(|e| !e.is_ascii_alphanumeric()),
            ']' if class => {
                class = false;
                None
            }
            _ if class => continue,
            '[' => {
                class = true;
                None
            }
            '(' => {
                depth += 1;
                None
            }
            ')' => {
                depth = depth.saturating_sub(1);
                None
            }
            // Either side may match alone, so no run is certain.
            '|' if depth == 0 => return Pattern::default(),
            // The character before may be absent.
            '*' | '?' | '{' => {
                if depth == 0 && !class {
                    chunks.last_mut().and_then(String::pop);
                }
                if c == '{' {
                    chars.by_ref().find(|c| *c == '}');
                }
                None
            }
            '.' | '+' => None,
            other => Some(other),
        };
        match literal {
            _ if depth > 0 || class => {}
            Some(l) => {
                if let Some(chunk) = chunks.last_mut() {
                    chunk.push(l);
                }
            }
            None => chunks.push(String::new()),
        }
    }
    Pattern { chunks, start, end }
}

/// The literal runs of a cucumber expression: all but its parameters,
/// optional text and alternatives.
fn expression(text: &str) -> Pattern {
    let mut chunks = vec![String::new()];
    let mut skip = None;
    for c in text.chars() {
        match (skip, c) {
            (Some(close), c) if c == close => skip = None,
            (Some(_), _) => {}
            (None, '{') => skip = Some('}'),
            (None, '(') => skip = Some(')'),
            // Either word of an alternative may stand here.
            (None, '/') => return Pattern::default(),
            (None, c) => {
                if let Some(chunk) = chunks.last_mut() {
                    chunk.push(c);
                }
                continue;
            }
        }
        if matches!(c, '{' | '(') {
            chunks.push(String::new());
        }
    }
    Pattern {
        chunks,
        start: true,
        end: true,
    }
}

/// The steps of each tagged scenario of a features file, its
/// background's first and an outline's once for each example.
pub(super) fn scenario_steps(body: &str) -> BTreeMap<String, Vec<String>> {
    let mut reader = Reader::default();
    for line in body.lines().map(str::trim) {
        reader.line(line);
    }
    reader.close();
    reader.found
}

/// Where the reading of a features file stands.
#[derive(Default)]
struct Reader {
    found: BTreeMap<String, Vec<String>>,
    background: Vec<String>,
    /// The tags read and not yet a scenario's.
    pending: Vec<String>,
    /// The open scenario's tags and steps.
    tags: Vec<String>,
    steps: Vec<String>,
    /// The open `Examples` table, its header first.
    examples: Option<Vec<Vec<String>>>,
    expanded: Vec<String>,
    in_background: bool,
    in_text: bool,
}

impl Reader {
    fn line(&mut self, line: &str) {
        if line.starts_with("\"\"\"") || line.starts_with("```") {
            self.in_text = !self.in_text;
        } else if self.in_text {
        } else if line.starts_with('@') {
            self.pending
                .extend(line.split_whitespace().map(str::to_owned));
        } else if line.starts_with("Background:") {
            self.close();
            self.in_background = true;
        } else if line.starts_with("Scenario") {
            self.close();
            self.tags = std::mem::take(&mut self.pending);
        } else if line.starts_with("Examples:") {
            self.expand();
            self.examples = Some(Vec::new());
        } else if line.starts_with('|') {
            if let Some(rows) = &mut self.examples {
                let cells = line.trim_matches('|').split('|');
                rows.push(cells.map(|c| c.trim().to_owned()).collect());
            }
        } else if let Some((keyword, text)) = line.split_once(' ')
            && ["Given", "When", "Then", "And", "But", "*"].contains(&keyword)
        {
            let steps = if self.in_background {
                &mut self.background
            } else {
                &mut self.steps
            };
            steps.push(text.trim().to_owned());
        }
    }

    /// Adds the steps of each row of the open `Examples` table.
    fn expand(&mut self) {
        let mut rows = self.examples.take().unwrap_or_default().into_iter();
        let header = rows.next().unwrap_or_default();
        for row in rows {
            self.expanded.extend(self.steps.iter().map(|step| {
                header.iter().zip(&row).fold(step.clone(), |step, (h, v)| {
                    step.replace(&format!("<{h}>"), v)
                })
            }));
        }
    }

    /// Ends the open scenario or background.
    fn close(&mut self) {
        let outline = self.examples.is_some() || !self.expanded.is_empty();
        self.expand();
        let steps = std::mem::take(&mut self.steps);
        let expanded = std::mem::take(&mut self.expanded);
        for tag in std::mem::take(&mut self.tags) {
            let held = self.found.entry(tag).or_default();
            held.extend(self.background.iter().cloned());
            held.extend(if outline { &expanded } else { &steps }.iter().cloned());
        }
        self.in_background = false;
    }
}

#[cfg(test)]
mod tests;
