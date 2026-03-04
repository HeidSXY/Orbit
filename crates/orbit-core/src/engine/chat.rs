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
        clone.querySelectorAll('style').forEach(function(s) { s.remove(); });
        
        // Process buttons: preserve Open/Proceed, remove others (Good/Bad)
        var artifactTitles = [];
        clone.querySelectorAll('button').forEach(function(b) {
            var txt = (b.innerText || '').trim();
            if (txt === 'Open') {
                // Find artifact title: sibling span with file name
                var card = b.closest('[class*="rounded-md"]');
                if (card) {
                    var spans = card.querySelectorAll('span');
                    for (var si = 0; si < spans.length; si++) {
                        var st = (spans[si].innerText || '').trim();
                        if (st.length > 3 && st !== 'Open' && st !== 'Proceed') {
                            artifactTitles.push(st);
                            break;
                        }
                    }
                }
                b.setAttribute('data-orbit-action', 'open-artifact');
                b.setAttribute('data-artifact-title', artifactTitles[artifactTitles.length - 1] || '');
            } else if (txt === 'Proceed') {
                b.setAttribute('data-orbit-action', 'proceed');
            } else {
                b.remove(); // Remove Good/Bad/other buttons
            }
        });
        
        var text = (clone.innerText || '').trim();
        var isCss = /^\s*(@keyframes|@media|\/\*|\.\[\w-]+\s*\{|--[\w-]+:)/m.test(text);
        if (!isCss && text.length > 2) {
            return JSON.stringify({
                has_completed: true,
                source: 'notify',
                notify_count: containers.length,
                html: clone.innerHTML,
                text_preview: text.substring(0, 500),
                text_length: text.length,
                artifact_titles: artifactTitles,
            });
        }
        // Debug: log why NOTIFY was skipped
        if (isCss || text.length <= 2) {
            return JSON.stringify({
                has_completed: false,
                source: 'notify_rejected',
                text_preview: isCss ? 'css_content' : 'too_short',
                html: text.substring(0, 200),
                text_length: text.length,
            });
        }
    }

    // No NOTIFY found — fall through to tailwind fallback
    return JSON.stringify({ has_completed: false, notify_count: 0 });
})()
"#;

