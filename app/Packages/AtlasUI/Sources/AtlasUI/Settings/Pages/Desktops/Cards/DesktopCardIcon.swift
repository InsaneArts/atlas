import SwiftUI

/// A desktop card's symbol: a person for Second Login or a window for a VM, on a quiet tile, with its status dot on the
/// tile's bottom-trailing corner inside a ring of the card's ground, hollow while quiet; no dot for a desktop not set
/// up. Its tone changes on ``Motion/crossfade``. VoiceOver skips it; the card's words say the same.
struct DesktopCardIcon: View {
  /// Whether the desktop is a VM.
  let isVM: Bool
  /// The dot's tone; nil for none.
  let tone: StatusTone?

  /// The tile with its dot.
  var body: some View {
    Image(systemName: isVM ? SymbolName.window.rawValue : SymbolName.personCircle.rawValue)
      .font(Typography.symbol(.glyph))
      .foregroundStyle(Color.textPrimary)
      .frame(width: DesktopCardLayout.tile, height: DesktopCardLayout.tile)
      .background(
        RoundedRectangle(cornerRadius: DesktopCardLayout.tileRadius, style: .continuous)
          .fill(Color.fillControl)
      )
      .overlay(alignment: .bottomTrailing) {
        if let tone {
          dot(tone)
            .offset(
              x: DesktopCardLayout.dotOverhang + DesktopCardLayout.dotRing,
              y: DesktopCardLayout.dotOverhang + DesktopCardLayout.dotRing
            )
        }
      }
      .accessibilityHidden(true)
  }

  /// The dot in its tone inside its ring of the card's ground, or hollow while quiet.
  ///
  /// - Parameter tone: The dot's tone.
  /// - Returns: The dot.
  private func dot(_ tone: StatusTone) -> some View {
    ZStack {
      Circle()
        .fill(Color.fillContent)
      if tone == .quiet {
        Circle()
          .strokeBorder(Color.textTertiary, lineWidth: Stroke.emphasis)
          .padding(DesktopCardLayout.dotRing)
      } else {
        Circle()
          .fill(tone.color)
          .padding(DesktopCardLayout.dotRing)
      }
    }
    .frame(
      width: DesktopCardLayout.dot + DesktopCardLayout.dotRing * 2,
      height: DesktopCardLayout.dot + DesktopCardLayout.dotRing * 2
    )
    .animation(Motion.crossfade, value: tone)
  }
}
