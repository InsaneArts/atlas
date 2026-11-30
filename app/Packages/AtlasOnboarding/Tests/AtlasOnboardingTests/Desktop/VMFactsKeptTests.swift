import AtlasOnboardingTesting
import Foundation
import Testing

@testable import AtlasOnboarding

@Suite("VMFacts+Kept")
struct VMFactsKeptTests {
  /// The VM being added beside Second Login, macOS 40% installed, its add running.
  private func installing() throws -> OnboardingFacts {
    var installing = vm(steps: ["agent"])
    installing["progress"] = ["phase": "installing", "fraction": 0.4]
    return try besideHelper(adding: installing)
  }

  @Test("a reading Atlas VM did not answer keeps how far the install got, and the window stays on the install")
  func anUnansweredReadingKeepsTheInstall() throws {
    let before = try installing()
    let silent = try besideHelper(adding: vm(steps: ["agent"]))
    var choices = OnboardingChoices()
    choices.adding = true
    #expect(OnboardingStep(facts: silent, choices: choices) == .downloadVM, "by itself it reads as not begun")
    let kept = silent.keepingProgress(of: before)
    #expect(kept.adding?.progress?.installed == 0.4)
    #expect(OnboardingStep(facts: kept, choices: choices) == .installVM)
  }

  @Test("a reading that says how far it is replaces what was kept")
  func aReadingThatSaysReplaces() throws {
    var further = vm(steps: ["agent"])
    further["progress"] = ["phase": "installing", "fraction": 0.6]
    let kept = try besideHelper(adding: further)
      .keepingProgress(of: try installing())
    #expect(kept.adding?.progress?.installed == 0.6)
  }

  @Test("the download's amount is kept the same way, on a first setup too")
  func theDownloadIsKept() throws {
    let before = try onVM(vm(steps: ["agent"], progress: "downloading"))
    let kept = try onVM(vm(steps: ["agent"]))
      .keepingProgress(of: before)
    #expect(kept.vm?.progress?.received == 12_400_000_000)
    #expect(kept.vm?.progress?.total == 25_600_000_000)
  }

  @Test("an add asked again says how far it is itself: nothing is kept across an add whose process had ended")
  func nothingIsKeptAcrossAnEndedAdd() throws {
    var ended = vm(steps: ["agent"], adderRunning: false)
    ended["progress"] = ["phase": "installing", "fraction": 0.4]
    let again = try besideHelper(adding: vm(steps: ["agent"]))
    #expect(again.keepingProgress(of: try besideHelper(adding: ended)).adding?.progress == nil)
    let stopped = try besideHelper(adding: vm(steps: ["agent"], adderRunning: false))
    #expect(stopped.keepingProgress(of: try installing()).adding?.progress == nil, "nor into one that ended")
  }

  @Test("another VM's progress is never kept, nor any once the VM is added")
  func anotherVMsProgressIsNeverKept() throws {
    var other = vm(steps: ["agent"])
    other["name"] = "vm-2"
    #expect(try besideHelper(adding: other).keepingProgress(of: try installing()).adding?.progress == nil)
    let added = try onVM(vm(adding: false, ready: true))
    let making = try onVM(vm(steps: ["agent"], progress: "installing"))
    #expect(added.keepingProgress(of: making).vm?.progress == nil)
    #expect(try besideHelper().keepingProgress(of: try installing()).adding == nil, "an add that ended is gone")
  }
}
