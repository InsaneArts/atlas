import AtlasCommands
import AtlasOnboarding
import Foundation

/// The choice of where agents work, and the VM's add, which runs as a command that outlives the window: its progress
/// is read back, so a window opened again finds it where it is and follows it to its end. While an add goes on the
/// window follows it with readings of the desktops alone, closely while it moves by itself with no other VM listed and
/// less often otherwise, and the full reading keeps its own pace; and the window comes back to the front once for each
/// add it asked for, as that add leaves Atlas's approval window, unless the VM's own window is where the person goes
/// on.
extension OnboardingController {
  /// Continue on the choice: Second Login's account choice comes next, or the VM's add begins.
  func continueDesktop() {
    guard let kind = snapshot.shownDesktop else { return }
    snapshot.choices.desktop = kind
    if kind == .vm { addVM() }
  }

  /// Opened from Settings' Add a Desktop…: the window chooses a desktop to add beside those set up, and follows that
  /// add.
  func addDesktop() {
    snapshot.choices.adding = true
    snapshot.choices.started = true
    refresh()
  }

  /// Asks for the VM's add, or for the add under way to go on, named as the facts name it: the person allows it in the
  /// approval window. Never a second one while this window's runs or the facts say one runs, and none once the window
  /// has closed. Only the wait ends with the window; the add goes on.
  ///
  /// The approval window is another app, which takes the front: the window owes the person its coming back once that
  /// add has left it (``comeForwardOnce()``), at the latest as the add's command ends, whatever it came to. An add
  /// asked to go on from its allow stage owes none: the VM's own window is where the person goes on, open still or
  /// opened again as the add goes on, and this window would cover it.
  func addVM() {
    guard !closed, adding == nil, snapshot.vmAdd != .running else { return }
    snapshot.addingHere = true
    snapshot.addFailure = nil
    frontOwed = !snapshot.vmWindowMayBeOpen
    followAdd()
    let name = snapshot.vm?.name
    let action = Action.addVM(name: name?.isEmpty == false ? name : nil)
    let folder = dependencies.commandsFolder
    adding = Task {
      let outcome = await commands.runLasting(action, keeping: folder)
      adding = nil
      guard !closed, !Task.isCancelled else { return }
      snapshot.addingHere = false
      // Its error's words, never its output: an add that said none Atlas could read fails with the window's line.
      if !outcome.ok { snapshot.addFailure = OnboardingWords.addReason(outcome) }
      // Once added, the VM is no longer one being added: the window follows it by the name the add gave it.
      if outcome.ok, snapshot.choices.adding {
        snapshot.choices.added = outcome.decode(DesktopAdded.self)?.name ?? name ?? snapshot.vm?.name
      }
      comeForwardOnce()
      followAdd()
      refresh()
    }
    refresh()
  }

  /// Says how closely follow readings keep up with the VM's add (``OnboardingSnapshot/addWork``): at the close pace
  /// while it moves by itself and its VM is the only one listed, every ``ReadingPace/waitingEvery`` while it waits for
  /// the person, in the approval window or the VM's own, or another VM is listed beside it, and not at all once none
  /// goes on. The full reading's pace is never the add's.
  func followAdd() {
    pace.follow(snapshot.addWork)
  }

  /// After a reading: the add this window asked for has left the approval window once the facts say its process
  /// makes the VM, which the add's record says only once the person allowed it. The window then comes back to the
  /// front.
  func noteAddLeftApproval() {
    if snapshot.addRunsByFacts { comeForwardOnce() }
  }

  /// A full reading's facts, before they land. The window follows the VM they name as being added. When they no
  /// longer name the one it followed, a status cannot say what became of it: that VM stays as it was, and a follow
  /// reading is asked for at once, which settles its end (``follow(_:)``), so no screen in between shows.
  ///
  /// - Parameter facts: The facts just read, not shown yet.
  /// - Returns: The facts to show.
  func keepingFollowedAdd(in facts: OnboardingFacts) -> OnboardingFacts {
    let named = facts.followedVM(snapshot.choices)
    guard let followed = followedAdd, !followed.isVM(named), snapshot.choices.added == nil else {
      remember(named)
      return facts
    }
    pace.askFollow()
    return facts.following(snapshot.vm, choices: snapshot.choices)
  }

  /// Takes a follow reading in: only the VM whose add the window follows changes, by its desktop ID. While its add
  /// goes on, the VM is as the list reads it now. Added: its check comes next, as after an add this window asked for.
  /// Gone with no VM made: the download says why, with Try Again, never the choice. Either end asks for a full reading
  /// at once, as the rest of the facts changed with it. An add this window asked for, which the facts name no VM for
  /// yet, is the first VM the list shows being added.
  ///
  /// The list also says whether the VM followed is the only one (``OnboardingSnapshot/addAlone``), which the pace of
  /// the readings after it goes by.
  ///
  /// - Parameter list: The desktops as `atlas desktop list` reports them now.
  func follow(_ list: DesktopListing) {
    settle(list)
    snapshot.addAlone = followedAdd?.isAlone(in: list) ?? false
  }

  /// Puts what `list` says of the followed add in the facts, and ends the following once the add has ended.
  ///
  /// - Parameter list: The desktops as `atlas desktop list` reports them now.
  private func settle(_ list: DesktopListing) {
    guard let followed = followedAdd else {
      if snapshot.addingHere, snapshot.vm == nil, let vm = list.beingAdded { follow(vm) }
      return
    }
    switch followed.standing(in: list) {
    case .goingOn(let vm): follow(vm)
    case .added(let vm):
      // Beside the desktops set up the window goes on by the VM's name; a first setup's facts name the VM itself.
      if snapshot.choices.adding { snapshot.choices.added = vm.name }
      follow(snapshot.choices.adding ? nil : vm)
      refresh()
    case .gone:
      follow(nil)
      showAddGone()
      refresh()
    }
  }

  /// Puts `vm` in place of the VM the window follows, and nothing else of the facts.
  ///
  /// - Parameter vm: The VM as read now, or nil once the window follows none.
  private func follow(_ vm: VMFacts?) {
    snapshot.facts = snapshot.facts.following(vm, choices: snapshot.choices)
    remember(vm)
  }

  /// Follows the add of `vm` from now, or none. What a list said of another add, or of none, no longer holds: until
  /// a list shows this VM alone, its add is not followed closely.
  ///
  /// - Parameter vm: The VM the readings name now, or nil for none.
  private func remember(_ vm: VMFacts?) {
    let followed = FollowedAdd(vm)
    if followed != followedAdd { snapshot.addAlone = false }
    followedAdd = followed
  }

  /// The add the window followed is gone with no VM made: the window stays on the VM's path, on the download, which
  /// says so with Try Again. While this window's own add still runs, its end says why instead.
  private func showAddGone() {
    snapshot.choices.started = true
    snapshot.choices.desktop = .vm
    if !snapshot.addingHere { snapshot.addFailure = OnboardingWords.vmGone }
  }

  /// Asks the window back to the front, once for each add it asked for: never again as the readings go on, so the
  /// window takes the front from nothing the person turned to since. From the add's allow stage on the VM's own
  /// window is where they go on, and this one would cover it or take the keyboard from it: what is owed is then
  /// dropped, never kept for later.
  private func comeForwardOnce() {
    guard frontOwed, !closed else { return }
    frontOwed = false
    guard !snapshot.vmWindowMayBeOpen else { return }
    frontAsks += 1
  }
}
