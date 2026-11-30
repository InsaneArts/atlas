import AtlasOnboarding
import AtlasOnboardingTesting
import AtlasUI
import Testing

@testable import AtlasApp

@Suite("OnboardingPresenter download")
struct OnboardingPresenterDownloadTests {
  /// A snapshot of a window opened from Settings' card, Second Login set up beside the VM being added.
  ///
  /// - Parameters:
  ///   - progress: What Atlas VM says of making the VM, or nil while it says nothing.
  ///   - running: Whether the add's process runs, by its record.
  ///   - addingHere: Whether this window runs the add now.
  /// - Returns: The snapshot.
  /// - Throws: When the reply is not a status.
  private func adding(
    progress: [String: Any]? = nil,
    running: Bool = true,
    addingHere: Bool = false
  ) throws -> OnboardingSnapshot {
    var vm: [String: Any] = [
      "name": "vm", "kind": "vm", "lifecycle": "adding", "steps": ["agent"], "adder": ["running": running],
    ]
    if let progress { vm["progress"] = progress }
    return try snapshot(adding: vm, addingHere: addingHere)
  }

  /// A snapshot of a window opened from Settings' card that continued with a VM, the facts saying `adding` of it.
  ///
  /// - Parameters:
  ///   - adding: The VM being added as the status reply writes it, or nil before its add has a record.
  ///   - addingHere: Whether this window runs the add now.
  /// - Returns: The snapshot.
  /// - Throws: When the reply is not a status.
  private func snapshot(adding: [String: Any]?, addingHere: Bool) throws -> OnboardingSnapshot {
    var reply: [String: Any] = [
      "ok": true, "role": "controller", "configured": true, "finished": true, "candidates": [],
      "helper": OnboardingSamples.helper(), "desktops": ["vm": ["available": true]],
    ]
    if let adding { reply["adding"] = adding }
    var choices = OnboardingChoices()
    choices.adding = true
    choices.started = true
    choices.desktop = .vm
    var snapshot = OnboardingSamples.snapshot(try facts(reply), choices)
    snapshot.addingHere = addingHere
    return snapshot
  }

  @Test("until the add this window asked for is allowed, the download says it waits for the person")
  func itWaitsForThePersonsAnswer() throws {
    let asked = try snapshot(adding: nil, addingHere: true)
    #expect(asked.step == .downloadVM)
    #expect(
      OnboardingPresenter.vmDownload(asked) == .init(fraction: nil, caption: "Waiting for you to allow it…")
    )
    let again = try adding(
      progress: ["phase": "downloading", "received": 12_400_000_000, "total": 25_600_000_000],
      running: false,
      addingHere: true
    )
    let download = OnboardingPresenter.vmDownload(again)
    #expect(download.caption == "Waiting for you to allow it…", "an add asked again waits for the answer too")
    #expect(download.fraction == 12.4 / 25.6, "what is down already stays on the meter")
    #expect(!download.isHeld && download.problem == nil)
  }

  @Test(
    "once allowed, the download says what Atlas does until any of macOS is down",
    arguments: [
      (nil, "Getting ready…"),
      ("checking", "Checking this Mac…"),
      ("downloading", "Starting the download…"),
      ("a word from a newer Atlas VM", "Getting ready…"),
    ] as [(String?, String)]
  )
  func itSaysWhatAtlasDoes(phase: String?, caption: String) throws {
    for addingHere in [true, false] {
      let progress: [String: Any]? = phase.map { ["phase": $0] }
      let snapshot = try adding(progress: progress, addingHere: addingHere)
      #expect(snapshot.step == .downloadVM)
      #expect(OnboardingPresenter.vmDownload(snapshot) == .init(fraction: nil, caption: caption))
    }
  }

  @Test("once bytes come, the download says how much is down of the whole")
  func itSaysHowMuchIsDown() throws {
    let downloading = try adding(
      progress: ["phase": "downloading", "received": 12_400_000_000, "total": 25_600_000_000, "fraction": 0.484]
    )
    #expect(
      OnboardingPresenter.vmDownload(downloading) == .init(fraction: 12.4 / 25.6, caption: "12.4 GB of 25.6 GB")
    )
  }

  @Test("with macOS already downloaded no amount ever shows: the download says it checks this Mac, then it installs")
  func aMacOSAlreadyDownloaded() throws {
    let checking = try adding(progress: ["phase": "checking"])
    let installing = try adding(progress: ["phase": "installing", "fraction": 0.19])
    guard case .screen(.vmDownload(let download)) = OnboardingPresenter.state(checking).content else {
      Issue.record("checking shows on the download")
      return
    }
    #expect(download.fraction == nil, "no bytes to count")
    #expect(download.caption == "Checking this Mac…", "and never an empty meter without words")
    guard case .screen(.vmInstall(let install)) = OnboardingPresenter.state(installing).content else {
      Issue.record("installing shows on the install, never back on the download")
      return
    }
    #expect(install.installed == 0.19)
  }

  @Test("an add held with nothing down says why and nothing else; one held mid-download keeps what is down")
  func aHeldAddSaysOnlyWhy() throws {
    let stopped = try adding(progress: ["phase": "checking"], running: false)
    #expect(
      OnboardingPresenter.vmDownload(stopped)
        == .init(fraction: nil, caption: nil, isHeld: true, problem: "Setting up the VM stopped.")
    )
    var refused = try snapshot(adding: nil, addingHere: false)
    refused.addFailure = "The person did not allow it in Atlas.app; nothing was done."
    let download = OnboardingPresenter.vmDownload(refused)
    #expect(download.caption == nil && download.isHeld)
    #expect(
      download.problem == "Atlas couldn’t make the VM: the person did not allow it in Atlas.app; nothing was done."
    )
    let midway = try adding(
      progress: ["phase": "downloading", "received": 12_400_000_000, "total": 25_600_000_000],
      running: false
    )
    #expect(OnboardingPresenter.vmDownload(midway).caption == "12.4 GB of 25.6 GB")
  }

  @Test("every download screen of an add that goes on has words under its meter")
  func theMeterNeverWaitsWithoutWords() throws {
    let progresses: [[String: Any]?] = [
      nil, ["phase": "checking"], ["phase": "downloading"], ["phase": "downloading", "received": 0, "total": 0],
      ["phase": "downloading", "received": 1, "total": 25_600_000_000], ["phase": "unknown"],
    ]
    var going = [try snapshot(adding: nil, addingHere: true)]
    for progress in progresses {
      going.append(try adding(progress: progress, addingHere: true))
      going.append(try adding(progress: progress))
    }
    for snapshot in going {
      let download = OnboardingPresenter.vmDownload(snapshot)
      #expect(download.problem == nil && !download.isHeld)
      #expect(download.caption?.isEmpty == false, "\(String(describing: snapshot.vm?.progress))")
    }
  }
}
