import AtlasService
import AtlasUI
import Observation

/// The main window's one observed object: what this window is doing (the place, watching or paused, the alert asked)
/// and the helper's facts, composed with its three parts, each with state of its own: ``control`` (the lease, its heartbeat and
/// the input that belongs to it), ``readingLoop`` (the status and the picture) and ``panesModel`` (the Activity
/// pane). Pictures stay in memory only. Every effect is a request to the viewer service or one of the helper's
/// commands, which own the helper's safety; ``ViewerPresenter`` decides what the window shows from
/// ``snapshot``. Its own parts are in `ViewerController+Places`, `+Sidebar`, `+Size`, `+Sessions`, `+Picture`,
/// `+Alert`, `+Cleanup` and `+Helper`.
@Observable
final class ViewerController {
  /// What this window is doing. Written only by the controller's own files; the shells call its methods.
  var session = ViewerSession() {
    didSet {
      if oldValue.place != session.place { dependencies.placeChanged() }
    }
  }
  /// What the helper row's menu lists that the status does not carry. Written only by the controller's own files.
  var helperFacts = ViewerHelperFacts()
  /// The window is on screen.
  private(set) var shown = false
  /// What it reaches outside itself, which its parts are made from.
  @ObservationIgnored let dependencies: ViewerDependencies
  /// The newest read of the helper's facts started; older replies cannot replace them (`ViewerController+Helper`).
  @ObservationIgnored var helperFactsGeneration = 0
  /// The moment a Recover that worked holds before its alert closes, which Done ends at once.
  @ObservationIgnored let doneHold = DoneHold()
  /// The lease, its heartbeat and release, and the input that belongs to it.
  @ObservationIgnored private(set) lazy var control = ViewerControl(viewer: self, dependencies: dependencies)
  /// The status and the picture, read one at a time while the window shows, and the picture's rate.
  @ObservationIgnored private(set) lazy var readingLoop = ViewerReadingLoop(viewer: self, dependencies: dependencies)
  /// The Activity pane, and its thumbnails.
  @ObservationIgnored private(set) lazy var panesModel = ViewerPanesModel(viewer: self, dependencies: dependencies) {
    [weak self] list in
    await self?.sessionsRead(list)
  }
  /// What VoiceOver hears of a state that asks something of the person, once it has held.
  @ObservationIgnored private let announcer = StatusAnnouncer()
  /// The window's state as its view last drew it (``drawnState()``), which a tick of the clock is compared with.
  @ObservationIgnored private var drawn: ViewerState?
  /// How many moves of the desktop shown the window has followed (``DesktopStore/moves``).
  @ObservationIgnored var desktopMoves: Int
  /// Counts the ticks of the clock that changed what the window shows. Observed, and read as the window draws, so
  /// only such a tick presents it again (``clockMoved()``).
  private var clockTurns = 0

  /// Creates a viewer that has read nothing yet, with the person's saved rate, corner and sidebar.
  ///
  /// - Parameter dependencies: What it reaches outside itself; a saved rate the window does not offer reads as Live.
  init(dependencies: ViewerDependencies) {
    self.dependencies = dependencies
    // A window follows only the moves made once it is open.
    desktopMoves = dependencies.actions.desktops.moves
    // Made now, so the saved rate is read as the window is made.
    _ = readingLoop
    session.sidebarHidden = dependencies.preferences.loadSidebarHidden()
    session.corner =
      dependencies.preferences
      .loadCorner()
      .flatMap(MiniCorner.init(rawValue:)) ?? .bottomTrailing
  }

  /// Everything the controller holds, as one value.
  var snapshot: ViewerSnapshot {
    ViewerSnapshot(
      reading: reading,
      session: session,
      lease: control.lease,
      acquiring: control.acquiring,
      composing: control.composing,
      rate: readingLoop.rate,
      now: readingLoop.now,
      running: actions.running,
      isOnConsole: actions.console.isOnConsole,
      agentRequests: actions.agentRequests,
      sound: actions.sound.button,
      controlBusy: actions.barrier.isBusy,
      agents: helperFacts.agents,
      loggedInAt: helperFacts.loggedInAt,
      panes: panesModel.panes,
      date: dependencies.wallClock(),
      asks: actions.asks.list,
      desktops: actions.desktops.list,
      switchingTo: actions.desktops.switchingTitle
    )
  }

  /// The window as it should look now, as of the last tick of the clock.
  var state: ViewerState { ViewerPresenter.state(snapshot) }

  /// The window as its view draws it now, kept to compare the clock's next tick with. Only the window's view asks for
  /// it.
  ///
  /// - Returns: The state.
  func drawnState() -> ViewerState {
    _ = clockTurns
    let state = state
    drawn = state
    return state
  }

