#if DEBUG
  /// The samples of the guide beside the VM in a new VM's setup window: before Atlas tells, Screen & System Audio
  /// Recording to turn on with Fill In, the password shown, the restart, Accessibility to turn on, and done.
  extension PreviewStates {
    /// The administrator, its password hidden.
    @MainActor public static let vmGuideAdmin = VMGuideAdmin(name: "atlas-admin")

    /// The administrator, its password shown in its groups.
    @MainActor public static let vmGuideAdminShown = VMGuideAdmin(
      name: "atlas-admin",
      password: ["kfbrt", "dhpsv", "gnecu", "jtbhk"]
    )

    /// The window just opened, Atlas not having told where the permissions stand yet.
    @MainActor public static let vmGuideWaiting = VMGuideState(standings: [], admin: vmGuideAdmin)

    /// Screen & System Audio Recording to turn on, with Fill In.
    @MainActor public static let vmGuideAllowing = VMGuideState(standings: [.current, .later], admin: vmGuideAdmin)

    /// Screen & System Audio Recording to turn on, the password shown to type by hand.
    @MainActor public static let vmGuideShown = VMGuideState(standings: [.current, .later], admin: vmGuideAdminShown)

    /// Atlas restarting in the VM to use Screen Recording, Accessibility next.
    @MainActor public static let vmGuideRestarting = VMGuideState(standings: [.allowed, .next], admin: vmGuideAdmin)

    /// Accessibility to turn on, Screen & System Audio Recording allowed.
    @MainActor public static let vmGuideSecond = VMGuideState(standings: [.allowed, .current], admin: vmGuideAdmin)

    /// Screen & System Audio Recording to turn on, Fill In having found a character it could not type.
    @MainActor public static let vmGuideCannotFill = VMGuideState(
      standings: [.current, .later],
      admin: VMGuideAdmin(name: "atlas-admin", cannotFill: true)
    )

    /// Both allowed: the window closes by itself.
    @MainActor public static let vmGuideDone = VMGuideState(standings: [.allowed, .allowed], admin: vmGuideAdmin)

    /// Every sample of the guide, by name, in the order the person meets them.
    @MainActor public static let vmGuide: [PreviewState<VMGuideState>] = [
      PreviewState(name: "Waiting", value: vmGuideWaiting),
      PreviewState(name: "Allowing", value: vmGuideAllowing),
      PreviewState(name: "Password shown", value: vmGuideShown),
      PreviewState(name: "Cannot fill", value: vmGuideCannotFill),
      PreviewState(name: "Restarting", value: vmGuideRestarting),
      PreviewState(name: "Accessibility", value: vmGuideSecond),
      PreviewState(name: "Done", value: vmGuideDone),
    ]
  }
#endif
