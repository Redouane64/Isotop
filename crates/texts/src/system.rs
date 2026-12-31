// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

/// The language of the system, such as `pt-br`, if it says so in the usual variables.
/// Windows never does, and macOS only does in a terminal.
pub fn system_language() -> Option<String> {
    language_from(|name| std::env::var(name).ok())
}

fn language_from(variable: impl Fn(&str) -> Option<String>) -> Option<String> {
    let names = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter();
    let value = names.filter_map(variable).find(|value| !value.is_empty())?;
    // Such as `pt_BR.UTF-8@euro`.
    let language = value.split(['.', '@']).next().unwrap_or_default();
    let language = language.to_ascii_lowercase().replace('_', "-");
    // These mean none.
    (!["", "c", "posix"].contains(&&*language)).then_some(language)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_variable_that_says_something_counts() {
        let find = |set: &[(&str, &str)]| {
            language_from(|name| {
                let found = set.iter().find(|(other, _)| *other == name);
                found.map(|(_, value)| value.to_string())
            })
        };
        for (set, language) in [
            (&[("LANG", "de_DE.UTF-8")][..], Some("de-de")),
            (&[("LANG", "ar")], Some("ar")),
            (&[("LANG", "ca_ES@valencia")], Some("ca-es")),
            (&[("LANG", "de_DE"), ("LC_ALL", "fr_FR")], Some("fr-fr")),
            (&[("LANG", "de_DE"), ("LC_ALL", "")], Some("de-de")),
            (&[("LANG", "de_DE"), ("LC_MESSAGES", "C.UTF-8")], None),
            (&[("LANG", "POSIX")], None),
            (&[], None),
        ] {
            assert_eq!(find(set).as_deref(), language, "{set:?}");
        }
    }
}
