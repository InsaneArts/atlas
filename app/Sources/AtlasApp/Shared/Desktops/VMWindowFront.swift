import AppKit
import Foundation

/// Brings the window of the VM being added to the front, as the setup window's Show the VM's Window asks: the Atlas VM
/// serving that VM, each VM having a process of its own, found by the record its run keeps in the VM's folder, and
/// activated only when that process is Atlas VM. Nothing when it cannot be told: never another VM's window.
enum VMWindowFront {
  /// Atlas VM's bundle identifier.
  static let bundle = "com.insanearts.atlas.vm"
  /// The most of a run's record read.
  private static let longest = 64 * 1024

  /// The run of a VM's runner, as its record in the VM's folder names it.
  private struct Record: Decodable {
    /// The run that wrote it.
    struct Run: Decodable {
      /// Its process.
      let pid: Int32
    }

    /// The run that serves the VM now.
    let run: Run
  }

  /// Where this account's VMs are kept.
  static let vms = FileManager.default.homeDirectoryForCurrentUser
    .appending(path: "Library/Application Support/Atlas/VMs", directoryHint: .isDirectory)

  /// Activate the Atlas VM serving the VM with the desktop ID `vm`; nothing when none is named, or its runner cannot
  /// be told.
  static func bringForward(_ vm: String?) {
    guard let vm, let pid = runner(of: vm, in: vms), let app = NSRunningApplication(processIdentifier: pid),
      app.bundleIdentifier == bundle
    else { return }
    _ = app.activate(from: .current, options: [])
  }

  /// The process of the run serving the VM `vm`, kept in `vms`, as its record names it; none for an ID that is no
  /// folder's name, or a record that cannot be read.
  ///
  /// - Parameters:
  ///   - vm: The VM's desktop ID.
  ///   - vms: Where the VMs are kept.
  /// - Returns: Its process's ID.
  static func runner(of vm: String, in vms: URL) -> pid_t? {
    let allowed = CharacterSet.alphanumerics
      .union(CharacterSet(charactersIn: "-_"))
    guard !vm.isEmpty, vm.unicodeScalars.allSatisfy(allowed.contains) else { return nil }
    let file = vms.appending(path: vm)
      .appending(path: "Incarnation.json")
    guard let handle = try? FileHandle(forReadingFrom: file) else { return nil }
    defer { try? handle.close() }
    guard let data = try? handle.read(upToCount: longest),
      let record = try? JSONDecoder().decode(Record.self, from: data),
      record.run.pid > 0
    else { return nil }
    return record.run.pid
  }
}
