import SwiftUI

/// Scanning animation view — matches the web radar animation
struct ScanView: View {
    @Environment(AppViewModel.self) var vm
    @State private var ringScale1: CGFloat = 0.3
    @State private var ringScale2: CGFloat = 0.3
    @State private var ringScale3: CGFloat = 0.3
    @State private var ringOpacity1: Double = 0.8
    @State private var ringOpacity2: Double = 0.8
    @State private var ringOpacity3: Double = 0.8

    var body: some View {
        VStack(spacing: 32) {
            Spacer()

            // Logo
            VStack(spacing: 8) {
                Text("🪐")
                    .font(.system(size: 48))
                Text("OrbitGravity")
                    .font(.system(size: 28, weight: .bold))
                    .foregroundStyle(Color.textPrimary)
                Text("Antigravity Remote Control")
                    .font(.system(size: 14))
                    .foregroundStyle(Color.textSecondary)
            }

            // Radar animation
            ZStack {
                // Rings
                ForEach(0..<3, id: \.self) { i in
                    Circle()
                        .stroke(Color.accentPurple, lineWidth: 1)
                        .frame(width: 80, height: 80)
                        .scaleEffect(ringScale(for: i))
                        .opacity(ringOpacity(for: i))
                }

                // Center dot
                Circle()
                    .fill(Color.accentPurple)
                    .frame(width: 8, height: 8)
            }
            .frame(width: 80, height: 80)

            // Status text
            VStack(spacing: 6) {
                Text(vm.scanRetries > 0
                     ? "Scanning... (\(vm.scanRetries)/10)"
                     : "Scanning for targets...")
                    .font(.system(size: 14))
                    .foregroundStyle(Color.textSecondary)

                if let server = vm.server {
                    Text(server.url)
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(Color.textMuted)
                }
            }

            Spacer()
        }
        .onAppear { startAnimation() }
    }

    private func ringScale(for idx: Int) -> CGFloat {
        switch idx {
        case 0: ringScale1
        case 1: ringScale2
        default: ringScale3
        }
    }

    private func ringOpacity(for idx: Int) -> Double {
        switch idx {
        case 0: ringOpacity1
        case 1: ringOpacity2
        default: ringOpacity3
        }
    }

    private func startAnimation() {
        // Ring 1
        withAnimation(.easeOut(duration: 2).repeatForever(autoreverses: false)) {
            ringScale1 = 1.0
            ringOpacity1 = 0
        }
        // Ring 2 — delayed
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) {
            withAnimation(.easeOut(duration: 2).repeatForever(autoreverses: false)) {
                ringScale2 = 1.0
                ringOpacity2 = 0
            }
        }
        // Ring 3 — more delayed
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) {
            withAnimation(.easeOut(duration: 2).repeatForever(autoreverses: false)) {
                ringScale3 = 1.0
                ringOpacity3 = 0
            }
        }
    }
}

/// Window selection list
struct WindowListView: View {
    @Environment(AppViewModel.self) var vm

    var body: some View {
        VStack(spacing: 24) {
            Spacer()

            // Status badge
            HStack(spacing: 6) {
                Circle()
                    .fill(Color.success)
                    .frame(width: 6, height: 6)
                Text("\(vm.windows.count) TARGET\(vm.windows.count > 1 ? "S" : "") ACQUIRED")
                    .font(.system(size: 12, weight: .semibold))
                    .tracking(0.5)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 6)
            .glassBackground(cornerRadius: 20)

            Text("Select a workspace to connect")
                .font(.system(size: 13))
                .foregroundStyle(Color.textSecondary)

            // Window cards
            VStack(spacing: 8) {
                ForEach(vm.windows) { window in
                    Button {
                        vm.connectToWindow(window)
                    } label: {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(window.title)
                                .font(.system(size: 14, weight: .semibold))
                                .foregroundStyle(Color.textPrimary)
                                .lineLimit(2)
                            Text(String(window.url.prefix(60)))
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundStyle(Color.textMuted)
                                .lineLimit(1)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(16)
                        .glassBackground()
                    }
                }
            }
            .padding(.horizontal, 24)

            Spacer()

            // Rescan
            Button {
                vm.startScan()
            } label: {
                Text("↻ Rescan")
                    .font(.system(size: 13))
                    .foregroundStyle(Color.accentPurple)
            }
            .padding(.bottom, 16)
        }
    }
}
