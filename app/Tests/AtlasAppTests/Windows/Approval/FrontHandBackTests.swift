import Foundation
import Testing

@testable import AtlasApp

@Suite("FrontHandBack")
struct FrontHandBackTests {
  /// The processes a hand-back brought forward, in order.
  final class Activated {
    /// The processes, in order.
    var pids: [pid_t] = []
    /// The VMs whose Atlas VM was given the front, by desktop ID, in order.
    var vms: [String] = []
  }

  /// Where the approval window's own app is on disk.
  private static let app = URL(fileURLWithPath: "/Applications/Atlas.app", isDirectory: true)

  /// An instance of the approval window's own app.
  ///
  /// - Parameters:
  ///   - pid: Its process.
  ///   - showsWindows: Whether it shows windows.
  /// - Returns: The running app.
  private static func atlas(_ pid: pid_t, showsWindows: Bool = true) -> RunningAtlas {
    RunningAtlas(pid: pid, bundle: app, showsWindows: showsWindows)
  }

  /// A hand-back from process 10, an instance of that app, over `running`, recording what it brings forward.
  ///
  /// - Parameters:
  ///   - running: The apps running under Atlas's identifier.
  ///   - activated: Where the processes brought forward are kept.
  ///   - vmFound: Whether a VM's Atlas VM is found to give the front to.
  /// - Returns: The hand-back.
  private static func handBack(
    _ running: [RunningAtlas],
    into activated: Activated,
    vmFound: Bool = true
  ) -> FrontHandBack {
    FrontHandBack(
      running: { running },
      own: 10,
      bundle: app,
      activate: { activated.pids.append($0) },
      showVM: { vm in
        activated.vms.append(vm)
        return vmFound
      }
    )
  }

  @Test("the front goes to the other Atlas that shows windows, never to the approval window's own app")
  func theOtherAtlasComesForward() {
    let activated = Activated()
    Self.handBack([Self.atlas(10), Self.atlas(30)], into: activated)()
    #expect(activated.pids == [30])
  }

  @Test("Atlas in the menu bar alone has no window to bring forward, so nothing takes the front from the next app")
  func theMenuBarAloneIsLeft() {
    let activated = Activated()
    Self.handBack([Self.atlas(20, showsWindows: false), Self.atlas(10)], into: activated)()
    #expect(activated.pids.isEmpty)
  }

  @Test("with no other Atlas running, nothing is brought forward")
  func aloneNothingComesForward() {
    let activated = Activated()
    Self.handBack([Self.atlas(10)], into: activated)()
    Self.handBack([], into: activated)()
    #expect(activated.pids.isEmpty)
  }

  @Test("among several, the one that shows windows is picked, and only one is brought forward")
  func oneIsPicked() {
    let running = [Self.atlas(20, showsWindows: false), Self.atlas(10), Self.atlas(30), Self.atlas(40)]
    #expect(FrontHandBack.other(among: running, own: 10, bundle: Self.app) == Self.atlas(30))
    let activated = Activated()
    Self.handBack(running, into: activated)()
    #expect(activated.pids == [30])
  }

  @Test("an answer that opens a VM's window hands the front to that VM's Atlas VM, never to Atlas over it")
  func theVMWindowComesForward() {
    let activated = Activated()
    Self.handBack([Self.atlas(10), Self.atlas(30)], into: activated)(opening: "vm-7f3a")
    #expect(activated.vms == ["vm-7f3a"])
    #expect(activated.pids.isEmpty, "Atlas's windows would cover the VM's")
  }

  @Test("when that VM's Atlas VM cannot be found, the front goes back to Atlas as for any other answer")
  func noAtlasVMFallsBack() {
    let activated = Activated()
    Self.handBack([Self.atlas(10), Self.atlas(30)], into: activated, vmFound: false)(opening: "vm-7f3a")
    #expect(activated.vms == ["vm-7f3a"])
    #expect(activated.pids == [30])
  }

  @Test("an app under Atlas's identifier that is not this app on disk is never handed the front")
  func anotherAppUnderTheIdentifierIsLeft() {
    let copy = URL(fileURLWithPath: "/Users/someone/Downloads/Atlas.app", isDirectory: true)
    let elsewhere = RunningAtlas(pid: 30, bundle: copy, showsWindows: true)
    let unsaid = RunningAtlas(pid: 40, bundle: nil, showsWindows: true)
    let activated = Activated()
    Self.handBack([Self.atlas(10), elsewhere, unsaid], into: activated)()
    #expect(activated.pids.isEmpty, "no other instance of this app runs, so nothing is handed back")
    Self.handBack([Self.atlas(10), elsewhere, unsaid, Self.atlas(50)], into: activated)()
    #expect(activated.pids == [50], "past the others, to the one that is this app")
  }

  @Test("the same app is the same however its path is written: with or without the folder's slash, or dots in it")
  func theSameAppHoweverWritten() {
    let plain = RunningAtlas(pid: 30, bundle: URL(fileURLWithPath: "/Applications/Atlas.app"), showsWindows: true)
    let dotted = RunningAtlas(
      pid: 30,
      bundle: URL(fileURLWithPath: "/Applications/Utilities/../Atlas.app/"),
      showsWindows: true
    )
    #expect(plain.runs(Self.app) && dotted.runs(Self.app))
    #expect(!plain.runs(URL(fileURLWithPath: "/Applications/Atlas VM.app", isDirectory: true)))
    #expect(!RunningAtlas(pid: 30, bundle: nil, showsWindows: true).runs(Self.app))
  }
}
