import AtlasService

/// Every `atlas` command the app runs, so each argument list is written, and tested, once.
public enum Action: Sendable, Equatable {
  /// Lock the screen to switch to this account (the helper, or back).
  case switchTo(String)
  /// Lock this account's screen, with no account named to switch to.
  case lockScreen
  /// List this Mac's accounts and which one is the helper.
  case listAccounts
  /// Restart the helper, settling an action of unknown outcome.
  case restart
  /// Start, reset or update the helper's input.
  case startInput
  /// Log the helper out; with `force`, even past an app that holds it up.
  case logOut(force: Bool)
  /// Read what the setup window needs to choose its step.
  case onboardingStatus
  /// Set an existing account up as the helper.
  case chooseHelper(String)
  /// Create a new helper account; its password travels on standard input.
  case createAccount(account: String, fullName: String)
  /// Take back the request of a helper that never answered, to choose another account.
  case forgetHelper
  /// Close the logins deleted accounts left open; macOS asks the person to approve.
  case closeLeftovers
  /// Log out the helper whose Atlas isn't answering, as root; macOS asks the person to approve.
  case closeHelper
  /// Run the end-to-end check of the helper.
  case finishSetup
  /// Check the VM a first setup made is ready for agents.
  case finishVM(String)
  /// Add a VM desktop, or go on with the add of the one named; the person allows it in the approval window. It runs
  /// for as long as macOS takes to download and install, so it is run with ``CommandRunning/runLasting(_:keeping:)``.
  case addVM(name: String?)
  /// List this account's desktops, each VM as the status reply writes the one it names: what the setup window
  /// follows a VM's add with, as it starts none of the account lookups a status does.
  case listDesktops
  /// Remove the VM desktop of this name: the VM, its settings entry and what Atlas kept of it; the person allows it in
  /// the approval window.
  case removeVM(String)
  /// Open the VM of this name for the person's own maintenance, or end it: the person allows either in the approval
  /// window, and agents wait while it is open.
  case maintainVM(String, end: Bool)
  /// Turn Open at Login on or off at the end of setup.
  case setOpensAtLogin(Bool)
  /// Turn Open at Login on or off from the menu bar, recorded as the person's choice.
  case openAtLogin(Bool)
  /// Open Atlas in the menu bar.
  case openMenuBar
  /// In the helper: allow the account that asked, exactly as shown.
  case allow(uid: Int, name: String)
  /// In the helper: tell Atlas whether the setup window is open, so its own notice stays quiet meanwhile.
  case markWindow(open: Bool)
  /// Read which agents are installed and connected.
  case agentsStatus
  /// Connect these agents.
  case installAgents([AgentID])
  /// Connect or disconnect the named CLI components in one command.
  case changeAgentParts([String], remove: Bool)
  /// Connect the Claude app alone.
  case connectClaudeApp
  /// Take the Atlas section out of the project in this folder, and off the list of projects taught.
  case forgetProject(path: String)
  /// Diagnose the helper, with its full status.
  case doctor
  /// Ask whether a newer Atlas is published, changing nothing.
  case checkForUpdate
  /// Install the newer Atlas, checking its signature first.
  case update
  /// Bring each VM's Atlas to this Mac's build, installing nothing on this Mac, trying again one that failed.
  case updateVMs
  /// Read whether apps in the helper can be heard.
  case helperSound
  /// Keep apps in the helper silent, or let them play.
  case setHelperSound(muted: Bool)
  /// Read whether the person's home folder is private from the helper, and what it can open there.
  case homeFiles
  /// Make the person's home folder private from the helper.
  case makeHomePrivate
  /// Let the helper open the person's home folder again; the person confirmed.
  case openHome
  /// Remember that keeping the home folder private was offered, changing nothing.
  case homeOffered
  /// Let agents copy sign-ins and secrets into the helper, or stop them; the person confirmed turning it on.
  case copySignIns(Bool)
  /// Read Atlas's settings with how many pictures of agent actions this Mac keeps, and their size.
  case picturesSummary
  /// Keep pictures of the helper's screen around each agent action, or stop keeping them.
  case keepPictures(Bool)
  /// Keep pictures of agent actions this many days.
  case keepPicturesFor(days: Int)
  /// Keep at most this many characters of what an agent typed; 0 keeps it all.
  case limitTypedText(Int)
  /// Delete every picture of agent actions on this Mac.
  case deletePictures
  /// Read the request a command made of the person, which the approval window shows.
  case lifecycleRequest(id: String)
  /// Answer that request: allow it, or refuse it.
  case lifecycleAnswer(id: String, allow: Bool)

