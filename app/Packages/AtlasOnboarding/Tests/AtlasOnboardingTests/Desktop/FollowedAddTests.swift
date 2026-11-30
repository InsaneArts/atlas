import AtlasOnboardingTesting
import Foundation
import Testing

@testable import AtlasOnboarding

@Suite("FollowedAdd")
struct FollowedAddTests {
  /// The VM `vm-2` being added beside Second Login, as the status reply names it.
  private func adding() throws -> VMFacts {
    var named = listedVM()
    named["ready"] = false
    return try #require(try besideHelper(adding: named).adding)
  }

  /// The list of this account's desktops with Second Login and `vms`.
  private func listed(_ vms: [[String: Any]]) throws -> DesktopListing {
    try #require(DesktopListing(json: try listing(vms)))
  }

  @Test("a VM is followed only while it is being added")
  func onlyWhileBeingAdded() throws {
    let followed = try #require(FollowedAdd(try adding()))
    #expect(followed.id == "2c3d4e5f6a7b8c9d0e1f2a3b" && followed.name == "vm-2")
    #expect(FollowedAdd(nil) == nil)
    #expect(FollowedAdd(try onVM(vm(adding: false, ready: true)).vm) == nil, "an added VM is followed by the facts")
  }

  @Test("while the list shows it being added, its add goes on, with the VM as the list reads it now")
  func goingOn() throws {
    let followed = try #require(FollowedAdd(try adding()))
    let installing = listedVM(
      progress: ["phase": "installing", "received": NSNull(), "total": NSNull(), "fraction": 0.6]
    )
    guard case .goingOn(let vm) = followed.standing(in: try listed([installing])) else {
      Issue.record("an add the list shows is going on")
      return
    }
    #expect(vm.progress?.installed == 0.6)
    #expect(followed.isVM(vm))
  }

  @Test("once the list shows it made, it is added, under the name it is listed with")
  func added() throws {
    let followed = try #require(FollowedAdd(try adding()))
    let made = listedVM(name: "work", lifecycle: "created", listed: true, steps: [])
    guard case .added(let vm) = followed.standing(in: try listed([made])) else {
      Issue.record("a VM the list shows as created is added")
      return
    }
    #expect(vm.name == "work" && !vm.isBeingAdded)
  }

  @Test("a VM the list no longer shows, or shows being removed, is gone, never added")
  func gone() throws {
    let followed = try #require(FollowedAdd(try adding()))
    #expect(followed.standing(in: try listed([])) == .gone)
    #expect(followed.standing(in: try listed([listedVM(lifecycle: "removing", listed: true)])) == .gone)
    let another = listedVM(id: "ffff4e5f6a7b8c9d0e1f2a3b", lifecycle: "created", listed: true)
    #expect(followed.standing(in: try listed([another])) == .gone, "another VM under its name is not it")
  }

  @Test("a VM the facts gave no ID is found by its name")
  func foundByName() throws {
    let unnamed = try #require(FollowedAdd(try #require(try besideHelper(adding: vm()).adding)))
    #expect(unnamed.id.isEmpty)
    let made = listedVM(name: "vm", lifecycle: "created", listed: true)
    guard case .added = unnamed.standing(in: try listed([made])) else {
      Issue.record("found by its name")
      return
    }
  }

  @Test("the command's own lists say where a followed add stands: going on, then made, or gone")
  func theCommandsOwnLists() throws {
    let followed = try #require(FollowedAdd(try CapturedReplies.named(CapturedReplies.addingAtAllow)))
    #expect(followed.id == "2c3d4e5f6a7b8c9d0e1f2a3b" && followed.name == "vm-2")
    guard case .goingOn(let set) = followed.standing(in: try CapturedReplies.listing(CapturedReplies.listSetUp))
    else {
      Issue.record("the list still shows it being added")
      return
    }
    #expect(set.stage == .check)
    guard case .added(let made) = followed.standing(in: try CapturedReplies.listing(CapturedReplies.listMade))
    else {
      Issue.record("the list shows it made")
      return
    }
    #expect(made.name == "vm-2" && !made.isBeingAdded)
    #expect(followed.standing(in: try CapturedReplies.listing(CapturedReplies.listWithoutIt)) == .gone)
  }

  @Test("the VM followed is alone only while the list shows no other VM: made, being removed or being added")
  func aloneOnlyWithNoOtherVM() throws {
    let followed = try #require(FollowedAdd(try adding()))
    #expect(followed.isAlone(in: try listed([listedVM()])), "the Second Login beside it is no VM")
    let other = "39914d6c5c8d0c9d0b60b50a"
    for lifecycle in ["created", "removing", "adding"] {
      let another = listedVM(name: "work", id: other, lifecycle: lifecycle, listed: true)
      #expect(!followed.isAlone(in: try listed([another, listedVM()])), "beside a VM that is \(lifecycle)")
    }
    #expect(!followed.isAlone(in: try listed([])), "a list that does not show it says nothing of it")
  }

  @Test("the command's own lists show the VM alone, with a Second Login in the settings and with none")
  func aloneInTheCommandsOwnLists() throws {
    let followed = try #require(FollowedAdd(try CapturedReplies.named(CapturedReplies.addingAtAllow)))
    #expect(followed.isAlone(in: try CapturedReplies.listing(CapturedReplies.listAtAllow)))
    #expect(followed.isAlone(in: try CapturedReplies.listing(CapturedReplies.listBeforeListed)))
    #expect(followed.isAlone(in: try CapturedReplies.listing(CapturedReplies.listAloneListed)))
    #expect(!followed.isAlone(in: try CapturedReplies.listing(CapturedReplies.listWithoutIt)))
  }
}
