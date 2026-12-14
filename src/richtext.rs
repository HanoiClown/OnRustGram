use egui::text::LayoutJob;
use egui::{Color32, FontFamily, FontId, Stroke, TextFormat};
use grammers_tl_types as tl;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum TextEntityKind {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Pre { language: String },
    Spoiler,
    Url,
    TextUrl { url: String },
    Mention,
    Hashtag,
    Blockquote,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TextEntity {
    /// UTF-8 byte start offset in `StoredMessage.text`.
    pub start: usize,
    /// UTF-8 byte end offset (exclusive) in `StoredMessage.text`.
    pub end: usize,
    pub kind: TextEntityKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeBlockSpan {
    pub language: String,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffSegment {
    Same(String),
    Removed(String),
    Added(String),
}

/// Convert Telegram UTF-16 code-unit offset + length to UTF-8 byte range `(start, end)`.
pub fn utf16_range_to_utf8(text: &str, offset_u16: i32, len_u16: i32) -> Option<(usize, usize)> {
    if offset_u16 < 0 || len_u16 <= 0 {
        return None;
    }
    let start_u16 = offset_u16 as usize;
    let end_u16 = start_u16.saturating_add(len_u16 as usize);

    let mut u16_pos = 0usize;
    let mut start_byte = None;
    let mut end_byte = None;

    for (byte_idx, ch) in text.char_indices() {
        if u16_pos == start_u16 && start_byte.is_none() {
            start_byte = Some(byte_idx);
        }
        u16_pos += ch.len_utf16();
        if u16_pos == end_u16 {
            end_byte = Some(byte_idx + ch.len_utf8());
            break;
        }
        if u16_pos > start_u16 && start_byte.is_none() {
            start_byte = Some(byte_idx);
        }
        if u16_pos > end_u16 {
            end_byte = Some(byte_idx + ch.len_utf8());
            break;
        }
    }
    if start_byte.is_none() && start_u16 == u16_pos {
        start_byte = Some(text.len());
    }
    if end_byte.is_none() && start_byte.is_some() {
        end_byte = Some(text.len());
    }

    match (start_byte, end_byte) {
        (Some(s), Some(e)) if s < e && e <= text.len() => Some((s, e)),
        _ => None,
    }
}

/// Convert UTF-8 byte range `(start, end)` to Telegram UTF-16 `(offset, length)`.
pub fn utf8_range_to_utf16(text: &str, start: usize, end: usize) -> (i32, i32) {
    let clamped_start = start.min(text.len());
    let clamped_end = end.min(text.len()).max(clamped_start);
    let offset: usize = text[..clamped_start].chars().map(char::len_utf16).sum();
    let length: usize = text[clamped_start..clamped_end]
        .chars()
        .map(char::len_utf16)
        .sum();
    (offset as i32, length as i32)
}

/// Extract our serializable `TextEntity` list from Telegram TL `MessageEntity` vector.
pub fn entities_from_tl(text: &str, raw: &[tl::enums::MessageEntity]) -> Vec<TextEntity> {
    let mut out = Vec::new();
    for e in raw {
        let (off, len, kind) = match e {
            tl::enums::MessageEntity::Bold(v) => (v.offset, v.length, TextEntityKind::Bold),
            tl::enums::MessageEntity::Italic(v) => (v.offset, v.length, TextEntityKind::Italic),
            tl::enums::MessageEntity::Underline(v) => {
                (v.offset, v.length, TextEntityKind::Underline)
            }
            tl::enums::MessageEntity::Strike(v) => (v.offset, v.length, TextEntityKind::Strike),
            tl::enums::MessageEntity::Code(v) => (v.offset, v.length, TextEntityKind::Code),
            tl::enums::MessageEntity::Pre(v) => (
                v.offset,
                v.length,
                TextEntityKind::Pre {
                    language: v.language.clone(),
                },
            ),
            tl::enums::MessageEntity::Spoiler(v) => (v.offset, v.length, TextEntityKind::Spoiler),
            tl::enums::MessageEntity::Url(v) => (v.offset, v.length, TextEntityKind::Url),
            tl::enums::MessageEntity::TextUrl(v) => (
                v.offset,
                v.length,
                TextEntityKind::TextUrl { url: v.url.clone() },
            ),
            tl::enums::MessageEntity::Mention(v) => (v.offset, v.length, TextEntityKind::Mention),
            tl::enums::MessageEntity::Hashtag(v) => (v.offset, v.length, TextEntityKind::Hashtag),
            tl::enums::MessageEntity::Blockquote(v) => {
                (v.offset, v.length, TextEntityKind::Blockquote)
            }
            _ => continue,
        };
        if let Some((start, end)) = utf16_range_to_utf8(text, off, len) {
            out.push(TextEntity { start, end, kind });
        }
    }
    out
}

/// Convert our `TextEntity` list back into Telegram TL `MessageEntity` vector for outgoing messages.
pub fn entities_to_tl(text: &str, entities: &[TextEntity]) -> Vec<tl::enums::MessageEntity> {
    let mut out = Vec::new();
    for e in entities {
        let (offset, length) = utf8_range_to_utf16(text, e.start, e.end);
        if length <= 0 {
            continue;
        }
        let tl_ent = match &e.kind {
            TextEntityKind::Bold => {
                tl::enums::MessageEntity::Bold(tl::types::MessageEntityBold { offset, length })
            }
            TextEntityKind::Italic => {
                tl::enums::MessageEntity::Italic(tl::types::MessageEntityItalic { offset, length })
            }
            TextEntityKind::Underline => {
                tl::enums::MessageEntity::Underline(tl::types::MessageEntityUnderline {
                    offset,
                    length,
                })
            }
            TextEntityKind::Strike => {
                tl::enums::MessageEntity::Strike(tl::types::MessageEntityStrike { offset, length })
            }
            TextEntityKind::Code => {
                tl::enums::MessageEntity::Code(tl::types::MessageEntityCode { offset, length })
            }
            TextEntityKind::Pre { language } => {
                tl::enums::MessageEntity::Pre(tl::types::MessageEntityPre {
                    offset,
                    length,
                    language: language.clone(),
                })
            }
            TextEntityKind::Spoiler => {
                tl::enums::MessageEntity::Spoiler(tl::types::MessageEntitySpoiler {
                    offset,
                    length,
                })
            }
            TextEntityKind::TextUrl { url } => {
                tl::enums::MessageEntity::TextUrl(tl::types::MessageEntityTextUrl {
                    offset,
                    length,
                    url: url.clone(),
                })
            }
            TextEntityKind::Blockquote => {
                tl::enums::MessageEntity::Blockquote(tl::types::MessageEntityBlockquote {
                    collapsed: false,
                    offset,
                    length,
                })
            }
            TextEntityKind::Url | TextEntityKind::Mention | TextEntityKind::Hashtag => continue,
        };
        out.push(tl_ent);
    }
    out
}

/// Parse outgoing Telegram-style Markdown into `(plain_text, entities)`:
/// - Fenced code blocks: ```` ```lang\n...\n``` ````
/// - Inline code: `` `code` ``
/// - Bold: `**bold**`
/// - Italic: `__italic__`
/// - Strikethrough: `~~strike~~`
/// - Spoiler: `||spoiler||`
/// - Links: `[label](https://...)`
/// Also detects bare `https://...`, `@mention`, and `#hashtag` tokens automatically.
pub fn parse_outgoing_markdown(input: &str) -> (String, Vec<TextEntity>) {
    let mut out = String::with_capacity(input.len());
    let mut entities = Vec::new();
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    while i < len {
        // 1. Fenced code block ```lang\n...\n```
        if input[i..].starts_with("```") {
            if let Some(rel_close) = input[i + 3..].find("```") {
                let inner = &input[i + 3..i + 3 + rel_close];
                let (language, code) = if let Some(nl) = inner.find('\n') {
                    let first = inner[..nl].trim();
                    if !first.contains(' ') && first.len() <= 24 {
                        (first.to_string(), &inner[nl + 1..])
                    } else {
                        (String::new(), inner)
                    }
                } else {
                    (String::new(), inner)
                };
                let code_trimmed = code.strip_suffix('\n').unwrap_or(code);
                let start = out.len();
                out.push_str(code_trimmed);
                let end = out.len();
                if end > start {
                    entities.push(TextEntity {
                        start,
                        end,
                        kind: TextEntityKind::Pre { language },
                    });
                }
                i = i + 3 + rel_close + 3;
                continue;
            }
        }

        // 2. Inline code `...`
        if bytes[i] == b'`' {
            if let Some(rel_close) = input[i + 1..].find('`') {
                if rel_close > 0 && !input[i + 1..i + 1 + rel_close].contains('\n') {
                    let start = out.len();
                    out.push_str(&input[i + 1..i + 1 + rel_close]);
                    let end = out.len();
                    entities.push(TextEntity {
                        start,
                        end,
                        kind: TextEntityKind::Code,
                    });
                    i = i + 1 + rel_close + 1;
                    continue;
                }
            }
        }

        // 3. Double-delimiter formatting: **bold**, __italic__, ~~strike~~, ||spoiler||
        let delim = if input[i..].starts_with("**") {
            Some(("**", TextEntityKind::Bold))
        } else if input[i..].starts_with("__") {
            Some(("__", TextEntityKind::Italic))
        } else if input[i..].starts_with("~~") {
            Some(("~~", TextEntityKind::Strike))
        } else if input[i..].starts_with("||") {
            Some(("||", TextEntityKind::Spoiler))
        } else {
            None
        };
        if let Some((marker, kind)) = delim {
            if let Some(rel_close) = input[i + 2..].find(marker) {
                if rel_close > 0 {
                    let inner = &input[i + 2..i + 2 + rel_close];
                    let start = out.len();
                    out.push_str(inner);
                    let end = out.len();
                    entities.push(TextEntity { start, end, kind });
                    i = i + 2 + rel_close + 2;
                    continue;
                }
            }
        }

        // 4. Markdown link [label](https://...)
        if bytes[i] == b'[' {
            if let Some(rel_mid) = input[i + 1..].find("](") {
                let label = &input[i + 1..i + 1 + rel_mid];
                let url_start = i + 1 + rel_mid + 2;
                if let Some(rel_end) = input[url_start..].find(')') {
                    let url = &input[url_start..url_start + rel_end];
                    if !label.is_empty()
                        && (url.starts_with("http://")
                            || url.starts_with("https://")
                            || url.starts_with("tg://"))
                    {
                        let start = out.len();
                        out.push_str(label);
                        let end = out.len();
                        entities.push(TextEntity {
                            start,
                            end,
                            kind: TextEntityKind::TextUrl {
                                url: url.to_string(),
                            },
                        });
                        i = url_start + rel_end + 1;
                        continue;
                    }
                }
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    // Auto-detect bare URLs, @mentions, and #hashtags not already inside code/links.
    detect_auto_entities(&out, &mut entities);
    (out, entities)
}

/// Detect bare URLs, `@mentions`, and `#hashtags` in plain text if they don't overlap explicit entities.
pub fn detect_auto_entities(text: &str, entities: &mut Vec<TextEntity>) {
    let overlaps = |s: usize, e: usize, ents: &[TextEntity]| {
        ents.iter().any(|x| x.start < e && s < x.end)
    };

    let mut idx = 0usize;
    for token in text.split_inclusive(|c: char| c.is_whitespace()) {
        let trimmed_end = token
            .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | ';' | ')' | ']' | '!' | '?'))
            .len();
        if trimmed_end > 0 {
            let word = &token[..trimmed_end];
            let start = idx;
            let end = idx + trimmed_end;
            if (word.starts_with("https://") || word.starts_with("http://")) && word.len() > 10 {
                if !overlaps(start, end, entities) {
                    entities.push(TextEntity {
                        start,
                        end,
                        kind: TextEntityKind::Url,
                    });
                }
            } else if word.starts_with('@')
                && word.len() >= 4
                && word[1..].chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                if !overlaps(start, end, entities) {
                    entities.push(TextEntity {
                        start,
                        end,
                        kind: TextEntityKind::Mention,
                    });
                }
            } else if word.starts_with('#')
                && word.len() >= 2
                && word[1..].chars().all(|c| c.is_alphanumeric() || c == '_')
            {
                if !overlaps(start, end, entities) {
                    entities.push(TextEntity {
                        start,
                        end,
                        kind: TextEntityKind::Hashtag,
                    });
                }
            }
        }
        idx += token.len();
    }
}

/// Extract fenced `Pre` code blocks from a message so UI can render them with Copy buttons.
pub fn extract_code_blocks(text: &str, entities: &[TextEntity]) -> Vec<CodeBlockSpan> {
    let mut blocks = Vec::new();
    for e in entities {
        if let TextEntityKind::Pre { language } = &e.kind {
            if e.start < e.end && e.end <= text.len() && text.is_char_boundary(e.start) && text.is_char_boundary(e.end) {
                blocks.push(CodeBlockSpan {
                    language: language.clone(),
                    code: text[e.start..e.end].to_string(),
                });
            }
        }
    }
    blocks
}

/// Validates and sanitizes an external URL before passing it to the OS browser.
/// Strictly allows ONLY `https://`, `http://`, and `tg://` schemes — rejecting dangerous OS
/// handlers (`file://`, `ms-msdt:`, `search-ms:`, `javascript:`, UNC `\\server\share`, etc.).
pub fn sanitize_external_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 4096 {
        return None;
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("tg://") {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Extract all clickable URLs (explicit `Url` / `TextUrl` or auto-detected `http(s)://`).
pub fn extract_urls(text: &str, entities: &[TextEntity]) -> Vec<(String, String)> {
    let mut urls: Vec<(String, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut effective = entities.to_vec();
    detect_auto_entities(text, &mut effective);
    for e in effective {
        if e.start >= e.end || e.end > text.len() || !text.is_char_boundary(e.start) || !text.is_char_boundary(e.end) {
            continue;
        }
        match e.kind {
            TextEntityKind::Url => {
                if let Some(safe) = sanitize_external_url(&text[e.start..e.end]) {
                    if seen.insert(safe.clone()) {
                        urls.push((safe.clone(), safe));
                    }
                }
            }
            TextEntityKind::TextUrl { url } => {
                let label = text[e.start..e.end].to_string();
                if let Some(safe) = sanitize_external_url(&url) {
                    if seen.insert(safe.clone()) {
                        urls.push((label, safe));
                    }
                }
            }
            _ => {}
        }
    }
    urls
}

/// Build an egui `LayoutJob` rendering Telegram rich text entities cleanly inside a chat bubble.
#[allow(clippy::too_many_arguments)]
pub fn build_rich_layout_job(
    text: &str,
    entities: &[TextEntity],
    font_size: f32,
    base_color: Color32,
    accent_color: Color32,
    code_bg: Color32,
    spoiler_bg: Color32,
    spoilers_revealed: bool,
    wrap_width: f32,
) -> (LayoutJob, bool) {
    let mut effective = entities.to_vec();
    detect_auto_entities(text, &mut effective);

    let mut has_spoiler = false;
    let mut boundaries = vec![0usize, text.len()];
    for e in &effective {
        if e.start < e.end
            && e.end <= text.len()
            && text.is_char_boundary(e.start)
            && text.is_char_boundary(e.end)
        {
            if matches!(e.kind, TextEntityKind::Spoiler) {
                has_spoiler = true;
            }
            boundaries.push(e.start);
            boundaries.push(e.end);
        }
    }
    boundaries.sort_unstable();
    boundaries.dedup();

    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;

    for pair in boundaries.windows(2) {
        let s = pair[0];
        let e = pair[1];
        if s >= e {
            continue;
        }
        let slice = &text[s..e];
        let mut is_bold = false;
        let mut is_italic = false;
        let mut is_underline = false;
        let mut is_strike = false;
        let mut is_code = false;
        let mut is_pre = false;
        let mut is_spoiler = false;
        let mut is_link = false;
        let mut is_quote = false;

        for ent in &effective {
            if ent.start <= s && e <= ent.end {
                match ent.kind {
                    TextEntityKind::Bold => is_bold = true,
                    TextEntityKind::Italic => is_italic = true,
                    TextEntityKind::Underline => is_underline = true,
                    TextEntityKind::Strike => is_strike = true,
                    TextEntityKind::Code => is_code = true,
                    TextEntityKind::Pre { .. } => is_pre = true,
                    TextEntityKind::Spoiler => is_spoiler = true,
                    TextEntityKind::Url
                    | TextEntityKind::TextUrl { .. }
                    | TextEntityKind::Mention
                    | TextEntityKind::Hashtag => is_link = true,
                    TextEntityKind::Blockquote => is_quote = true,
                }
            }
        }

        // Skip fenced code blocks here if they'll be rendered as rich Copy-enabled code cards,
        // or render them in monospace if mixed inline. We render inline nicely as monospace too.
        let family = if is_code || is_pre {
            FontFamily::Monospace
        } else {
            FontFamily::Proportional
        };
        let sz = if is_code || is_pre {
            (font_size - 1.0).max(11.0)
        } else {
            font_size
        };

        let mut color = if is_link {
            accent_color
        } else if is_code || is_pre {
            Color32::from_rgb(168, 224, 255)
        } else if is_quote {
            Color32::from_rgb(198, 214, 232)
        } else if is_bold {
            Color32::WHITE
        } else {
            base_color
        };

        let mut bg = if is_code || is_pre {
            code_bg
        } else if is_quote {
            Color32::from_rgba_unmultiplied(94, 181, 247, 22)
        } else {
            Color32::TRANSPARENT
        };

        let mut render_text = slice.to_string();
        if is_spoiler && !spoilers_revealed {
            bg = spoiler_bg;
            color = spoiler_bg;
            render_text = slice
                .chars()
                .map(|c| if c.is_whitespace() { c } else { '█' })
                .collect();
        } else if is_spoiler && spoilers_revealed {
            bg = Color32::from_rgba_unmultiplied(94, 181, 247, 26);
        }

        let underline = if is_underline || is_link {
            Stroke::new(1.0, color)
        } else {
            Stroke::NONE
        };
        let strikethrough = if is_strike {
            Stroke::new(1.2, color)
        } else {
            Stroke::NONE
        };

        job.append(
            &render_text,
            0.0,
            TextFormat {
                font_id: FontId::new(sz, family),
                color,
                background: bg,
                italics: is_italic || is_quote,
                underline,
                strikethrough,
                ..Default::default()
            },
        );
    }

    (job, has_spoiler)
}

/// Word-level LCS diff between an older message revision and a newer revision.
pub fn compute_word_diff(old: &str, new: &str) -> Vec<DiffSegment> {
    let a: Vec<&str> = old.split_whitespace().collect();
    let b: Vec<&str> = new.split_whitespace().collect();
    let m = a.len();
    let n = b.len();

    // Guard quadratic DP for very large pasted documents
    if m * n > 20_000 {
        if old == new {
            return vec![DiffSegment::Same(new.to_string())];
        }
        return vec![
            DiffSegment::Removed(old.to_string()),
            DiffSegment::Added(new.to_string()),
        ];
    }

    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            if a[i] == b[j] {
                dp[i][j] = dp[i + 1][j + 1] + 1;
            } else {
                dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
            }
        }
    }

    let mut raw: Vec<DiffSegment> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < m && j < n {
        if a[i] == b[j] {
            push_diff(&mut raw, DiffSegment::Same(a[i].to_string()));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            push_diff(&mut raw, DiffSegment::Removed(a[i].to_string()));
            i += 1;
        } else {
            push_diff(&mut raw, DiffSegment::Added(b[j].to_string()));
            j += 1;
        }
    }
    while i < m {
        push_diff(&mut raw, DiffSegment::Removed(a[i].to_string()));
        i += 1;
    }
    while j < n {
        push_diff(&mut raw, DiffSegment::Added(b[j].to_string()));
        j += 1;
    }
    raw
}

fn push_diff(out: &mut Vec<DiffSegment>, seg: DiffSegment) {
    match (out.last_mut(), seg) {
        (Some(DiffSegment::Same(prev)), DiffSegment::Same(w)) => {
            prev.push(' ');
            prev.push_str(&w);
        }
        (Some(DiffSegment::Removed(prev)), DiffSegment::Removed(w)) => {
            prev.push(' ');
            prev.push_str(&w);
        }
        (Some(DiffSegment::Added(prev)), DiffSegment::Added(w)) => {
            prev.push(' ');
            prev.push_str(&w);
        }
        (_, other) => out.push(other),
    }
}

/// Build an egui `LayoutJob` highlighting word removals in crimson strikethrough and additions in green.
pub fn build_diff_layout_job(old: &str, new: &str, base_color: Color32, wrap_width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    let segments = compute_word_diff(old, new);
    for (idx, seg) in segments.into_iter().enumerate() {
        if idx > 0 {
            job.append(
                " ",
                0.0,
                TextFormat {
                    font_id: FontId::proportional(11.5),
                    color: base_color,
                    ..Default::default()
                },
            );
        }
        match seg {
            DiffSegment::Same(s) => {
                job.append(
                    &s,
                    0.0,
                    TextFormat {
                        font_id: FontId::proportional(11.5),
                        color: base_color,
                        ..Default::default()
                    },
                );
            }
            DiffSegment::Removed(s) => {
                let c = Color32::from_rgb(255, 138, 150);
                job.append(
                    &s,
                    0.0,
                    TextFormat {
                        font_id: FontId::proportional(11.5),
                        color: c,
                        background: Color32::from_rgba_unmultiplied(180, 46, 62, 65),
                        strikethrough: Stroke::new(1.1, c),
                        ..Default::default()
                    },
                );
            }
            DiffSegment::Added(s) => {
                job.append(
                    &s,
                    0.0,
                    TextFormat {
                        font_id: FontId::proportional(11.5),
                        color: Color32::from_rgb(138, 240, 172),
                        background: Color32::from_rgba_unmultiplied(40, 148, 84, 65),
                        ..Default::default()
                    },
                );
            }
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outgoing_markdown_parses_code_bold_spoiler_and_links() {
        let input = "Check **OnRustGram** `cargo test` ||secret|| and [Repo](https://github.com/HanoiClown/OnRustGram)";
        let (plain, ents) = parse_outgoing_markdown(input);
        assert_eq!(plain, "Check OnRustGram cargo test secret and Repo");
        assert!(ents.iter().any(|e| matches!(e.kind, TextEntityKind::Bold) && &plain[e.start..e.end] == "OnRustGram"));
        assert!(ents.iter().any(|e| matches!(e.kind, TextEntityKind::Code) && &plain[e.start..e.end] == "cargo test"));
        assert!(ents.iter().any(|e| matches!(e.kind, TextEntityKind::Spoiler) && &plain[e.start..e.end] == "secret"));
        assert!(ents.iter().any(|e| matches!(&e.kind, TextEntityKind::TextUrl { url } if url == "https://github.com/HanoiClown/OnRustGram")));
    }

    #[test]
    fn utf16_utf8_roundtrip_handles_emoji_and_cyrillic() {
        let text = "Привет 🚀 мир!";
        let emoji_start = text.find("мир").unwrap();
        let emoji_end = emoji_start + "мир".len();
        let (off, len) = utf8_range_to_utf16(text, emoji_start, emoji_end);
        // "Привет " = 7 UTF-16 units, "🚀" = 2 UTF-16 units, " " = 1 => offset 10, len 3
        assert_eq!((off, len), (10, 3));
        assert_eq!(utf16_range_to_utf8(text, off, len), Some((emoji_start, emoji_end)));
    }

    #[test]
    fn word_diff_highlights_insertions_and_removals() {
        let segs = compute_word_diff(
            "Meet at 18:00 near old office",
            "Meet at 19:30 near new office lobby",
        );
        assert!(segs.contains(&DiffSegment::Same("Meet at".into())));
        assert!(segs.contains(&DiffSegment::Removed("18:00".into())));
        assert!(segs.contains(&DiffSegment::Added("19:30".into())));
        assert!(segs.contains(&DiffSegment::Removed("old".into())));
        assert!(segs.contains(&DiffSegment::Added("new".into())));
        assert!(segs.contains(&DiffSegment::Added("lobby".into())));
    }

    #[test]
    fn external_url_sanitizer_blocks_dangerous_schemes() {
        assert_eq!(
            sanitize_external_url("https://github.com/HanoiClown/OnRustGram"),
            Some("https://github.com/HanoiClown/OnRustGram".into())
        );
        assert_eq!(
            sanitize_external_url("tg://resolve?domain=durov"),
            Some("tg://resolve?domain=durov".into())
        );
        assert_eq!(sanitize_external_url("file:///C:/Windows/System32/calc.exe"), None);
        assert_eq!(sanitize_external_url("ms-msdt:/id PCWDiagnostic"), None);
        assert_eq!(sanitize_external_url("javascript:alert(1)"), None);
        assert_eq!(sanitize_external_url(r"\\attacker.local\share\payload.exe"), None);
        assert_eq!(sanitize_external_url("https://evil.com/\nnewline"), None);
    }
}
