import SwiftUI
import WebKit

/// HTML response card using WKWebView for rendering
struct ResponseCardView: View {
    let turn: ChatTurn
    @Environment(AppViewModel.self) var vm
    @State private var webviewHeight: CGFloat = 100

    var body: some View {
        VStack(spacing: 0) {
            // Timestamp
            if let ts = turn.createdAt, !ts.isEmpty {
                Text(formatTime(ts))
                    .font(.system(size: 10))
                    .foregroundStyle(Color.textMuted)
                    .tracking(0.5)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12)
                    .padding(.top, 4)
            }

            // Badge
            HStack {
                Text(turn.isNotify ? "✓ AI Response" : "📋 AI Response (text)")
                    .font(.system(size: 11, weight: .semibold))
                    .tracking(0.3)
                Spacer()
                if turn.isLive {
                    ProgressView()
                        .scaleEffect(0.6)
                        .tint(Color.warning)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(turn.isNotify
                        ? Color.success.opacity(0.15)
                        : Color.accentLavender.opacity(0.15))
            .foregroundStyle(turn.isNotify ? Color.success : Color.accentLavender)

            // HTML Content via WKWebView
            // Allow internal scrolling for tall content (>500pt)
            let maxCardHeight: CGFloat = 500
            HTMLWebView(
                html: turn.html,
                dynamicHeight: $webviewHeight,
                allowScroll: webviewHeight > maxCardHeight,
                onAction: { action, title in
                    handleAction(action, title: title)
                }
            )
            .frame(height: min(webviewHeight, maxCardHeight))
        }
        .glassBackground()
    }

    private func handleAction(_ action: String, title: String) {
        switch action {
        case "open-artifact":
            vm.openArtifact(title: title)
        case "proceed":
            vm.clickProceed()
        default:
            break
        }
    }

    private func formatTime(_ iso: String) -> String {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withFullDate, .withTime, .withColonSeparatorInTime]
        if let date = formatter.date(from: iso + "Z") {
            let tf = DateFormatter()
            tf.timeStyle = .short
            return tf.string(from: date)
        }
        return ""
    }
}

// MARK: - WKWebView wrapper (P0-1 + P0-2 fixed)
struct HTMLWebView: UIViewRepresentable {
    let html: String
    @Binding var dynamicHeight: CGFloat
    var allowScroll: Bool = false
    var onAction: ((String, String) -> Void)?

    func makeCoordinator() -> Coordinator {
        Coordinator(self)
    }

    func makeUIView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()

        // Use a wrapper to avoid strong-reference retain cycle (P0-1 fix)
        let handler = WeakScriptMessageHandler(delegate: context.coordinator)
        config.userContentController.add(handler, name: "orbitAction")

