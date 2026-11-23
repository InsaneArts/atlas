import AppKit

/// Atlas.app once it is set up, as AppKit sees it: launch, the lines `atlas menubar` sends, termination, and the
/// main menu's own actions, each handed to the coordinator. Everything the app runs is the container's
/// (``AppContainer``). The app has no Dock icon unless a window is open (``DockIcon``).
final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuItemValidation {
  /// Everything the running app built.
  let container: AppContainer
  /// Whether the app was asked to leave for its replacement, so it is asked once.
  private var leaving = false

  /// A delegate over the app's parts.
  ///
  /// - Parameter container: Everything the running app builds; started at launch.
  init(container: AppContainer) {
    self.container = container
    super.init()
  }

  /// Sets up the menu, then builds the menu bar panel and the rest of the app's live parts.
  ///
  /// - Parameter notification: The app's notification.
  func applicationDidFinishLaunching(_ notification: Notification) {
    // One window of each kind: no Show Tab Bar in the Window menu.
    NSWindow.allowsAutomaticWindowTabbing = false
    NSApp.mainMenu = MainMenu.make(
      quit: (self, #selector(quitFromMenu(_:))),
      settings: (self, #selector(settingsFromMenu(_:))),
      checkForUpdates: (self, #selector(checkForUpdatesFromMenu(_:))),
      gettingStarted: (self, #selector(gettingStartedFromMenu(_:))),
      openViewer: (self, #selector(openViewerFromMenu(_:))),
      copyDiagnostics: (self, #selector(copyDiagnosticsFromMenu(_:))),
      viewer: true
    )
    container.start()
  }

  /// Atlas is opened again, from the Finder, Launchpad or the Dock, while it runs: the main window comes forward, so
  /// opening the app never leaves the person with only its menu bar item.
  ///
  /// - Parameters:
  ///   - sender: The app.
  ///   - hasVisibleWindows: Whether a window already shows; then AppKit brings it forward itself.
  /// - Returns: Whether the reopen was handled; not when a window was already visible.
  func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
    guard !hasVisibleWindows else { return false }
    sender.activate()
    container.coordinator.openViewer()
    return true
  }

  /// Atlas is asked to terminate, from the panel's Quit, the Dock or the system: the main window's control goes back
  /// first, and Atlas quits once the release is answered or its bounded wait ends.
  ///
  /// - Parameter sender: The app.
  /// - Returns: Now, with no control work under way; later, once it is answered.
  func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
    container.coordinator.prepareToTerminate {
      sender.reply(toApplicationShouldTerminate: true)
    }
  }

  /// The Dock icon's menu: the main window's control, its agent and its picture, while it is open.
  ///
  /// - Parameter sender: The app.
  /// - Returns: The menu, or nil for none.
  func applicationDockMenu(_ sender: NSApplication) -> NSMenu? {
    container.coordinator.dockMenu()
  }

  /// A line from `atlas menubar` on standard input: `viewer` opens the main window.
  ///
  /// - Parameter line: The line, as read.
  func received(_ line: String) {
    switch line.trimmingCharacters(in: .whitespacesAndNewlines) {
    case "viewer": container.coordinator.openViewer()
    default: break
    }
  }

  /// The service went away: the control, pictures and requests the app had of it are gone with it, so the panel
  /// forgets them and the windows close, and open on the next service when the person asks. Returns once they did.
  func serviceEnded() async {
    container.panel?.forgetService()
    await container.coordinator.closeAllWindowsAnswered()
  }

  /// Standard input closed: the service is gone, so the app goes too.
  func parentClosed() {
    NSApp.terminate(nil)
  }

  /// An update replaced the app, or the app started after it asks this one to quit: Atlas quits once, as from the
  /// Dock, its control given back first and its windows left as they are, so the new app opens them again.
  func leave() {
    guard !leaving else { return }
    leaving = true
    NSApp.terminate(nil)
  }

  /// Quit Atlas (⌘Q): gives control back and closes every window, keeping Atlas in the menu bar.
  ///
  /// - Parameter sender: The menu item.
  @objc func quitFromMenu(_ sender: Any?) {
    container.coordinator.closeAllWindows()
  }

  /// Settings… (⌘,) in the Atlas menu.
  ///
  /// - Parameter sender: The menu item.
  @objc func settingsFromMenu(_ sender: Any?) {
    container.coordinator.openSettings()
  }

  /// Check for Updates in the Atlas menu: Settings opens on About and checks.
  ///
  /// - Parameter sender: The menu item.
  @objc func checkForUpdatesFromMenu(_ sender: Any?) {
    container.coordinator.checkForUpdates()
  }

  /// Whether one of the app's own menu items can be chosen now: Check for Updates… waits while Settings asks something,
  /// as About couldn't show its answer; every other item can.
  ///
  /// - Parameter menuItem: The item.
  /// - Returns: Whether it can be chosen.
  func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
    guard menuItem.action == #selector(checkForUpdatesFromMenu(_:)) else { return true }
    return container.coordinator.canCheckForUpdates
  }

  /// Open Atlas (⌘O) in the File menu: the main window, brought forward.
  ///
  /// - Parameter sender: The menu item.
  @objc func openViewerFromMenu(_ sender: Any?) {
    container.coordinator.openViewer()
  }

  /// Copy Diagnostics in the Help menu.
  ///
  /// - Parameter sender: The menu item.
  @objc func copyDiagnosticsFromMenu(_ sender: Any?) {
    // Unstructured, as the menu's action is synchronous.
    Task { await container.coordinator.copyDiagnostics() }
  }

  /// Getting Started… in the Help menu.
  ///
  /// - Parameter sender: The menu item.
  @objc func gettingStartedFromMenu(_ sender: Any?) {
    container.coordinator.showOnboarding()
  }
}
