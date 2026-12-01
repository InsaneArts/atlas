import CoreGraphics
import Foundation
import Testing

@testable import AtlasApp

@Suite("VMWindowFront")
struct VMWindowFrontTests {
  /// A VMs folder of a test's own, with `record` as the run record of the VM `vm`, when given.
  ///
  /// - Parameters:
  ///   - vm: The VM's desktop ID.
  ///   - record: The record's text, or nil for none.
  /// - Returns: The folder.
  /// - Throws: When it cannot be made.
  private func vms(_ vm: String, record: String?) throws -> URL {
    let folder = FileManager.default.temporaryDirectory
      .appending(path: "vm-window-front-\(UUID().uuidString)", directoryHint: .isDirectory)
    let own = folder.appending(path: vm, directoryHint: .isDirectory)
    try FileManager.default
      .createDirectory(at: own, withIntermediateDirectories: true)
    if let record {
      try Data(record.utf8)
        .write(to: own.appending(path: "Incarnation.json"))
    }
    return folder
  }

  @Test("the Atlas VM to bring forward is the one its VM's run record names, and no other")
  func theRunnerOfTheVMBeingAdded() throws {
    let record = #"{"run":{"pid":4242,"startSeconds":1,"startMicroseconds":0,"id":"a"},"earlier":[]}"#
    let folder = try vms("vm-7f3a", record: record)
    defer {
      try? FileManager.default
        .removeItem(at: folder)
    }

    #expect(VMWindowFront.runner(of: "vm-7f3a", in: folder) == 4242)
    #expect(VMWindowFront.runner(of: "vm-other", in: folder) == nil, "another VM has no record here")
  }

  @Test("an ID that is no folder's name, or a record that cannot be read, names no process")
  func nothingUnsure() throws {
    let folder = try vms("vm-1", record: "not a record")
    defer {
      try? FileManager.default
        .removeItem(at: folder)
    }

    #expect(VMWindowFront.runner(of: "vm-1", in: folder) == nil)
    #expect(VMWindowFront.runner(of: "../vm-1", in: folder) == nil)
    #expect(VMWindowFront.runner(of: "", in: folder) == nil)
    #expect(VMWindowFront.bundle == "com.insanearts.atlas.vm")
  }

  @Test("only an ordinary window of that Atlas VM counts as on screen, not a menu bar item or another app's")
  func onScreen() {
    let owner = kCGWindowOwnerPID as String
    let layer = kCGWindowLayer as String
    let window: [String: Any] = [owner: 4242, layer: 0]
    let item: [String: Any] = [owner: 4242, layer: 25]
    let other: [String: Any] = [owner: 77, layer: 0]

    #expect(VMWindowFront.shows([item, window], of: 4242))
    #expect(!VMWindowFront.shows([item, other], of: 4242), "a menu bar item and another app's window")
    #expect(!VMWindowFront.shows([], of: 4242), "closed or minimized, it is listed nowhere")
  }

  @Test("only the Atlas VM inside this Atlas is given the front, never another app under its identifier")
  func onlyThisAtlasVM() {
    let installed = URL(fileURLWithPath: "/Applications/Atlas.app/Contents/Library/Atlas VM.app", isDirectory: true)
    let elsewhere = URL(fileURLWithPath: "/Users/someone/Downloads/Atlas VM.app", isDirectory: true)
    let dotted = URL(fileURLWithPath: "/Applications/Utilities/../Atlas.app/Contents/Library/Atlas VM.app/")

    #expect(VMWindowFront.isAtlasVM(at: installed, named: VMWindowFront.bundle, installed: installed))
    #expect(VMWindowFront.isAtlasVM(at: dotted, named: VMWindowFront.bundle, installed: installed))
    #expect(!VMWindowFront.isAtlasVM(at: elsewhere, named: VMWindowFront.bundle, installed: installed))
    #expect(!VMWindowFront.isAtlasVM(at: installed, named: "com.example.other", installed: installed))
    #expect(!VMWindowFront.isAtlasVM(at: nil, named: VMWindowFront.bundle, installed: installed))
  }
}
