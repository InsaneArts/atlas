import SwiftUI

/// A desktop card's label with what it answers: the pointer's fill over the card on ``Motion/hover(_:)``, the press on
/// ``CapsuleButtonStyle/pressAnimation(isPressed:)``, the selected card's accent ring outside its edge, with the card's
/// ground between them, and the focus ring on its edge while the keyboard focuses it. The pointer's fill waits while
/// the window is being resized (``EnvironmentValues/hoverPaused``).
struct DesktopCardBody: View {
  /// The button's label and pressed state.
  let configuration: ButtonStyleConfiguration
  /// Whether the card is the one selected.
  let isSelected: Bool
  /// Whether the pointer is over the card.
  @State private var isHovered = false
  @Environment(\.hoverPaused) private var hoverPaused
  @Environment(\.isFocused) private var isFocused

  /// The label with its fills and rings.
  var body: some View {
    configuration.label
      .contentShape(shape)
      .overlay {
        shape
          .fill(fill)
          .allowsHitTesting(false)
      }
      .overlay {
        if isFocused {
          shape
            .strokeBorder(Color.strokeFocus, lineWidth: Stroke.regular)
            .allowsHitTesting(false)
        }
      }
      .overlay {
        if isSelected {
          RoundedRectangle(cornerRadius: DesktopCardLayout.ringRadius, style: .continuous)
            .strokeBorder(Color.accent, lineWidth: DesktopCardLayout.ring)
            .padding(-(DesktopCardLayout.ringGap + DesktopCardLayout.ring))
            .allowsHitTesting(false)
        }
      }
      .focusEffectDisabled()
      .onHover { isHovered = $0 }
      .animation(CapsuleButtonStyle.pressAnimation(isPressed: configuration.isPressed), value: configuration.isPressed)
      .animation(Motion.hover(isLit), value: isLit)
      .animation(Motion.crossfade, value: isSelected)
  }

  /// The card's outline.
  private var shape: RoundedRectangle {
    RoundedRectangle(cornerRadius: DesktopCardLayout.radius, style: .continuous)
  }

  /// Whether the pointer's fill shows: under the pointer, unless the window is being resized.
  private var isLit: Bool {
    isHovered && !hoverPaused
  }

  /// The fill over the card: the pressed one while pressed, the hover one under the pointer, else none.
  private var fill: Color {
    if configuration.isPressed { return .fillControlOn }
    return isLit ? .fillRowHover : .clear
  }
}
