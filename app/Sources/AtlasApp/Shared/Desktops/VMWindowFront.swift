import AppKit
import Foundation

/// Brings a VM's window to the front, as the setup window's Show the VM's Window and an allowed maintenance ask: the
/// Atlas VM serving that VM, each VM having a process of its own, found by the record its run keeps in the VM's folder,
/// and given the front only when that process is the Atlas VM inside this Atlas. Made active, Atlas VM brings its open
/// window forward, restored when minimized. A closed window it does not open again: that is a change of the VM's,
/// which only the person's Show Window asks, through the viewer service. Nothing when the runner cannot be told: never
/// another VM's window.
enum VMWindowFront {
  /// Atlas VM's bundle identifier.
  static let bundle = "com.insanearts.atlas.vm"
  /// The most of a run's record read.
  private static let longest = 64 * 1024
  /// How long a window brought forward is waited for on screen.
  private static let showing = Duration.seconds(1)
  /// How often it is looked for meanwhile.
  private static let looking = Duration.milliseconds(50)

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

  /// Gives the front to the Atlas VM serving the VM `vm`, and waits a moment for a window of it on screen.
  ///
  /// - Parameter vm: The VM's desktop ID; nil brings nothing forward.
  /// - Returns: Whether a window of that Atlas VM is on screen now: false when its window is closed, or its runner
  ///   cannot be told.
  @discardableResult
  static func bringForward(_ vm: String?) async -> Bool {
    guard let vm, let pid = handFront(to: vm) else { return false }
    let giving = ContinuousClock.now + showing
    while !onScreen(pid) {
      guard ContinuousClock.now < giving else { return false }
      try? await Task.sleep(for: looking)
    }
    return true
  }

  /// Gives the front to the Atlas VM serving the VM `vm`: given way to, then asked to take it.
  ///
  /// - Parameter vm: The VM's desktop ID.
  /// - Returns: That Atlas VM's process, or nil when none serves it, or the process is not Atlas VM.
  @discardableResult
  static func handFront(to vm: String) -> pid_t? {
    guard let pid = runner(of: vm, in: vms), let app = NSRunningApplication(processIdentifier: pid),
      isAtlasVM(at: app.bundleURL, named: app.bundleIdentifier, installed: installed)
    else { return nil }
    // macOS lets an app take the front from the one in front only when that one gives it.
    NSApp.yieldActivation(to: app)
    _ = app.activate(from: .current, options: [])
    return pid
  }

  /// Where Atlas VM is installed: inside this Atlas.
  static let installed = Bundle.main.bundleURL
    .appending(path: "Contents/Library/Atlas VM.app", directoryHint: .isDirectory)

  /// Whether an app running from `bundle` under the identifier `identifier` is the Atlas VM installed at
  /// `installed`: Atlas VM's identifier alone is not enough, as any app may name itself so.
  ///
  /// - Parameters:
  ///   - bundle: Where the running app is on disk; nil when macOS does not say.
  ///   - identifier: Its bundle identifier.
  ///   - installed: Where Atlas VM is installed.
  /// - Returns: Whether it is that very Atlas VM, however the two paths are written.
  static func isAtlasVM(at bundle: URL?, named identifier: String?, installed: URL) -> Bool {
    guard let bundle, identifier == self.bundle else { return false }
    return bundle.standardizedFileURL.path == installed.standardizedFileURL.path
  }

  /// Whether the process `pid` has a window on screen now: on the Space the person is on, and not minimized.
  ///
  /// - Parameter pid: The process.
  /// - Returns: Whether one of its windows is.
  private static func onScreen(_ pid: pid_t) -> Bool {
    let listed = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
    return shows(listed as? [[String: Any]] ?? [], of: pid)
  }

  /// Whether `windows`, as the window server lists those on screen, has a window of the process `pid` among the
  /// ordinary ones: its menu bar items and other levels are no window.
  ///
  /// - Parameters:
  ///   - windows: The window server's list.
  ///   - pid: The process.
  /// - Returns: Whether one of its ordinary windows is listed.
  static func shows(_ windows: [[String: Any]], of pid: pid_t) -> Bool {
    windows.contains { window in
      let owner = window[kCGWindowOwnerPID as String] as? Int
      return owner == Int(pid) && window[kCGWindowLayer as String] as? Int == 0
    }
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
