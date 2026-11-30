import Foundation
import Testing

@testable import AtlasVMKit

@Suite("Where a setup window's guide says the setup stands")
struct SetupGuideTests {
  @Test("the first permission not allowed is the one to do now, the other later or allowed")
  func current() {
    let fresh = SetupGuide(recording: false, accessibility: false)
    let second = SetupGuide(recording: true, accessibility: false)
    let backwards = SetupGuide(recording: false, accessibility: true)

    #expect(fresh.standings == [.current, .later])
    #expect(second.standings == [.allowed, .current])
    #expect(backwards.standings == [.current, .allowed])
    #expect([fresh, second, backwards].allSatisfy { $0.isAllowing && !$0.isDone })
  }

  @Test("while the guest restarts for Screen Recording, it is taken and Accessibility is next, with nothing to do")
  func restarting() {
    let guide = SetupGuide(recording: false, accessibility: false, restarting: true)

    #expect(guide.standings == [.allowed, .next])
    #expect(!guide.isAllowing)
    #expect(!guide.isDone)
  }

  @Test("both allowed is done, with nothing to do")
  func done() {
    let guide = SetupGuide(recording: true, accessibility: true)

    #expect(guide.standings == [.allowed, .allowed])
    #expect(guide.isDone)
    #expect(!guide.isAllowing)
  }

  @Test("both allowed while Atlas checks the guest's screen is not done, and nothing is to be turned on")
  func checking() {
    let checking = SetupGuide(recording: true, accessibility: true, checking: true)

    #expect(checking.standings == [.allowed, .allowed])
    #expect(!checking.isDone && !checking.isAllowing)
    #expect(SetupGuide(recording: true, accessibility: true).isDone, "an add that says nothing of a check")
  }

  @Test("both allowed while macOS asks once more is not done: the window stays until the person answered")
  func asking() {
    let asking = SetupGuide(recording: true, accessibility: true, asking: true)
    let early = SetupGuide(recording: true, accessibility: false, asking: true)

    #expect(asking.standings == [.allowed, .allowed])
    #expect(!asking.isDone && !asking.isAllowing)
    #expect(early.standings == [.allowed, .current])
    #expect(early.isAllowing && !early.isDone, "the step still to do stays")
    #expect(!early.mayFillIn && !asking.mayFillIn, "no Fill In while macOS asks")
    #expect(SetupGuide(recording: true, accessibility: false).mayFillIn)
  }
}
