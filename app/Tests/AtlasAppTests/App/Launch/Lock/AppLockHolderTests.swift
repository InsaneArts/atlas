import Darwin
import Foundation
import Testing

@testable import AtlasApp

@Suite("AppLockHolder")
struct AppLockHolderTests {
  /// The installed app's executable, as the app from before the update ran it.
  private let before = ExecutableFile(path: "/Applications/Atlas.app/Contents/MacOS/AtlasApp", device: 16, inode: 100)
  /// The same path once the update swapped the bundle in.
  private let after = ExecutableFile(path: "/Applications/Atlas.app/Contents/MacOS/AtlasApp", device: 16, inode: 200)

  @Test("an older instance running when the new one starts is asked to quit, and the new one takes its place")
  func anOlderInstanceIsReplaced() throws {
    let older = AppRecord(pid: 4242, start: [1_700_000_000, 5], executable: before)
    let data = try #require(older.data)
    let read = try #require(AppRecord(data))
    #expect(read == older, "the record reads back as written")
    #expect(AppLockHolder.of(read, running: true, mine: after) == .replaced(older))
  }

  @Test("an app from a build that recorded no executable is older, and is replaced")
  func aRecordWithNoExecutableIsOlder() throws {
    let written = try #require(AppRecord(Data(#"{"pid": 4242, "start": [1700000000, 5]}"#.utf8)))
    #expect(written.executable == nil)
    #expect(AppLockHolder.of(written, running: true, mine: after) == .replaced(written))
  }

  @Test("the same build running keeps the lock, and so does one started from elsewhere")
  func theSameBuildKeepsTheLock() {
    let same = AppRecord(pid: 4242, start: [1_700_000_000, 5], executable: after)
    let elsewhere = AppRecord(
      pid: 4242,
      start: [1_700_000_000, 5],
      executable: ExecutableFile(path: "/Users/me/Applications/Atlas.app/Contents/MacOS/AtlasApp", device: 16, inode: 9)
    )
    #expect(AppLockHolder.of(same, running: true, mine: after) == .kept)
    #expect(AppLockHolder.of(elsewhere, running: true, mine: after) == .kept)
    #expect(AppLockHolder.of(same, running: true, mine: nil) == .kept, "an app that can't read its own file leaves")
  }

  @Test("a record of no running app is not known yet, and nothing is asked of it")
  func aRecordOfNoRunningAppIsUnknown() {
    let gone = AppRecord(pid: 4242, start: [1_700_000_000, 5], executable: before)
    #expect(AppLockHolder.of(gone, running: false, mine: after) == .unknown)
    #expect(AppLockHolder.of(nil, running: false, mine: after) == .unknown)
  }

  @Test("this process's record names it running, and a later start of its number never")
  func thisProcessRunsByItsStart() throws {
    let this = try #require(AppRecord.this(running: after))
    #expect(this.pid == getpid())
    #expect(this.isRunning)
    let later = AppRecord(pid: this.pid, start: [this.start[0] + 1, this.start[1]], executable: after)
    #expect(!later.isRunning)
  }
}
