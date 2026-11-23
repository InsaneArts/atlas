import AtlasService
import AtlasStatus
import AtlasUI

extension SettingsPresenter {
  /// The rows of the VM selected on Desktops: the rows AtlasStatus decides it can show, in their sections; each button
  /// waits while one of its commands or an alert runs. Nil while Second Login is selected, or none was read.
  ///
  /// - Parameter snapshot: What the controller holds and reads.
  /// - Returns: The rows, or nil.
  static func vmRows(_ snapshot: SettingsSnapshot) -> SettingsVMState? {
    guard let entry = selectedDesktop(snapshot), entry.kind == .vm else { return nil }
    let session = snapshot.session
    let working = session.desktopWorking == entry.id
    let idle = !working && !session.alertRunning
    let decided = VMPageRows.of(entry)
    let sections = VMPageSection.allCases
      .compactMap { section -> SettingsVMSection? in
        let rows =
          decided
          .filter { $0.section == section }
          .map { row(of: $0, vm: entry.id, idle: idle) }
        guard !rows.isEmpty else { return nil }
        return SettingsVMSection(title: title(of: section), rows: rows)
      }
    return SettingsVMState(
      id: entry.id,
      sections: sections,
      waiting: working ? session.desktopWaiting : nil,
      notice: notice(snapshot, on: .page(.helper), busy: working, desktop: entry.id)
    )
  }

  /// A section's heading, as every Settings page has them; none over Remove, as an account's page has none.
  ///
  /// - Parameter section: The section.
  /// - Returns: Its heading, or nil.
  static func title(of section: VMPageSection) -> String? {
    switch section {
    case .use: SettingsWords.useSection
    case .about: SettingsWords.aboutSection
    case .removal: nil
    }
  }

  /// One of a VM's rows, worded, its button sending what it does for the VM `vm`.
  ///
  /// - Parameters:
  ///   - row: The row AtlasStatus decided.
  ///   - vm: The VM's ID.
  ///   - idle: Whether nothing on its rows runs now, so its buttons can.
  /// - Returns: The row.
  static func row(of row: VMPageRow, vm: String, idle: Bool) -> SettingsVMRow {
    switch row {
    case .power(let power, let button):
      let shown: SettingsVMButton? =
        switch button {
        case .stop(let enabled):
          SettingsVMButton(title: SettingsWords.stop, event: .askStopVM(vm), isEnabled: enabled && idle)
        case .start(let enabled):
          SettingsVMButton(title: SettingsWords.start, event: .startVM(vm), isEnabled: enabled && idle)
        case nil: nil
        }
      return SettingsVMRow(
        id: "power",
        title: SettingsWords.power(power),
        detail: SettingsWords.startsByItself,
        button: shown
      )
    case .maintenance(let isOn, let enabled):
      return SettingsVMRow(
        id: "maintenance",
        title: SettingsWords.maintenanceTitle,
        detail: isOn ? SettingsWords.maintenanceOn : SettingsWords.maintenanceDetail,
        button: SettingsVMButton(
          title: isOn ? SettingsWords.endMaintenance : SettingsWords.openMaintenance,
          event: isOn ? .endMaintenance(vm) : .maintainVM(vm),
          isEnabled: enabled && idle
        )
      )
    case .disk(let used, let size):
      return SettingsVMRow(id: "disk", title: SettingsWords.disk, value: SettingsWords.diskUse(used: used, size: size))
    case .macOS(let version, let newer):
      return SettingsVMRow(
        id: "macos",
        title: SettingsWords.macOS(version),
        detail: newer.map(SettingsWords.newerMacOS)
      )
    case .atlas(let state, let next):
      return SettingsVMRow(
        id: "atlas",
        title: SettingsWords.atlasInVM,
        detail: state == .available || state == .newer ? next : nil,
        value: SettingsWords.atlas(state)
      )
    case .remove:
      return SettingsVMRow(
        id: "remove",
        title: SettingsWords.removeVMTitle,
        detail: SettingsWords.removeVMDetail,
        button: SettingsVMButton(
          title: SettingsWords.removeVM,
          event: .removeVM(vm),
          isDestructive: true,
          isEnabled: idle
        )
      )
    }
  }
}
