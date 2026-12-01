import AtlasService
import AtlasUI

/// What the panel asks of the rest of the app, as closures ``WindowCoordinator`` gives it at `init`: the panel never
/// touches another window itself.
struct PanelLinks {
  /// Opens the main window, on `place` or, for nil, on the place it shows.
  var openViewer: @MainActor (ViewerPlace?) -> Void = { _ in }
  /// Opens the main window on Activity showing every host session's work or one's, which it chooses first, or, for
  /// nil, whose work it shows, with every session to choose from in its sessions column.
  var openSessions: @MainActor (ViewerSessionChoice?) -> Void = { _ in }
  /// Opens the Settings window on Helper, which says what the helper needs.
  var openSettings: @MainActor () -> Void = {}
  /// Opens the Settings window on Accounts, from the accounts line.
  var openAccounts: @MainActor () -> Void = {}
  /// Asks before one of the helper's commands runs: in the main window when it is open, else in the alert window.
  var showAlert: @MainActor (HelperAlert) -> Void = { _ in }
  /// Closes the menu bar panel.
  var closePanel: @MainActor () -> Void = {}
  /// Whether Atlas's main window holds control now.
  var holdingControl: @MainActor () -> Bool = { false }
  /// Ends the control Atlas's main window holds.
  var giveBack: @MainActor () -> Void = {}
  /// Gives control back and closes every Atlas window, keeping the menu bar item running.
  var closeWindows: @MainActor () -> Void = {}
  /// Quits Atlas.
  var quit: @MainActor () -> Void = {}
  /// Brings the window of the VM with this ID, open for the person's maintenance, to the front: whether it is on
  /// screen then.
  var showVMWindow: @MainActor (_ desktop: String) async -> Bool = { _ in true }
  /// Hands on each status reading that ended: the service's answer, or nil when the reading failed. The panel reads
  /// the status all the time, so what Atlas shows outside its windows follows it.
  var read: @MainActor (ViewerStatus?) -> Void = { _ in }
}
