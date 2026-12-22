//! Switching this Mac to the user desktop: its login window, with the
//! helper's account to choose, or any account where none is known.
use crate::{cli, prompt};
use atlas_cli::ui::progress::say;
use atlas_core::error::{Code, Error, Result};
use serde_json::{Value, json};

/// `atlas switch` among this Mac's accounts, the second login `login`
/// among them when there is one, and the one chosen when none is named.
pub(crate) fn switch_on_this_mac(
    login: Option<&atlas_core::user::User>,
    args: cli::Switch,
) -> Result<Value> {
    let accounts = atlas_client::user::switch::accounts(login.map(|login| login.uid))?;

    if args.list {
        return Ok(json!({"ok": true, "accounts": accounts}));
    }

    let target = match args.account {
        Some(name) => Some(
            accounts
                .iter()
                .find(|candidate| candidate.name == name)
                .cloned()
                .ok_or_else(|| {
                    Error::new(
                        Code::Switch,
                        format!("No account named {name} to switch to"),
                    )
                })?,
        ),
        None if args.lock => None,
        None => accounts.iter().find(|candidate| candidate.helper).cloned(),
    };

    if !args.yes {
        let question = match &target {
            Some(account) => {
                let name = account.real_name.as_deref().unwrap_or(&account.name);
                if atlas_cli::ui::interactive() {
                    say(&atlas_client::user::switch::where_to_find(name));
                }

                format!("Show the login window so you can switch to {name}?")
            }
            None if args.lock => "Lock the screen now?".to_owned(),
            None => {
                if atlas_cli::ui::interactive() {
                    say(atlas_client::user::switch::WHERE_TO_FIND_ANY);
                }

                "Show the login window so you can switch accounts?".to_owned()
            }
        };

        if !prompt::confirm(&question, true, "pass --yes")? {
            return Err(prompt::cancelled());
        }
    }

    match target {
        Some(account) => atlas_client::user::switch::to(&account),
        None if args.lock => atlas_client::user::switch::lock_screen(),
        None => atlas_client::user::switch::to_any(),
    }
}
