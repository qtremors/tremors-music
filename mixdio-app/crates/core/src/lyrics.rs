// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use serde::{Deserialize, Serialize};
pub mod file;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LyricLine {
    pub seconds: f64,
    pub text: String,
    #[serde(default)]
    pub words: Vec<LyricWord>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LyricWord {
    pub seconds: f64,
    pub start: usize,
    pub end: usize,
}

const MAX_TTML_LINES: usize = 50_000;
const MAX_TTML_TEXT: usize = 2_000_000;

/// Parse standard LRC, including multiple timestamps and signed millisecond offsets.
/// Plain lyrics stay plain; malformed timecodes do not become seek targets.
pub fn parse_lrc(text: &str) -> Vec<LyricLine> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    if text.trim_start().starts_with('<') {
        let ttml = parse_ttml(text);
        if !ttml.is_empty() {
            return ttml;
        }
    }
    let offset = text
        .lines()
        .find_map(|line| {
            let trimmed = line.trim();
            if trimmed.len() >= 9
                && trimmed.as_bytes()[..8].eq_ignore_ascii_case(b"[offset:")
                && trimmed.ends_with(']')
            {
                trimmed[8..trimmed.len() - 1].trim().parse::<i64>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0) as f64
        / 1000.;
    let mut lines = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        let mut stamps = Vec::new();
        while let Some(s) = rest.strip_prefix('[') {
            let Some((stamp, tail)) = s.split_once(']') else {
                break;
            };
            let Some(seconds) = parse_lrc_stamp(stamp.trim()) else {
                break;
            };
            stamps.push((seconds + offset).max(0.));
            rest = tail.trim_start();
        }
        let (clean, words) = enhanced_text(rest.trim(), offset);
        for seconds in stamps {
            lines.push(LyricLine {
                seconds,
                text: clean.clone(),
                words: words.clone(),
            });
        }
    }
    merge_same_time(lines)
}

fn parse_lrc_stamp(stamp: &str) -> Option<f64> {
    let (minutes, tail) = stamp.split_once(':')?;
    let minutes = minutes.parse::<u32>().ok()?;
    let seconds = if let Some((whole, frac)) = tail.split_once(':') {
        // Support colon-centisecond / millisecond stamps such as [00:12:34].
        if frac.is_empty() || frac.len() > 6 || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let whole = whole.parse::<u32>().ok()? as f64;
        let frac_val = frac.parse::<u32>().ok()? as f64 / 10_f64.powi(frac.len() as i32);
        whole + frac_val
    } else {
        tail.parse::<f64>().ok()?
    };
    if !seconds.is_finite() || !(0. ..60.).contains(&seconds) {
        return None;
    }
    Some(minutes as f64 * 60. + seconds)
}

fn merge_same_time(mut lines: Vec<LyricLine>) -> Vec<LyricLine> {
    lines.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
    // Multiple languages at the same line time stay together rather than fighting for focus.
    let mut merged: Vec<LyricLine> = Vec::new();
    for mut line in lines {
        if let Some(previous) = merged.last_mut().filter(|p| p.seconds == line.seconds) {
            let shift = previous.text.len() + 1;
            previous.text.push('\n');
            previous.text.push_str(&line.text);
            for word in &mut line.words {
                word.start += shift;
                word.end += shift;
            }
            previous.words.extend(line.words);
        } else {
            merged.push(line);
        }
    }
    merged
}

pub fn active_line(lines: &[LyricLine], position: f64) -> Option<usize> {
    lines
        .partition_point(|line| line.seconds <= position)
        .checked_sub(1)
}

fn clock(text: &str) -> Option<f64> {
    let text = text.trim();
    let seconds = if let Some(ms) = text.strip_suffix("ms") {
        ms.parse::<f64>().ok()? / 1000.
    } else if let Some(s) = text.strip_suffix('s') {
        s.parse::<f64>().ok()?
    } else if let Some(m) = text.strip_suffix('m') {
        m.parse::<f64>().ok()? * 60.
    } else if let Some(h) = text.strip_suffix('h') {
        h.parse::<f64>().ok()? * 3600.
    } else {
        let parts: Vec<_> = text.split(':').collect();
        match parts.as_slice() {
            [m, s] => {
                let m = m.parse::<u32>().ok()?;
                let s = s.parse::<f64>().ok()?;
                if !s.is_finite() || !(0. ..60.).contains(&s) {
                    return None;
                }
                m as f64 * 60. + s
            }
            [h, m, s] => {
                let h = h.parse::<u32>().ok()?;
                let m = m.parse::<u32>().ok()?;
                let s = s.parse::<f64>().ok()?;
                if m >= 60 || !s.is_finite() || !(0. ..60.).contains(&s) {
                    return None;
                }
                h as f64 * 3600. + m as f64 * 60. + s
            }
            _ => return None,
        }
    };
    (seconds.is_finite() && seconds >= 0.).then_some(seconds)
}

fn enhanced_text(text: &str, offset: f64) -> (String, Vec<LyricWord>) {
    let mut output = String::new();
    let mut words: Vec<LyricWord> = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        output.push_str(&rest[..open]);
        if let Some(previous) = words.last_mut() {
            previous.end = output.len();
        }
        let Some(close) = rest[open..].find('>').map(|i| i + open) else {
            output.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let Some(seconds) = clock(&rest[open + 1..close]) else {
            output.push_str(&rest[open..=close]);
            rest = &rest[close + 1..];
            continue;
        };
        words.push(LyricWord {
            seconds: (seconds + offset).max(0.),
            start: output.len(),
            end: output.len(),
        });
        rest = &rest[close + 1..];
    }
    output.push_str(rest);
    if let Some(previous) = words.last_mut() {
        previous.end = output.len();
    }
    words.retain(|w| w.end > w.start);
    (output, words)
}

const MAX_TTML_DEPTH: usize = 64;

pub(crate) fn xml_depth_ok(text: &str, max_depth: usize) -> bool {
    if text.len() > MAX_TTML_TEXT {
        return false;
    }
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"<!--") {
            let Some(end) = text[i + 4..].find("-->") else {
                return false;
            };
            i += 4 + end + 3;
            continue;
        }
        if bytes[i..].starts_with(b"<![CDATA[") {
            let Some(end) = text[i + 9..].find("]]>") else {
                return false;
            };
            i += 9 + end + 3;
            continue;
        }
        let Some(rel_end) = text[i + 1..].find('>') else {
            return false;
        };
        let end = i + 1 + rel_end;
        let inside = text[i + 1..end].trim();
        if inside.starts_with('?') || inside.starts_with('!') {
            // Processing instruction or declaration.
        } else if inside.starts_with('/') {
            depth = depth.saturating_sub(1);
        } else if !inside.ends_with('/') {
            depth += 1;
            if depth > max_depth {
                return false;
            }
        }
        i = end + 1;
    }
    true
}

