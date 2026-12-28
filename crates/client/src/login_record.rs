//! Whether macOS still lists the helper as logged in after it has logged
//! out. Reading macOS's records on this Mac is the user desktop's, in
//! [`crate::user::login_record`].
//!
//! macOS keeps a record of each login at the screen and marks it ended
//! when that login logs out. The helper logs out while it is hidden, and
//! its record can then be left as it was: macOS goes on listing the helper
//! as logged in, and a restart of the Mac clears it. `sharingd` in the
//! person's login reads these records, so it goes on as it did while the
//! helper was logged in: Universal Control can stop when the helper logs
//! in and stay stopped while this record is left, as seen between two Macs
//! on macOS 27.3.1.

/// Whether macOS still lists the helper as logged in at the screen after
/// its login has gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginRecord {
    /// The helper has logged out and macOS still lists its account, by
    /// this name, as logged in.
    Left { name: String },
    /// The helper is logged in, or macOS lists no login of it.
    Clear,
    /// Whether the helper has logged out could not be told, macOS's
    /// records could not be read, or nobody looked.
    Unknown,
}

impl LoginRecord {
    /// From the helper's account `name`, whether it has logged out (`None`
    /// when that could not be told), and the accounts macOS lists as logged
    /// in at the screen.
    pub(crate) fn of(name: &str, logged_out: Option<bool>, listed: &[String]) -> Self {
        match logged_out {
            None => Self::Unknown,
            Some(false) => Self::Clear,
            // The person's own login is listed too, so a list with nobody
            // on it is one that could not be read.
            Some(true) if listed.is_empty() => Self::Unknown,
            Some(true) if listed.iter().any(|listed| listed == name) => Self::Left {
                name: name.to_owned(),
            },
            Some(true) => Self::Clear,
        }
    }
}

#[cfg(test)]
#[path = "login_record_tests.rs"]
mod tests;
