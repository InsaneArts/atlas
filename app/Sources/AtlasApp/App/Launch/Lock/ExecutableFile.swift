import Foundation

/// The file an app runs, by its path and by which file it is there: an update swaps Atlas.app by rename, so the path
/// stays and the file under it is another.
nonisolated struct ExecutableFile: Equatable, Sendable {
  /// The executable's path, its links resolved.
  let path: String
  /// The device the file is on.
  let device: UInt64
  /// The file's number on its device.
  let inode: UInt64

  /// The file at `url` now.
  ///
  /// - Parameter url: The executable's path, its links resolved.
  /// - Returns: The file, or nil when nothing can be read there.
  static func at(_ url: URL) -> ExecutableFile? {
    guard let attributes = try? FileManager.default.attributesOfItem(atPath: url.path),
      let device = (attributes[.systemNumber] as? NSNumber)?.uint64Value,
      let inode = (attributes[.systemFileNumber] as? NSNumber)?.uint64Value
    else { return nil }
    return ExecutableFile(path: url.path, device: device, inode: inode)
  }

  /// The file as a record names it.
  ///
  /// - Parameter json: The record's `executable`.
  init?(json: [String: Any]) {
    guard let path = json["path"] as? String,
      let device = (json["device"] as? NSNumber)?.uint64Value,
      let inode = (json["inode"] as? NSNumber)?.uint64Value
    else { return nil }
    self.init(path: path, device: device, inode: inode)
  }

  /// A file by its path and number.
  ///
  /// - Parameters:
  ///   - path: The executable's path.
  ///   - device: The device it is on.
  ///   - inode: Its number there.
  init(path: String, device: UInt64, inode: UInt64) {
    self.path = path
    self.device = device
    self.inode = inode
  }

  /// The file as a record keeps it.
  var json: [String: Any] { ["path": path, "device": device, "inode": inode] }

  /// Whether another file now stands at this one's path, as an update leaves it; false while it is this one, and
  /// when nothing can be read there.
  var isReplaced: Bool {
    guard let now = Self.at(URL(fileURLWithPath: path)) else { return false }
    return now != self
  }
}
