import SwiftUI

/// The desktops' cards in two columns, in the settings' order, the selected one ringed, then the card of a VM not set
/// up yet while another fits. Every card is a button the keyboard focuses, Set Up… standing for its card; the arrow
/// keys move the focus to the card beside, above or below, and a desktop's card the focus comes to is selected, as
/// the system's choices of tiles are.
struct DesktopCardGrid: View {
  /// The cards.
  let state: SettingsDesktopsState
  /// Receives what the person does.
  let send: @MainActor (SettingsEvent) -> Void
  @FocusState private var focused: DesktopCardStop?

  /// The grid.
  var body: some View {
    VStack(spacing: DesktopCardLayout.gap) {
      ForEach(Self.rows(Self.stops(state)), id: \.self) { row in
        HStack(spacing: DesktopCardLayout.gap) {
          ForEach(row, id: \.self) { stop in
            cell(stop)
              .frame(maxWidth: .infinity)
          }
          // A short last row keeps its card one column wide.
          ForEach(row.count..<DesktopCardLayout.columns, id: \.self) { _ in
            Color.clear
              .frame(maxWidth: .infinity, maxHeight: .zero)
          }
        }
      }
    }
    .padding(DesktopCardLayout.gridInset)
    .onKeyPress(.leftArrow) { move(.left) }
    .onKeyPress(.rightArrow) { move(.right) }
    .onKeyPress(.upArrow) { move(.up) }
    .onKeyPress(.downArrow) { move(.down) }
  }

  /// The card at a stop: a desktop's, or the card of a VM not set up yet.
  ///
  /// - Parameter stop: The stop.
  /// - Returns: The card.
  @ViewBuilder private func cell(_ stop: DesktopCardStop) -> some View {
    switch stop {
    case .desktop(let id):
      if let card = state.cards.first(where: { $0.id == id }) {
        DesktopCardButton(card: card, isSelected: card.id == state.selected) {
          send(.selectDesktop(card.id))
        }
        .focused($focused, equals: stop)
      }
    case .setUp:
      DesktopSetUpCard(addsAnother: state.addsAnotherVM, send: send, focus: $focused)
    }
  }

  /// The stops in rows of ``DesktopCardLayout/columns``, the last one short when they run out.
  ///
  /// - Parameter stops: Every stop, in reading order.
  /// - Returns: The rows.
  static func rows(_ stops: [DesktopCardStop]) -> [[DesktopCardStop]] {
    stride(from: 0, to: stops.count, by: DesktopCardLayout.columns)
      .map { Array(stops[$0..<min($0 + DesktopCardLayout.columns, stops.count)]) }
  }

  /// Every place the focus can stand, in reading order: each desktop's card, then Set Up… while it shows.
  ///
  /// - Parameter state: The cards.
  /// - Returns: The stops.
  static func stops(_ state: SettingsDesktopsState) -> [DesktopCardStop] {
    state.cards.map { .desktop($0.id) } + (state.offersVM ? [.setUp] : [])
  }

  /// The stop an arrow key moves the focus to: the one beside for left and right, a row up or down for up and down;
  /// none past the grid's edges, or from nowhere.
  ///
  /// - Parameters:
  ///   - stop: Where the focus stands.
  ///   - direction: The arrow pressed.
  ///   - stops: Every stop, in reading order.
  /// - Returns: The stop, or nil where the focus stays.
  static func stop(
    from stop: DesktopCardStop?,
    _ direction: KeyboardStep,
    in stops: [DesktopCardStop]
  ) -> DesktopCardStop? {
    guard let stop, let index = stops.firstIndex(of: stop) else { return nil }
    let offset =
      switch direction {
      case .left: -1
      case .right: 1
      case .up: -DesktopCardLayout.columns
      case .down: DesktopCardLayout.columns
      }
    let next = index + offset
    guard stops.indices.contains(next) else { return nil }
    return stops[next]
  }

  /// Moves the focus with an arrow key, selecting the desktop whose card it comes to.
  ///
  /// - Parameter direction: The arrow pressed.
  /// - Returns: Handled while the focus moved, so the key goes no further.
  private func move(_ direction: KeyboardStep) -> KeyPress.Result {
    guard let next = Self.stop(from: focused, direction, in: Self.stops(state)) else { return .ignored }
    focused = next
    if let id = next.desktop { send(.selectDesktop(id)) }
    return .handled
  }
}
