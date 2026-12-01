import AtlasCommands
import AtlasOnboarding
import AtlasService
import AtlasUI

/// The desktops: the list read while the window shows, the card selected, whether another VM fits, and what the
/// person does with a VM. Start and Stop go through the service as the person's own, Stop asking first; maintenance
/// and removal are `atlas desktop` commands the approval window confirms. One VM command runs at a time on its rows,
/// its buttons waiting meanwhile, and the list is read again once it ends.
extension SettingsController {
  /// How often the desktops are read while the window shows: 3 s, so a VM starting, stopping or opened for
  /// maintenance shows soon.
  static let desktopsEvery: Duration = .seconds(3)

  /// Reads the desktops now, then every ``desktopsEvery`` while the window shows; never two readings at once.
  func followDesktops() {
    guard desktopsReading == nil else { return }
    let clock = dependencies.clock
    desktopsReading = Task { [weak self] in
      while !Task.isCancelled {
        // The controller is held for the reading alone, never through the pause.
        guard let controller = self else { return }
        await controller.readDesktops()
        try? await clock.sleep(for: Self.desktopsEvery)
      }
    }
  }

  /// Reads the desktops once, keeping the last list while the service cannot say: a selected desktop no longer listed
  /// gives way to the default. Once a desktop is added or removed, whether another VM fits is read again.
  func readDesktops() async {
    guard let list = await dependencies.links.desktops() else { return }
    let changed = desktops.map { $0.desktops.map(\.id) != list.desktops.map(\.id) } ?? false
    if list != desktops { desktops = list }
    if let id = session.selectedDesktop, !list.desktops.contains(where: { $0.id == id }) {
      session.selectedDesktop = nil
    }
    // Unstructured, so the list's reading never waits on setup's facts.
    if changed { Task { await readRoom() } }
  }

  /// Reads setup's facts for whether another VM fits on this Mac now, keeping the last answer while they cannot be
  /// read; never two readings at once.
  func readRoom() async {
    guard !roomReading else { return }
    roomReading = true
    defer { roomReading = false }
    let outcome = await dependencies.commands.run(.onboardingStatus)
    guard outcome.ok, let facts = OnboardingFacts(json: outcome.reply) else { return }
    let fits = facts.vmLack == nil
    if fits != vmFits { vmFits = fits }
  }

  /// Selects a desktop's card, so its rows show under the cards; none while the window asks something.
  ///
  /// - Parameter id: The desktop's ID.
  func selectDesktop(_ id: String) {
    guard !isAsking, session.selectedDesktop != id else { return }
    session.selectedDesktop = id
  }

  /// The VM listed with `id`, by its name in the settings; nil when none is.
  ///
  /// - Parameter id: The VM's ID.
  /// - Returns: Its entry.
  func listedVM(_ id: String) -> DesktopList.Entry? {
    desktops?.desktops.first { $0.id == id && $0.kind == .vm }
  }

  /// Start: the service starts the VM as an agent's command would.
  ///
  /// - Parameter id: The VM's ID.
  func start(_ id: String) async {
    guard let vm = listedVM(id) else { return }
    let title = Words.title(of: vm)
    await working(on: id, waiting: SettingsWords.starting(title)) {
      do {
        try await dependencies.links.setPower(id, true)
        say(nil, on: .page(.helper), desktop: id)
      } catch {
        say(
          SettingsWords.powerFailed(title, start: true, error.localizedDescription),
          on: .page(.helper),
          kind: .problem,
          desktop: id
        )
      }
    }
  }

  /// Stop, once asked: the service stops the VM, ending work there, and keeps the stop until Atlas VM confirms it.
  ///
  /// - Parameter id: The VM's ID.
  func stop(_ id: String) async {
    guard let vm = listedVM(id) else { return }
    let title = Words.title(of: vm)
    await working(on: id, waiting: nil) {
      do {
        try await dependencies.links.setPower(id, false)
        say(nil, on: .page(.helper), desktop: id)
      } catch {
        say(
          SettingsWords.powerFailed(title, start: false, error.localizedDescription),
          on: .page(.helper),
          kind: .problem,
          desktop: id
        )
      }
    }
  }

  /// Open for Maintenance… or End…: `atlas desktop maintain`, which the approval window confirms. Once maintenance is
  /// open, the VM's window comes to the front.
  ///
  /// - Parameters:
  ///   - id: The VM's ID.
  ///   - end: Whether it ends the maintenance.
  func maintain(_ id: String, end: Bool) async {
    guard let vm = listedVM(id) else { return }
    await working(on: id, waiting: SettingsWords.approving) {
      let outcome = await dependencies.commands.run(.maintainVM(vm.name, end: end))
      say(outcome.ok ? nil : outcome.message, on: .page(.helper), kind: .problem, desktop: id)
      if outcome.ok && !end { _ = await dependencies.links.showVMWindow(id) }
    }
  }

  /// Show Window: the service shows the window of the maintenance open on the VM, as the person's own, and it comes
  /// to the front. It never begins a maintenance or asks to be allowed; one still not on screen, or a refusal, says
  /// so under the VM's rows.
  ///
  /// - Parameter id: The VM's ID.
  func showWindow(_ id: String) async {
    guard let vm = listedVM(id) else { return }
    await working(on: id, waiting: nil) {
      do {
        try await dependencies.links.showWindow(id)
        let shown = await dependencies.links.showVMWindow(id)
        let notShown = SettingsWords.windowNotShown(Words.title(of: vm))
        say(shown ? nil : notShown, on: .page(.helper), kind: .problem, desktop: id)
      } catch {
        say(error.localizedDescription, on: .page(.helper), kind: .problem, desktop: id)
      }
    }
  }

  /// Update on Atlas in the VM: `atlas update --vms`, which brings each VM's Atlas to this Mac's build and installs
  /// nothing on this Mac; agents there wait for the person's Resume after.
  ///
  /// - Parameter id: The VM's ID.
  func updateVM(_ id: String) async {
    guard let vm = listedVM(id) else { return }
    await working(on: id, waiting: SettingsWords.updating(Words.title(of: vm))) {
      let outcome = await dependencies.commands.run(.updateVMs)
      say(outcome.ok ? nil : outcome.message, on: .page(.helper), kind: .problem, desktop: id)
    }
  }

  /// Remove…: `atlas desktop remove`, which the approval window confirms. Once removed, Desktops selects the default
  /// desktop again and says so under the cards.
  ///
  /// - Parameter id: The VM's ID.
  func remove(_ id: String) async {
    guard let vm = listedVM(id) else { return }
    let title = Words.title(of: vm)
    await working(on: id, waiting: SettingsWords.approving) {
      let outcome = await dependencies.commands.run(.removeVM(vm.name))
      guard outcome.ok else { return say(outcome.message, on: .page(.helper), kind: .problem, desktop: id) }
      if !isAsking { session.selectedDesktop = nil }
      say(SettingsWords.removed(title), on: .page(.helper), desktop: id)
    }
  }

  /// Runs one command of the VM `id`'s rows, its buttons waiting meanwhile under `waiting`, then reads the desktops
  /// again; none while another of its commands runs.
  ///
  /// - Parameters:
  ///   - id: The VM's ID.
  ///   - waiting: What it waits on, in words; nil for none, as while an alert shows it.
  ///   - command: The command.
  private func working(on id: String, waiting: String?, _ command: () async -> Void) async {
    guard session.desktopWorking == nil else { return }
    session.desktopWorking = id
    session.desktopWaiting = waiting
    await command()
    await readDesktops()
    session.desktopWorking = nil
    session.desktopWaiting = nil
  }
}
