#if DEBUG
  extension PreviewStates {
    /// Second Login's card: ready, its screen 2560 × 1440.
    static let settingsSecondLoginCard = SettingsDesktopCard(
      id: "user-id",
      title: "Second Login",
      line: "Ready · 2560 × 1440",
      tone: .ready,
      isVM: false
    )

    /// The VM work's card while it runs.
    static let settingsWorkCard = SettingsDesktopCard(
      id: "vm-id",
      title: "work",
      line: "VM · Running · 1920 × 1200",
      tone: .ready,
      isVM: true
    )

    /// Second Login alone, selected, with no VM to set up: every sample's cards unless it says otherwise.
    static let settingsDesktopsAlone = SettingsDesktopsState(cards: [settingsSecondLoginCard], selected: "user-id")

    /// work's rows while it runs: Stop…, Open…, its disk, a newer macOS, its Atlas up to date, and Remove….
    static let settingsVMPane = SettingsVMState(
      id: "vm-id",
      sections: [
        SettingsVMSection(
          title: "Power and Maintenance",
          rows: [
            SettingsVMRow(
              id: "power",
              title: "Running",
              detail: "Starts by itself when an agent needs it",
              button: SettingsVMButton(title: "Stop…", event: .askStopVM("vm-id"))
            ),
            SettingsVMRow(
              id: "maintenance",
              title: "Open for maintenance",
              detail: "Use the VM yourself, such as to update macOS. Agents wait.",
              button: SettingsVMButton(title: "Open…", event: .maintainVM("vm-id"))
            ),
          ]
        ),
        SettingsVMSection(
          title: "Disk and Software",
          rows: [
            SettingsVMRow(id: "disk", title: "Disk", value: "28 GB used of 128 GB"),
            SettingsVMRow(
              id: "macos",
              title: "macOS 27.2.1",
              detail: "macOS 27.3 is available. Open for maintenance to update it."
            ),
            SettingsVMRow(id: "atlas", title: "Atlas in the VM", value: "Up to date"),
          ]
        ),
        SettingsVMSection(
          rows: [
            SettingsVMRow(
              id: "remove",
              title: "Remove this VM",
              detail: "Deletes the VM and everything in it",
              button: SettingsVMButton(title: "Remove…", event: .removeVM("vm-id"), isDestructive: true)
            )
          ]
        ),
      ]
    )

    /// One desktop: Second Login selected, its rows under it, and a VM to set up beside it.
    @MainActor static let settingsDesktopsOne: SettingsState = {
      var state = selecting(.helper)
      state.desktops.offersVM = true
      return state
    }()

    /// Two desktops, the VM work selected while it runs, its rows under the cards.
    @MainActor static let settingsVM: SettingsState = {
      var state = selecting(.helper)
      state.desktops = SettingsDesktopsState(cards: [settingsSecondLoginCard, settingsWorkCard], selected: "vm-id")
      state.vm = settingsVMPane
      return state
    }()

    /// work selected while the person has it open for maintenance: its card says so with a blue dot, End… stands in
    /// Open…'s place and Stop… waits.
    @MainActor static let settingsVMMaintenance: SettingsState = {
      var state = settingsVM
      state.desktops.cards[1].line = "VM · In maintenance"
      state.desktops.cards[1].tone = .link
      var vm = settingsVMPane
      vm.sections[0].rows[0].button?.isEnabled = false
      vm.sections[0].rows[1] = SettingsVMRow(
        id: "maintenance",
        title: "Open for maintenance",
        detail: "Agents wait until you end it",
        button: SettingsVMButton(title: "End…", event: .endMaintenance("vm-id"))
      )
      state.vm = vm
      return state
    }()

    /// Stop… asked on work's rows.
    @MainActor static let settingsStopVM: SettingsState = {
      var state = settingsVM
      state.alert = AlertCardState(
        title: "Stop work?",
        message: "Anything agents are doing there stops. It starts again when an agent needs it.",
        buttons: [
          AlertCardButton(id: .cancel, title: "Cancel", role: .safeCancel),
          AlertCardButton(id: .confirm, title: "Stop", role: .destructive),
        ]
      )
      return state
    }()
  }
#endif
