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
