import AtlasService
import AtlasStatus
import Foundation

/// The words of the desktops: Desktops, each desktop's card, a VM's rows, its Stop alert and what its commands say.
/// A VM is never "the helper".
extension SettingsWords {
  /// The first page, whatever the number of desktops.
  static let desktops = "Desktops"
  /// What a VM's card says it is, first on its line.
  static let vmKind = "VM"
  /// A VM's first section: what the person does with it.
  static let useSection = "Power and Maintenance"
  /// A VM's second section: what it holds.
  static let aboutSection = "Disk and Software"
  /// What the power row says a VM does.
  static let startsByItself = "Starts by itself when an agent needs it"
  /// The power row's button while the VM runs.
  static let stop = "Stop…"
  /// The power row's button while the VM is stopped.
  static let start = "Start"
  /// The maintenance row's title.
  static let maintenanceTitle = "Open for maintenance"
  /// What maintenance is, while it is not on.
  static let maintenanceDetail = "Use the VM yourself, such as to update macOS. Agents wait."
  /// What maintenance means while it is on.
  static let maintenanceOnLine = "Agents wait until you end it"

  /// The maintenance row's line while it is on, as its window shows (`open`, `hidden` or `closed`).
  ///
  /// - Parameter window: The window, or nil when it is not said.
  /// - Returns: The line.
  static func maintenanceOn(window: String?) -> String {
    switch window {
    case "closed": "Its window is closed."
    case "hidden": "Its window is behind other windows."
    default: maintenanceOnLine
    }
  }
  /// The maintenance row's button while it is not on.
  static let openMaintenance = "Open…"
  /// The maintenance row's button while it is on.
  static let endMaintenance = "End…"
  /// The maintenance row's second button while it is on, which brings the VM's window to the front.
  static let showWindow = "Show Window"
  /// The Atlas row's button while an update is available.
  static let update = "Update"
  /// The Atlas row's line while an update is available and maintenance is on.
  static let updateAfterMaintenance = "End maintenance, then update"

  /// The Atlas row's line while agents work in a VM an update would hold.
  ///
  /// - Parameter title: That VM's title.
  /// - Returns: The line.
  static func updateAfterWork(_ title: String) -> String {
    "Agents are working in \(title). Update once they finish."
  }
  /// The disk row's title.
  static let disk = "Disk"
  /// The Atlas row's title.
  static let atlasInVM = "Atlas in the VM"
  /// The remove row's title.
  static let removeVMTitle = "Remove this VM"
  /// What removing a VM does.
  static let removeVMDetail = "Deletes the VM and everything in it"
  /// The remove row's button.
  static let removeVM = "Remove…"
  /// The Stop alert's message.
  static let stopVMMessage = "Anything agents are doing there stops. It starts again when an agent needs it."
  /// The Stop alert's button.
  static let stopVM = "Stop"
  /// The Stop alert's button while the VM stops.
  static let stoppingVM = "Stopping…"
  /// What a maintenance or a removal waits on while it runs.
  static let approving = "Allow it in the approval window to go on."

  /// Second Login's card line while Atlas shows another desktop, by how its newest status read stands.
  ///
  /// - Parameter standing: How it stands.
  /// - Returns: "Ready", "Needs setup", or "Connecting" while none was read.
  static func secondLoginLine(_ standing: DesktopStanding) -> String {
    switch standing {
    case .needsSetup: helperNeedsSetup
    case .unknown: helperConnecting
    case .ready, .running, .starting, .stopping, .stopped, .maintenance: helperReady
    }
  }

  /// A VM's card line: that it is one, how it stands when there is a word for it, and its screen's size when it is
  /// given.
  ///
  /// - Parameters:
  ///   - standing: How it stands.
  ///   - display: Its screen's size, in words, such as "1920 × 1200"; nil for none.
  /// - Returns: "VM · Running · 1920 × 1200", or "VM · In maintenance".
  static func vmCardLine(standing: DesktopStanding, display: String?) -> String {
    [vmKind, Words.standing(standing), display]
      .compactMap { $0 }
      .joined(separator: " · ")
  }

