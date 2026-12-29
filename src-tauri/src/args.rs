//! The command line.

use crate::{ending, startup};

pub enum Request {
    Run(Args),
    Version,
}

#[derive(Default)]
pub struct Args {
    /// Without a game window, the primary monitor stands in for one.
    pub always_show: bool,
    /// Keep a log this time, for a program that ends before the player can turn it on in Settings.
    pub log: bool,
    /// Open no window by itself: Windows started it.
    pub tray: bool,
    /// The same: the program itself started it, after its web view had ended.
    pub again: bool,
}

#[derive(Debug, thiserror::Error)]
#[error("unknown option \"{0}\"; known are --always-show, --log, --tray and --version")]
pub struct UnknownOption(String);

pub fn parse(arguments: impl Iterator<Item = String>) -> Result<Request, UnknownOption> {
    let mut args = Args::default();
    for argument in arguments {
        match argument.as_str() {
            "--always-show" => args.always_show = true,
            "--log" => args.log = true,
            startup::QUIETLY => args.tray = true,
            ending::AGAIN => args.again = true,
            "--version" => return Ok(Request::Version),
            _ => return Err(UnknownOption(argument)),
        }
    }
    Ok(Request::Run(args))
}
