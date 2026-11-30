import AtlasOnboardingTesting
import Foundation
import Testing

@testable import AtlasOnboarding

@Suite("OnboardingFacts+Following")
struct OnboardingFactsFollowingTests {
  /// The VM a list shows being added, macOS `fraction` installed.
  private func installing(_ fraction: Double) throws -> VMFacts {
    let entry = listedVM(
      progress: ["phase": "installing", "received": NSNull(), "total": NSNull(), "fraction": fraction]
    )
    return try #require(DesktopListing(json: try listing([entry]))?.beingAdded)
  }

  @Test("a reading of the add alone changes the VM the window follows and nothing else of the facts")
  func onlyTheVMChanges() throws {
    var named = listedVM()
    named["ready"] = false
    let before = try besideHelper(adding: named)
    var choices = OnboardingChoices()
    choices.adding = true
    let after = before.following(try installing(0.6), choices: choices)
    #expect(after.adding?.progress?.installed == 0.6)
    var same = after
    same.adding = before.adding
    #expect(same == before, "the helper, the candidates, the room and every flag are as the status read them")
    #expect(before.following(nil, choices: choices).adding == nil)
    #expect(before.following(nil, choices: choices).helper == before.helper)
  }

  @Test("on a first setup it is the first setup's VM that changes")
  func theFirstSetupsVM() throws {
    let before = try onVM(vm(steps: ["agent"]))
    let after = before.following(try installing(0.3), choices: OnboardingChoices())
    #expect(after.vm?.progress?.installed == 0.3)
    #expect(after.adding == nil && after.configured == before.configured)
  }

  @Test("a reading in which Atlas VM says nothing keeps how far the add got")
  func progressIsKept() throws {
    var choices = OnboardingChoices()
    choices.adding = true
    var named = listedVM(
      progress: ["phase": "installing", "received": NSNull(), "total": NSNull(), "fraction": 0.4]
    )
    named["ready"] = false
    let before = try besideHelper(adding: named)
    let silent = try #require(DesktopListing(json: try listing([listedVM()]))?.beingAdded)
    #expect(before.following(silent, choices: choices).adding?.progress?.installed == 0.4)
  }
}
