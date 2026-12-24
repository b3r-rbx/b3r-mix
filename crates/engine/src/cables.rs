//! b3r Mix's own virtual cables, which carry the stream and Discord mixes to other
//! apps. How they are made is in the Windows part of [`crate::backend`].

use crate::backend::cables as backend;
use crate::model::DeviceRef;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cable {
    Stream,
    Discord,
}

impl Cable {
    pub const ALL: [Cable; 2] = [Cable::Stream, Cable::Discord];

    /// What other apps show. Windows adds the name of the driver behind it.
    pub fn name(self) -> &'static str {
        match self {
            Cable::Stream => "b3r Mix Stream",
            Cable::Discord => "b3r Mix Discord",
        }
    }
}

/// The two ends of a cable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ends {
    /// Where b3r Mix plays into.
    pub playback: DeviceRef,
    /// What other apps use as a mic.
    pub recording: DeviceRef,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Cables {
    /// The driver they run on comes with Steam.
    pub steam: bool,
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CableError {
    NoSteam,
    /// Everything is installed, but Windows doesn't show the devices.
    NotShown,
    /// The person said no when Windows asked for permission.
    Refused,
    /// An error number from Windows.
    Windows(i32),
}

impl CableError {
    /// Only a number gets from the helper with administrator rights to b3r Mix.
    pub fn code(self) -> i32 {
        match self {
            CableError::NoSteam => 2,
            CableError::NotShown => 3,
            CableError::Refused => 4,
            CableError::Windows(code) => code,
        }
    }

    pub fn from_code(code: i32) -> Self {
        match code {
            2 => CableError::NoSteam,
            3 => CableError::NotShown,
            4 => CableError::Refused,
            code => CableError::Windows(code),
        }
    }

    pub fn text(self) -> String {
        match self {
            CableError::NoSteam => {
                "Install Steam and open it once. b3r Mix uses the audio driver it brings.".into()
            }
            CableError::NotShown => {
                "Windows doesn't show the cables yet. Restart your PC and try again.".into()
            }
            CableError::Refused => "Windows needs your permission for this. Nothing was changed.".into(),
            CableError::Windows(code) => {
                format!("Windows couldn't add the cables: {} ({code:#010x})", backend::describe(code))
            }
        }
    }
}

/// Makes the cables that don't exist yet. Needs administrator rights.
pub fn create() -> Result<(), CableError> {
    backend::create()
}

/// Takes them away again. Needs administrator rights.
pub fn remove() -> Result<(), CableError> {
    backend::remove()
}

pub fn find(cable: Cable) -> Option<Ends> {
    backend::find(cable)
}

pub fn state() -> Cables {
    Cables {
        steam: backend::driver_file().is_some(),
        ready: Cable::ALL.into_iter().all(|cable| find(cable).is_some()),
    }
}

/// Starts this program again with administrator rights, which Windows asks the person
/// about, and waits until it is done.
pub fn as_administrator(arguments: &str) -> Result<(), CableError> {
    match backend::run_as_administrator(arguments)? {
        0 => Ok(()),
        code => Err(CableError::from_code(code)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_survive_the_trip_as_a_number() {
        let each = [CableError::NoSteam, CableError::NotShown, CableError::Refused, CableError::Windows(-7)];
        for error in each {
            assert_eq!(CableError::from_code(error.code()), error);
            assert_ne!(error.code(), 0, "that means it worked");
        }
    }
}
