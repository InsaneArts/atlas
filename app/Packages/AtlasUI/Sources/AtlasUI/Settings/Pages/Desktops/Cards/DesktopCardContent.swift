import SwiftUI

/// What a desktop card draws on its group's fill: its symbol with its dot, its title over its line, and anything at its
/// trailing edge, such as Set Up…, which stays whole while the rest is dimmed. The title and the line keep to one line
/// each, the line's figures even.
struct DesktopCardContent<Trailing: View>: View {
  /// Whether the desktop is a VM.
  let isVM: Bool
  /// The dot's tone; nil for none.
  let tone: StatusTone?
  /// Its title.
  let title: String
  /// How it stands.
  let line: String
  /// Whether its symbol and words are dimmed, as a desktop not set up yet; its trailing control is not.
  var isDimmed = false
  /// What stands at its trailing edge.
  @ViewBuilder let trailing: () -> Trailing

  /// The card's face on its fill.
  var body: some View {
    HStack(spacing: DesktopCardLayout.spacing) {
      DesktopCardIcon(isVM: isVM, tone: tone)
        .opacity(isDimmed ? Opacity.notYet : 1)
      VStack(alignment: .leading, spacing: DesktopCardLayout.lineGap) {
        Text(title)
          .textStyle(.body, weight: .semibold)
          .foregroundStyle(Color.textPrimary)
          .lineLimit(1)
        Text(line)
          .textStyle(.caption)
          .foregroundStyle(Color.textSecondary)
          .lineLimit(1)
          .monospacedDigit()
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .opacity(isDimmed ? Opacity.notYet : 1)
      trailing()
    }
    .padding(.horizontal, DesktopCardLayout.inset)
    .frame(maxWidth: .infinity, minHeight: DesktopCardLayout.minHeight)
    .background(
      RoundedRectangle(cornerRadius: DesktopCardLayout.radius, style: .continuous)
        .fill(Color.fillGroupInset)
    )
  }
}

extension DesktopCardContent where Trailing == EmptyView {
  /// A card with nothing at its trailing edge.
  ///
  /// - Parameters:
  ///   - isVM: Whether the desktop is a VM.
  ///   - tone: The dot's tone; nil for none.
  ///   - title: Its title.
  ///   - line: How it stands.
  init(isVM: Bool, tone: StatusTone?, title: String, line: String) {
    self.init(isVM: isVM, tone: tone, title: title, line: line) { EmptyView() }
  }
}
