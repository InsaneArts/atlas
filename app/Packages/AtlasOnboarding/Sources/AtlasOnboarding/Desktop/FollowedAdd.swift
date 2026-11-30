/// The VM whose add a setup window follows: remembered by its desktop ID and name while it is being added, so that a
/// reading of the desktops alone (``DesktopListing``) tells how its add goes on and what became of it, whether or not
/// the window asked for that add itself. A window opened again mid-add follows the add to its end this way.
public struct FollowedAdd: Equatable, Sendable {
  /// Its desktop ID.
  public let id: String
  /// Its name in the settings.
  public let name: String

  /// The add of `vm` to follow, while it is still being added; none once it is added, or with no VM.
  ///
  /// - Parameter vm: The VM the window follows, as the facts say it now; nil for none.
  public init?(_ vm: VMFacts?) {
    guard let vm, vm.isBeingAdded else { return nil }
    id = vm.id
    name = vm.name
  }

  /// Whether `vm` is the VM followed: the one with its ID, or with its name when the facts gave it no ID.
  ///
  /// - Parameter vm: A VM as the facts say it, or nil for none.
  /// - Returns: Whether it is the one followed.
  public func isVM(_ vm: VMFacts?) -> Bool {
    guard let vm else { return false }
    return id.isEmpty ? vm.name == name : vm.id == id
  }

  /// How its add stands, as `atlas desktop list` shows this account's VMs now.
  ///
  /// - Parameter list: The VMs listed.
  /// - Returns: Going on, added, or gone.
  public func standing(in list: DesktopListing) -> Standing {
    guard let listed = list.vms.first(where: { isVM($0.vm) }) else { return .gone }
    switch listed.lifecycle {
    case "adding": return .goingOn(listed.vm)
    case "created": return .added(listed.vm)
    default: return .gone
    }
  }

  /// Whether the VM followed is the only VM `list` shows: none made before it, being removed or being added beside
  /// it. Reading the desktops then asks no other VM anything.
  ///
  /// - Parameter list: The VMs listed.
  /// - Returns: Whether the list shows it and no other VM.
  public func isAlone(in list: DesktopListing) -> Bool {
    !list.vms.isEmpty && list.vms.allSatisfy { isVM($0.vm) }
  }
}
