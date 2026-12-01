import AtlasService
import AtlasUI

/// What Settings shares with the app's other parts, which only ``WindowCoordinator`` knows: the helper's status as the
/// menu bar last read it, Open at Login as the panel keeps it, the menu bar's glyph as its item draws it, the picture
/// as the main window keeps it, switching to the helper, the desktops and a VM's power, and the setup window. Reached through closures, so Settings
/// never holds another window, and a value the panel, the menu bar or the main window also shows stays one value.
struct SettingsLinks {
  /// The helper's latest status, and whether Atlas waits for the service: before its first answer, and again after a
  /// reading that failed.
  var status: @MainActor () -> (status: ViewerStatus, connecting: Bool)
  /// Reads the helper's status again now.
  var readStatus: @MainActor () async -> Void
  /// Where Open at Login stands.
  var opensAtLogin: @MainActor () -> OpenAtLogin.State
  /// Turns Open at Login on or off.
  var setOpenAtLogin: @MainActor (Bool) async -> Void
  /// The glyph the menu bar item draws.
  var menuBarIcon: @MainActor () -> MenuBarIcon
  /// Draws the menu bar item as another glyph, kept for the next launch.
  var chooseMenuBarIcon: @MainActor (MenuBarIcon) -> Void
  /// The picture choice in force: the main window's, else the rate saved.
  var picture: @MainActor () -> SettingsPicture
  /// Whether Paused can be chosen: only while the main window is open, since only it pauses.
  var canPause: @MainActor () -> Bool
  /// Makes a picture choice: the main window's when it is open, else the rate saved for the next one.
  var choosePicture: @MainActor (SettingsPicture) -> Void
  /// Locks the screen so the person can log in to the helper, returning what to tell them.
  var switchToHelper: @MainActor () async -> String
  /// Opens the setup window.
  var gettingStarted: @MainActor () -> Void
  /// Adds an app to the helper's accounts, by its bundle identifier and name, through the viewer service.
  var addAccount: @MainActor (_ app: String, _ name: String) async throws -> Void = { _, _ in }
  /// Takes an account off the helper's list, through the viewer service.
  var removeAccount: @MainActor (ViewerStatus.Account) async throws -> Void = { _ in }
  /// Sets how freely agents act in an account, through the viewer service.
  var setLevel: @MainActor (AccountLevel, ViewerStatus.Account) async throws -> Void = { _, _ in }
  /// Every desktop the service serves, as `desktops.json` lists them; nil while it cannot say, as an older service
  /// that serves one desktop.
  var desktops: @MainActor () async -> DesktopList? = { nil }
  /// Starts or stops a VM as the person, by its ID, through the service.
  var setPower: @MainActor (_ desktop: String, _ on: Bool) async throws -> Void = { _, _ in }
  /// Shows the window of the maintenance open on a VM as the person, by its ID, through the service.
  var showWindow: @MainActor (_ desktop: String) async throws -> Void = { _ in }
  /// Opens the setup window on its choice of a desktop to add.
  var addDesktop: @MainActor () -> Void = {}
  /// Brings the window of the VM with this ID, open for the person's maintenance, to the front: whether it is on
  /// screen then.
  var showVMWindow: @MainActor (_ desktop: String) async -> Bool = { _ in true }
  /// Starts a held sign-in in the main window, which comes forward on the Screen: what it is for, the site and the
  /// browser. Returns why it couldn't start, or nil when it did.
  var startSignIn: @MainActor (SignInPurpose, String, String?) async -> String? = { _, _, _ in nil }
}
