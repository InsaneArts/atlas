import Testing

@testable import AtlasUI

@Suite("Desktop cards")
@MainActor
struct DesktopCardsTests {
  /// Second Login, the VM work and a VM to set up, Second Login selected.
  private let three = SettingsDesktopsState(
    cards: [PreviewStates.settingsSecondLoginCard, PreviewStates.settingsWorkCard],
    selected: "user-id",
    offersVM: true
  )

  @Test("the cards are reachable by keyboard, each desktop's card and Set Up… in reading order")
  func theCardsAreReachableByKeyboard() {
    #expect(DesktopCardGrid.stops(three) == [.desktop("user-id"), .desktop("vm-id"), .setUp])
    let rows = DesktopCardGrid.rows(DesktopCardGrid.stops(three))
    #expect(rows == [[.desktop("user-id"), .desktop("vm-id")], [.setUp]])
    var alone = three
    alone.offersVM = false
    #expect(DesktopCardGrid.stops(alone) == [.desktop("user-id"), .desktop("vm-id")], "no Set Up… once no VM fits")
  }

  @Test("the arrows move between the cards, a row up or down, and stop at the grid's edges")
  func theArrowsMoveBetweenTheCards() {
    let stops = DesktopCardGrid.stops(three)
    #expect(DesktopCardGrid.stop(from: .desktop("user-id"), .right, in: stops) == .desktop("vm-id"))
    #expect(DesktopCardGrid.stop(from: .desktop("vm-id"), .left, in: stops) == .desktop("user-id"))
    #expect(DesktopCardGrid.stop(from: .desktop("user-id"), .down, in: stops) == .setUp)
    #expect(DesktopCardGrid.stop(from: .setUp, .up, in: stops) == .desktop("user-id"))
    #expect(DesktopCardGrid.stop(from: .desktop("user-id"), .left, in: stops) == nil)
    #expect(DesktopCardGrid.stop(from: .desktop("vm-id"), .down, in: stops) == nil, "nothing under it")
    #expect(DesktopCardGrid.stop(from: nil, .right, in: stops) == nil, "no focus, no move")
  }

  @Test("an arrow to a desktop's card selects it; Set Up… selects none")
  func anArrowToACardSelectsIt() {
    #expect(DesktopCardStop.desktop("vm-id").desktop == "vm-id")
    #expect(DesktopCardStop.setUp.desktop == nil)
  }

  @Test("a VM not set up reads its kind, Not set up and Set Up…")
  func theSetUpCardReadsItsWords() {
    #expect(DesktopSetUpCard.title == "VM")
    #expect(DesktopSetUpCard.line == "Not set up")
    #expect(DesktopSetUpCard.button == "Set Up…")
  }

  @Test("once a VM is set up the card reads Add Another VM, never a second card of that VM")
  func theSetUpCardAddsAnother() {
    #expect(DesktopSetUpCard.anotherTitle == "Add Another VM")
    #expect(DesktopSetUpCard.anotherLine == "Another VM fits on this Mac")
  }

  @Test("selecting a VM's card shows its rows, and Second Login's shows the helper's")
  func selectingACardShowsItsRows() {
    let vm = PreviewStates.settings(PreviewStates.settingsDesktopsOne, applying: .selectDesktop("vm-id"))
    #expect(vm.desktops.selected == "vm-id")
    #expect(vm.vm == PreviewStates.settingsVMPane)
    let back = PreviewStates.settings(PreviewStates.settingsVM, applying: .selectDesktop("user-id"))
    #expect(back.desktops.selectedCard == PreviewStates.settingsSecondLoginCard)
    #expect(back.vm == nil)
  }

  @Test("Switch sits in Second Login's rows, first under When Something Goes Wrong")
  func switchSitsInSecondLoginsRows() {
    #expect(HelperRecovery.allCases == [.switchToHelper, .recover, .logOut])
    #expect(PreviewStates.settingsDesktopsOne.helper.buttons.canSwitch)
    #expect(PreviewStates.settingsDesktopsOne.vm == nil, "Second Login's rows show while it is selected")
  }

  @Test("Desktops is the first page's title, whatever the number of desktops")
  func desktopsIsTheTitle() {
    #expect(PreviewStates.settingsDesktopsOne.title == "Desktops")
    #expect(PreviewStates.settingsVM.title == "Desktops")
  }
}
