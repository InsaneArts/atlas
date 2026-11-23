import Foundation

/// The outcome of one `atlas` command: whether it worked, its JSON reply,
/// and what to tell the person in one line.
public struct Outcome: Sendable {
  /// Whether the command worked.
  public let ok: Bool
  /// The reply as the command printed it (JSON), for decoding; empty when none could be read.
  public let reply: Data
  /// What to tell the person, in one line.
  public let message: String
  /// The failure's kind (`logout-held`, say), when it names one.
  public let code: String?
  /// What the failure says to do next, when it says.
  public let next: String?

  /// Creates an outcome.
  ///
  /// - Parameters:
  ///   - ok: Whether the command worked.
  ///   - reply: The reply as the command printed it.
  ///   - message: What to tell the person, in one line.
  ///   - code: The failure's kind, when it names one.
  ///   - next: What the failure says to do next, when it says.
  public init(ok: Bool, reply: Data, message: String, code: String? = nil, next: String? = nil) {
    self.ok = ok
    self.reply = reply
    self.message = message
    self.code = code
    self.next = next
  }

  /// Whether an app in the helper held a log-out up, so it may be forced.
  public var isLogOutHeld: Bool { code == "logout-held" }

  /// Whether the command's reply was read: false when it printed none, or could not start.
  public var isRead: Bool { !reply.isEmpty }

  /// The reply decoded as `type`, if it is one.
  ///
  /// - Parameter type: The reply's expected shape.
  /// - Returns: The decoded reply, or `nil` when the reply is not one.
  public func decode<T: Decodable>(_ type: T.Type) -> T? {
    let decoder = JSONDecoder()
    return try? decoder.decode(type, from: reply)
  }

  /// Read a command's output: replies go to stdout, errors to stderr. A stream that is not one reply is read by its
  /// lines, the last reply among them counted, never the `{"progress": …}` lines a long command says its steps in.
  ///
  /// - Parameters:
  ///   - status: The command's exit status.
  ///   - stdout: What it printed on standard output.
  ///   - stderr: What it printed on standard error.
  /// - Returns: The outcome; a command that printed no JSON failed with its standard error as the message.
  public static func parse(status: Int32, stdout: Data, stderr: Data) -> Outcome {
    for data in [stdout, stderr] where !data.isEmpty {
      // Output that is not the reply is skipped: the other stream, or the fallback below, tells what happened.
      guard let (reply, read) = Self.reply(in: data) else { continue }
      let worked = status == 0 && reply.ok != false
      return Outcome(
        ok: worked,
        reply: read,
        message: worked ? "Done" : (reply.error ?? "It did not work"),
        code: worked ? nil : reply.code,
        next: worked ? nil : reply.next
      )
    }
    let text = String(decoding: stderr, as: UTF8.self)
      .trimmingCharacters(in: .whitespacesAndNewlines)
    return Outcome(ok: false, reply: Data(), message: text.isEmpty ? "Atlas did not answer" : text)
  }

  /// The reply `data` holds, and its own bytes: all of it when it is one, else its last line that is one and not a
  /// progress line.
  ///
  /// - Parameter data: One stream of the command's output.
  /// - Returns: The reply and its bytes, or nil when it holds none.
  private static func reply(in data: Data) -> (OutcomeReply, Data)? {
    let decoder = JSONDecoder()
    if !isProgress(data), let reply = try? decoder.decode(OutcomeReply.self, from: data) { return (reply, data) }
    let lines = data.split(separator: UInt8(ascii: "\n"))
      .map { Data($0) }
    for line in lines.reversed() where !isProgress(line) {
      if let reply = try? decoder.decode(OutcomeReply.self, from: line) { return (reply, line) }
    }
    return nil
  }

  /// Whether `line` is a step a long command says as it goes: an object with `progress` as its only key.
  ///
  /// - Parameter line: One line of output.
  /// - Returns: Whether it is a progress line.
  private static func isProgress(_ line: Data) -> Bool {
    guard let object = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else { return false }
    return object.count == 1 && object["progress"] != nil
  }
}
