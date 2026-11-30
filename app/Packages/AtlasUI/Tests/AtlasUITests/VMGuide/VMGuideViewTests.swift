#if DEBUG
  import Testing

  @testable import AtlasUI

  @MainActor
  @Suite("VMGuideView")
  struct VMGuideViewTests {
    @Test(
      "before Atlas tells where the setup stands, both steps wait with their titles alone and nothing is under them"
    )
    func beforeAtlasTells() {
      let state = PreviewStates.vmGuideWaiting

      let steps = VMGuideView.steps(state)

      #expect(steps.map(\.title) == ["Screen & System Audio Recording", "Accessibility"])
      #expect(steps.map(\.detail) == ["", ""])
      #expect(steps.map(\.state) == [.waiting, .waiting])
      #expect(!state.isAllowing && !state.isRestarting && !state.isDone)
    }

    @Test("the permission to turn on now says what to do in the VM, and the card shows with it")
    func allowing() {
      let first = VMGuideView.steps(PreviewStates.vmGuideAllowing)
      let second = VMGuideView.steps(PreviewStates.vmGuideSecond)

      #expect(first.map(\.detail) == ["In System Settings, turn on Atlas.", ""])
      #expect(first.map(\.state) == [.current, .waiting])
      #expect(second.map(\.detail) == ["Allowed", "In System Settings, turn on Atlas."])
      #expect(second.map(\.state) == [.done, .current])
      #expect(PreviewStates.vmGuideAllowing.isAllowing && PreviewStates.vmGuideSecond.isAllowing)
    }

    @Test("while Atlas restarts in the VM, Screen Recording is allowed and Accessibility is next, with no card")
    func restarting() {
      let state = PreviewStates.vmGuideRestarting

      let steps = VMGuideView.steps(state)

      #expect(steps.map(\.detail) == ["Allowed", "Next"])
      #expect(steps.map(\.state) == [.done, .waiting])
      #expect(state.isRestarting && !state.isAllowing)
    }

    @Test("both allowed, each says Allowed and the guide is done")
    func done() {
      let state = PreviewStates.vmGuideDone

      let steps = VMGuideView.steps(state)

      #expect(steps.map(\.detail) == ["Allowed", "Allowed"])
      #expect(steps.map(\.state) == [.done, .done])
      #expect(state.isDone && !state.isAllowing && !state.isRestarting)
    }

    @Test("once both are allowed the guide says Atlas is checking the VM's screen, never yet that the window closes")
    func checking() {
      let state = PreviewStates.vmGuideChecking

      #expect(VMGuideView.steps(state).map(\.detail) == ["Allowed", "Allowed"])
      #expect(state.saying == .checking)
      #expect(state.isChecking && !state.isDone && !state.isAsking && !state.isAllowing)
      #expect(VMGuideView.checking == "Atlas is checking the VM’s screen.")
      #expect(VMGuideView.done.line == "This window closes by itself.")
    }

    @Test("both on, then checking, then macOS asks, then done: each is said in turn, and done only last")
    func orderWithMacOSAsking() {
      let both: [VMGuideStanding] = [.allowed, .allowed]
      let order = [
        VMGuideState(standings: [.allowed, .current]),
        VMGuideState(standings: both, checking: true),
        VMGuideState(standings: both, asking: true),
        VMGuideState(standings: both),
      ]

      #expect(order.map(\.saying) == [.allowing, .checking, nil, .done])
      #expect(order.map(\.isAsking) == [false, false, true, false])
      #expect(order.map(\.isDone) == [false, false, false, true])
    }

    @Test("both on, then checking, then done when macOS asks nothing")
    func orderWithNothingAsked() {
      let both: [VMGuideStanding] = [.allowed, .allowed]
      let order = [
        VMGuideState(standings: [.allowed, .current]),
        VMGuideState(standings: both, checking: true),
        VMGuideState(standings: both),
      ]

      #expect(order.map(\.saying) == [.allowing, .checking, .done])
      #expect(order.allSatisfy { !$0.isAsking })
    }

    @Test("a guide told nothing of a check is done once both are allowed, as an Atlas that does not check tells it")
    func orderWithoutACheck() {
      let order = [
        VMGuideState(standings: [.allowed, .current]),
        VMGuideState(standings: [.allowed, .allowed]),
      ]

      #expect(order.map(\.saying) == [.allowing, .done])
    }

    @Test("while macOS asks once more in the VM, the guide says so and what to click, and is not done")
    func asking() {
      let state = PreviewStates.vmGuideAsking

      let steps = VMGuideView.steps(state)

      #expect(steps.map(\.detail) == ["Allowed", "Allowed"])
      #expect(state.isAsking && !state.isDone, "the window does not close by itself yet")
      #expect(state.saying == nil, "what macOS asks is said alone")
      #expect(!state.isAllowing && !state.isRestarting)
      #expect(VMGuideView.asking.title == "macOS asks once more.")
      #expect(
        VMGuideView.asking.line == "Click Allow in the VM, so Atlas can see the screen without asking each time."
      )
      #expect(!PreviewStates.vmGuideDone.isAsking && PreviewStates.vmGuideDone.isDone)
    }

    @Test("macOS asking while Accessibility is still to turn on is said with that step, its card hidden until answered")
    func askingBeforeAccessibility() {
      let state = PreviewStates.vmGuideAskingSecond

      let steps = VMGuideView.steps(state)

      #expect(steps.map(\.state) == [.done, .current])
      #expect(state.isAsking && state.saying == .allowing && !state.isDone)
      #expect(state.admin != nil && state.card == nil)
      #expect(PreviewStates.vmGuideAllowing.card != nil, "the card is back once nothing is asked")
    }

    @Test("Fill In that found a character it could not type says so in the card, and asks to type it by hand")
    func cannotFill() {
      let admin = PreviewStates.vmGuideCannotFill.admin

      #expect(admin?.cannotFill == true)
      #expect(VMGuideAdminCard.cannotFill == "Fill In couldn’t type this. Show the password and type it.")
      #expect(PreviewStates.vmGuideAllowing.admin?.cannotFill == false, "never before a press")
    }

    @Test("the card's administrator never says its password when it is described, shown or not")
    func adminNeverDescribed() {
      let shown = PreviewStates.vmGuideAdminShown
      let password = (shown.password ?? [])
        .joined()

      let described = ["\(shown)", String(reflecting: shown), "\(PreviewStates.vmGuideShown)"]

      #expect(!password.isEmpty)
      for said in described {
        #expect(!said.contains(password), "\(said)")
        #expect(!said.contains("kfbrt"), "\(said)")
      }
    }
  }
#endif
