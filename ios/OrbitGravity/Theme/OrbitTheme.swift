import SwiftUI

// MARK: - Color tokens (from tokens.css)
extension Color {
    // Background
    static let bgBase = Color(hex: 0x0e0825)
    static let bgPurple = Color(hex: 0x1a0533)
    static let bgNavy = Color(hex: 0x0f0a2e)
    static let bgDeep = Color(hex: 0x0a0a2e)
    static let glass = Color.white.opacity(0.08)
    static let glassHover = Color.white.opacity(0.12)
    static let glassActive = Color.white.opacity(0.04)
    static let bgCode = Color.black.opacity(0.4)

    // Accent
    static let accentPurple = Color(hex: 0x7C6EF0)
    static let accentPurpleHover = Color(hex: 0x8f82f5)
    static let accentCyan = Color(hex: 0x00D4FF)
    static let accentLavender = Color(hex: 0xa78bfa)
    static let accentIndigo = Color(hex: 0xa5b4fc)

    // Semantic
    static let success = Color(hex: 0x3ecf8e)
    static let successBg = Color(hex: 0x3ecf8e).opacity(0.12)
    static let warning = Color(hex: 0xFF9F0A)
    static let warningBg = Color(hex: 0xFF9F0A).opacity(0.12)
    static let error = Color(hex: 0xe54d42)
    static let errorBg = Color(hex: 0xe54d42).opacity(0.12)

    // Text
    static let textPrimary = Color(hex: 0xf0f0f4)
    static let textSecondary = Color(hex: 0xf0f0f4).opacity(0.6)
    static let textMuted = Color(hex: 0xf0f0f4).opacity(0.35)

    // Tool card colors
    static let searchCardBg = Color(hex: 0x6366f1).opacity(0.06)
    static let searchCardBorder = Color(hex: 0x6366f1).opacity(0.15)
    static let createdCardBg = Color(hex: 0x22c55e).opacity(0.06)
    static let createdCardBorder = Color(hex: 0x22c55e).opacity(0.15)
    static let editedCardBg = Color(hex: 0xfbbf24).opacity(0.06)
    static let editedCardBorder = Color(hex: 0xfbbf24).opacity(0.15)
    static let readCardBg = Color(hex: 0x60a5fa).opacity(0.06)
    static let readCardBorder = Color(hex: 0x60a5fa).opacity(0.15)

    init(hex: UInt, alpha: Double = 1.0) {
        self.init(
            red: Double((hex >> 16) & 0xFF) / 255.0,
            green: Double((hex >> 8) & 0xFF) / 255.0,
            blue: Double(hex & 0xFF) / 255.0,
            opacity: alpha
        )
    }
}

// MARK: - Background gradient
extension LinearGradient {
    static let orbitBackground = LinearGradient(
        colors: [Color.bgPurple, Color.bgNavy, Color.bgDeep],
        startPoint: .topLeading,
        endPoint: .bottomTrailing
    )
}

// MARK: - Glass modifier
struct GlassBackground: ViewModifier {
    var cornerRadius: CGFloat = 12

    func body(content: Content) -> some View {
        content
            .background(.ultraThinMaterial.opacity(0.3))
            .background(Color.glass)
            .clipShape(RoundedRectangle(cornerRadius: cornerRadius))
            .overlay(
                RoundedRectangle(cornerRadius: cornerRadius)
                    .stroke(Color.white.opacity(0.08), lineWidth: 1)
            )
    }
}

extension View {
    func glassBackground(cornerRadius: CGFloat = 12) -> some View {
        modifier(GlassBackground(cornerRadius: cornerRadius))
    }
}
