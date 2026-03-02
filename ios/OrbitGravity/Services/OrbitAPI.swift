import Foundation

/// REST API client for Orbit server
actor OrbitAPI {
    let server: OrbitServer

    init(server: OrbitServer) {
        self.server = server
    }

    // MARK: - Connection Management

    func healthCheck() async throws -> Bool {
        let data = try await get("/health")
        return data["status"] as? String == "ok"
    }

    func listWindows() async throws -> [AntigravityWindow] {
        let data = try await get("/windows")
        guard let windows = data["windows"] as? [[String: Any]] else { return [] }
        return windows.map { AntigravityWindow(from: $0) }
    }

    func connectToWindow(targetId: String) async throws -> (ok: Bool, title: String) {
        let data = try await post("/connect", body: ["target_id": targetId])
        return (
            data["ok"] as? Bool ?? false,
            data["title"] as? String ?? "Antigravity"
        )
    }

    func disconnect() async throws {
        _ = try await post("/disconnect")
    }

    // MARK: - Chat

    func sendMessage(_ text: String) async throws -> Bool {
        let data = try await post("/chat", body: ["text": text])
        return data["ok"] as? Bool ?? false
    }

    // MARK: - Actions

    func accept() async throws -> Bool {
        let data = try await post("/accept")
        return data["ok"] as? Bool ?? false
    }

    func reject() async throws -> Bool {
        let data = try await post("/reject")
        return data["ok"] as? Bool ?? false
    }

    func stop() async throws -> Bool {
        let data = try await post("/stop")
        return data["ok"] as? Bool ?? false
    }

    func clickButton(_ text: String) async throws -> Bool {
        let data = try await post("/click", body: ["button_text": text])
        return data["ok"] as? Bool ?? false
    }

    // MARK: - Artifact

    func getArtifact(title: String) async throws -> (ok: Bool, title: String, html: String) {
        let encoded = title.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? title
        let data = try await get("/artifact?title=\(encoded)")
        return (
            data["ok"] as? Bool ?? false,
            data["title"] as? String ?? "Artifact",
            data["html"] as? String ?? ""
        )
    }

    // MARK: - HTTP Helpers

    private func get(_ path: String) async throws -> [String: Any] {
        let urlStr = server.apiBase + path + (path.contains("?") ? "&" : "?") + "token=\(server.token)"
        guard let url = URL(string: urlStr) else { throw APIError.invalidURL }
        var request = URLRequest(url: url)
        request.setValue("Bearer \(server.token)", forHTTPHeaderField: "Authorization")
        request.timeoutInterval = 10
        let (data, _) = try await URLSession.shared.data(for: request)
        guard let json = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw APIError.invalidResponse
        }
        return json
    }

    private func post(_ path: String, body: [String: Any]? = nil) async throws -> [String: Any] {
        guard let url = URL(string: server.apiBase + path) else { throw APIError.invalidURL }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("Bearer \(server.token)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.timeoutInterval = 15
        if let body {
            request.httpBody = try JSONSerialization.data(withJSONObject: body)
        }
        let (data, _) = try await URLSession.shared.data(for: request)
        guard let json = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw APIError.invalidResponse
        }
        return json
    }
}

enum APIError: LocalizedError {
    case invalidURL
    case invalidResponse

    var errorDescription: String? {
        switch self {
        case .invalidURL: "Invalid server URL"
        case .invalidResponse: "Invalid response from server"
        }
    }
}
