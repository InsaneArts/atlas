import AtlasOnboardingTesting
import Foundation
import Testing

@testable import AtlasOnboarding

@Suite("DesktopListing")
struct DesktopListingTests {
  /// The steps of an add done once Atlas in the VM is connected, before the VM's window opens.
  private static let made = [
    "agent", "created", "started", "enrolled", "installed", "listed", "keeper", "paired", "closed",
  ]

  /// A VM being added at each point of its add, as the command writes it.
  private static var readings: [[String: Any]] {
    [
      listedVM(steps: []),
      listedVM(progress: ["phase": "checking", "received": NSNull(), "total": NSNull(), "fraction": NSNull()]),
      listedVM(
        progress: ["phase": "downloading", "received": 12_400_000_000, "total": 25_600_000_000, "fraction": 0.484]
      ),
      listedVM(progress: ["phase": "installing", "received": NSNull(), "total": NSNull(), "fraction": 0.19]),
      listedVM(listed: true, steps: made),
      listedVM(
        listed: true,
        steps: made + ["shown"],
        setup: "waiting",
        allowed: ["screenCapture": true, "accessibility": false, "asking": false, "checking": false]
      ),
      listedVM(
        listed: true,
        steps: made + ["shown"],
        setup: "waiting",
        allowed: ["screenCapture": true, "accessibility": true, "asking": true, "checking": false]
      ),
      listedVM(listed: true, steps: made + ["shown", "allowed", "hidden", "ready"], setup: "done"),
      listedVM(
        progress: ["phase": "installing", "received": NSNull(), "total": NSNull(), "fraction": 0.4],
        running: false,
        failure: "The VM's disk could not be made."
      ),
      listedVM(running: nil),
    ]
  }

  /// The VM a list of `reading` alone names as being added.
  private func added(_ reading: [String: Any]) throws -> VMFacts {
    try #require(DesktopListing(json: try listing([reading]))?.beingAdded)
  }

  /// The commands' own replies at four moments of one add: the list, and what the status named as `adding` then.
  private static let captured = [
    (list: CapturedReplies.listBeforeListed, adding: CapturedReplies.addingBeforeListed),
    (list: CapturedReplies.listAtAllow, adding: CapturedReplies.addingAtAllow),
    (list: CapturedReplies.listSetUp, adding: CapturedReplies.addingSetUp),
    (list: CapturedReplies.listStopped, adding: CapturedReplies.addingStopped),
  ]

  @Test("the command's own list and the status' own adding write the VM with the same fields and the same values")
  func theCommandsWriteTheSameFields() throws {
    for moment in Self.captured {
      let entry = try CapturedReplies.entry(in: moment.list)
      var named = try CapturedReplies.object(moment.adding)
      #expect(named.removeValue(forKey: "ready") as? Bool == false, "the status adds only whether it is ready")
      #expect(Set(named.keys) == Set(entry.keys))
      #expect(NSDictionary(dictionary: named).isEqual(to: entry))
    }
  }

  @Test("the command's own list reads as the very VM the status' own adding of that moment reads as")
  func theCommandsOwnRepliesReadAlike() throws {
    for moment in Self.captured {
      let listed = try CapturedReplies.listing(moment.list)
      #expect(listed.beingAdded == (try CapturedReplies.named(moment.adding)))
      #expect(listed.beingAdded != nil)
    }
  }

  @Test("what the window reads of the command's own lists: who the VM is, how far, what waits, why it stopped")
  func theCommandsOwnListsRead() throws {
    let early = try #require(try CapturedReplies.listing(CapturedReplies.listBeforeListed).beingAdded)
    #expect(early.id == "2c3d4e5f6a7b8c9d0e1f2a3b" && early.name == "vm-2" && early.isBeingAdded)
    #expect(early.stage == .download && early.progress == nil)
    #expect(VMAdd.of(early, runningHere: false, failedHere: nil) == .running)
    let allowing = try #require(try CapturedReplies.listing(CapturedReplies.listAtAllow).beingAdded)
    #expect(allowing.stage == .allow && allowing.allowSteps == [.done, .current] && allowing.asksAgain)
    #expect(allowing.makingSteps == [.done, .done, .done, .done])
    let set = try #require(try CapturedReplies.listing(CapturedReplies.listSetUp).beingAdded)
    #expect(set.stage == .check && !set.asksAgain)
    let stopped = try #require(try CapturedReplies.listing(CapturedReplies.listStopped).beingAdded)
    let why = "The VM could not be made: its disk could not be written."
    #expect(VMAdd.of(stopped, runningHere: false, failedHere: nil) == .failed(why))
  }

