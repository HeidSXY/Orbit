import SwiftUI

enum AgentPhase: String, Codable {
    case idle
    case working
    case needs_action

    var displayText: String {
        switch self {
        case .idle: "Idle"
        case .working: "AI is working..."
        case .needs_action: "Action required"
        }
    }

    var dotColor: Color {
        switch self {
        case .idle: Color.success
        case .working: Color.warning
        case .needs_action: Color(hex: 0xf97316) // P2-11 fix: match web orange
        }
    }

    var barBackground: Color {
        switch self {
        case .idle: Color.success.opacity(0.1)
        case .working: Color.warning.opacity(0.15)
        case .needs_action: Color(hex: 0xf97316).opacity(0.2)
        }
    }

    var shouldPulse: Bool {
        self != .idle
    }
}
