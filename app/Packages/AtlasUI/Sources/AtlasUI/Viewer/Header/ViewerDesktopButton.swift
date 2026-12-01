import SwiftUI

/// The popup at the trailing end of the viewer's header while more than one desktop is set up: the title of the desktop
/// shown and a chevron, as a small popup button draws them, opening the desktops under it, each with its dot and state,
/// the one shown checked. The shell opens the menu (``ViewerEvent/pickDesktop(below:)``), so its items carry their dots.
struct ViewerDesktopButton: View {
  /// The title of the desktop shown.
  let title: String
  /// Receives the click, with the popup's frame.
  let send: @MainActor (ViewerEvent) -> Void
  /// Where the popup is in the window, so its menu opens under it.
  @State private var frame = CGRect.zero

  /// The popup.
  var body: some View {
    Button {
      send(.pickDesktop(below: frame))
    } label: {
      PopupButtonLabel(title: title, isOn: false)
    }
    .buttonStyle(.plain)
    .fixedSize()
    .onGeometryChange(for: CGRect.self) {
      $0.frame(in: .global)
    } action: {
      frame = $0
    }
    .help("Choose a desktop")
    .accessibilityLabel("Desktop")
    .accessibilityValue(title)
    .accessibilityHint("Opens a menu")
  }
}
