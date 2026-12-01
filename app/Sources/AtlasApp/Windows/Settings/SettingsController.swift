import AtlasService
import AtlasUI
import Foundation
import Observation

/// The Settings window's one observed object: where the window stands and has been, the alert asked, the agents and
/// projects, and the person's choices. Values another window also shows (the helper's status, Open at Login, the picture) are read
/// through ``SettingsLinks`` each time the window draws, so they stay one value; ``SettingsPresenter`` decides what
/// the window shows. Its parts are in `SettingsController+Navigation`, `+Helper`, `+Desktops`, `+Agents`, `+Updates`,
/// `+Alert` and the others beside them.
@Observable
final class SettingsController {
  /// What the window is doing. Written only by the controller's own files.
  var session = SettingsSession()
  /// The agents as `atlas agents status` last reported them. Written only by the controller's own files.
  var agents = SettingsAgents()
  /// The icons of the agents whose apps are on this Mac, by agent id: read once, through the dependencies.
  private(set) var icons: [String: IconImage] = [:]
  /// Whether Notify me is on.
  private(set) var notify = false
  /// The pictures of agent actions: shown, confirmed and being written, and how many this Mac holds. Written only by
  /// the controller's own files.
  var pictures = SettingsPictures()
  /// The person's files and the helper, as last read. Written only by the controller's own files.
  var files = SettingsFiles()
  /// When the account whose note the person read was added, in milliseconds since 1970. Written only by the
  /// controller's own files.
  var accountNoteRead: Double = 0
  /// Sign In to a Site…'s sheet, while it shows. Written only by the controller's own files.
  var signIn: SignInSheetState?
  /// The icons of the accounts listed, by account: an app's own, or a site's. Written only by the controller's own
  /// files.
  var accountIcons: [String: SettingsAccountIcon] = [:]
  /// The accounts whose icon was asked for, so each is asked once while it stays listed.
  @ObservationIgnored var askedIcons: Set<String> = []
  /// Counts the times the window came forward and a choice was kept where no other window shows it, so what the
  /// links read is read again then.
  private(set) var revision = 0

  /// What it reaches outside itself.
  @ObservationIgnored let dependencies: SettingsDependencies
  /// The moment a Recover that worked holds before its alert closes, which Done ends at once.
  @ObservationIgnored let doneHold = DoneHold()
  /// Reads the agents; the newest reading replaces any still under way.
  @ObservationIgnored var agentsReading: Task<Void, Never>?
  /// Numbers each agents reading, so only the newest one started is kept.
  @ObservationIgnored var agentsGeneration = 0
  /// Every desktop the service serves, as last read; nil until read. Written only by the controller's own files.
  var desktops: DesktopList?
  /// Reads the desktops while the window shows.
  @ObservationIgnored var desktopsReading: Task<Void, Never>?
  /// Whether another VM fits on this Mac, as setup's facts last said; not until they are read. Written only by the
  /// controller's own files.
  var vmFits = false
  /// Whether setup's facts are being read for ``vmFits``, so never two readings run at once.
  @ObservationIgnored var roomReading = false

  /// Creates the window's controller on the page last shown, with the person's saved choices.
  ///
  /// - Parameter dependencies: What it reaches outside itself.
  init(dependencies: SettingsDependencies) {
    self.dependencies = dependencies
    let preferences = dependencies.preferences
    session.route = .page(SettingsPage.saved(preferences.loadTab()))
    notify = preferences.loadNotify()
    accountNoteRead = preferences.loadAccountNoteRead()
    icons = AgentRowIcons.onThisMac(home: FileManager.default.homeDirectoryForCurrentUser) { path in
      dependencies.icon(forFile: path)
    }
    followAccounts()
  }

  /// The helper's own commands, shared with the panel and the main window.
  var actions: HelperActions { dependencies.actions }

  /// Everything the controller holds and reads now, as one value.
  var snapshot: SettingsSnapshot {
    // Read so the window draws again when it comes forward or keeps a choice no other window shows.
    _ = revision
    let links = dependencies.links
    let helper = links.status()
    return SettingsSnapshot(
      session: session,
      agents: agents,
      icons: icons,
      notify: notify,
      sound: actions.sound.button,
      files: files,
      pictures: pictures,
      facts: SettingsFacts(
        status: helper.status,
        connecting: helper.connecting,
        opensAtLogin: links.opensAtLogin(),
        menuBarIcon: links.menuBarIcon(),
        picture: links.picture(),
        canPause: links.canPause(),
        running: actions.running,
        isOnConsole: actions.console.isOnConsole,
        installing: dependencies.installs.installing,
        isRemoving: dependencies.installs.isRemoving,
        version: dependencies.version
      ),
      desktops: desktops,
      vmFits: vmFits,
      accountNoteRead: accountNoteRead,
      signIn: signIn,
      accountIcons: accountIcons
    )
  }

  /// The window as it should look now.
  var state: SettingsState { SettingsPresenter.state(snapshot) }

