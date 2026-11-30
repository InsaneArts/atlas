import AtlasOnboardingTesting
import Foundation
import Testing

@testable import AtlasOnboarding

/// The step rule over the readings of one add, in the order `atlas onboarding status` gives them.
@Suite("OnboardingStep+Rule, a VM's add")
struct OnboardingStepAddTests {
  /// One reading of an add: the VM as the status reply writes it, and the screen it shows.
  typealias Reading = (vm: [String: Any], step: OnboardingStep)

  /// The steps of an add done once Atlas in the VM is connected, before the VM's window opens.
  private static let made = [
    "agent", "created", "started", "enrolled", "installed", "listed", "keeper", "paired", "closed",
  ]

  /// The screens that read as the VM made: its check, the agents and Done.
  private static let finished: [OnboardingStep] = [.finishing, .agents, .done]

  /// The VM being added at `steps`, with Atlas VM saying `phase` as it does: byte counts only while it downloads, its
  /// own fraction only while it installs.
  ///
  /// - Parameters:
  ///   - steps: The steps of its add done.
  ///   - phase: What Atlas VM says it does, or nil while it says nothing.
  ///   - setup: Where its setup stands, once its window opened.
  /// - Returns: The VM's part of the reply.
  private static func adding(_ steps: [String], phase: String? = nil, setup: String? = nil) -> [String: Any] {
    var reading = vm(steps: steps, setup: setup)
    switch phase {
    case "downloading":
      reading["progress"] = ["phase": "downloading", "received": 3_000_000_000, "total": 25_600_000_000]
    case "installing": reading["progress"] = ["phase": "installing", "fraction": 0.19]
    case .some(let phase): reading["progress"] = ["phase": phase]
    case nil: break
    }
    return reading
  }

  /// One add's readings from its record's first writing to the VM's window closing its input, with the screen each
  /// shows: the record alone, Atlas VM checking this Mac, downloading, installing, the VM made, started and connected,
  /// then its window open for the two permissions.
  private static var readings: [Reading] {
    [
      (adding([]), .downloadVM),
      (adding(["agent"]), .downloadVM),
      (adding(["agent"], phase: "checking"), .downloadVM),
      (adding(["agent"], phase: "downloading"), .downloadVM),
      (adding(["agent"], phase: "installing"), .installVM),
      (adding(["agent"], phase: "done"), .installVM),
      (adding(["agent", "created"], phase: "done"), .installVM),
      (adding(["agent", "created", "started"]), .installVM),
      (adding(["agent", "created", "started", "enrolled", "installed"]), .installVM),
      (adding(made), .installVM),
      (adding(made + ["shown"], setup: "waiting"), .allowVM),
      (adding(made + ["shown", "allowed"], setup: "resuming"), .allowVM),
      (adding(made + ["shown", "allowed", "hidden"], setup: "resuming"), .allowVM),
    ]
  }

  /// The add set up, its window closed, agents waiting for Resume: the first reading the VM's check may show at.
  private static var setUp: [String: Any] {
    adding(made + ["shown", "allowed", "hidden", "ready"], setup: "done")
  }

  /// The choices of the window that asked for the add from Settings' card.
  private static var askedFromSettings: OnboardingChoices {
    var choices = OnboardingChoices()
    choices.adding = true
    choices.started = true
    choices.desktop = .vm
    return choices
  }

  @Test("from Settings, an add goes download, install, allow, and never shows the check before the VM is set up")
  func anAddFromSettings() throws {
    let choices = Self.askedFromSettings
    #expect(OnboardingStep(facts: try besideHelper(), choices: choices) == .downloadVM, "asked, no record yet")
    for reading in Self.readings {
      let step = OnboardingStep(facts: try besideHelper(adding: reading.vm), choices: choices)
      #expect(step == reading.step, "\(reading.vm)")
      #expect(!Self.finished.contains(step))
    }
    #expect(OnboardingStep(facts: try besideHelper(adding: Self.setUp), choices: choices) == .finishing)
  }

  @Test("on a first setup, an add goes the same way, and never shows the check before the VM is set up")
  func anAddOnAFirstSetup() throws {
    var choices = OnboardingChoices()
    choices.started = true
    choices.desktop = .vm
    #expect(OnboardingStep(facts: try controller(), choices: choices) == .downloadVM, "asked, no record yet")
    for reading in Self.readings {
      let step = OnboardingStep(facts: try onVM(reading.vm), choices: choices)
      #expect(step == reading.step, "\(reading.vm)")
      #expect(!Self.finished.contains(step))
    }
    #expect(OnboardingStep(facts: try onVM(Self.setUp), choices: choices) == .finishing)
  }

  @Test("a window opened while an add runs shows the add's own screen at every reading, from Settings or by itself")
  func aWindowOpenedMidAdd() throws {
    var fromSettings = OnboardingChoices()
    fromSettings.adding = true
    fromSettings.started = true
    for reading in Self.readings {
      #expect(OnboardingStep(facts: try besideHelper(adding: reading.vm), choices: fromSettings) == reading.step)
      #expect(OnboardingStep(facts: try onVM(reading.vm), choices: OnboardingChoices()) == reading.step)
    }
  }

  @Test("once macOS installs, no later reading of the add shows the download or the choice again")
  func theDownloadNeverComesBack() throws {
    let choices = Self.askedFromSettings
    let steps = try Self.readings
      .map { reading in
        OnboardingStep(facts: try besideHelper(adding: reading.vm), choices: choices)
      }
    let installing = try #require(steps.firstIndex(of: .installVM))
    #expect(!steps[installing...].contains(.downloadVM))
    #expect(!steps[installing...].contains(.chooseDesktop))
  }

  @Test("the check, the agents and Done wait for the VM to be set up, whatever the person pressed before")
  func nothingFinishedShowsEarly() throws {
    var choices = Self.askedFromSettings
    choices.checked = true
    choices.agentsDone = true
    #expect(!Self.finished.contains(OnboardingStep(facts: try besideHelper(), choices: choices)), "no record yet")
    for reading in Self.readings {
      let step = OnboardingStep(facts: try besideHelper(adding: reading.vm), choices: choices)
      #expect(!Self.finished.contains(step), "\(reading.vm)")
    }
  }
}
