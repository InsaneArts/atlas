extension ApprovalState {
  /// The alert the window draws: what is asked as its title, who asked and what it means as its message, Allow and
  /// Don't Allow as its buttons, and where the answer stands in place. A destructive request asks as a destructive
  /// alert does, Don't Allow its default. Once nothing is left to answer, its one way out closes the window. An
  /// allowed add never shows as done (``showsAnswer``): its card stays as while the answer was kept.
  public var card: AlertCardState<ApprovalChoice> {
    switch phase {
    case .loading:
      AlertCardState(
        title: "Reading the request…",
        message: "Atlas shows what it asks in a moment.",
        buttons: [AlertCardButton(id: .refuse, title: Self.refuseWord, role: .safeCancel)]
      )
    case .asking:
      asked
    case .answering(let choice):
      keeping(choice)
    case .answered(let allowed):
      showsAnswer ? kept(allowed: allowed) : keeping(.allow)
    case .answeredEarlier(let answer):
      AlertCardState(
        title: asked.title,
        message: Self.earlier(answer),
        buttons: [closeButton]
      )
    case .expired:
      AlertCardState(
        title: "This request expired",
        message: "Nothing changes. Ask again if you still want this.",
        buttons: [closeButton]
      )
    case .failed(let reason):
      AlertCardState(
        title: operation == nil ? "Atlas can't show this request" : asked.title,
        message: operation == nil ? "" : asked.message,
        buttons: [closeButton],
        phase: .refused(message: reason)
      )
    }
  }

  /// Whether the answer just kept shows, with its check and Done, for a moment before the window closes: every kept
  /// answer but an allowed add. Allowing an add only begins it, and making the VM takes long after, so a check and
  /// Done here would read as the VM made; its window closes at once, and where the add was asked says how far it is.
  public var showsAnswer: Bool {
    guard case .answered(let allowed) = phase else { return false }
    return !(allowed && operation == .add)
  }

  /// The alert while the answer `choice` is kept: its buttons wait, the one that answers holding a spinner.
  ///
  /// - Parameter choice: The answer being kept.
  /// - Returns: The alert.
  private func keeping(_ choice: ApprovalChoice) -> AlertCardState<ApprovalChoice> {
    AlertCardState(
      title: asked.title,
      message: asked.message,
      buttons: asked.buttons,
      phase: .running(label: choice == .allow ? "Allowing…" : "Not Allowing…")
    )
  }

  /// The alert once an answer is kept: what was answered and what follows, with one Done that closes the window.
  ///
  /// - Parameter allowed: Whether the person allowed it.
  /// - Returns: The alert.
  private func kept(allowed: Bool) -> AlertCardState<ApprovalChoice> {
    AlertCardState(
      title: asked.title,
      message: asked.message,
      buttons: asked.buttons.map { button in
        button.id == .refuse ? AlertCardButton(id: .close, title: button.title, role: button.role) : button
      },
      phase: .done(
        title: allowed ? "Allowed" : "Not allowed",
        message: allowed ? goingOn : "Nothing changes.",
        button: "Done"
      )
    )
  }

  /// What an answer given before the window opened again says.
  ///
  /// - Parameter answer: The answer given.
  /// - Returns: Its sentence.
  private static func earlier(_ answer: ApprovalEarlierAnswer) -> String {
    switch answer {
    case .allowed: "You allowed this already. Nothing is left to answer."
    case .refused: "You didn't allow this. Nothing changes."
    case .used: "You allowed this already, and it has gone ahead."
    }
  }

  /// The word of the way out while the person may still answer.
  private static let refuseWord = "Don't Allow"

  /// The one button once nothing is left to answer.
  private var closeButton: AlertCardButton<ApprovalChoice> {
    AlertCardButton(id: .close, title: "Close", role: .safeCancel)
  }

  /// The alert as it asks.
  private var asked: AlertCardState<ApprovalChoice> {
    AlertCardState(title: question, message: explanation, buttons: buttons)
  }

  /// What is asked, naming the VM.
  private var question: String {
    switch operation {
    case .add: "Add the VM “\(desktop)”?"
    case .remove: "Remove the VM “\(desktop)”?"
    case .uninstall: "Uninstall Atlas and its VMs?"
    case .cancelUninstall: "Call off uninstalling Atlas?"
    case .maintain: "Open the VM “\(desktop)” for maintenance?"
    case .endMaintenance: "End maintenance of “\(desktop)”?"
    case nil: "Reading the request…"
    }
  }

  /// Who asked, what allowing it does, and that it is the person's to allow.
  private var explanation: String {
    let asked = "Asked from \(session)."
    let allow = "Allow it only if you asked for this."
    switch operation {
    case .add:
      let making = "Atlas downloads macOS from Apple (about 26 GB), makes a VM on this Mac"
      return "\(asked) \(making) and opens its window once, so you can allow Atlas there. \(allow)"
    case .remove: return "\(asked) The VM and everything in it are deleted. \(allow)"
    case .uninstall:
      return "\(asked) Atlas is removed, and these VMs are deleted with everything in them: \(desktop). \(allow)"
    case .cancelUninstall:
      return "\(asked) Atlas stays and nothing more is removed. VMs it removed stay removed. \(allow)"
    case .maintain(let restart):
      let window = "Its window takes your keyboard and mouse; agents wait until you end it."
      let first = restart ? " Atlas VM stops it and starts it again first; work running there ends." : ""
      return "\(asked) \(window)\(first) \(allow)"
    case .endMaintenance: return "\(asked) Its window closes. \(allow)"
    case nil: return asked
    }
  }

  /// The buttons, the default first: Allow's word then Don't Allow, or for a destructive request Don't Allow then the
  /// red action.
  private var buttons: [AlertCardButton<ApprovalChoice>] {
    let action: String
    switch operation {
    case .add, nil: action = "Add VM"
    case .remove: action = "Remove VM"
    case .uninstall: action = "Uninstall"
    case .cancelUninstall: action = "Call Off"
    case .maintain: action = "Open Window"
    case .endMaintenance: action = "End Maintenance"
    }
    guard operation?.isDestructive == true else {
      return [
        AlertCardButton(id: .allow, title: action, role: .action),
        AlertCardButton(id: .refuse, title: Self.refuseWord, role: .cancel),
      ]
    }
    return [
      AlertCardButton(id: .refuse, title: Self.refuseWord, role: .safeCancel),
      AlertCardButton(id: .allow, title: action, role: .destructive),
    ]
  }

  /// What happens next once allowed, under "Allowed". An allowed add never shows its line: its window closes at once.
  private var goingOn: String {
    switch operation {
    case .add, nil: "Atlas goes on adding “\(desktop)”."
    case .remove: "Atlas goes on removing “\(desktop)”."
    case .uninstall: "Atlas goes on uninstalling."
    case .cancelUninstall: "Atlas calls the uninstall off."
    case .maintain: "Atlas opens the window of the VM “\(desktop)”."
    case .endMaintenance: "Atlas closes the window of the VM “\(desktop)”."
    }
  }
}
