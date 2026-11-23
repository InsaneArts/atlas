/// The app that holds the lock, as an app starting finds it: one it waits for and then leaves to, or an older build
/// it asks to quit, so an update never leaves the app from before it running in place of the new one.
nonisolated enum AppLockHolder: Equatable, Sendable {
  /// No record names a running app: the lock is about to be let go, or its record written. The starting app waits.
  case unknown
  /// The same build, or an app started from elsewhere: the starting app waits for it to leave, and else leaves.
  case kept
  /// An older build, its executable replaced at the starting app's path since it started, or one from before records
  /// named it: the starting app asks it to quit, then ends it, and takes its place.
  ///
  /// - Parameter record: The older app's record.
  case replaced(AppRecord)

  /// The holder `record` names.
  ///
  /// - Parameters:
  ///   - record: The record beside the lock, if one could be read.
  ///   - running: Whether the process it names runs now, that very one.
  ///   - mine: The file the starting app runs; nil when it can't be read.
  /// - Returns: The holder.
  static func of(_ record: AppRecord?, running: Bool, mine: ExecutableFile?) -> AppLockHolder {
    guard let record, running else { return .unknown }
    guard let theirs = record.executable else { return .replaced(record) }
    guard let mine, theirs.path == mine.path, theirs != mine else { return .kept }
    return .replaced(record)
  }
}
