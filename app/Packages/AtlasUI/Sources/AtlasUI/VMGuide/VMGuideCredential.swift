import SwiftUI

/// One of the administrator's name and password in the guide's card: what it is, small, over its value in a fixed
/// width face, the password in its groups set apart, and what may end the row, such as Hide.
struct VMGuideCredential<Trailing: View>: View {
  /// What it is: Name or Password.
  let key: String
  /// Its value, in the groups it is read in; one group for the name.
  let groups: [String]
  /// What ends the row, if anything.
  let trailing: Trailing

  /// Creates one of the card's rows.
  ///
  /// - Parameters:
  ///   - key: What it is.
  ///   - groups: Its value, in the groups it is read in.
  ///   - trailing: What ends the row.
  init(key: String, groups: [String], @ViewBuilder trailing: () -> Trailing) {
    self.key = key
    self.groups = groups
    self.trailing = trailing()
  }

  /// The key over the value, and what ends the row.
  var body: some View {
    HStack(spacing: Spacing.s) {
      VStack(alignment: .leading, spacing: Spacing.hairline) {
        Text(key)
          .textStyle(.caption)
          .foregroundStyle(Color.textTertiary)
        HStack(spacing: VMGuideLayout.groupGap) {
          ForEach(groups.indices, id: \.self) { index in
            Text(verbatim: groups[index])
          }
        }
        .font(Typography.font(.caption, design: .monospaced))
        .foregroundStyle(Color.textPrimary)
        .lineLimit(1)
        .accessibilityElement(children: .combine)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      trailing
    }
    .padding(.vertical, VMGuideLayout.credentialVertical)
    .padding(.horizontal, VMGuideLayout.cardSmall)
  }
}

extension VMGuideCredential where Trailing == EmptyView {
  /// Creates one of the card's rows with nothing at its end.
  ///
  /// - Parameters:
  ///   - key: What it is.
  ///   - groups: Its value, in the groups it is read in.
  init(key: String, groups: [String]) {
    self.init(key: key, groups: groups) { EmptyView() }
  }
}
