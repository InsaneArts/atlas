import Foundation
import Testing

@testable import AtlasApp

@Suite("ExecutableFile")
struct ExecutableFileTests {
  @Test("an app's executable reads as replaced once another file is renamed over it, never while it stays")
  func anExecutableSwappedByRenameIsReplaced() throws {
    let folder = FileManager.default.temporaryDirectory
      .appending(path: "atlas-executable-\(UUID().uuidString)")
    try FileManager.default
      .createDirectory(at: folder, withIntermediateDirectories: true)
    defer {
      try? FileManager.default
        .removeItem(at: folder)
    }
    let installed = folder.appending(path: "AtlasApp")
    let staged = folder.appending(path: "AtlasApp.new")
    try Data("before".utf8)
      .write(to: installed)
    let running = try #require(ExecutableFile.at(installed))
    #expect(!running.isReplaced)
    try Data("after".utf8)
      .write(to: staged)
    #expect(rename(staged.path, installed.path) == 0)
    #expect(running.isReplaced)
    try FileManager.default
      .removeItem(at: installed)
    #expect(!running.isReplaced, "nothing there to read is not a replacement")
  }
}