/// Local TTML clock-time paragraphs and spans; XML entities are decoded by the parser.
/// External entities, network references, styling, and scripts are never evaluated.
pub fn parse_ttml(text: &str) -> Vec<LyricLine> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    if !xml_depth_ok(text, MAX_TTML_DEPTH) {
        return vec![];
    }
    let Ok(document) = roxmltree::Document::parse(text) else {
        return vec![];
    };
    struct ParagraphState {
        line: LyricLine,
        pending_space: bool,
    }
    enum Event<'a, 'input> {
        Enter(roxmltree::Node<'a, 'input>),
        Exit {
            pushed_parent_offset: bool,
            pushed_span_offset: bool,
            opened_paragraph: bool,
            pushed_space: bool,
        },
    }
    let mut lines: Vec<LyricLine> = Vec::new();
    let mut total_text = 0usize;
    let mut parent_offsets: Vec<f64> = vec![0.];
    let mut span_offsets: Vec<f64> = Vec::new();
    let mut space_preserve: Vec<bool> = vec![false];
    let mut active: Option<ParagraphState> = None;
    let mut stack = vec![Event::Enter(document.root())];

    while let Some(event) = stack.pop() {
        match event {
            Event::Exit {
                pushed_parent_offset,
                pushed_span_offset,
                opened_paragraph,
                pushed_space,
            } => {
                if pushed_space {
                    space_preserve.pop();
                }
                if pushed_span_offset {
                    span_offsets.pop();
                }
                if opened_paragraph
                    && let Some(state) = active.take()
                    && !state.line.text.trim().is_empty()
                    && lines.len() < MAX_TTML_LINES
                    && total_text.saturating_add(state.line.text.len()) <= MAX_TTML_TEXT
                {
                    total_text += state.line.text.len();
                    lines.push(state.line);
                }
                if pushed_parent_offset {
                    parent_offsets.pop();
                }
            }
            Event::Enter(node) => {
                if node.is_text() {
                    if let Some(state) = &mut active {
                        let raw = node.text().unwrap_or_default();
                        let preserve = *space_preserve.last().unwrap_or(&false);
                        let word_time = if !span_offsets.is_empty() {
                            let sum = state.line.seconds + *span_offsets.last().unwrap_or(&0.);
                            sum.is_finite().then_some(sum)
                        } else {
                            None
                        };
                        if preserve {
                            let start = state.line.text.len();
                            state.line.text.push_str(raw);
                            if let Some(at) = word_time
                                && state.line.text.len() > start
                            {
                                state.line.words.push(LyricWord {
                                    seconds: at,
                                    start,
                                    end: state.line.text.len(),
                                });
                            }
                        } else {
                            append_normalized_ttml_text(
                                &mut state.line,
                                &mut state.pending_space,
                                raw,
                                word_time,
                            );
                        }
                    }
                    continue;
                }
                let mut pushed_space = false;
                let mut pushed_parent_offset = false;
                let mut pushed_span_offset = false;
                let mut opened_paragraph = false;
                if node.is_element() {
                    if let Some(space) = node
                        .attributes()
                        .find(|a| a.name() == "space")
                        .map(|a| a.value())
                    {
                        space_preserve.push(space == "preserve");
                        pushed_space = true;
                    }
                    if node.has_tag_name("p") && active.is_none() {
                        if let Some(begin) = node.attribute("begin").and_then(clock) {
                            let base = *parent_offsets.last().unwrap_or(&0.);
                            let seconds = base + begin;
                            if seconds.is_finite() {
                                active = Some(ParagraphState {
                                    line: LyricLine {
                                        seconds,
                                        text: String::new(),
                                        words: vec![],
                                    },
                                    pending_space: false,
                                });
                                opened_paragraph = true;
                            }
                        }
                    } else if let Some(state) = &mut active {
                        if node
                            .attributes()
                            .any(|a| a.name() == "role" && a.value().contains("translation"))
                            && !state.line.text.is_empty()
                            && !state.line.text.ends_with('\n')
                        {
                            state.line.text.push('\n');
                            state.pending_space = false;
                        }
                        if node.has_tag_name("br") {
                            state.line.text.push('\n');
                            state.pending_space = false;
                        }
                        if node.has_tag_name("span")
                            && let Some(at) = node.attribute("begin").and_then(clock)
                        {
                            let base = *span_offsets.last().unwrap_or(&0.);
                            let sum = base + at;
                            if sum.is_finite() {
                                span_offsets.push(sum);
                                pushed_span_offset = true;
                            }
                        }
                    } else if let Some(begin) = node.attribute("begin").and_then(clock) {
                        let base = *parent_offsets.last().unwrap_or(&0.);
                        let sum = base + begin;
                        if sum.is_finite() {
                            parent_offsets.push(sum);
                            pushed_parent_offset = true;
                        }
                    }
                }
                stack.push(Event::Exit {
                    pushed_parent_offset,
                    pushed_span_offset,
                    opened_paragraph,
                    pushed_space,
                });
                let children: Vec<_> = node.children().collect();
                for child in children.into_iter().rev() {
                    stack.push(Event::Enter(child));
                }
            }
        }
    }
    merge_same_time(lines)
}

