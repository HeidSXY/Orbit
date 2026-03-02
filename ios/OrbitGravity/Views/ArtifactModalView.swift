import SwiftUI
import WebKit

/// Full-screen artifact viewer
struct ArtifactModalView: View {
    @Environment(AppViewModel.self) var vm

    var body: some View {
        NavigationStack {
            ArtifactWebView(html: vm.artifactHtml)
                .ignoresSafeArea(edges: .bottom)
                .background(LinearGradient.orbitBackground)
                .navigationTitle(vm.artifactTitle)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button { vm.showArtifact = false } label: {
                            Image(systemName: "xmark.circle.fill")
                                .foregroundStyle(Color.textSecondary)
                        }
                    }
                }
        }
    }
}

/// WKWebView for artifact content
struct ArtifactWebView: UIViewRepresentable {
    let html: String

    func makeUIView(context: Context) -> WKWebView {
        let webView = WKWebView()
        webView.isOpaque = false
        webView.backgroundColor = .clear
        webView.scrollView.backgroundColor = .clear
        return webView
    }

    func updateUIView(_ webView: WKWebView, context: Context) {
        let styled = """
        <!DOCTYPE html>
        <html>
        <head>
        <meta name="viewport" content="width=device-width, initial-scale=1">
        <style>
        * { margin: 0; padding: 0; box-sizing: border-box; }
        body {
            font-family: -apple-system, sans-serif;
            font-size: 14px;
            line-height: 1.7;
            color: #f0f0f4;
            background: transparent;
            padding: 16px;
            -webkit-text-size-adjust: none;
        }
        h1 { font-size: 20px; margin: 16px 0 8px; font-weight: 700; }
        h2 { font-size: 17px; margin: 14px 0 6px; font-weight: 600; color: #8b5cf6; }
        h3 { font-size: 15px; margin: 12px 0 4px; font-weight: 600; }
        p { margin: 6px 0; }
        li { margin: 3px 0; padding-left: 4px; }
        strong { color: #fff; font-weight: 600; }
        code {
            background: rgba(255,255,255,0.08);
            padding: 1px 5px;
            border-radius: 3px;
            font-family: 'SF Mono', monospace;
            font-size: 12px;
        }
        pre {
            background: rgba(0,0,0,0.4);
            padding: 10px;
            border-radius: 8px;
            overflow-x: auto;
            font-family: 'SF Mono', monospace;
            font-size: 12px;
        }
        pre code { background: none; padding: 0; }
        a { color: #a5b4fc; }
        hr { border: none; border-top: 1px solid rgba(255,255,255,0.1); margin: 16px 0; }
        blockquote {
            border-left: 3px solid #8b5cf6;
            padding: 4px 12px;
            margin: 8px 0;
            color: rgba(255,255,255,0.6);
        }
        table { width: 100%; border-collapse: collapse; margin: 12px 0; font-size: 13px; }
        th { background: rgba(99,102,241,0.15); color: #a5b4fc; font-weight: 600; text-align: left; padding: 8px 10px; border: 1px solid rgba(255,255,255,0.1); }
        td { padding: 6px 10px; border: 1px solid rgba(255,255,255,0.08); }
        tbody tr:nth-child(even) { background: rgba(255,255,255,0.03); }
        img { max-width: 100%; border-radius: 8px; margin: 8px 0; }
        </style>
        </head>
        <body>\(html)</body>
        </html>
        """
        webView.loadHTMLString(styled, baseURL: nil)
    }
}
