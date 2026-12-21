//! Wire decoding preserves last-member values and deferred field refusals.
use crate::native::lease::Who;
use atlas_core::screen::elements::Scope;
use atlas_core::{
    actions::{Action, Expect},
    error::{Code, Error, Result},
    files::Token,
    session::InputEpoch,
};
use serde::Deserialize;
use serde_json::Value;

fn owner(value: &Value) -> String {
    value["owner"].as_str().unwrap_or_default().to_owned()
}

/// The accounts and grants an agent's request is judged by, when it brings
/// any.
fn asking(value: &Value) -> Result<Option<crate::native::asking::Asking>> {
    if value.is_null() {
        return Ok(None);
    }
    crate::native::asking::Asking::deserialize(value)
        .map(Some)
        .map_err(|_| Error::new(Code::Input, "The accounts to ask about could not be read"))
}

fn epoch(value: &Value) -> Result<InputEpoch> {
    InputEpoch::deserialize(&value["epoch"]).map_err(Error::from)
}

/// The name a request gives the change it asks for, when it brings one.
fn change(value: &Value) -> Result<Option<Token>> {
    match &value["change"] {
        Value::Null => Ok(None),
        named => named
            .as_str()
            .and_then(Token::parse)
            .map(Some)
            .ok_or_else(|| Error::new(Code::Input, "A change is named by 48 lowercase hex digits")),
    }
}

/// Each operation's shape, wire word and decoder are one row, so a declared
/// operation cannot go undecoded. Any other word is `Unknown`.
macro_rules! requests {
    ($value:ident => $($word:literal $variant:ident $({$($field:tt)*})? = $decode:expr),+ $(,)?) => {
        /// Field refusals remain typed until the operation reaches its original guard.
        #[derive(Debug)]
        pub(super) enum Request {
            $($variant $({$($field)*})?,)+
            Unknown { epoch: Result<InputEpoch> },
        }

        impl Request {
            fn named(word: &str, $value: &Value) -> Self {
                match word {
                    $($word => $decode,)+
                    _ => Self::Unknown { epoch: epoch($value) },
                }
            }
        }
    };
}

requests! { value =>
    "hello" Hello = Self::Hello,
    "shutdown" Shutdown { pid: u64 } = Self::Shutdown {
        pid: value["pid"].as_u64().unwrap_or_default(),
    },
    "hold" Hold { on: Result<bool> } = Self::Hold {
        on: value["on"]
            .as_bool()
            .ok_or_else(|| Error::new(Code::Input, "Hold requires a boolean on")),
    },
    "release" Release { owner: String } = Self::Release { owner: owner(value) },
    "renew" Renew { owner: String } = Self::Renew { owner: owner(value) },
    "acquire" Acquire {
        owner: String,
        epoch: Result<InputEpoch>,
        who: Who,
    } = Self::Acquire {
        owner: owner(value),
        epoch: epoch(value),
        who: if value["person"] == true {
            Who::Person
        } else {
            Who::Agent
        },
    },
    "reset" Reset { epoch: Result<InputEpoch> } = Self::Reset { epoch: epoch(value) },
    "input" Input {
        owner: String,
        epoch: Result<InputEpoch>,
        actions: Result<Vec<Action>>,
        expect: Result<Option<Expect>>,
        app: bool,
        asking: Result<Option<crate::native::asking::Asking>>,
    } = Self::Input {
        owner: owner(value),
        epoch: epoch(value),
        actions: Vec::deserialize(&value["actions"]).map_err(Error::from),
        expect: Expect::from_request(&value["expect"]),
        app: value["app"] == true,
        asking: asking(&value["asking"]),
    },
    "elements" Elements {
        scope: Scope,
        epoch: Result<InputEpoch>,
        expect: Result<Option<Expect>>,
    } = Self::Elements {
        scope: if value["windowControls"] == true { Scope::WindowControls } else { Scope::Full },
        epoch: epoch(value),
        expect: Expect::from_request(&value["expect"]),
    },
    "outcome" Outcome { change: Result<Token> } = Self::Outcome {
        change: change(value).and_then(|change| {
            change.ok_or_else(|| Error::new(Code::Input, "An outcome is asked of the change it names"))
        }),
    },
}

impl Request {
    /// The request in `bytes`, and the name it gives the change it asks
    /// for: one named badly keeps its refusal until the request is served.
    pub(super) fn decode_named(bytes: &[u8]) -> Result<(Self, Result<Option<Token>>)> {
        // Materialize once: duplicate members use their last value, and nested
        // serde refusals follow sorted member order rather than source order.
        let value: Value = serde_json::from_slice(bytes)?;
        let operation = value["op"]
            .as_str()
            .ok_or_else(|| Error::new(Code::Input, "Native operation requires a string op"))?;
        Ok((Self::named(operation, &value), change(&value)))
    }

    /// The request in `bytes`, whatever name it gives its change.
    #[cfg(test)]
    pub(super) fn decode(bytes: &[u8]) -> Result<Self> {
        Self::decode_named(bytes).map(|(request, _)| request)
    }
}
