import AppKit

/// Gives the front away as the approval window closes. The approval window is an app of its own with Atlas's
/// identifier, so that it opens whether or not Atlas runs. When it quits, macOS decides by itself which app comes
/// forward, and the window that asked, such as the setup window, can be left behind another app's, with the
/// approval's Dock icon gone: Atlas then reads as closed. So the approval window, the app in front while the person
/// answers in it, hands the front to the other Atlas first. Only to another instance of this same app on disk, never
/// to whatever else runs under Atlas's identifier; and only to one that shows windows: Atlas in the menu bar alone has
/// nothing to bring forward. An answer that opens a VM's window hands the front to the Atlas VM that opens it
/// instead, never to Atlas, whose windows would cover the VM's.
struct FrontHandBack {
  /// The apps running in this login under Atlas's identifier now, this one among them.
  var running: @MainActor () -> [RunningAtlas]
  /// This process.
  var own: pid_t
  /// Where this app is on disk.
  var bundle: URL
  /// Brings the app that is this process to the front, its windows with it.
  var activate: @MainActor (pid_t) -> Void
  /// Gives the front to the Atlas VM serving the VM with this desktop ID, as it opens that VM's window: whether that
  /// Atlas VM was found to give it to.
  var showVM: @MainActor (String) -> Bool

  /// Gives the front to the Atlas VM serving the VM `opening` whose window the person's answer opens; with none, or
  /// when that Atlas VM cannot be found, brings the other instance of this app that shows windows to the front, and
  /// nothing when none does.
  ///
  /// - Parameter opening: The desktop ID of the VM whose window opens, or nil.
  func callAsFunction(opening: String? = nil) {
    if let opening, showVM(opening) {
      return
    }
    guard let other = Self.other(among: running(), own: own, bundle: bundle) else { return }
    activate(other.pid)
  }

  /// The Atlas to bring forward: the first other than this process that runs this same app and shows windows.
  ///
  /// - Parameters:
  ///   - running: The apps running under Atlas's identifier now.
  ///   - own: This process.
  ///   - bundle: Where this app is on disk.
  /// - Returns: The app, or nil when no other instance of this app shows windows.
  static func other(among running: [RunningAtlas], own: pid_t, bundle: URL) -> RunningAtlas? {
    running.first { $0.pid != own && $0.runs(bundle) && $0.showsWindows }
  }

  /// The hand-back over the apps macOS lists under this app's own identifier.
  static let live = FrontHandBack(
    running: {
      guard let identifier = Bundle.main.bundleIdentifier else { return [] }
      return NSRunningApplication.runningApplications(withBundleIdentifier: identifier)
        .map { app in
          RunningAtlas(
            pid: app.processIdentifier,
            bundle: app.bundleURL,
            showsWindows: app.activationPolicy == .regular
          )
        }
    },
    own: ProcessInfo.processInfo.processIdentifier,
    bundle: Bundle.main.bundleURL,
    activate: { pid in
      guard let other = NSRunningApplication(processIdentifier: pid) else { return }
      // Given, then taken: macOS lets an app take the front from the one in front only when that one gives it.
      NSApp.yieldActivation(to: other)
      _ = other.activate(from: .current, options: [.activateAllWindows])
    },
    showVM: { vm in
      VMWindowFront.handFront(to: vm) != nil
    }
  )
}