  /// A VM's power, as its power row's title.
  ///
  /// - Parameter power: Its power.
  /// - Returns: "Running", "Starting…", "Stopping…" or "Stopped".
  static func power(_ power: VMPower) -> String {
    switch power {
    case .running: "Running"
    case .starting: "Starting…"
    case .stopping: "Stopping…"
    case .stopped: "Stopped"
    }
  }

  /// The Desktops row's line while a desktop needs setup.
  ///
  /// - Parameter title: The desktop's title.
  /// - Returns: "work needs setup"
  static func needsSetup(_ title: String) -> String {
    "\(title) needs setup"
  }

  /// How much of a VM's disk is used, of the most it may grow to.
  ///
  /// - Parameters:
  ///   - used: The bytes used; nil while not said.
  ///   - size: The most it may grow to, in bytes.
  /// - Returns: "28 GB used of 128 GB", or "Up to 128 GB" while its use is not said.
  static func diskUse(used: Int64?, size: Int64) -> String {
    guard let used else { return "Up to \(gigabytes(size))" }
    return "\(gigabytes(used)) used of \(gigabytes(size))"
  }

  /// A VM's macOS row's title.
  ///
  /// - Parameter version: Its version.
  /// - Returns: "macOS 27.2.1"
  static func macOS(_ version: String) -> String {
    "macOS \(version)"
  }

  /// What the macOS row says while a newer macOS is out.
  ///
  /// - Parameter version: The newer version.
  /// - Returns: "macOS 27.3 is available. Open for maintenance to update it."
  static func newerMacOS(_ version: String) -> String {
    "macOS \(version) is available. Open for maintenance to update it."
  }

  /// How a VM's Atlas stands, at its row's end.
  ///
  /// - Parameter state: How it stands.
  /// - Returns: "Up to date", "Update available", "Newer than this Mac’s", "Updating…" or "Not known".
  static func atlas(_ state: VMPageRow.AtlasState) -> String {
    switch state {
    case .current: "Up to date"
    case .available: "Update available"
    case .newer: "Newer than this Mac’s"
    case .updating: "Updating…"
    case .unknown: "Not known"
    }
  }

  /// The Stop alert's title.
  ///
  /// - Parameter title: The VM's title.
  /// - Returns: "Stop work?"
  static func stopVMTitle(_ title: String) -> String {
    "Stop \(title)?"
  }

  /// What a VM's rows say while its Start runs.
  ///
  /// - Parameter title: The VM's title.
  /// - Returns: "Starting work…"
  static func starting(_ title: String) -> String {
    "Starting \(title)…"
  }

  /// Why a VM's window shown again is still not on screen.
  ///
  /// - Parameter title: The VM's title.
  /// - Returns: The words.
  static func windowNotShown(_ title: String) -> String {
    "\(title)'s window could not be shown."
  }

  /// What a VM's rows wait on while its Atlas is updated.
  ///
  /// - Parameter title: The VM's title.
  /// - Returns: The words.
  static func updating(_ title: String) -> String {
    "Updating Atlas in \(title)…"
  }

  /// What a VM's rows say when its Start or Stop was refused.
  ///
  /// - Parameters:
  ///   - title: The VM's title.
  ///   - start: Whether it was the Start.
  ///   - message: What the service said.
  /// - Returns: "Atlas couldn't stop work. work is open for maintenance; end its maintenance before stopping it."
  static func powerFailed(_ title: String, start: Bool, _ message: String) -> String {
    "Atlas couldn't \(start ? "start" : "stop") \(title). \(Words.sentence(message))"
  }

  /// What Desktops says under the cards once a VM was removed.
  ///
  /// - Parameter title: The VM's title.
  /// - Returns: "work was removed."
  static func removed(_ title: String) -> String {
    "\(title) was removed."
  }

  /// A count of bytes as whole gigabytes, as Atlas VM counts them.
  ///
  /// - Parameter bytes: The bytes.
  /// - Returns: "28 GB"
  private static func gigabytes(_ bytes: Int64) -> String {
    let gigabytes = Double(bytes) / 1_000_000_000
    let number = gigabytes.formatted(
      .number
        .precision(.fractionLength(0))
        .locale(Locale(identifier: "en_US_POSIX"))
    )
    return "\(number) GB"
  }
}
