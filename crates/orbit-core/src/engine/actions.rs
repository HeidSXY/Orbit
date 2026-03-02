//! Actions engine — Accept/Reject/Stop/Send via CDP
//!
//! Follows AntiBridge patterns: keyboard shortcuts as primary method,
//! DOM click as fallback.

use std::sync::Arc;
use std::time::Duration;

use tracing::{info, warn};

use crate::cdp::CdpConnection;
use crate::Result;

/// Send a chat message by typing into Antigravity's chat input
pub async fn send_message(cdp: &Arc<CdpConnection>, text: &str) -> Result<()> {
    let preview: String = text.chars().take(40).collect();
    info!("📝 Sending message: {}...", preview);

    // Step 1: Focus the chat input via JS
    let focus_js = r#"
    (function() {
        // Strategy 1: Claw's chat input — contenteditable div with cursor-text class
        const chatDivs = document.querySelectorAll('[contenteditable="true"]');
        for (const el of chatDivs) {
            if (el.closest('.xterm, [class*="terminal"]')) continue;
            // Skip code editor elements
            if (el.classList.contains('native-edit-context')) continue;
            if (el.closest('.overflow-guard')) continue;
            // Chat input typically has cursor-text in its class
            if (el.className.includes('cursor-text') || el.className.includes('max-h-')) {
                el.focus();
                el.click();
                return 'focused_chat_div';
            }
        }

        // Strategy 2: Standard textarea with chat-like placeholder
        const textareas = document.querySelectorAll('textarea');
        for (const el of textareas) {
            if (el.closest('.xterm, [class*="terminal"]')) continue;
            if (el.classList.contains('ime-text-area')) continue;
            if (el.closest('.overflow-guard')) continue;
            const placeholder = (el.placeholder || el.getAttribute('aria-label') || '').toLowerCase();
            if (placeholder.includes('message') || placeholder.includes('ask') ||
                placeholder.includes('chat') || placeholder.includes('prompt') ||
                placeholder.includes('type')) {
                el.focus();
                el.click();
                return 'focused_textarea';
            }
        }

        // Strategy 3: Fallback — any visible contenteditable NOT in editor
        for (const el of chatDivs) {
            if (el.closest('.xterm, [class*="terminal"], .overflow-guard')) continue;
            if (el.classList.contains('native-edit-context')) continue;
            if (el.offsetHeight > 0) {
                el.focus();
                el.click();
                return 'focused_fallback';
            }
        }

        return 'not_found';
    })()
    "#;

    let result = cdp.evaluate(focus_js).await?;
    let status = result.as_str().unwrap_or("unknown");
    if status == "not_found" {
        warn!("⚠️ Could not find chat input");
        return Err(crate::error::OrbitError::CommandFailed(
            "Chat input not found".into(),
        ));
    }

    tokio::time::sleep(Duration::from_millis(100)).await;

    // Step 2: Clear existing text via JS (more reliable than key events for contenteditable)
    cdp.evaluate(r#"
    (function() {
        const el = document.activeElement;
        if (el && el.getAttribute('contenteditable') === 'true') {
            el.textContent = '';
        } else if (el && el.tagName === 'TEXTAREA') {
            el.value = '';
        }
    })()
    "#).await?;

    tokio::time::sleep(Duration::from_millis(50)).await;

    // Step 3: Insert text
    cdp.type_text(text).await?;

    tokio::time::sleep(Duration::from_millis(50)).await;

    // Step 4: Press Enter to send
    cdp.press_key("Enter").await?;

    info!("✅ Message sent ({} chars)", text.len());
    Ok(())
}

/// Accept the current action (Accept All)
/// Uses Ctrl+Shift+Enter or CDP click
pub async fn accept(cdp: &Arc<CdpConnection>) -> Result<()> {
    info!("🟢 Accept action");
    // Try keyboard shortcut first (Antigravity standard shortcut)
    let result = cdp
        .evaluate(
            r#"
        (function() {
            // Find and click Accept button
            const btns = document.querySelectorAll('button, [role="button"]');
            for (const btn of btns) {
                const text = (btn.textContent || '').toLowerCase();
                const label = (btn.getAttribute('aria-label') || '').toLowerCase();
                if (text.includes('accept') || label.includes('accept')) {
                    btn.click();
                    return 'clicked';
                }
            }
            return 'not_found';
        })()
    "#,
        )
        .await?;

    if result.as_str() == Some("not_found") {
        warn!("Accept button not found, trying keyboard shortcut");
        // Fallback: keyboard shortcut
        send_key_combo(cdp, &["Control", "Shift"], "Enter").await?;
    }

    Ok(())
}

/// Reject the current action
pub async fn reject(cdp: &Arc<CdpConnection>) -> Result<()> {
    info!("🔴 Reject action");
    let result = cdp
        .evaluate(
            r#"
        (function() {
            const btns = document.querySelectorAll('button, [role="button"]');
            for (const btn of btns) {
                const text = (btn.textContent || '').toLowerCase();
                const label = (btn.getAttribute('aria-label') || '').toLowerCase();
                if (text.includes('reject') || label.includes('reject') ||
                    text.includes('discard') || label.includes('discard')) {
                    btn.click();
                    return 'clicked';
                }
            }
            return 'not_found';
        })()
    "#,
        )
        .await?;

    if result.as_str() == Some("not_found") {
        warn!("Reject button not found");
    }

    Ok(())
}

/// Stop current AI generation
pub async fn stop_generation(cdp: &Arc<CdpConnection>) -> Result<()> {
    info!("⏹️ Stop generation");
    // Try to click the stop/cancel button
    let result = cdp
        .evaluate(
            r#"
        (function() {
            // Antigravity-specific stop button selectors
            const selectors = [
                '[data-tooltip-id*="cancel"]',
                '.bg-red-500',
                'button[aria-label*="Stop" i]',
                'button[aria-label*="Cancel" i]',
            ];
            for (const sel of selectors) {
                const btn = document.querySelector(sel);
                if (btn) { btn.click(); return 'clicked:' + sel; }
            }
            // Fallback: find by text
            const btns = document.querySelectorAll('button, [role="button"]');
            for (const btn of btns) {
                const text = (btn.textContent || '').toLowerCase();
                if (text.includes('stop') || text.includes('cancel')) {
                    btn.click();
                    return 'clicked:text';
                }
            }
            return 'not_found';
        })()
    "#,
        )
        .await?;

    if result.as_str().map_or(true, |s| s.starts_with("not_found")) {
        warn!("Stop button not found, sending Escape");
        cdp.press_key("Escape").await?;
    }

    Ok(())
}

/// Send a key combination (e.g., Ctrl+Shift+Enter)
async fn send_key_combo(cdp: &Arc<CdpConnection>, modifiers: &[&str], key: &str) -> Result<()> {
    // Press modifiers down
    for m in modifiers {
        cdp.send_command(
            "Input.dispatchKeyEvent",
            serde_json::json!({
                "type": "keyDown",
                "key": m,
            }),
        )
        .await?;
    }

    // Press the main key
    cdp.press_key(key).await?;

    // Release modifiers
    for m in modifiers.iter().rev() {
        cdp.send_command(
            "Input.dispatchKeyEvent",
            serde_json::json!({
                "type": "keyUp",
                "key": m,
            }),
        )
        .await?;
    }

    Ok(())
}
