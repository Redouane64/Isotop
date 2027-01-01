// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the program tells the player, as a game can translate it.

use controls::Key;
use game_client::session::SessionError;
use game_shared::protocol::Refusal;

macro_rules! texts {
    ($($name:ident = $text:literal;)*) => {
        $(pub const $name: &str = $text;)*
        const ALL: &[&str] = &[$($text),*];
    };
}

texts! {
    CANT_START = "The game can't start: {why}.";
    CANT_JOIN = "Joining the server failed: {why}.";
    HAS_ENDED = "The game has ended: {why}.";
    CANT_CHANGE_MAP = "The game can't go on in \"{map}\": {why}.";
    CANT_SAVE = "The game can't be saved: {why}.";
    CANT_SAVE_AS = "The game can't be saved as \"{name}\": {why}.";
    CANT_LOAD = "The saved game can't be loaded: {why}.";
    CANT_LOAD_NAME = "The saved game \"{name}\" can't be loaded: {why}.";
    CANT_DELETE = "The saved game \"{name}\" can't be deleted: {why}.";
    CANT_LIST = "The saved games can't be listed: {why}.";
    SAVING_CRASHED = "Saving has crashed. The log says more.";
    WRONG_NAME = "this name is not allowed";
    NOT_ALONE = "this only works for someone who plays alone";
    NOT_PLAYING = "no game is running";
    NO_PLACE = "there is no place for saved games";
    JUST_NOW = "just now";
    MINUTE_AGO = "{count} minute ago";
    MINUTES_AGO = "{count} minutes ago";
    HOUR_AGO = "{count} hour ago";
    HOURS_AGO = "{count} hours ago";
    DAY_AGO = "{count} day ago";
    DAYS_AGO = "{count} days ago";
    NOT_VISITING = "this only works in your own game";
    ASKING = "Asking {server} for its game";
    OFFERED = "{server} plays \"{name}\" {version}, which you don't have.";
    MADE_BY = "By {author}. License: {license}.";
    CAN_DOWNLOAD = "Download {size} from this server and play?";
    HAS_CRASHED = "The game crashed earlier.";
    CRASH_REPORT = "A report about it is on this computer, and was sent to nobody: {report}";
    CAN_SHOW_REPORT = "Show its folder?";
    ANSWERS = "Enter: yes. Escape: no.";
    NEEDS_PASSWORD = "{server} asks for a password.";
    WRONG_PASSWORD = "That was the wrong password.";
    CAN_ENTER = "Enter: join. Escape: go back.";
    TOO_MANY_MAPS = "the server changes its map again and again";
    DOWNLOADING = "Downloading \"{name}\" from {server}";
    DOWNLOADED = "{done} of {size}";
    NO_ANSWER = "No answer";
    OTHER_VERSION = "Another version";
    IS_FULL = "Full";
    HAS_PASSWORD = "Password";
    CAN_STOP = "Escape: stop. The next time, it goes on from there.";
}

/// All that the engine shows by itself, for whoever translates a game. Rare problems with
/// changing parts in the middle are missing.
pub fn own_texts() -> Vec<String> {
    let reasons = [
        saves::Error::Missing.to_string(),
        saves::Error::Newer.to_string(),
        SessionError::NoAnswer.to_string(),
        SessionError::Refused(Refusal::Full).to_string(),
        SessionError::Refused(Refusal::Version).to_string(),
        SessionError::Refused(Refusal::Password).to_string(),
        SessionError::Refused(Refusal::WrongPassword).to_string(),
        SessionError::Refused(Refusal::Wait).to_string(),
        SessionError::Refused(Refusal::Banned).to_string(),
        SessionError::Kicked.to_string(),
        SessionError::Lost.to_string(),
        SessionError::Stopped.to_string(),
        SessionError::OtherOffer.to_string(),
    ];
    // `A` and `F1` are the same everywhere.
    let is_word = |key: &&str| key.contains(char::is_lowercase);
    let keys = Key::all().map(Key::name).filter(is_word);
    let names = [settings::AUTOMATIC_NAME, texts::ORIGINAL_NAME];
    let fixed = game_client::OWN_TEXTS
        .into_iter()
        .chain(ALL.iter().copied());
    let texts = fixed.chain(names).chain(keys).map(String::from);
    texts.chain(reasons).collect()
}
