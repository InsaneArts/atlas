/// What an `atlas` command printed as its reply: whether it worked, and when it did not, why, its kind and what to do
/// next.
struct OutcomeReply: Decodable {
  /// Whether the command worked; missing counts as worked when it exited 0.
  let ok: Bool?
  /// What went wrong, in words, when it did not work.
  let error: String?
  /// What went wrong, as a code, when it did not work.
  let code: String?
  /// What to do next, in words, when it did not work and says.
  let next: String?
}
