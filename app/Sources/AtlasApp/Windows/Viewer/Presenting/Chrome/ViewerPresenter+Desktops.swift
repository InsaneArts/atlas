import AtlasUI

extension ViewerPresenter {
  /// `header` with the desktop popup at its trailing end, titled by the desktop shown, or the one a pick is moving to,
  /// while more than one desktop is set up; as it is while one is.
  ///
  /// - Parameters:
  ///   - header: The header.
  ///   - snapshot: What the controller holds.
  /// - Returns: The header.
  static func picking(_ header: ViewerHeaderState, _ snapshot: ViewerSnapshot) -> ViewerHeaderState {
    var picking = header
    picking.desktop = DesktopItems.shownTitle(snapshot.desktops)
      .map { snapshot.switchingTo ?? $0 }
    return picking
  }
}
