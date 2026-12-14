//! Markdown manuscript analysis: highlight tokens and the heading outline,
//! for the Pandoc Markdown that Think Tank's Markdown venues use.

use std::ops::Range;

use crate::latex::{Heading, TokenKind};

/// Byte-offset spans of highlighted tokens, in order and non-overlapping.
///
/// Headings use `Keyword`, code `Environment`, math `Math`, citations and
/// links `Command`, HTML comments and YAML front matter `Comment`.
pub fn tokens(text: &str) -> Vec<(Range<usize>, TokenKind)> {
    let mut tokens = Vec::new();
    let mut offset = 0;
    let mut in_fence = false;
    let mut in_front_matter = false;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let content = line.trim_end_matches(['\n', '\r']);
        let span = offset..offset + content.len();
        let trimmed = content.trim_start();
        if index == 0 && content == "---" {
            in_front_matter = true;
            tokens.push((span, TokenKind::Comment));
        } else if in_front_matter {
            tokens.push((span, TokenKind::Comment));
            if content == "---" || content == "..." {
                in_front_matter = false;
            }
        } else if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            tokens.push((span, TokenKind::Environment));
        } else if in_fence {
            tokens.push((span, TokenKind::Environment));
        } else if heading_level(content).is_some() {
            tokens.push((span, TokenKind::Keyword));
        } else {
            inline_tokens(content, offset, &mut tokens);
        }
        offset += line.len();
    }
    tokens
}

fn inline_tokens(line: &str, base: usize, tokens: &mut Vec<(Range<usize>, TokenKind)>) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &line[i..];
        let found = if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(rest.len(), |at| at + 3);
            Some((end, TokenKind::Comment))
        } else if bytes[i] == b'`' {
            rest[1..]
                .find('`')
                .map(|at| (at + 2, TokenKind::Environment))
        } else if bytes[i] == b'$' {
            rest[1..].find('$').map(|at| (at + 2, TokenKind::Math))
        } else if rest.starts_with("[@") || rest.starts_with("[") && rest.contains("](") {
            rest.find(']').map(|close| {
                // A link continues with its target in parentheses.
                let end = if rest[close + 1..].starts_with('(') {
                    rest[close..]
                        .find(')')
                        .map_or(close + 1, |at| close + at + 1)
                } else {
                    close + 1
                };
                (end, TokenKind::Command)
            })
        } else if bytes[i] == b'@' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            let end = 1 + rest[1..]
                .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-' || c == ':'))
                .unwrap_or(rest.len() - 1);
            (end > 1).then_some((end, TokenKind::Command))
        } else {
            None
        };
        match found {
            Some((length, kind)) => {
                tokens.push((base + i..base + i + length, kind));
                i += length;
            }
            None => i += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
}

/// The level of an ATX heading line (`#` to `######`), if it is one.
fn heading_level(line: &str) -> Option<usize> {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&hashes) && line[hashes..].starts_with(' ')).then_some(hashes)
}

/// ATX headings in document order, outside code fences and front matter.
pub fn outline(text: &str) -> Vec<Heading> {
    let mut headings = Vec::new();
    let mut in_fence = false;
    let mut in_front_matter = false;
    for (index, line) in text.lines().enumerate() {
        if index == 0 && line == "---" {
            in_front_matter = true;
            continue;
        }
        if in_front_matter {
            in_front_matter = !(line == "---" || line == "...");
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some(level) = heading_level(line) {
            let title = line[level..].trim().trim_end_matches('#').trim();
            // Pandoc attributes such as {#sec:intro} are not part of the title.
            let title = title
                .rfind(" {")
                .filter(|_| title.ends_with('}'))
                .map_or(title, |at| &title[..at]);
            headings.push(Heading {
                level,
                title: title.to_owned(),
                line: index,
            });
        }
    }
    headings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_headings_outside_code_and_front_matter() {
        let text = "---\ntitle: A\n# not a heading\n---\n# Introduction {#sec:intro}\n```\n# code\n```\n## Method\n#no space";
        assert_eq!(
            outline(text),
            vec![
                Heading {
                    level: 1,
                    title: "Introduction".into(),
                    line: 4
                },
                Heading {
                    level: 2,
                    title: "Method".into(),
                    line: 8
                },
            ]
        );
    }

    #[test]
    fn highlights_citations_code_math_and_comments() {
        let text = "See [@knuth1984] and `code`, $x^2$ <!-- note --> [link](https://x.org).";
        let spans: Vec<(&str, &str)> = tokens(text)
            .into_iter()
            .map(|(range, kind)| (&text[range], kind.name()))
            .collect();
        assert_eq!(
            spans,
            vec![
                ("[@knuth1984]", "command"),
                ("`code`", "environment"),
                ("$x^2$", "math"),
                ("<!-- note -->", "comment"),
                ("[link](https://x.org)", "command"),
            ]
        );
    }
}