  @Test("the command's own lists name the add with no Second Login too, and none once the VM is made or gone")
  func theCommandsOwnListsNameTheAdd() throws {
    let first = try CapturedReplies.listing(CapturedReplies.listAloneBeforeListed)
    #expect(first.beingAdded?.name == "vm-2" && first.vms.count == 1)
    #expect(try CapturedReplies.listing(CapturedReplies.listAloneListed).beingAdded?.name == "vm-2")
    let made = try CapturedReplies.listing(CapturedReplies.listMade)
    #expect(made.beingAdded == nil && made.vms.first?.lifecycle == "created")
    #expect(try CapturedReplies.listing(CapturedReplies.listWithoutIt).vms.isEmpty)
  }

  @Test("the samples these suites build write a VM with the very fields the command writes")
  func theSamplesHaveTheCommandsFields() throws {
    // Only the power differs: no Atlas VM answered the command, and one answers the samples.
    var real = try CapturedReplies.entry(in: CapturedReplies.listBeforeListed)
    var sample = listedVM()
    #expect(real.removeValue(forKey: "power") != nil && sample.removeValue(forKey: "power") != nil)
    #expect(NSDictionary(dictionary: sample).isEqual(to: real))
    let stopped = try CapturedReplies.entry(in: CapturedReplies.listStopped)
    #expect(Set(listedVM(failure: "It stopped.").keys) == Set(stopped.keys))
    let made = try CapturedReplies.entry(in: CapturedReplies.listMade)
    #expect(Set(listedVM(lifecycle: "created", listed: true).keys) == Set(made.keys))
  }

  @Test("a VM the list shows is read exactly as the status reply's adding reads it, at every point of an add")
  func theListReadsAsTheStatusDoes() throws {
    for reading in Self.readings {
      var named = reading
      named["ready"] = false
      let status = try besideHelper(adding: named)
      let listed = try #require(DesktopListing(json: try listing([reading])))
      #expect(listed.beingAdded == status.adding, "\(reading)")
      #expect(listed.beingAdded != nil)
    }
  }

  @Test("every field the window shows of an add comes through the list: who it is, how far, what waits, why it stopped")
  func everyFieldComesThrough() throws {
    let downloading = try added(Self.readings[2])
    #expect(downloading.id == "2c3d4e5f6a7b8c9d0e1f2a3b" && downloading.name == "vm-2")
    #expect(downloading.isBeingAdded && downloading.stage == .download)
    #expect(downloading.progress?.received == 12_400_000_000 && downloading.progress?.total == 25_600_000_000)
    #expect(VMAdd.of(downloading, runningHere: false, failedHere: nil) == .running)
    let installing = try added(Self.readings[3])
    #expect(installing.stage == .install && installing.progress?.installed == 0.19)
    let allowing = try added(Self.readings[5])
    #expect(allowing.stage == .allow && allowing.allowSteps == [.done, .current])
    #expect(allowing.makingSteps == [.done, .done, .done, .done])
    let asking = try added(Self.readings[6])
    #expect(asking.asksAgain, "what macOS asks once more in the VM's window")
    let set = try added(Self.readings[7])
    #expect(set.stage == .check)
    let failed = try added(Self.readings[8])
    #expect(failed.failure == "The VM's disk could not be made.")
    #expect(
      VMAdd.of(failed, runningHere: false, failedHere: nil) == .failed("The VM's disk could not be made.")
    )
  }

  @Test("only a VM being added is named as the add: never a Second Login, nor a VM made or being removed")
  func onlyAVMBeingAdded() throws {
    let made = listedVM(name: "work", id: "39914d6c5c8d0c9d0b60b50a", lifecycle: "created", listed: true, steps: [])
    let removing = listedVM(name: "old", id: "aaaa4d6c5c8d0c9d0b60b50a", lifecycle: "removing", listed: true)
    #expect(DesktopListing(json: try listing([]))?.beingAdded == nil)
    #expect(DesktopListing(json: try listing([made, removing]))?.beingAdded == nil)
    let listed = try #require(DesktopListing(json: try listing([made, removing, listedVM()])))
    #expect(listed.beingAdded?.name == "vm-2")
    #expect(listed.vms.map(\.vm.name) == ["work", "old", "vm-2"], "the Second Login is no VM")
  }

  @Test("a reply that lists no desktops is no list")
  func notAList() throws {
    let refusal = try JSONSerialization.data(withJSONObject: ["ok": false, "error": "The settings do not load."])
    #expect(DesktopListing(json: refusal) == nil)
    #expect(DesktopListing(json: Data("not JSON".utf8)) == nil)
    #expect(DesktopListing(json: try listing([], secondLogin: false))?.vms.isEmpty == true)
  }
}