  /// Applies one of the window's events.
  ///
  /// - Parameter event: What the person did.
  func send(_ event: SettingsEvent) {
    // Unstructured, as `send` is the view's synchronous callback: each async event runs in a task of its own.
    switch event {
    case .select(let page): select(page)
    case .openAccount(let id): go(to: .account(id))
    case .selectDesktop(let id): selectDesktop(id)
    case .addDesktop: dependencies.links.addDesktop()
    case .startVM(let id): Task { await start(id) }
    case .askStopVM(let id): ask(.stopVM(id))
    case .maintainVM(let id): Task { await maintain(id, end: false) }
    case .endMaintenance(let id): Task { await maintain(id, end: true) }
    case .showVMWindow(let id): Task { await showWindow(id) }
    case .updateVM(let id): Task { await updateVM(id) }
    case .removeVM(let id): Task { await remove(id) }
    case .checkAgain: Task { await checkAgain() }
    case .askSwitch: ask(.helper(.switchToHelper))
    case .askRecover: ask(.helper(.recover))
    case .askLogOut: ask(.helper(.logOut))
    case .closeLeftovers: Task { await closeLogin(.closeLeftovers) }
    case .closeHelper: Task { await closeLogin(.closeHelper) }
    case .makeHomePrivate: Task { await changeHome(makePrivate: true) }
    case .askOpenHome: ask(.openHome)
    case .setSignInCopies(let allow): askSignInCopies(allow)
    case .connect(let id): Task { await connect(id) }
    case .disconnect(let id): Task { await disconnect(id) }
    case .askForget(let path): askForget(path)
    case .checkForUpdates: Task { await checkForUpdates() }
    case .askInstall: askInstall()
    case .askDeletePictures: ask(.deletePictures)
    case .addApp: Task { await addApp() }
    case .askRemoveAccount(let id): ask(.removeAccount(id))
    case .setAccountLevel(let id, let level): Task { await setLevel(AccountLevel(level), of: id) }
    case .dismissAccountNote: dismissAccountNote()
    case .askSignIn(let site): askSignIn(site)
    case .editSignInSite(let site): editSignInSite(site)
    case .continueSignIn: Task { await continueSignIn() }
    case .cancelSignIn: cancelSignInSheet()
    case .signOutAccount(let id): Task { await holdFor(.signOut, account: id) }
    case .forgetAccount(let id): Task { await holdFor(.forget, account: id) }
    case .resetBrowser(let id): Task { await holdFor(.reset, account: id) }
    case .gettingStarted: dependencies.links.gettingStarted()
    case .showAppInFinder: dependencies.revealFile(Bundle.main.bundlePath)
    case .showAgentFile(let id): showAgentFile(id)
    case .alertConfirm: Task { await confirmAlert() }
    case .alertCancel: cancelAlert()
    }
  }

  /// Writes what changed on the General and Activity pages where each value belongs: Open at Login through the panel's
  /// command, the glyph to the menu bar item, the picture to the main window or its saved rate, muting the helper
  /// through `atlas sound`, the pictures of agent actions to Atlas's settings, and Notify me to the saved choices.
  ///
  /// - Parameter general: The pane as the person left it.
  func update(_ general: SettingsGeneralState) {
    let shown = SettingsPresenter.general(snapshot)
    let links = dependencies.links
    if general.opensAtLogin != shown.opensAtLogin {
      // Unstructured, as an edit is synchronous: the change runs beside it.
      Task { await links.setOpenAtLogin(general.opensAtLogin) }
    }
    if general.menuBarIcon != shown.menuBarIcon {
      links.chooseMenuBarIcon(general.menuBarIcon)
      revision += 1
    }
    if general.picture != shown.picture {
      links.choosePicture(general.picture)
      revision += 1
    }
    if general.muteHelper != shown.muteHelper {
      // Unstructured, as an edit is synchronous: the change runs beside it.
      Task { await setHelperSound(muted: general.muteHelper) }
    }
    updatePictures(general)
    if general.notify != notify {
      notify = general.notify
      dependencies.preferences.saveNotify(notify)
    }
  }

  /// The window came forward: what the links read is read again, the desktops from then on while it shows, whether
  /// another VM fits, and the agents, the projects, the helper's sound and the pictures of agent actions afresh.
  func cameForward() {
    revision += 1
    followDesktops()
    // Unstructured, as coming forward is synchronous: the reading runs beside it.
    Task { await readRoom() }
    readAgents()
    // Unstructured, as coming forward is synchronous: the readings run beside it.
    Task { await readHelperSound() }
    Task { await readPictures() }
    if session.route == .page(.privacy) { Task { await readFiles() } }
  }

  /// The window closed: the agents reading under way stops, and Desktops will open on the default desktop again. A
  /// command it started, such as a check for updates or a Connect, runs on, and the app keeps this controller, so a
  /// window opened meanwhile waits for it rather than starting another.
  func close() {
    agentsReading?.cancel()
    agentsReading = nil
    desktopsReading?.cancel()
    desktopsReading = nil
    session.selectedDesktop = nil
  }

  /// One line about what a command just did, on the page that ran it; it stays until the next.
  ///
  /// - Parameters:
  ///   - text: The line, or nil to show none.
  ///   - page: The page it shows on.
  ///   - kind: How it reads: quiet by default, a spinner while what it waits for runs, or the problem line.
  ///   - fromCheck: Whether Check Again said it, which places it under "Ready to Act"; not by default.
  func say(_ text: String?, in page: SettingsPage, kind: SettingsNote.Kind = .quiet, fromCheck: Bool = false) {
    say(text, on: .page(page), kind: kind, fromCheck: fromCheck)
  }

  /// One line about what a command just did, on the route that ran it, such as an account's page; it stays until the
  /// next.
  ///
  /// - Parameters:
  ///   - text: The line, or nil to show none.
  ///   - route: The route it shows on.
  ///   - kind: How it reads: quiet by default, a spinner while what it waits for runs, or the problem line.
  ///   - fromCheck: Whether Check Again said it; not by default.
  ///   - desktop: The desktop on Desktops whose rows it shows under, by its ID; none by default, as Second Login's.
  func say(
    _ text: String?,
    on route: SettingsRoute,
    kind: SettingsNote.Kind = .quiet,
    fromCheck: Bool = false,
    desktop: String? = nil
  ) {
    session.notice = text.map {
      SettingsNotice(route: route, desktop: desktop, text: $0, kind: kind, fromCheck: fromCheck)
    }
  }
}
