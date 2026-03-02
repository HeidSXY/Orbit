//! Chat extraction — v5: smart fallback with turn separation.
//!
//! 1. Search all runtime contexts for .notify-user-container (best quality)
//! 2. Fallback: Tailwind container → only take LAST turn, split user/thinking/response

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::{debug, info};

use crate::cdp::CdpConnection;
use crate::Result;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletedResponse {
    pub html: String,
    pub text_preview: String,
    pub text_length: usize,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatStatus {
    pub has_completed: bool,
    pub latest_response: Option<CompletedResponse>,
    pub notify_count: usize,
}

/// JS extraction: notify-first, then smart tailwind fallback
const EXTRACT_JS: &str = r#"
(function() {
    // ═══ PRIMARY: .notify-user-container ═══
    var containers = document.querySelectorAll('.notify-user-container');
    if (containers.length > 0) {
        var last = containers[containers.length - 1];
        var clone = last.cloneNode(true);
        clone.querySelectorAll('svg').forEach(function(s) { s.remove(); });
        clone.querySelectorAll('button').forEach(function(b) { b.remove(); });
        var text = (clone.innerText || '').trim();
        return JSON.stringify({
            has_completed: true,
            source: 'notify',
            notify_count: containers.length,
            html: clone.innerHTML,
            text_preview: text.substring(0, 500),
            text_length: text.length,
        });
    }

    // ═══ FALLBACK: Tailwind container — LAST TURN ONLY ═══
    var allDivs = document.querySelectorAll('div');
    var container = null;
    for (var i = 0; i < allDivs.length; i++) {
        var cls = (allDivs[i].className || '').toString();
        if (cls.indexOf('relative') >= 0 && cls.indexOf('flex-col') >= 0 &&
            cls.indexOf('gap-y-3') >= 0 && cls.indexOf('px-4') >= 0) {
            if ((allDivs[i].innerText || '').length > 5) {
                container = allDivs[i];
                break;
            }
        }
    }

    if (!container) {
        return JSON.stringify({ has_completed: false, notify_count: 0 });
    }

    // Find the LAST meaningful child (= most recent turn)
    var children = container.children;
    var lastChild = null;
    for (var ci = children.length - 1; ci >= 0; ci--) {
        var text = (children[ci].innerText || '').trim();
        if (text.length < 3) continue;
        // Skip CSS garbage
        if (/^\s*\/\*/.test(text) || text.indexOf('--color-') >= 0) continue;
        // Skip pure feedback
        if (/^(Good|Bad)\s*$/i.test(text) || text === 'Good\nBad') continue;
        lastChild = children[ci];
        break;
    }

    if (!lastChild) {
        return JSON.stringify({ has_completed: false, notify_count: 0 });
    }

    // Now parse the last child's text into sections
    var fullText = (lastChild.innerText || '').trim();

    // Remove trailing Good/Bad
    fullText = fullText.replace(/\n\s*(Good|Bad)\s*$/gm, '');
    fullText = fullText.replace(/\s+(Good|Bad)\s*$/gm, '');
    fullText = fullText.trim();

    // Split into lines/blocks for classification
    var lines = fullText.split('\n');
    var sections = [];
    var currentSection = { type: 'unknown', lines: [] };

    for (var li = 0; li < lines.length; li++) {
        var line = lines[li];
        var trimmed = line.trim();

        // Detect "Thought for Xs" header
        if (/^Thought for \d+/.test(trimmed)) {
            // Save previous section
            if (currentSection.lines.length > 0) {
                sections.push(currentSection);
            }
            // This is a thinking header — start thinking section
            currentSection = { type: 'thinking_header', lines: [trimmed] };
            sections.push(currentSection);
            currentSection = { type: 'thinking', lines: [] };
            continue;
        }

        // Detect thinking patterns (AI's internal reasoning)
        if (currentSection.type === 'thinking' || currentSection.type === 'unknown') {
            var isThinking =
                /^(The user is|I should|Let me think|From a PM|I'm seeing|Beyond those|Now I should|Looking at)/i.test(trimmed) ||
                /^(What users|What's low|What differentiates|What creates)/i.test(trimmed);

            if (isThinking && currentSection.type === 'unknown') {
                // Switch to thinking
                if (currentSection.lines.length > 0) {
                    sections.push(currentSection);
                }
                currentSection = { type: 'thinking', lines: [line] };
                continue;
            }
        }

        // Detect response start patterns (after thinking)
        if (currentSection.type === 'thinking') {
            var isResponse =
                /^从产品角度/.test(trimmed) ||
                /^(性价比|方向|用户价值|开发成本)/.test(trimmed) ||
                /^(①|②|③|④|⑤|🎯|📋|▸)/.test(trimmed) ||
                /^[|│┌┬]/.test(trimmed) ||  // table
                /^\d+\.\s/.test(trimmed) ||  // numbered list
                trimmed.length > 200;        // long text = likely response

            if (isResponse) {
                // Save thinking, start response
                if (currentSection.lines.length > 0) {
                    sections.push(currentSection);
                }
                currentSection = { type: 'response', lines: [line] };
                continue;
            }
        }

        currentSection.lines.push(line);
    }
    if (currentSection.lines.length > 0) {
        sections.push(currentSection);
    }

    // Build output HTML from sections
    var htmlParts = [];
    var responseText = '';

    for (var si = 0; si < sections.length; si++) {
        var sec = sections[si];
        var secText = sec.lines.join('\n').trim();
        if (secText.length < 2) continue;

        if (sec.type === 'thinking_header') {
            htmlParts.push('<details class="thinking"><summary>💭 ' +
                secText.replace(/</g, '&lt;') + '</summary>');
            // If next section is thinking content, include it
            if (si + 1 < sections.length && sections[si + 1].type === 'thinking') {
                var thinkText = sections[si + 1].lines.join('\n').trim();
                htmlParts.push('<p class="think-body">' +
                    thinkText.replace(/</g, '&lt;').replace(/\n/g, '<br>') + '</p>');
                si++; // skip next section
            }
            htmlParts.push('</details>');
        } else if (sec.type === 'thinking') {
            // Standalone thinking without header — collapse it
            htmlParts.push('<details class="thinking"><summary>💭 AI Reasoning</summary>');
            htmlParts.push('<p class="think-body">' +
                secText.replace(/</g, '&lt;').replace(/\n/g, '<br>') + '</p>');
            htmlParts.push('</details>');
        } else if (sec.type === 'response' || sec.type === 'unknown') {
            // This is the actual response — format nicely
            var formatted = secText
                .replace(/</g, '&lt;')
                .replace(/>/g, '&gt;')
                .replace(/\n\n+/g, '</p><p>')
                .replace(/\n/g, '<br>');
            htmlParts.push('<div class="ai-response"><p>' + formatted + '</p></div>');
            responseText += secText;
        }
    }

    responseText = responseText.trim();
    if (responseText.length < 2 && htmlParts.length === 0) {
        return JSON.stringify({ has_completed: false, notify_count: 0 });
    }

    return JSON.stringify({
        has_completed: true,
        source: 'tailwind',
        notify_count: 1,
        html: htmlParts.join(''),
        text_preview: responseText.substring(0, 500),
        text_length: responseText.length,
    });
})()
"#;

#[derive(Deserialize)]
struct RawResult {
    has_completed: bool,
    notify_count: usize,
    source: Option<String>,
    html: Option<String>,
    text_preview: Option<String>,
    text_length: Option<usize>,
}

fn parse_result(val: &serde_json::Value) -> Option<RawResult> {
    val.as_str().and_then(|s| serde_json::from_str(s).ok())
}

/// Extract the latest completed AI response from Antigravity.
pub async fn extract_latest(cdp: &Arc<CdpConnection>) -> Result<ChatStatus> {
    let contexts = cdp.get_runtime_context_ids().await;

    // Try each runtime context for .notify-user-container
    for ctx in &contexts {
        if let Ok(result) = cdp.evaluate_in_context(ctx.id, EXTRACT_JS).await {
            if let Some(raw) = parse_result(&result) {
                if raw.has_completed && raw.source.as_deref() == Some("notify") {
                    let preview: String = raw.text_preview.as_deref()
                        .unwrap_or("").chars().take(60).collect();
                    info!("📋 [ctx={}, NOTIFY] {} items, preview: {}",
                        ctx.id, raw.notify_count, preview);
                    return Ok(build_status(raw));
                }
            }
        }
    }

    // Check default context
    if let Ok(result) = cdp.evaluate(EXTRACT_JS).await {
        if let Some(raw) = parse_result(&result) {
            if raw.has_completed {
                let source = raw.source.as_deref().unwrap_or("?");
                let preview: String = raw.text_preview.as_deref()
                    .unwrap_or("").chars().take(60).collect();
                info!("📋 [default, {}] {} items, preview: {}",
                    source, raw.notify_count, preview);
                return Ok(build_status(raw));
            }
        }
    }

    // Try fallback from any context
    for ctx in &contexts {
        if let Ok(result) = cdp.evaluate_in_context(ctx.id, EXTRACT_JS).await {
            if let Some(raw) = parse_result(&result) {
                if raw.has_completed {
                    let preview: String = raw.text_preview.as_deref()
                        .unwrap_or("").chars().take(60).collect();
                    debug!("📋 [ctx={}, fallback] {} items, preview: {}",
                        ctx.id, raw.notify_count, preview);
                    return Ok(build_status(raw));
                }
            }
        }
    }

    debug!("📋 No chat content found across {} contexts", contexts.len());
    Ok(ChatStatus {
        has_completed: false,
        latest_response: None,
        notify_count: 0,
    })
}

fn build_status(raw: RawResult) -> ChatStatus {
    ChatStatus {
        has_completed: true,
        latest_response: Some(CompletedResponse {
            html: raw.html.unwrap_or_default(),
            text_preview: raw.text_preview.unwrap_or_default(),
            text_length: raw.text_length.unwrap_or(0),
            source: raw.source.unwrap_or_else(|| "unknown".to_string()),
        }),
        notify_count: raw.notify_count,
    }
}
