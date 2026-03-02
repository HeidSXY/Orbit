import SwiftUI

/// Phase indicator bar (idle/working/needs_action)
struct PhaseBarView: View {
    let phase: AgentPhase
    let model: String?
    let statusText: String?

    @State private var pulseOpacity: Double = 1.0

    var body: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(phase.dotColor)
                .frame(width: 8, height: 8)
                .opacity(pulseOpacity)

            Text(displayText)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(Color.textPrimary)
                .lineLimit(1)

            Spacer()

            if let model, !model.isEmpty {
                Text(model)
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(Color.textMuted)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(phase.barBackground)
        .onAppear { startPulse() }
        .onChange(of: phase) { startPulse() }
    }

    private var displayText: String {
        if phase == .working {
            return statusText ?? "AI is working..."
        }
        return phase.displayText
    }

    private func startPulse() {
        if phase.shouldPulse {
            withAnimation(.easeInOut(duration: phase == .needs_action ? 0.8 : 1.2).repeatForever(autoreverses: true)) {
                pulseOpacity = 0.3
            }
        } else {
            pulseOpacity = 1.0
        }
    }
}
