import AtlasStatus

/// What Atlas says outside its windows: each notification's title, body and actions.
/// `nonisolated`: constants and a pure function, which Notification Center's delegate reads off the main actor.
nonisolated enum NotificationWords {
  /// The notification's one action, which recovers the helper without opening Atlas: it runs the alert's own
  /// recovery, with its guards, without asking first. A click on the notification itself opens Atlas.
  static let recover = "Recover"
  /// The helper needs you's kind, which carries its action.
  static let attentionCategory = "atlas.attention"
  /// Recover's identifier, as Notification Center hands it back.
  static let recoverAction = "atlas.recover"
  /// An earlier Open Atlas action's identifier, as Notification Center may still hand it back: it opens Atlas.
  static let openAction = "atlas.open"
  /// Agents wait's one action, which lets agents go on as the panel's Resume does.
  static let resume = "Resume"
  /// Agents wait's kind, which carries Resume.
  static let resumeCategory = "atlas.agents-wait"
  /// Resume's identifier, as Notification Center hands it back.
  static let resumeAction = "atlas.resume"
  /// The helper needs you's title, for every reason.
  static let needsYou = "The helper needs you"

  /// A notification's words.
  struct Note: Equatable {
    /// The bold first line.
    let title: String
    /// The sentence under it.
    let body: String
    /// Whether it carries The helper needs you's action.
    let acts: Bool
    /// Whether it plays a sound: not for news the person needn't act on, such as the helper logging out.
    var sounds = true
    /// Whether it carries Resume in place of The helper needs you's action.
    var resumes = false
  }

  /// The words for what Atlas tells the person: The helper needs you says the reason and nothing more, since its
  /// action says what to do next. The helper logging out is told quietly, with no sound.
  ///
  /// - Parameter notice: What to tell them.
  /// - Returns: The notification's title and body.
  static func note(_ notice: RecoveryNotice) -> Note {
    switch notice {
    case .unfinished:
      Note(
        title: needsYou,
        body: "An action may not have finished in the helper.",
        acts: true
      )
    case .inputStopped:
      Note(
        title: needsYou,
        body: "Mouse and keyboard stopped in the helper.",
        acts: true
      )
    case .loggedOut:
      Note(
        title: "The helper logged out",
        body: "Agents can't use it until you log in to it again.",
        acts: false,
        sounds: false
      )
    case .agentsWait(let reason):
      Note(title: "Agents are waiting", body: reason, acts: false, resumes: true)
    }
  }

  /// The words when a Recover started from the notification did not run: The helper needs you again, saying why.
  ///
  /// - Parameter reason: Why, in plain words.
  /// - Returns: The notification's title and body.
  static func refusal(_ reason: String) -> Note {
    Note(title: needsYou, body: reason, acts: true)
  }
}
