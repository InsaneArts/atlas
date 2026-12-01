import AsyncSupportTesting
import AtlasCommands
import AtlasCommandsTesting
import AtlasService
import AtlasUI
import Testing

@testable import AtlasApp

@Suite("Settings desktops")
struct SettingsDesktopsTests {
  /// Second Login, the default and the desktop shown, as `desktops.json` lists it.
  static let secondLogin = DesktopList.Entry(
    id: "user-id",
    key: "user",
    name: "main",
    kind: .user,
    isDefault: true,
    isViewed: true,
    standing: .idle
  )

  /// The VM work, running, as `desktops.json` lists it.
  static let work = DesktopList.Entry(
    id: "vm-id",
    key: "vm-vm-id",
    name: "work",
    kind: .vm,
    standing: .idle,
    can: ["stop", "maintain", "remove"],
    facts: DesktopList.Facts(
      power: "running",
      display: ViewerStatus.Size(width: 1920, height: 1200),
      diskUsed: 28_000_000_000,
      diskSize: 128_000_000_000,
      macOS: "27.2.1",
      latestMacOS: "27.3",
      newerMacOS: true,
      maintenance: "none",
      atlas: "current"
    )
  )

  /// Setup's facts on a Mac where another VM fits.
  static let room = """
    {"ok": true, "role": "controller", "me": {"name": "me"}, "app": {"installed": true, "signed": true},
     "configured": true, "candidates": [], "desktops": {"vm": {"available": true}}}
    """

  /// A snapshot listing `desktops`, the one selected `selected`, with another VM fitting while `fits`.
  private func snapshot(
    _ desktops: [DesktopList.Entry],
    selected: String? = nil,
    fits: Bool = false
  ) -> SettingsSnapshot {
    var snapshot = SettingsSnapshot()
    snapshot.desktops = DesktopList(viewed: desktops.first?.id, desktops: desktops)
    snapshot.session.selectedDesktop = selected
    snapshot.vmFits = fits
    return snapshot
  }

  @Test("one desktop shows Second Login's card selected and its rows, under Desktops")
  func oneDesktop() throws {
    let state = SettingsPresenter.state(snapshot([Self.secondLogin], fits: true))
    #expect(state.title == "Desktops")
    #expect(state.sidebar.rows.first?.title == "Desktops")
    #expect(
      state.sidebar.rows.first?.subtitle == SettingsPresenter.helperStanding(SettingsFacts()).word,
      "as the helper stands"
    )
    #expect(state.desktops.cards.map(\.title) == ["Second Login"])
    #expect(state.desktops.selectedCard?.id == "user-id")
    #expect(state.desktops.selectedCard?.isVM == false)
    #expect(state.vm == nil, "Second Login's rows are the helper's")
    #expect(state.helper == SettingsPresenter.helper(SettingsSnapshot()), "its rows are as without the list")

