import Foundation

/// A chat turn displayed in the UI
struct ChatTurn: Identifiable {
    let id: String
    let html: String
    let textPreview: String
    let source: String // "notify" or "tailwind"
    let phase: String?
    let createdAt: String?
    var isLive: Bool = false

    var isNotify: Bool { source == "notify" }

    init(from dict: [String: Any], isLive: Bool = false) {
        self.id = dict["id"] as? String ?? UUID().uuidString
        self.html = dict["html"] as? String ?? ""
        self.textPreview = dict["text_preview"] as? String ?? ""
        self.source = dict["source"] as? String ?? "unknown"
        self.phase = dict["phase"] as? String
        self.createdAt = dict["created_at"] as? String
        self.isLive = isLive
    }
}

/// A user-sent message bubble
struct SentMessage: Identifiable {
    let id = UUID()
    let text: String
    let timestamp = Date()
}

/// Antigravity window target
struct AntigravityWindow: Identifiable {
    let id: String
    let title: String
    let url: String

    init(from dict: [String: Any]) {
        self.id = dict["id"] as? String ?? ""
        self.title = dict["title"] as? String ?? "Untitled"
        self.url = dict["url"] as? String ?? ""
    }
}
