//! The logins macOS has on record as open: what `who` lists.
//!
//! macOS adds a record when an account logs in, at the screen or in a
//! terminal, and normally marks it ended when that login ends. `who` and
//! macOS's `sharingd` read these records to tell which accounts are logged
//! in.
use std::sync::{Mutex, PoisonError};

/// One login macOS has on record as open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The account's short name.
    pub user: String,
    /// Where it logged in: `console` for a login at the screen, or the
    /// name of a terminal.
    pub line: String,
}

/// macOS hands the records out through one cursor for the whole process,
/// so one look at a time.
static CURSOR: Mutex<()> = Mutex::new(());

/// Every login macOS has on record as open, in the records' own order.
/// Reading them changes nothing. macOS does not tell records it could not
/// read from no records: the list is empty either way.
#[allow(
    unsafe_code,
    reason = "FFI: the login records are read through a cursor libc keeps"
)]
pub fn read() -> Vec<Record> {
    let _one_look = CURSOR.lock().unwrap_or_else(PoisonError::into_inner);
    let mut records = Vec::new();

    // SAFETY: takes no arguments and only moves the cursor back to the
    // first record. Atlas makes no other call on the cursor in this
    // process, and the lock keeps this function's looks apart.
    unsafe { libc::setutxent() };
    // SAFETY: the answer is null after the last record, and otherwise
    // points at libc's one record, which the next call on the cursor
    // overwrites. That call is this loop's own, made after the fields are
    // copied, under the same lock.
    while let Some(record) = unsafe { libc::getutxent().as_ref() } {
        if record.ut_type == libc::USER_PROCESS {
            records.push(Record {
                user: text(&record.ut_user),
                line: text(&record.ut_line),
            });
        }
    }
    // SAFETY: takes no arguments and only closes the cursor this look
    // opened, under the same lock.
    unsafe { libc::endutxent() };

    records
}

/// A record's field as text: a fixed run of bytes, ended by a zero when
/// the text is shorter than the field.
fn text(field: &[libc::c_char]) -> String {
    let bytes: Vec<u8> = field
        .iter()
        .take_while(|byte| **byte != 0)
        .map(|byte| byte.to_ne_bytes()[0])
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
#[path = "login_records_tests.rs"]
mod tests;
