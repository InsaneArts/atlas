import AtlasService

/// Picking the desktop the panel shows, and following the desktop shown as it moves, from here or anywhere else.
extension PanelController {
  /// Shows `desktop` from now on, then reads it; what keeps it from being shown is said in place of the line.
  ///
  /// - Parameter desktop: The desktop's ID.
  func view(_ desktop: String) async {
    session.notice = nil
    if let refused = await actions.view(desktop) { session.notice = Words.sentence(refused) }
    await readStatus()
  }

  /// Reads the desktops, and forgets the picture of the desktop shown before once the one shown has moved, so a
  /// picture of another desktop never shows under this one's status.
  func readDesktops() async {
    await actions.desktops.read()
    let moves = actions.desktops.moves
    guard moves != desktopMoves else { return }
    desktopMoves = moves
    frameReading += 1
    picture = nil
  }

  /// Reads the status at once once the desktop shown has moved from another window, so the menu bar follows it
  /// without waiting for the next reading; nothing while the panel has followed every move.
  func followDesktops() {
    guard actions.desktops.moves != desktopMoves else { return }
    // Unstructured, as a move is told synchronously: the reading runs beside it.
    Task { await readStatus() }
  }

  /// Marks the desktops' menu open or closed, so the popup draws pressed while it is open.
  ///
  /// - Parameter open: Whether the menu is open.
  func setDesktopsOpen(_ open: Bool) {
    session.desktopsOpen = open
  }
}

/// What the panel does with the VM it shows while that VM is stopped or open for the person's maintenance: Start and
/// Show Window go through the service as the person's own, as Settings' do, Show Window then bringing the window
/// forward; End Maintenance is `atlas desktop maintain --end`, which the approval window confirms. One runs at a time,
/// the buttons waiting meanwhile.
extension PanelController {
  /// The VM the panel shows, by its ID and name; nil while it shows Second Login.
  var shownVM: DesktopList.Entry? {
    guard let list = actions.desktops.list else { return nil }
    let shown = list.desktops.first { $0.id == list.viewed } ?? list.desktops.first(where: \.isViewed)
    return shown?.kind == .vm ? shown : nil
  }

  /// Start: the service starts the VM shown as the person's own; a refusal says why.
  func startShownVM() async {
    await onShownVM { vm in
      do {
        try await service.setPower(vm.id, on: true)
      } catch {
        session.notice = Words.sentence(error.localizedDescription)
      }
    }
  }

  /// Show Window: the service shows the window of the maintenance open on the VM shown, as the person's own, then
  /// it comes to the front; one still not on screen, or a refusal, says so.
  func showShownVMWindow() async {
    await onShownVM { vm in
      do {
        try await service.showWindow(vm.id)
        if await !links.showVMWindow(vm.id) {
          session.notice = PanelWords.windowNotShown(Words.title(of: vm))
        }
      } catch {
        session.notice = Words.sentence(error.localizedDescription)
      }
    }
  }

  /// End Maintenance: `atlas desktop maintain --end` on the VM shown, which the approval window confirms; a refusal
  /// says why.
  func endShownVMMaintenance() async {
    await onShownVM { vm in
      let outcome = await commands.run(.maintainVM(vm.name, end: true))
      if !outcome.ok { session.notice = Words.sentence(outcome.message) }
    }
  }

  /// Runs `action` on the VM shown, its buttons waiting meanwhile, then reads the status; nothing while another runs.
  ///
  /// - Parameter action: What it does with the VM.
  private func onShownVM(_ action: (DesktopList.Entry) async -> Void) async {
    guard let vm = shownVM, !session.vmRunning else { return }
    session.notice = nil
    session.vmRunning = true
    await action(vm)
    session.vmRunning = false
    await readStatus()
  }
}
