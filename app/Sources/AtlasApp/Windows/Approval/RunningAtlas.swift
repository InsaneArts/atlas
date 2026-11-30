import Foundation

/// An app running in this login under Atlas's identifier, as the approval window, an app of its own, sees the
/// others. The identifier alone does not make it this Atlas: another copy elsewhere on disk, or another app that
/// names itself so, runs under it too.
struct RunningAtlas: Equatable {
  /// Its process.
  let pid: pid_t
  /// Where its app is on disk; nil when macOS does not say.
  let bundle: URL?
  /// Whether it shows windows now, and so a Dock icon: Atlas while one of its windows is open, or the setup window on
  /// its own. Atlas in the menu bar alone shows none.
  let showsWindows: Bool

  /// Whether it is an instance of the app at `bundle`: the same app on disk, however the two paths are written.
  ///
  /// - Parameter bundle: An app on disk.
  /// - Returns: Whether this process runs that app; never when macOS does not say where its own is.
  func runs(_ bundle: URL) -> Bool {
    guard let own = self.bundle else { return false }
    return own.standardizedFileURL.path == bundle.standardizedFileURL.path
  }
}