    let unread = SettingsPresenter.state(SettingsSnapshot())
    #expect(unread.title == "Desktops")
    #expect(unread.desktops.cards.map(\.title) == ["Second Login"], "its card stands before the list is read")
    #expect(unread.desktops.selectedCard != nil)
  }

  @Test("Second Login's card says how the helper stands with its screen's size while it is the one shown")
  func secondLoginCard() throws {
    var shown = snapshot([Self.secondLogin, Self.work])
    shown.facts.status.overview.display = ViewerStatus.Size(width: 2560, height: 1440)
    shown.facts.connecting = false
    let card = try #require(SettingsPresenter.state(shown).desktops.cards.first)
    #expect(card.line == SettingsPresenter.helperStanding(shown.facts).word + " · 2560 × 1440")
    #expect(card.tone == SettingsPresenter.helperStanding(shown.facts).tone)

    var elsewhere = shown
    elsewhere.desktops?.viewed = "vm-id"
    let other = try #require(SettingsPresenter.state(elsewhere).desktops.cards.first)
    #expect(other.line == "Ready", "its newest status read, with no size, while a VM is shown")
    #expect(other.tone == .ready)
  }

  @Test("the Not set up card shows only while another VM fits")
  func setUpCardFollowsTheRoom() {
    #expect(SettingsPresenter.state(snapshot([Self.secondLogin], fits: true)).desktops.offersVM)
    #expect(!SettingsPresenter.state(snapshot([Self.secondLogin], fits: false)).desktops.offersVM)
    #expect(SettingsPresenter.state(snapshot([Self.secondLogin, Self.work], fits: true)).desktops.offersVM)
    #expect(!SettingsPresenter.state(SettingsSnapshot()).desktops.offersVM, "not before setup's facts are read")
  }

  @Test("the card that sets up a VM adds another once a VM is listed")
  func setUpCardAddsAnother() {
    #expect(!SettingsPresenter.state(snapshot([Self.secondLogin], fits: true)).desktops.addsAnotherVM)
    #expect(SettingsPresenter.state(snapshot([Self.secondLogin, Self.work], fits: true)).desktops.addsAnotherVM)
  }

  @Test("whether another VM fits is read from setup's facts as the window comes forward")
  @MainActor
  func theRoomIsRead() async throws {
    let commands = ScriptedCommands(["onboarding status": Self.room])
    let controller = SettingsController.scripted(commands: commands)
    await controller.readRoom()
    #expect(controller.state.desktops.offersVM)
    #expect(commands.ran == [Action.onboardingStatus.arguments])

    let full = ScriptedCommands([
      "onboarding status": Self.room.replacingOccurrences(
        of: #"{"available": true}"#,
        with: #"{"available": false, "why": "disk"}"#
      )
    ])
    let crowded = SettingsController.scripted(commands: full)
    await crowded.readRoom()
    #expect(!crowded.state.desktops.offersVM, "no card once no more VM fits")
  }

  @Test("Set Up… on the Not set up card opens setup in its adding mode")
  @MainActor
  func setUpOpensSetupAdding() throws {
    let opened = CallCount()
    let controller = SettingsController.scripted(
      commands: ScriptedCommands([:]),
      edit: { dependencies in
        dependencies.links.addDesktop = { opened.count += 1 }
      }
    )
    controller.send(.addDesktop)
    #expect(opened.count == 1)

    let parts = StandInParts()
    let coordinator = parts.coordinator()
    coordinator.settingsLinks()
      .addDesktop()
    let setup = try #require(coordinator.onboarding?.controller)
    #expect(setup.snapshot.choices.adding, "the setup window adds a desktop beside those set up")
  }

  @Test("selecting a VM's card shows its rows, in sections under their headings, its card saying it runs")
  @MainActor
  func selectingAVMShowsItsRows() async throws {
    let controller = SettingsController.scripted(
      commands: ScriptedCommands([:]),
      edit: { dependencies in
        dependencies.links.desktops = { DesktopList(viewed: "user-id", desktops: [Self.secondLogin, Self.work]) }
      }
    )
    await controller.readDesktops()
    #expect(controller.state.desktops.selected == "user-id", "it starts on the default desktop")
    #expect(controller.state.vm == nil)
    controller.send(.selectDesktop("vm-id"))
    let state = controller.state
    #expect(state.route == .page(.helper))
    #expect(state.title == "Desktops")
    let card = try #require(state.desktops.selectedCard)
    #expect(
      card
        == SettingsDesktopCard(id: "vm-id", title: "work", line: "VM · Running · 1920 × 1200", tone: .ready, isVM: true)
    )
    let page = try #require(state.vm)
    #expect(page.sections.map(\.title) == ["Power and Maintenance", "Disk and Software", nil])
    let rows = page.sections.flatMap(\.rows)
    #expect(
      rows.map(\.title) == [
        "Running", "Open for maintenance", "Disk", "macOS 27.2.1", "Atlas in the VM", "Remove this VM",
      ]
    )
    #expect(rows[0].button == SettingsVMButton(title: "Stop…", event: .askStopVM("vm-id")))
    #expect(rows[1].button == SettingsVMButton(title: "Open…", event: .maintainVM("vm-id")))
    #expect(rows[2].value == "28 GB used of 128 GB")
    #expect(rows[3].detail == "macOS 27.3 is available. Open for maintenance to update it.")
    #expect(rows[4].value == "Up to date")
    #expect(rows[5].button == SettingsVMButton(title: "Remove…", event: .removeVM("vm-id"), isDestructive: true))
  }

  @Test("the selection lasts while the window is open, and it opens again on the default desktop")
  @MainActor
  func theSelectionLastsWhileOpen() async {
    let controller = SettingsController.scripted(
      commands: ScriptedCommands([:]),
      edit: { dependencies in
        dependencies.links.desktops = { DesktopList(viewed: "user-id", desktops: [Self.secondLogin, Self.work]) }
      }
    )
    await controller.readDesktops()
    controller.send(.selectDesktop("vm-id"))
    controller.send(.select(.general))
    controller.send(.select(.helper))
    #expect(controller.state.desktops.selected == "vm-id", "kept across pages")
    controller.close()
    #expect(controller.state.desktops.selected == "user-id")
    #expect(controller.state.vm == nil)
  }

  @Test("maintenance reads In maintenance on its card, its dot blue, End… on and Stop… waiting")
  func maintenanceOnItsCard() throws {
    var maintained = Self.work
    maintained.facts?.maintenance = "on"
    maintained.can = ["end", "remove"]
    let state = SettingsPresenter.state(snapshot([Self.secondLogin, maintained], selected: "vm-id"))
    let card = try #require(state.desktops.selectedCard)
    #expect(card.line == "VM · In maintenance")
    #expect(card.tone == .link)
    let rows = try #require(state.vm)
      .sections
      .flatMap(\.rows)
    #expect(rows[0].button?.isEnabled == false)
    #expect(rows[1].detail == "Agents wait until you end it")
    #expect(rows[1].button == SettingsVMButton(title: "End…", event: .endMaintenance("vm-id")))
    #expect(rows[1].secondButton == SettingsVMButton(title: "Show Window", event: .showVMWindow("vm-id")))
  }

  @Test("with two desktops the sidebar's Desktops row names one that needs setup")
  func twoDesktopsSidebar() throws {
    let state = SettingsPresenter.state(snapshot([Self.secondLogin, Self.work]))
    #expect(state.sidebar.rows.first?.title == "Desktops")
    #expect(state.sidebar.rows.first?.subtitle == "Ready")
    var needing = Self.work
    needing.standing = .notReady
    let named = SettingsPresenter.state(snapshot([Self.secondLogin, needing]))
    #expect(named.sidebar.rows.first?.subtitle == "work needs setup")
    #expect(named.sidebar.rows.first?.tone == .attention)
    #expect(named.desktops.cards.last?.line == "VM · Needs setup")
  }

  @Test("with one VM alone its card is selected and its rows show")
  func oneVM() throws {
    let state = SettingsPresenter.state(snapshot([Self.work]))
    #expect(state.title == "Desktops")
    #expect(state.sidebar.rows.first?.subtitle == "Ready")
    #expect(state.desktops.selected == "vm-id")
    #expect(state.vm != nil)
  }

  @Test("the sound row is hidden for a desktop without sound")
  func soundRow() {
    #expect(SettingsPresenter.general(SettingsSnapshot()).hasSound)
    #expect(SettingsPresenter.general(snapshot([Self.secondLogin, Self.work])).hasSound)
    #expect(!SettingsPresenter.general(snapshot([Self.work])).hasSound)
  }

  @Test("a selected desktop no longer listed gives way to the default")
  func anUnlistedSelectionGivesWay() {
    let state = SettingsPresenter.state(snapshot([Self.secondLogin, Self.work], selected: "gone"))
    #expect(state.desktops.selected == "user-id")
    #expect(state.vm == nil)
  }

  @Test("Stop asks first and names the VM, then stops it through the service as the person")
  @MainActor
  func stopAsksFirst() async throws {
    let powered = PowerLog()
    let controller = SettingsController.scripted(
      commands: ScriptedCommands([:]),
      edit: { dependencies in
        dependencies.links.desktops = { DesktopList(viewed: "user-id", desktops: [Self.secondLogin, Self.work]) }
        dependencies.links.setPower = { id, on in powered.calls.append("\(id) \(on ? "on" : "off")") }
      }
    )
    await controller.readDesktops()
    controller.send(.selectDesktop("vm-id"))
    controller.send(.askStopVM("vm-id"))
    let alert = try #require(controller.state.alert)
    #expect(alert.title == "Stop work?")
    #expect(alert.message == "Anything agents are doing there stops. It starts again when an agent needs it.")
    #expect(powered.calls.isEmpty, "nothing stops before the person confirms")
    await controller.confirmAlert()
    #expect(powered.calls == ["vm-id off"])
    #expect(controller.state.alert == nil)
  }

  @Test("a VM's refused Start shows under its own rows, never Second Login's")
  @MainActor
  func aRefusalShowsUnderItsRows() async {
    let controller = SettingsController.scripted(
      commands: ScriptedCommands([:]),
      edit: { dependencies in
        dependencies.links.desktops = { DesktopList(viewed: "user-id", desktops: [Self.secondLogin, Self.work]) }
        dependencies.links.setPower = { _, _ in throw ServiceError("work is open for maintenance") }
      }
    )
    await controller.readDesktops()
    controller.send(.selectDesktop("vm-id"))
    await controller.start("vm-id")
    #expect(controller.state.vm?.notice?.kind == .problem)
    #expect(controller.state.helper.notice == nil)
    controller.send(.selectDesktop("user-id"))
    #expect(controller.state.helper.notice == nil)
  }

  @Test("Open… and End… run atlas desktop maintain, which the approval window confirms, and Remove… goes back")
  @MainActor
  func maintainAndRemove() async throws {
    let commands = ScriptedCommands(["desktop maintain": #"{"ok": true}"#, "desktop remove": #"{"ok": true}"#])
    let listed = ListedDesktops(DesktopList(viewed: "user-id", desktops: [Self.secondLogin, Self.work]))
    let controller = SettingsController.scripted(
      commands: commands,
      edit: { dependencies in
        dependencies.links.desktops = { listed.list }
      }
    )
    await controller.readDesktops()
    controller.send(.selectDesktop("vm-id"))
    await controller.maintain("vm-id", end: false)
    await controller.maintain("vm-id", end: true)
    listed.list = DesktopList(viewed: "user-id", desktops: [Self.secondLogin])
    await controller.remove("vm-id")
    #expect(
      commands.ran.prefix(3)
        == [
          Action.maintainVM("work", end: false).arguments, Action.maintainVM("work", end: true).arguments,
          Action.removeVM("work").arguments,
        ]
    )
    #expect(controller.state.desktops.selected == "user-id")
    #expect(controller.state.desktops.notice?.text == "work was removed.", "said under the cards")
    #expect(controller.state.helper.notice == nil)
  }

  @Test("an update available offers Update, which waits saying why while maintenance is kept")
  func updateRow() throws {
    var older = Self.work
    older.facts?.atlas = "available"
    let free = try #require(SettingsPresenter.state(snapshot([Self.secondLogin, older], selected: "vm-id")).vm)
      .sections
      .flatMap(\.rows)
    let atlas = try #require(free.first { $0.id == "atlas" })
    #expect(atlas.button == SettingsVMButton(title: "Update", event: .updateVM("vm-id")))
    #expect(atlas.detail == "Update available")
    older.facts?.maintenance = "on"
    older.can = ["end"]
    let held = try #require(SettingsPresenter.state(snapshot([Self.secondLogin, older], selected: "vm-id")).vm)
      .sections
      .flatMap(\.rows)
    let waiting = try #require(held.first { $0.id == "atlas" })
    #expect(waiting.button?.isEnabled == false)
    #expect(waiting.detail == "End maintenance, then update")
  }

  @Test("Show Window goes through the service as the person's, not a command; Update runs update --vms")
  @MainActor
  func showWindowAndUpdate() async {
    let commands = ScriptedCommands(["update --vms": #"{"ok": true}"#])
    let shown = PowerLog()
    let controller = SettingsController.scripted(
      commands: commands,
      edit: { dependencies in
        dependencies.links.desktops = { DesktopList(viewed: "user-id", desktops: [Self.secondLogin, Self.work]) }
        dependencies.links.showWindow = { id in shown.calls.append("show \(id)") }
        dependencies.links.showVMWindow = { id in
          shown.calls.append("front \(id)")
          return false
        }
      }
    )
    await controller.readDesktops()
    controller.send(.selectDesktop("vm-id"))
    await controller.showWindow("vm-id")
    #expect(shown.calls == ["show vm-id", "front vm-id"])
    #expect(controller.state.vm?.notice?.text == "work's window could not be shown.")
    #expect(!commands.ran.contains { $0.first == "desktop" }, "no command, so no approval")
    await controller.updateVM("vm-id")
    #expect(commands.ran.contains(Action.updateVMs.arguments))
  }
}