/// JS extraction: TAILWIND FALLBACK ONLY (skips NOTIFY)
/// Used during Working phase since NOTIFY has stale content from previous turn
const EXTRACT_FALLBACK_JS: &str = r#"
(function() {
    // ═══ FALLBACK: Tailwind container — LAST TURN ONLY ═══
    // Based on DOM forensics: turn has 3 children:
    //   [0] = user bubble (rounded-lg bg-gray-500/10)
    //   [1] = AI area → child[0] = content div (flex flex-col space-y-2) with N children
    //         Each child is a "flex flex-row" div:
    //         - has "my-2" → AI prose (thinking or response text)
    //         - no "my-2"  → tool call (Searched / Ran command / Created)
    //   [2] = hidden feedback (whitespace-nowrap hidden opacity-0)
    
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

    // Find the LAST meaningful turn
    var children = container.children;
    var lastChild = null;
    for (var ci = children.length - 1; ci >= 0; ci--) {
        var text = (children[ci].innerText || '').trim();
        if (text.length < 3) continue;
        if (/^\s*\/\*/.test(text) || text.indexOf('--color-') >= 0) continue;
        lastChild = children[ci];
        break;
    }
    if (!lastChild) {
        return JSON.stringify({ has_completed: false, notify_count: 0 });
    }

    // Navigate: turn → child[1] (AI area) → child[0] (content div)
    // Find the AI area: skip user bubble (rounded+bg-) and hidden feedback
    var contentDiv = null;
    for (var ti = 0; ti < lastChild.children.length; ti++) {
        var kid = lastChild.children[ti];
        var kidCls = (kid.className || '').toString();
        if (kidCls.indexOf('hidden') >= 0 || kidCls.indexOf('opacity-0') >= 0) continue;
        if (kidCls.indexOf('rounded') >= 0 && kidCls.indexOf('bg-') >= 0) continue;
        // This is the AI area — get its first child (the content div)
        var kidText = (kid.innerText || '').trim();
        if (kidText.length > 10) {
            contentDiv = kid.children[0] || kid;
            break;
        }
    }
    if (!contentDiv || contentDiv.children.length === 0) {
        contentDiv = lastChild; // ultimate fallback
    }

    // Process each child of the content div
    var htmlParts = [];
    var responseText = '';
    var items = contentDiv.children;
    
    for (var idx = 0; idx < items.length; idx++) {
        var el = items[idx];
        var elCls = (el.className || '').toString();
        var elText = (el.innerText || '').trim();
        var isMyBlock = elCls.indexOf('my-2') >= 0; // AI prose block
        
        // Skip Good/Bad feedback
        if (/^(Good|Bad|Good\s*Bad)\s*$/i.test(elText)) continue;
        // Skip empty
        if (elText.length < 1) continue;
        
        if (isMyBlock) {
            // ═══ AI PROSE (thinking or response text) ═══
            if (/^Thought for /i.test(elText)) {
                // Thinking block — extract header and collapse
                var thinkLines = elText.split('\n');
                var thinkHeader = thinkLines[0];
                var thinkBody = thinkLines.slice(1).join('\n').trim();
                htmlParts.push('<details class="thinking"><summary>💭 ' +
                    thinkHeader.replace(/</g, '&lt;') + '</summary>');
                if (thinkBody.length > 0) {
                    htmlParts.push('<p class="think-body">' +
                        thinkBody.replace(/</g, '&lt;').replace(/\n/g, '<br>') + '</p>');
                }
                htmlParts.push('</details>');
            } else {
                // Regular AI response text
                var formatted = elText
                    .replace(/</g, '&lt;')
                    .replace(/>/g, '&gt;')
                    .replace(/\n\n+/g, '</p><p>')
                    .replace(/\n/g, '<br>');
                htmlParts.push('<div class="ai-text"><p>' + formatted + '</p></div>');
                responseText += elText + '\n';
            }
        } else {
            // ═══ TOOL CALL (Searched / Ran command / Created / etc) ═══
            var firstLine = elText.split('\n')[0].trim();
            
            if (/^Searched$/i.test(firstLine)) {
                // Search result card
                var searchLines = elText.split('\n');
                var query = searchLines[1] || '';
                var results = searchLines[2] || '';
                htmlParts.push('<div class="tool-card search-card">' +
                    '<div class="tool-header">🔍 Searched</div>' +
                    '<div class="tool-body"><code>' + query.replace(/</g, '&lt;') + '</code>' +
                    '<span class="tool-meta">' + results.replace(/</g, '&lt;') + '</span></div></div>');
                    
            } else if (/^Ran command$/i.test(firstLine)) {
                // Terminal command card
                var cmdLines = elText.split('\n');
                // Find the line with $ (the actual command)
                var cmdStr = '';
                var outputLines = [];
                var afterCmd = false;
                for (var cl = 0; cl < cmdLines.length; cl++) {
                    var cLine = cmdLines[cl].trim();
                    if (cLine.indexOf('$') >= 0 && !afterCmd) {
                        cmdStr = cLine;
                        afterCmd = true;
                    } else if (afterCmd) {
                        // Skip UI text like "Always run", "Exit code N"
                        if (/^(Always run|Exit code \d+|Relocate)$/i.test(cLine)) continue;
                        outputLines.push(cLine);
                    }
                }
                htmlParts.push('<div class="tool-card command-card">' +
                    '<div class="tool-header">⚡ Terminal</div>' +
                    '<pre class="command-pre"><code>' + 
                    (cmdStr ? cmdStr.replace(/</g, '&lt;') + '\n' : '') +
                    outputLines.join('\n').replace(/</g, '&lt;') + 
                    '</code></pre></div>');
                    
            } else if (/^Created$/i.test(firstLine)) {
                // File created card
                var createLines = elText.split('\n');
                var fileName = createLines[1] || '';
                var diffInfo = createLines.slice(2).join(' ').trim();
                htmlParts.push('<div class="tool-card created-card">' +
                    '<div class="tool-header">📄 Created <code>' + 
                    fileName.replace(/</g, '&lt;') + '</code>' +
                    '<span class="tool-meta">' + diffInfo.replace(/</g, '&lt;') + '</span></div></div>');
                    
            } else if (/^(Edited|Modified)$/i.test(firstLine)) {
                var editLines = elText.split('\n');
                var editFile = editLines[1] || '';
                var editInfo = editLines.slice(2).join(' ').trim();
                htmlParts.push('<div class="tool-card edited-card">' +
                    '<div class="tool-header">✏️ Edited <code>' +
                    editFile.replace(/</g, '&lt;') + '</code>' +
                    '<span class="tool-meta">' + editInfo.replace(/</g, '&lt;') + '</span></div></div>');
                    
            } else if (/^Read$/i.test(firstLine)) {
                var readLines = elText.split('\n');
                var readFile = readLines[1] || '';
                htmlParts.push('<div class="tool-card read-card">' +
                    '<div class="tool-header">📖 Read <code>' +
                    readFile.replace(/</g, '&lt;') + '</code></div></div>');
                    
            } else {
                // Unknown tool — render as generic card
                htmlParts.push('<div class="tool-card generic-card">' +
                    '<div class="tool-body"><pre>' + 
                    elText.substring(0, 500).replace(/</g, '&lt;') + 
                    '</pre></div></div>');
            }
        }
    }

    if (htmlParts.length === 0) {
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
/// When `working` is true, skip NOTIFY (which has stale content) and use
/// the tailwind fallback that captures live thinking/command/edit content.
pub async fn extract_latest(cdp: &Arc<CdpConnection>, working: bool) -> Result<ChatStatus> {
    let contexts = cdp.get_runtime_context_ids().await;

    if !working {
        // ── IDLE: Try NOTIFY path (best quality for completed responses) ──
        let known_ids: Vec<u64> = contexts.iter().map(|c| c.id).collect();
        for ctx in &contexts {
            if let Ok(result) = cdp.evaluate_in_context(ctx.id, EXTRACT_JS).await {
                if let Some(raw) = parse_result(&result) {
                    if raw.has_completed && raw.source.as_deref() == Some("notify") {
                        let preview: String = raw
                            .text_preview
                            .as_deref()
                            .unwrap_or("")
                            .chars()
                            .take(60)
                            .collect();
                        info!(
                            "📋 [ctx={}, NOTIFY] {} items, preview: {}",
                            ctx.id, raw.notify_count, preview
                        );
                        return Ok(build_status(raw));
                    }
                    if raw.source.as_deref() == Some("notify_rejected") {
                        let reason = raw.text_preview.as_deref().unwrap_or("unknown");
                        let text_start: String = raw
                            .html
                            .as_deref()
                            .unwrap_or("")
                            .chars()
                            .take(100)
                            .collect();
                        info!(
                            "⚠️  [ctx={}, NOTIFY_REJECTED] reason={}, text_start={}",
                            ctx.id, reason, text_start
                        );
                    }
                }
            }
        }

        // Brute-force: try context IDs 1-10
        for ctx_id in 1u64..=10 {
            if known_ids.contains(&ctx_id) {
                continue;
            }
            if let Ok(result) = cdp.evaluate_in_context(ctx_id, EXTRACT_JS).await {
                if let Some(raw) = parse_result(&result) {
                    if raw.has_completed && raw.source.as_deref() == Some("notify") {
                        let preview: String = raw
                            .text_preview
                            .as_deref()
                            .unwrap_or("")
                            .chars()
                            .take(60)
                            .collect();
                        info!(
                            "📋 [ctx={}, NOTIFY/brute] {} items, preview: {}",
                            ctx_id, raw.notify_count, preview
                        );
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
                    let preview: String = raw
                        .text_preview
                        .as_deref()
                        .unwrap_or("")
                        .chars()
                        .take(60)
                        .collect();
                    info!(
                        "📋 [default, {}] {} items, preview: {}",
                        source, raw.notify_count, preview
                    );
                    return Ok(build_status(raw));
                }
                if raw.source.as_deref() == Some("notify_rejected") {
                    let reason = raw.text_preview.as_deref().unwrap_or("unknown");
                    let text_start: String = raw
                        .html
                        .as_deref()
                        .unwrap_or("")
                        .chars()
                        .take(100)
                        .collect();
                    info!(
                        "⚠️  [default, NOTIFY_REJECTED] reason={}, text_start={}",
                        reason, text_start
                    );
                }
            }
        }
    } else {
        debug!("📋 Working mode: skipping NOTIFY, using tailwind fallback");
    }

    // ── FALLBACK: tailwind-only extraction (captures live Working content) ──
    let fallback_js = EXTRACT_FALLBACK_JS;
    for ctx in &contexts {
        if let Ok(result) = cdp.evaluate_in_context(ctx.id, fallback_js).await {
            if let Some(raw) = parse_result(&result) {
                if raw.has_completed {
                    let preview: String = raw
                        .text_preview
                        .as_deref()
                        .unwrap_or("")
                        .chars()
                        .take(60)
                        .collect();
                    info!("📋 [ctx={}, fallback] preview: {}", ctx.id, preview);
                    return Ok(build_status(raw));
                }
            }
        }
    }

    // Default context fallback
    if let Ok(result) = cdp.evaluate(fallback_js).await {
        if let Some(raw) = parse_result(&result) {
            if raw.has_completed {
                let preview: String = raw
                    .text_preview
                    .as_deref()
                    .unwrap_or("")
                    .chars()
                    .take(60)
                    .collect();
                info!("📋 [default, fallback] preview: {}", preview);
                return Ok(build_status(raw));
            }
        }
    }

    debug!(
        "📋 No chat content found across {} contexts",
        contexts.len()
    );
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
