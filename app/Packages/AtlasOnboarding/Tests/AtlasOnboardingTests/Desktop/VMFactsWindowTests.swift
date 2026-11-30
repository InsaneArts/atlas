import AtlasOnboardingTesting
import Testing

@testable import AtlasOnboarding

@Suite("VMFacts+Window")
struct VMFactsWindowTests {
  /// The steps of an add done once Atlas in the VM is connected, before the VM's window opens.
  private static let made = [
    "agent", "created", "started", "enrolled", "installed", "listed", "keeper", "paired", "closed",
  ]

  /// The VM being added beside Second Login as the status reply writes it in `reply`.
  private func adding(_ reply: [String: Any]) throws -> VMFacts {
    try #require(try besideHelper(adding: reply).adding)
  }

  @Test("while macOS comes down and installs, and the VM is made and connected, its own window is not open yet")
  func notBeforeTheAllowStage() throws {
    let readings = [
      vm(), vm(steps: ["agent"], progress: "downloading"), vm(steps: ["agent"], progress: "installing"),
      vm(steps: Self.made), vm(steps: Self.made, adderRunning: false),
    ]
    for reading in readings {
      #expect(!(try adding(reading).windowMayBeOpen), "\(reading)")
    }
  }

  @Test("from the allow stage on the VM's own window may be open, whether or not its add still runs")
  func fromTheAllowStageOn() throws {
    let readings = [
      vm(steps: Self.made + ["shown"], setup: "waiting"),
      vm(steps: Self.made + ["shown"], setup: "waiting", adderRunning: false),
      vm(steps: Self.made + ["shown", "allowed", "hidden"], setup: "resuming"),
      vm(steps: Self.made + ["shown", "allowed", "hidden", "ready"], setup: "done"),
    ]
    for reading in readings {
      #expect(try adding(reading).windowMayBeOpen, "\(reading)")
    }
  }
}