        let webView = WKWebView(frame: .zero, configuration: config)
        webView.isOpaque = false
        webView.backgroundColor = .clear
        webView.scrollView.backgroundColor = .clear
        webView.scrollView.isScrollEnabled = false // controlled dynamically
        webView.scrollView.bounces = false
        webView.scrollView.showsVerticalScrollIndicator = true
        webView.navigationDelegate = context.coordinator
        context.coordinator.webView = webView
        return webView
    }

    func updateUIView(_ webView: WKWebView, context: Context) {
        // Enable/disable internal scrolling based on content height
        webView.scrollView.isScrollEnabled = allowScroll

        // P0-2 fix: only reload if HTML actually changed
        guard context.coordinator.lastHTML != html else { return }
        context.coordinator.lastHTML = html
        let styledHTML = wrapHTML(html)
        webView.loadHTMLString(styledHTML, baseURL: nil)
    }

    static func dismantleUIView(_ webView: WKWebView, coordinator: Coordinator) {
        // P0-1 fix: clean up script message handler to break retain cycle
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "orbitAction")
    }

    private func wrapHTML(_ content: String) -> String {
        """
        <!DOCTYPE html>
        <html>
        <head>
        <meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1">
        <style>
        * { margin: 0; padding: 0; box-sizing: border-box; }
        body {
            font-family: -apple-system, 'SF Pro', 'Helvetica Neue', sans-serif;
            font-size: 14px;
            line-height: 1.6;
            color: #f0f0f4;
            background: transparent;
            padding: 12px;
            word-break: break-word;
            -webkit-text-size-adjust: none;
        }
        p { margin: 6px 0; }
        ol, ul { padding-left: 1.5em; margin: 4px 0; }
        li { margin: 2px 0; }
        code {
            font-family: 'SF Mono', 'Menlo', monospace;
            font-size: 12px;
            background: rgba(255,255,255,0.08);
            padding: 1px 5px;
            border-radius: 3px;
        }
        pre {
            background: rgba(0,0,0,0.3);
            padding: 10px;
            border-radius: 8px;
            overflow-x: auto;
            font-family: 'SF Mono', monospace;
            font-size: 12px;
        }
        pre code { background: none; padding: 0; }
        a { color: #a5b4fc; }
        strong { color: #fff; font-weight: 600; }
        svg { display: none; }

        /* Tool cards */
        .tool-card {
            border: 1px solid rgba(255,255,255,0.08);
            border-radius: 8px;
            margin: 6px 0;
            overflow: hidden;
            font-size: 13px;
        }
        .tool-header {
            padding: 6px 10px;
            font-size: 12px;
            font-weight: 500;
            color: rgba(255,255,255,0.7);
            display: flex;
            align-items: center;
            gap: 6px;
        }
        .tool-header code { font-weight: 600; color: #f0f0f4; }
        .tool-meta { margin-left: 8px; color: rgba(255,255,255,0.4); font-size: 11px; }
        .tool-body { padding: 6px 10px; display: flex; align-items: center; gap: 8px; }
        .tool-body code { color: #c4b5fd; font-size: 12px; }

        .search-card { background: rgba(99,102,241,0.06); border-color: rgba(99,102,241,0.15); }
        .command-card { background: rgba(0,0,0,0.3); border-color: rgba(255,255,255,0.1); }
        .command-card .tool-header { border-bottom: 1px solid rgba(255,255,255,0.06); background: rgba(255,255,255,0.03); }
        .command-pre { margin: 0; padding: 8px 10px; background: transparent; border: none; font-family: 'SF Mono', monospace; font-size: 12px; color: #a5f3fc; white-space: pre-wrap; word-break: break-all; max-height: 200px; overflow-y: auto; }
        .created-card { background: rgba(34,197,94,0.06); border-color: rgba(34,197,94,0.15); }
        .created-card .tool-header { color: rgba(74,222,128,0.8); }
        .edited-card { background: rgba(251,191,36,0.06); border-color: rgba(251,191,36,0.15); }
        .edited-card .tool-header { color: rgba(251,191,36,0.8); }
        .read-card { background: rgba(96,165,250,0.06); border-color: rgba(96,165,250,0.15); }
        .read-card .tool-header { color: rgba(96,165,250,0.8); }
        .generic-card { background: rgba(255,255,255,0.02); }
        .generic-card pre { margin: 0; padding: 8px 10px; font-family: 'SF Mono', monospace; font-size: 12px; color: rgba(255,255,255,0.6); white-space: pre-wrap; }

        .ai-text { margin: 8px 0; }
        .ai-text p { margin: 4px 0; line-height: 1.6; }

        details.thinking { margin: 6px 0; }
        details.thinking summary { cursor: pointer; color: rgba(255,255,255,0.6); font-size: 13px; }
        details.thinking .think-body { padding: 8px; color: rgba(255,255,255,0.5); font-size: 13px; }

        /* Orbit action buttons */
        button { display: none; }
        button[data-orbit-action] {
            display: inline-flex;
            align-items: center;
            gap: 4px;
            padding: 6px 14px;
            font-size: 13px;
            font-weight: 600;
            border-radius: 8px;
            border: 1px solid rgba(255,255,255,0.15);
            color: #f0f0f4;
            background: rgba(255,255,255,0.08);
            -webkit-appearance: none;
            cursor: pointer;
            margin: 4px 4px 4px 0;
        }
        button[data-orbit-action="open-artifact"] {
            background: rgba(99,102,241,0.2);
            color: #a5b4fc;
            border-color: rgba(99,102,241,0.3);
        }
        button[data-orbit-action="proceed"] {
            background: rgba(34,197,94,0.2);
            color: #3ecf8e;
            border-color: rgba(34,197,94,0.3);
        }

        table { width: 100%; border-collapse: collapse; margin: 12px 0; font-size: 13px; }
        th { background: rgba(99,102,241,0.15); color: #a5b4fc; font-weight: 600; text-align: left; padding: 8px 10px; border: 1px solid rgba(255,255,255,0.1); }
        td { padding: 6px 10px; border: 1px solid rgba(255,255,255,0.08); }
        tbody tr:nth-child(even) { background: rgba(255,255,255,0.03); }
        hr { border: none; border-top: 1px solid rgba(255,255,255,0.1); margin: 16px 0; }
        blockquote { border-left: 3px solid #7C6EF0; padding: 4px 12px; margin: 8px 0; color: rgba(255,255,255,0.6); }
        h1 { font-size: 18px; margin: 12px 0 6px; }
        h2 { font-size: 16px; margin: 10px 0 4px; color: #7C6EF0; }
        h3 { font-size: 14px; margin: 8px 0 4px; }
        </style>
        <script>
        document.addEventListener('click', function(e) {
            var btn = e.target.closest('[data-orbit-action]');
            if (!btn) return;
            e.preventDefault();
            var action = btn.getAttribute('data-orbit-action');
            var title = btn.getAttribute('data-artifact-title') || '';
            window.webkit.messageHandlers.orbitAction.postMessage({action: action, title: title});
        });

        // Auto-report height
        function reportHeight() {
            var h = document.body.scrollHeight;
            window.webkit.messageHandlers.orbitAction.postMessage({action: 'resize', height: h});
        }
        window.addEventListener('load', function() { setTimeout(reportHeight, 100); });
        new MutationObserver(reportHeight).observe(document.body, {childList: true, subtree: true});
        </script>
        </head>
        <body>\(content)</body>
        </html>
        """
    }

    // P0-1 fix: weak wrapper to avoid retain cycle
    class WeakScriptMessageHandler: NSObject, WKScriptMessageHandler {
        weak var delegate: WKScriptMessageHandler?

        init(delegate: WKScriptMessageHandler) {
            self.delegate = delegate
        }

        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
            delegate?.userContentController(controller, didReceive: message)
        }
    }

    class Coordinator: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
        var parent: HTMLWebView
        var lastHTML: String = ""
        weak var webView: WKWebView?

        init(_ parent: HTMLWebView) {
            self.parent = parent
        }

        func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
            guard let body = message.body as? [String: Any],
                  let action = body["action"] as? String else { return }

            DispatchQueue.main.async { [weak self] in
                switch action {
                case "open-artifact", "proceed":
                    let title = body["title"] as? String ?? ""
                    self?.parent.onAction?(action, title)
                case "resize":
                    if let h = body["height"] as? CGFloat {
                        self?.parent.dynamicHeight = h + 4
                    }
                default:
                    break
                }
            }
        }

        func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
            if navigationAction.navigationType == .linkActivated {
                if let url = navigationAction.request.url {
                    UIApplication.shared.open(url)
                }
                decisionHandler(.cancel)
            } else {
                decisionHandler(.allow)
            }
        }
    }
}
