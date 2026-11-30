import AtlasOnboardingTesting
import Foundation
import Testing

@testable import AtlasOnboarding

@Suite("VMAdd+Work")
struct VMAddWorkTests {
  /// The steps of an add done once Atlas in the VM is connected, before the VM's window opens.
  private static let made = [
    "agent", "created", "started", "enrolled", "installed", "listed", "keeper", "paired", "closed",
  ]

  /// The VM being added beside Second Login as the status reply writes it in `reply`.
  private func adding(_ reply: [String: Any]) throws -> VMFacts {
    try #require(try besideHelper(adding: reply).adding)
  }

  @Test("while macOS comes down and installs, and the VM is made and connected, the add moves by itself")
  func movingByItself() throws {
    var installing = vm(steps: ["agent"])
    installing["progress"] = ["phase": "installing", "fraction": 0.4]
    let readings = [
      vm(), vm(steps: ["agent"], progress: "downloading"), installing, vm(steps: ["agent", "created", "started"]),
      vm(steps: Self.made),
    ]
    for reading in readings {
      #expect(VMAdd.running.work(of: try adding(reading), answered: true, alone: true) == .moving, "\(reading)")
    }
  }

  @Test("from the VM's window opening on, the add waits for the person")
  func waitingInTheVMsWindow() throws {
    let readings = [
      vm(steps: Self.made + ["shown"], setup: "waiting"),
      vm(steps: Self.made + ["shown", "allowed", "hidden"], setup: "resuming"),
      vm(steps: Self.made + ["shown", "allowed", "hidden", "ready"], setup: "done"),
    ]
    for reading in readings {
      #expect(VMAdd.running.work(of: try adding(reading), answered: true, alone: true) == .waiting, "\(reading)")
    }
  }

  @Test("until the person answers the approval window, the add waits for them, whatever its record says")
  func waitingForTheAnswer() throws {
    var installing = vm(steps: ["agent"], adderRunning: false)
    installing["progress"] = ["phase": "installing", "fraction": 0.4]
    #expect(VMAdd.running.work(of: nil, answered: false, alone: true) == .waiting, "no record yet")
    #expect(VMAdd.running.work(of: try adding(installing), answered: false, alone: true) == .waiting, "asked to go on")
  }

  @Test("an add that does not run is followed no closer, wherever it stopped")
  func notRunning() throws {
    let installing = try adding(vm(steps: ["agent"], progress: "installing", adderRunning: false))
    #expect(VMAdd.stopped.work(of: installing, answered: true, alone: true) == nil)
    #expect(VMAdd.failed("The VM's disk could not be made.").work(of: installing, answered: true, alone: true) == nil)
    #expect(VMAdd.stopped.work(of: nil, answered: true, alone: true) == nil)
  }

  @Test("an add that moves by itself is followed closely only while its VM is the only one, else as one that waits")
  func closelyOnlyAlone() throws {
    var installing = vm(steps: ["agent"])
    installing["progress"] = ["phase": "installing", "fraction": 0.4]
    let readings = [vm(), vm(steps: ["agent"], progress: "downloading"), installing, vm(steps: Self.made)]
    for reading in readings {
      let added = try adding(reading)
      #expect(VMAdd.running.work(of: added, answered: true, alone: true) == .moving, "\(reading)")
      #expect(VMAdd.running.work(of: added, answered: true, alone: false) == .waiting, "\(reading)")
    }
  }

  @Test("beside another VM an add that waits is followed as before, and one that does not run not at all")
  func besideAnotherVMTheRestStands() throws {
    let shown = try adding(vm(steps: Self.made + ["shown"], setup: "waiting"))
    #expect(VMAdd.running.work(of: shown, answered: true, alone: false) == .waiting)
    #expect(VMAdd.running.work(of: nil, answered: false, alone: false) == .waiting)
    #expect(VMAdd.stopped.work(of: shown, answered: true, alone: false) == nil)
  }
}