  /// The clock moved on, or a fresh picture ended a stale one. What the window shows counts some things in time, such
  /// as how long ago a session was last seen or whether the picture is too old to take control over, which nothing
  /// observed tells: the window presents again only when the time has changed what it would show.
  func clockMoved() {
    guard let drawn, state != drawn else { return }
    clockTurns += 1
  }

  /// What acts on the window's picture now, as the stage's menu and the main menu offer it.
  var pictureMenu: ViewerPictureMenu { ViewerPresenter.pictureMenu(snapshot) }

  /// The viewer service it reads and asks.
  var service: any ViewerService { dependencies.service }

  /// The helper's own commands, shared with the panel.
  var actions: HelperActions { dependencies.actions }

  /// The app's control work not yet answered, shared with the helper's commands and any later window.
  var barrier: ControlBarrier { actions.barrier }

  /// What the last reading showed.
  var reading: ViewerReading { readingLoop.reading }

  /// What the Activity pane holds.
  var panes: ViewerPanes { panesModel.panes }

  /// Whether this window holds control.
  var holdingControl: Bool { control.lease != nil }

  /// Applies one of the window's events.
  ///
  /// - Parameter event: What the person did.
  func send(_ event: ViewerEvent) {
    // Unstructured, as `send` is the view's synchronous callback: each async event runs in a task of its own.
    switch event {
    case .show(let place):
      setOverlayShown(false)
      show(place)
    case .menu(let command): perform(command)
    case .answerAsk(let id, let choice):
      // The store takes the question away at once, here and in the panel, then answers.
      Task { await actions.asks.answer(id, with: AskAnswer(choice)) }
    case .togglePause: togglePause()
    // Unstructured, as `send` is the view's synchronous callback; the switch runs one change at a time.
    case .toggleSound: Task { await actions.sound.toggle() }
    case .takeControl: Task { await control.takeControlOnScreen() }
    // Giving control back during a held sign-in is its Cancel.
    case .giveBack:
      if session.signIn != nil { Task { await cancelSignIn() } } else { control.releaseControl() }
    case .signInDone: Task { await finishSignIn() }
    case .signInCancel: Task { await cancelSignIn() }
    case .stopAgent: Task { await setStopped(true) }
    case .resumeAgent: Task { await setStopped(false) }
    case .chooseSession(let choice):
      setOverlayShown(false)
      openSession(choice)
    case .toggleSidebar: toggleSidebar()
    case .dismissSidebarOverlay: setOverlayShown(false)
    case .toggleEnded: toggleEnded()
    case .openSearch: openSearch()
    case .search(let query): search(query)
    case .closeSearch: closeSearch()
    case .openSettings: dependencies.openSettings()
    case .view(let desktop): Task { await view(desktop) }
    // The window's shell opens the desktops' menu over the row.
    case .showDesktops, .pickDesktop: break
    case .askRecover: ask(.helper(.recover))
    case .askSwitch: ask(.helper(.switchToHelper))
    case .askLogOut: ask(.helper(.logOut))
    case .askRestart: ask(.restart)
    case .alertConfirm: Task { await confirmAlert() }
    case .alertCancel: cancelAlert()
    case .moveCorner(let corner): moveCorner(corner)
    case .filterActivity, .toggleSession, .toggleRun, .showRunPictures, .showAllRunPictures, .hideRunPictures,
      .showDaySessions, .thumbnailNeeded, .openShot, .openAction, .previousPicture,
      .nextPicture, .pictureSide, .copyPicture, .showPictureInFinder, .closePicture, .openReplay, .replayFrame,
      .previousFrame, .nextFrame, .togglePlay, .closeReplay:
      panesModel.sendPane(event)
    }
  }

  /// Take Control or Give Back from a menu, presenting the window before Take Control so a paused picture can resume.
  ///
  /// - Parameter present: Brings the window forward and updates its visibility and focus.
  func toggleControl(present: () -> Void) {
    guard let control = ViewerPresenter.controls(snapshot).control, control.isEnabled,
      control.event == .takeControl || control.event == .giveBack
    else { return }
    if control.event == .takeControl { present() }
    send(control.event)
  }

  /// Sends one of Send Key's keys to the helper, by its place in ``HelperKey/all``; nothing goes without control.
  ///
  /// - Parameter index: The key's place.
  func sendKey(at index: Int) {
    guard let key = HelperKey.key(at: index) else { return }
    control.sendKey(key.sent)
  }

  /// The small screen settled in a corner: the window keeps it there, and the next window starts there.
  ///
  /// - Parameter corner: The corner.
  func moveCorner(_ corner: MiniCorner) {
    session.corner = corner
    dependencies.preferences.saveCorner(corner.rawValue)
  }