fn append_normalized_ttml_text(
    line: &mut LyricLine,
    pending_space: &mut bool,
    raw: &str,
    word_time: Option<f64>,
) {
    let mut normalized = String::new();
    let mut saw_leading_ws = false;
    let mut saw_trailing_ws = false;
    let mut in_ws = false;
    let mut has_non_ws = false;
    for ch in raw.chars() {
        if matches!(ch, ' ' | '\t' | '\r' | '\n') {
            if !has_non_ws {
                saw_leading_ws = true;
            } else {
                in_ws = true;
                saw_trailing_ws = true;
            }
        } else {
            if in_ws {
                normalized.push(' ');
                in_ws = false;
            }
            saw_trailing_ws = false;
            has_non_ws = true;
            normalized.push(ch);
        }
    }
    if !has_non_ws {
        if !line.text.is_empty() && !line.text.ends_with('\n') && !line.text.ends_with(' ') {
            *pending_space = true;
        }
        return;
    }
    if (*pending_space || saw_leading_ws)
        && !line.text.is_empty()
        && !line.text.ends_with('\n')
        && !line.text.ends_with(' ')
    {
        line.text.push(' ');
    }
    let start = line.text.len();
    line.text.push_str(&normalized);
    if let Some(at) = word_time
        && line.text.len() > start
    {
        line.words.push(LyricWord {
            seconds: at,
            start,
            end: line.text.len(),
        });
    }
    *pending_space = saw_trailing_ws;
}
