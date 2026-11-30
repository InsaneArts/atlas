import AtlasOnboarding
import AtlasService
import Foundation

/// The words of the choice of where agents work and of the VM's path that depend on what Atlas reports: why a kind
/// cannot be chosen, how much of macOS is down, why the add is held, and Done's paragraph with a VM.
extension OnboardingWords {
  /// The add's process ended before the VM was set up.
  static let vmStopped = "Setting up the VM stopped."
  /// The add failed and said nothing Atlas could read.
  static let vmUnread = "Atlas couldn’t make the VM."
  /// Under the two permissions while macOS asks once more in the VM, whether Atlas may see its screen without asking
  /// each time.
  static let vmAsksAgain = "macOS asks once more. Click Allow in the VM’s window."
  /// Under the two permissions once both are on, while Atlas in the VM checks its screen to see whether macOS asks once
  /// more.
  static let vmChecksScreen = "Atlas is checking the VM’s screen."
  /// The most characters the VM's problem line takes with what to do next added: the setup window's fit test measures
  /// one this long on the download, install and permissions screens.
  static let vmProblemRoom = 270
  /// Done's paragraph with a VM: no login to come back to after a restart.
  static let vmDoneLede =
    "Atlas lives in your menu bar. Ask your agent to check something on screen and watch it work there."
  /// On each of the VM's screens while the add waits for the person's answer in the approval window: under the
  /// download's meter, and under the steps of the install and of the permissions once the add is asked to go on.
  static let vmAwaitingAnswer = "Waiting for you to allow it…"
  /// Under the download's meter once the add has begun, while Atlas VM does not say what it does yet.
  static let vmGettingReady = "Getting ready…"
  /// Under the download's meter while Atlas VM checks this Mac and chooses the macOS to install. A macOS already
  /// downloaded is used again, and the install follows this with no download: Atlas VM has no word of its own for it.
  static let vmChecking = "Checking this Mac…"
  /// Under the download's meter once the download began, while its size is not known.
  static let vmDownloadStarting = "Starting the download…"
  /// Why an add the window followed ended with no VM made, once its record is gone or the VM is being removed: said
  /// after the window's own words, as a failed add's reason is.
  static let vmGone = "It is no longer being added."

  /// Why a kind of desktop cannot be chosen now, at the end of its row.
  ///
  /// - Parameter lack: What it lacks.
  /// - Returns: "Not available yet", "Added" for one set up already, or what a VM needs.
  static func lack(_ lack: DesktopChoice.Lack) -> String {
    switch lack {
    case .notYet: "Not available yet"
    case .added: "Added"
    case .macOS: "Needs macOS 27"
    case .chip: "Needs Apple silicon"
    case .disk: "Needs 70 GB free"
    case .running: "Two VMs already run"
    }
  }

  /// How much of macOS is down, of the whole, in gigabytes to one place, as Atlas VM counts them.
  ///
  /// - Parameter progress: Atlas VM's word on making the VM.
  /// - Returns: "12.4 GB of 25.6 GB", or nil while either is not known.
  static func downloaded(_ progress: VMFacts.Progress?) -> String? {
    guard let received = progress?.received, let total = progress?.total, total > 0 else { return nil }
    return "\(gigabytes(received)) of \(gigabytes(total))"
  }

  /// What Atlas does while the download has no amount to show, so its meter never sits empty without words.
  ///
  /// - Parameter phase: What Atlas VM says making the VM does now; nil while it says nothing.
  /// - Returns: "Checking this Mac…", "Starting the download…", or "Getting ready…" while Atlas VM says neither.
  static func beforeDownload(_ phase: VMFacts.Phase?) -> String {
    switch phase {
    case .checking: vmChecking
    case .downloading: vmDownloadStarting
    case .installing, .done, .unknown, nil: vmGettingReady
    }
  }

  /// Why the VM's add failed, in its own words: as a clause after the window's, without the terminal's way to go on,
  /// which Try Again is. With no words, the window's line alone.
  ///
  /// - Parameter reason: The add's reason; empty when its output could not be read.
  /// - Returns: "Atlas couldn’t make the VM: the VM’s disk could not be made.", or "Atlas couldn’t make the VM."
  static func vmFailed(_ reason: String) -> String {
    let kept = withoutRerun(reason)
    guard !kept.isEmpty else { return vmUnread }
    return "Atlas couldn’t make the VM: \(Words.sentence(clause(kept)))"
  }

  /// The reason a failed add of this window gives, for ``vmFailed(_:)``: its error's words, followed by what it says to
  /// do next while the whole line stays within ``vmProblemRoom``; empty when its reply could not be read, so neither
  /// its raw output nor its progress ever shows.
  ///
  /// - Parameter outcome: The add's outcome.
  /// - Returns: The reason, or empty.
  static func addReason(_ outcome: Outcome) -> String {
    guard outcome.isRead else { return "" }
    let error = withoutRerun(outcome.message)
    let next = Words.sentence(outcome.next ?? "")
    guard !error.isEmpty, !next.isEmpty, !error.contains(next) else { return error }
    let both = "\(Words.sentence(error)) \(next)"
    return vmFailed(both).count <= vmProblemRoom ? both : error
  }

  /// `reason` without the terminal's way to go on, which Try Again is, and the spaces around it.
  ///
  /// - Parameter reason: The add's reason.
  /// - Returns: What is left.
  private static func withoutRerun(_ reason: String) -> String {
    let kept =
      reason.components(separatedBy: " Run atlas desktop add vm again")
      .first ?? reason
    return kept.trimmingCharacters(in: .whitespacesAndNewlines)
  }

  /// `text` set to follow a colon: its first word in lower case when it is an ordinary capitalised word, never a name
  /// such as Atlas or a word in capitals such as VM.
  ///
  /// - Parameter text: A sentence.
  /// - Returns: The clause.
  static func clause(_ text: String) -> String {
    let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
    guard let first = trimmed.split(separator: " ").first, first.count > 1, first != "Atlas",
      first.dropFirst().allSatisfy({ $0.isLowercase || !$0.isLetter })
    else { return trimmed }
    let initial = trimmed.prefix(1)
      .lowercased()
    return initial + trimmed.dropFirst()
  }

  /// A count of bytes as gigabytes to one place.
  ///
  /// - Parameter bytes: The bytes.
  /// - Returns: "12.4 GB"
  private static func gigabytes(_ bytes: Int64) -> String {
    let gigabytes = Double(bytes) / 1_000_000_000
    let number = gigabytes.formatted(
      .number
        .precision(.fractionLength(1))
        .locale(Locale(identifier: "en_US_POSIX"))
    )
    return "\(number) GB"
  }
}
