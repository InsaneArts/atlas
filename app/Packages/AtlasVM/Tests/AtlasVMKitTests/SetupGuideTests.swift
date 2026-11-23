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
}