  /// Recover as the viewer service's own Recover does: restart the helper while an action's outcome is unknown or
  /// under way, else start its input, which never needs the full restart.
  ///
  /// - Parameter overview: The service's latest overview.
  /// - Returns: ``restart`` or ``startInput``.
  public static func recover(_ overview: ViewerStatus.Overview) -> Action {
    overview.recoveryRestarts ? .restart : .startInput
  }

  /// The `atlas` arguments the action runs, after `--json`.
  public var arguments: [String] {
    switch self {
    // The person clicked Switch: that is the confirmation.
    case .switchTo(let account): ["switch", account, "--yes"]
    case .lockScreen: ["switch", "--lock", "--yes"]
    case .listAccounts: ["switch", "--list"]
    case .restart: ["restart"]
    case .startInput: ["start-input"]
    // The person confirmed in the panel.
    case .logOut(let force): ["logout", "--yes"] + (force ? ["--force"] : [])
    case .onboardingStatus: ["onboarding", "status"]
    case .chooseHelper(let account): ["onboarding", "choose", account]
    case .createAccount(let account, let fullName):
      ["onboarding", "create", "--account", account, "--full-name", fullName]
    case .forgetHelper: ["onboarding", "forget"]
    // macOS's approval dialog is the confirmation.
    case .closeLeftovers: ["onboarding", "close"]
    case .closeHelper: ["onboarding", "close", "--helper"]
    case .finishSetup: ["onboarding", "finish"]
    case .finishVM(let name): ["onboarding", "finish", "--desktop", name]
    // The approval window is the confirmation.
    case .addVM(let name): ["desktop", "add", "vm"] + (name.map { ["--name", $0] } ?? [])
    // The approval window is the confirmation of each.
    case .listDesktops: ["desktop", "list"]
    case .removeVM(let name): ["desktop", "remove", name]
    case .maintainVM(let name, let end): ["desktop", "maintain", name] + (end ? ["--end"] : [])
    case .setOpensAtLogin(let on): ["onboarding", "login", on ? "on" : "off"]
    case .openMenuBar: ["menubar"]
    case .openAtLogin(let on): ["menubar", "--login", on ? "on" : "off"]
    case .allow(let uid, let name):
      ["onboarding", "accept", "--controller-uid", String(uid), "--controller-name", name]
    case .markWindow(let open): ["onboarding", "window", open ? "open" : "closed"]
    case .agentsStatus: ["agents", "status"]
    case .installAgents(let agents): ["agents", "install"] + agents.map { "--\($0.rawValue)" }
    case .changeAgentParts(let parts, let remove):
      ["agents", remove ? "remove" : "install"]
        + parts.map { $0 == AgentsStatus.claudeAppID ? "--app" : "--\($0)" }
    case .connectClaudeApp: ["agents", "install", "--app"]
    // The person confirmed in Settings.
    case .forgetProject(let path): ["agents", "forget", path]
    case .doctor: ["doctor", "--verbose"]
    // Only asks: the check downloads nothing and installs nothing.
    case .checkForUpdate: ["update", "--check"]
    // The person confirmed in Settings.
    case .update: ["update"]
    // The person pressed Update on a VM's Atlas in Settings: their press is the retry of one that failed.
    case .updateVMs: ["update", "--vms", "--retry-vms"]
    case .helperSound: ["sound"]
    case .setHelperSound(let muted): ["sound", muted ? "off" : "on"]
    case .homeFiles: ["onboarding", "files"]
    case .makeHomePrivate: ["onboarding", "files", "private"]
    // The person confirmed in Settings.
    case .openHome: ["onboarding", "files", "open"]
    case .homeOffered: ["onboarding", "files", "offered"]
    case .copySignIns(let allow): ["onboarding", "sign-ins", allow ? "allow" : "refuse"]
    case .picturesSummary: ["config", "--pictures-summary"]
    // The person turned the switch in Settings.
    case .keepPictures(let on): ["config", "--pictures-before-actions", on ? "on" : "off"]
    // The person chose how long in Settings.
    case .keepPicturesFor(let days): ["config", "--keep-pictures-days", "\(days)"]
    // The person chose a limit in Settings.
    case .limitTypedText(let characters): ["config", "--typed-text-limit", "\(characters)"]
    // The person confirmed in Settings.
    case .deletePictures: ["config", "--delete-pictures"]
    case .lifecycleRequest(let id): ["lifecycle", "request", "--id", id]
    // The person pressed a button in the approval window.
    case .lifecycleAnswer(let id, let allow): ["lifecycle", "answer", "--id", id, allow ? "--allow" : "--refuse"]
    }
  }
}
