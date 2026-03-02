import Foundation

/// Saved server connection configuration
struct OrbitServer: Codable, Identifiable, Hashable {
    var id: String { url }
    var url: String
    var token: String
    var name: String?
    var lastConnected: Date?

    /// Base URL for API requests
    var apiBase: String {
        let base = url.hasSuffix("/") ? String(url.dropLast()) : url
        return base + "/api"
    }

    /// WebSocket URL
    var wsURL: String {
        var base = url.hasSuffix("/") ? String(url.dropLast()) : url
        if base.hasPrefix("https://") {
            base = "wss://" + String(base.dropFirst(8)) // P2-9 fix: explicit String()
        } else if base.hasPrefix("http://") {
            base = "ws://" + String(base.dropFirst(7))
        }
        return base + "/ws?token=" + token
    }
}
