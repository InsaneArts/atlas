import AtlasService

/// The desktops a test's Settings reads from the service, which the test changes as it goes.
@MainActor
final class ListedDesktops {
  /// The list the service answers with now.
  var list: DesktopList

  /// Creates the list.
  ///
  /// - Parameter list: The list the service answers with first.
  init(_ list: DesktopList) {
    self.list = list
  }
}
