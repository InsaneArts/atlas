import Darwin
import Foundation

/// The record beside the app's lock, naming the app that holds it: its process, told apart from a later one given the
/// same number by when it started, and the executable it runs. Builds before records named it wrote none.
nonisolated struct AppRecord: Equatable, Sendable {
  /// The app's process.
  let pid: Int32
  /// When that process started: seconds and microseconds since 1970.
  let start: [Int]
  /// The file it runs; nil in a record an earlier build wrote.
  let executable: ExecutableFile?

  /// A record of a process.
  ///
  /// - Parameters:
  ///   - pid: The process.
  ///   - start: When it started.
  ///   - executable: The file it runs.
  init(pid: Int32, start: [Int], executable: ExecutableFile?) {
    self.pid = pid
    self.start = start
    self.executable = executable
  }

  /// The record as written.
  ///
  /// - Parameter data: Its JSON.
  init?(_ data: Data) {
    guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
      let pid = (object["pid"] as? NSNumber).flatMap({ Int32(exactly: $0.int64Value) }),
      let start = object["start"] as? [Int], start.count == 2
    else { return nil }
    self.init(
      pid: pid,
      start: start,
      executable: (object["executable"] as? [String: Any]).flatMap(ExecutableFile.init(json:))
    )
  }

  /// This process, running `executable`.
  ///
  /// - Parameter executable: The file it runs.
  /// - Returns: The record, or nil when when it started can't be read.
  static func this(running executable: ExecutableFile?) -> AppRecord? {
    let pid = getpid()
    guard let start = start(of: pid) else { return nil }
    return AppRecord(pid: pid, start: start, executable: executable)
  }

  /// The record as JSON.
  var data: Data? {
    var object: [String: Any] = ["pid": Int(pid), "start": start]
    if let executable { object["executable"] = executable.json }
    return try? JSONSerialization.data(withJSONObject: object)
  }

  /// Whether the process it names runs now: that number, started then.
  var isRunning: Bool { Self.start(of: pid) == start }

  /// Sends `signal` to the process it names, only while that very process runs.
  ///
  /// - Parameter signal: The signal: `SIGTERM` to ask it to quit, `SIGKILL` to end it.
  func send(_ signal: Int32) {
    guard isRunning else { return }
    kill(pid, signal)
  }

  /// When process `pid` started, as the kernel says.
  ///
  /// - Parameter pid: The process.
  /// - Returns: Seconds and microseconds since 1970, or nil when no such process runs.
  static func start(of pid: Int32) -> [Int]? {
    var info = kinfo_proc()
    var size = MemoryLayout<kinfo_proc>.size
    var name: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, pid]
    guard sysctl(&name, 4, &info, &size, nil, 0) == 0, size > 0 else { return nil }
    let start = info.kp_proc.p_un.__p_starttime
    return [Int(start.tv_sec), Int(start.tv_usec)]
  }
}