  /// What VoiceOver should say about the helper's state now: its word and line while it asks something of the person
  /// (it needs them, agents are stopped, they have control, it is logged out or not ready) and this window has the
  /// keyboard; nil otherwise, as for every Working and Idle.
  var askingStatus: String? {
    guard shown, control.focused else { return nil }
    let snapshot = snapshot
    switch snapshot.mode.kind {
    case .needsYou, .stopped, .control, .loggedOut, .notReady:
      let status = ViewerPresenter.status(snapshot)
      return status.line.isEmpty ? status.label : "\(status.label), \(status.line)"
    case .idle, .working, .inUseElsewhere, .connecting:
      return nil
    }
  }

  /// Says `text` once it has held on the window's clock; a newer one, or none, calls it off.
  ///
  /// - Parameter text: What VoiceOver should say now, from ``askingStatus``.
  func announceSoon(_ text: String?) {
    announcer.soon(text, clock: dependencies.clock) { [weak self] text in
      guard let self, text != nil || session.announcement != nil else { return }
      session.announcement = text
    }
  }

  /// One line about what just happened, on the footer's line: it stays until the next, or until an action newer than
  /// it is done.
  ///
  /// - Parameter text: The line, or nil to show none.
  func say(_ text: String?) {
    session.notice = text
    session.noticeAction = reading.statusReading.activity(limit: 1).first?.id
  }

  /// Take Control was refused: the reason shows on the footer's line, each refusal its own line, while the button stays
  /// where it is. The reason leaves by itself after ``Motion/Duration/toast`` on the window's clock; only the newest
  /// refusal's wait removes it.
  ///
  /// - Parameter reason: Why, such as "The agent is mid-action. Try again in a moment."
  func refuse(_ reason: String) {
    session.refusals += 1
    session.toast = reason
    let refusal = session.refusals
    let clock = dependencies.clock
    // Unstructured, as the reason leaves by itself while the window goes on.
    Task { [weak self] in
      try? await clock.sleep(for: .seconds(Motion.Duration.toast.seconds))
      guard let self, session.refusals == refusal else { return }
      session.toast = nil
    }
  }

  /// The refusal's reason goes at once: control was taken after all.
  func dismissToast() {
    if session.toast != nil { session.toast = nil }
  }

  /// Stop or Resume, saying how it went, then reads the status so the window shows it at once.
  ///
  /// - Parameter stopped: Whether agents stop.
  func setStopped(_ stopped: Bool) async {
    do {
      let outcome = try await actions.setStopped(stopped)
      say(
        stopped
          ? HelperWords.stopped(outcome, titles: actions.desktops.titles, noun: snapshot.noun)
          : HelperWords.resumeHeld(outcome) ?? ViewerWords.agentResumed
      )
    } catch {
      say(error.localizedDescription)
    }
    await readingLoop.readStatus()
    readingLoop.refresh()
  }

  /// Pauses the picture, or resumes it. Either way control goes back; resuming reads afresh.
  func togglePause() {
    session.paused.toggle()
    control.suspend()
    if !session.paused { readingLoop.forgetFrame() }
    readingLoop.watch(shown)
    control.resumeIfEligible()
  }

  /// Resume reading after the window was hidden; the first time it shows, it reads the helper's facts that the status
  /// does not carry.
  ///
  /// - Parameter shown: Whether the window is on screen.
  func setVisible(_ shown: Bool) {
    // Unstructured, as AppKit's notification is synchronous: the facts are read beside it.
    if shown, !self.shown, helperFacts.agents == nil { Task { await readHelperFacts() } }
    self.shown = shown
    if shown { control.resumeIfEligible() } else { control.suspend() }
    readingLoop.watch(shown)
    panesModel.followPane()
  }

  /// The window entered or left full screen, which hides or shows its title bar buttons.
  ///
  /// - Parameter fullScreen: Whether the window is in full screen.
  func setFullScreen(_ fullScreen: Bool) {
    session.fullScreen = fullScreen
  }

  /// Shows every host session's work, or one's, in Activity; the list of sessions is read again for it, and
  /// Activity at once while it shows, as its log is the chosen session's own. A picture in the sheet goes, as its run
  /// may no longer be among those listed.
  ///
  /// - Parameter choice: Whose work.
  func chooseSession(_ choice: ViewerSessionChoice) {
    guard choice != session.chosenSession else { return }
    session.chosenSession = choice
    panesModel.sendPane(.closePicture)
    panesModel.followSessions(readNow: true)
    if session.place == .activity { panesModel.followPane() }
  }

  /// The screen took the keyboard, or gave it up.
  ///
  /// - Parameter connected: Whether the screen takes the keyboard now.
  func setKeyboardConnected(_ connected: Bool) {
    session.keyboardConnected = connected
  }

  /// The window is closing: give control back, stop reading, and forget that it was open, at once, as Atlas may quit
  /// before the close settles.
  func close() {
    dependencies.preferences.saveWindowOpen(false)
    shown = false
    control.releaseControl()
    readingLoop.watch(false)
    panesModel.followPane()
    panesModel.stopPictures()
  }
}
