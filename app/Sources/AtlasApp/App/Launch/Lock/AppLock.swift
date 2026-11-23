import Darwin
import Foundation

/// The one running Atlas app of this account: a lock held for as long as the app runs, and a record beside it naming
/// the app's process and the file it runs, so updates and removal find it with no service running, and an app
/// started after an update finds the one from before it.
nonisolated enum AppLock {
  /// The person's Atlas folder.
  static var folder: URL {
    FileManager.default.homeDirectoryForCurrentUser
      .appending(path: "Library/Application Support/Atlas")
  }

  /// How long a new app waits for one that is leaving, in seconds: one that found itself started for another service
  /// leaves the lock to the app started for it.
  static let handover: TimeInterval = 10

  /// How long an older app asked to quit has to do so, in seconds, before it is ended: long enough to give its
  /// control back.
  static let leaving: TimeInterval = 5

  /// How long an older app ended has to let go of the lock, in seconds.
  static let ending: TimeInterval = 5

  /// Takes the lock for this app for as long as it runs, and records its process; false while another app holds it
  /// past `waiting` seconds, or when it can't be recorded. An older build holding it, one an update replaced, is
  /// asked to quit, then ended, and this app takes its place, however short `waiting` is.
  ///
  /// - Parameters:
  ///   - executable: The file this app runs, as it started; nil when it could not be read.
  ///   - waiting: How long to wait for another app to leave.
  /// - Returns: Whether this app is the one.
  static func claim(running executable: ExecutableFile?, waiting: TimeInterval = 0) -> Bool {
    try? FileManager.default
      .createDirectory(
        at: folder,
        withIntermediateDirectories: true,
        attributes: [.posixPermissions: 0o700]
      )
    let lock = open(folder.appending(path: "app.lock").path, O_RDWR | O_CREAT | O_NOFOLLOW, 0o600)
    guard lock >= 0 else { return false }
    let path = folder.appending(path: "app.json")
    var deadline = Date()
      .addingTimeInterval(waiting)
    var asked: Date?
    var ended = false
    while flock(lock, LOCK_EX | LOCK_NB) != 0 {
      let record = (try? Data(contentsOf: path))
        .flatMap(AppRecord.init)
      if case .replaced(let older) = AppLockHolder.of(record, running: record?.isRunning == true, mine: executable) {
        let now = Date()
        if let asked {
          if !ended, now >= asked.addingTimeInterval(leaving) {
            ended = true
            older.send(SIGKILL)
          }
        } else {
          // Asked as the system asks an app to quit, so it gives its control back; ended once that wait passes.
          asked = now
          older.send(SIGTERM)
          deadline = max(deadline, now.addingTimeInterval(leaving + ending))
        }
      }
      guard Date() < deadline else {
        close(lock)
        return false
      }
      Thread.sleep(forTimeInterval: 0.25)
    }
    // Held open, and so locked, until the app exits. The record names this very process, its start included, so a
    // later process given the same number is never taken for it; one that can't be written leaves no app running.
    guard let data = AppRecord.this(running: executable)?.data else {
      close(lock)
      return false
    }
    do {
      try data.write(to: path, options: .atomic)
      try FileManager.default
        .setAttributes([.posixPermissions: 0o600], ofItemAtPath: path.path)
    } catch {
      close(lock)
      return false
    }
    return true
  }
}
