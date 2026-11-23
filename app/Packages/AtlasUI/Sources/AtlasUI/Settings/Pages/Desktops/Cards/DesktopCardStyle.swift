import SwiftUI

/// A desktop's card as a button: a faint fill under the pointer and a firmer one while pressed, the selected card
/// ringed in the accent just outside its edge, and the keyboard's focus a ring on the card's own edge. A style, not a
/// view, so the card stays a `Button` with its own label and accessibility.
struct DesktopCardStyle: ButtonStyle {
  /// Whether the card is the one selected.
  let isSelected: Bool

  /// Draws the card with its rings.
  ///
  /// - Parameter configuration: The button's label and pressed state.
  /// - Returns: The styled button.
  func makeBody(configuration: Configuration) -> some View {
    DesktopCardBody(configuration: configuration, isSelected: isSelected)
  }
}
