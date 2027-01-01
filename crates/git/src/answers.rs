// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Reads what `git` prints. Most of it comes from the repository of a stranger.

use std::io::{BufRead, Read};

use crate::{Problem, is_tag};

/// More than any project needs.
pub const MAX_ENTRIES: usize = 100_000;

/// Something in the folder of a repository.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Whatever the repository says, such as `../a` or `.git/config`, so check it before
    /// you use it. Bytes that are not text are written as `\xff`, which is no name for a
    /// file of a project, as `\` is not allowed there.
    pub path: String,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    File {
        /// Under which [`Fetched::read`](crate::Fetched::read) finds its content.
        id: String,
        bytes: u64,
    },
    /// A symbolic link.
    Link,
    /// Another repository, which was not fetched.
    Repository,
}

fn unexpected() -> Problem {
    Problem::new(
        "git answered something unexpected",
        "install the newest version of git, and try again",
    )
}

/// What `git ls-remote --tags --refs` prints. Tags that [`is_tag`] refuses are left out.
pub fn tags(answer: &[u8]) -> Result<Vec<String>, Problem> {
    let mut tags = Vec::new();
    for line in answer.split(|byte| *byte == b'\n') {
        if line.is_empty() {
            continue;
        }
        let tab = line.iter().position(|byte| *byte == b'\t');
        let (id, name) = line.split_at(tab.ok_or_else(unexpected)?);
        if !is_id(id) {
            return Err(unexpected());
        }
        let tag = name.strip_prefix(b"\trefs/tags/");
        let tag = std::str::from_utf8(tag.ok_or_else(unexpected)?);
        tags.extend(tag.ok().filter(|tag| is_tag(tag)).map(String::from));
    }
    Ok(tags)
}

/// What `git ls-tree -r -z -l` prints.
pub fn entries(answer: &[u8]) -> Result<Vec<Entry>, Problem> {
    let mut entries = Vec::new();
    let Some(answer) = answer.strip_suffix(&[0]) else {
        return match answer {
            [] => Ok(entries),
            _ => Err(unexpected()),
        };
    };
    for line in answer.split(|byte| *byte == 0) {
        if entries.len() == MAX_ENTRIES {
            return Err(too_many_files());
        }
        entries.push(entry(line).ok_or_else(unexpected)?);
    }
    Ok(entries)
}

pub(crate) fn too_many_files() -> Problem {
    Problem::new(
        format!("the repository has more than {MAX_ENTRIES} files there"),
        "keep the project in a folder of its own, or in a smaller repository",
    )
}

/// `<mode> <type> <id> <size>\t<path>`, with more spaces before the size.
fn entry(line: &[u8]) -> Option<Entry> {
    let tab = line.iter().position(|byte| *byte == b'\t')?;
    let (about, path) = (std::str::from_utf8(&line[..tab]).ok()?, &line[tab + 1..]);
    let mut words = about.split_ascii_whitespace();
    let (mode, kind, id, size) = (words.next()?, words.next()?, words.next()?, words.next()?);
    if !is_id(id.as_bytes()) || words.next().is_some() {
        return None;
    }
    let kind = match (mode, kind) {
        ("120000", "blob") => Kind::Link,
        ("160000", "commit") => Kind::Repository,
        (mode, "blob") if mode.starts_with("100") => Kind::File {
            id: id.into(),
            bytes: size.parse().ok()?,
        },
        _ => return None,
    };
    let mut text = String::new();
    for chunk in path.utf8_chunks() {
        text.push_str(chunk.valid());
        text.extend(chunk.invalid().iter().map(|byte| format!("\\x{byte:02x}")));
    }
    Some(Entry { path: text, kind })
}

/// What `git cat-file --batch` prints for these ids, which must have these sizes.
pub fn contents(
    mut answer: impl BufRead,
    expected: &[(&str, u64)],
) -> Result<Vec<Vec<u8>>, Problem> {
    let mut contents = Vec::new();
    for (id, bytes) in expected {
        let first = format!("{id} blob {bytes}\n");
        if take(&mut answer, first.len() as u64)? != first.as_bytes() {
            return Err(unexpected());
        }
        contents.push(take(&mut answer, *bytes)?);
        if take(&mut answer, 1)? != b"\n" {
            return Err(unexpected());
        }
    }
    match take(&mut answer, 1)?.is_empty() {
        true => Ok(contents),
        false => Err(unexpected()),
    }
}

/// Fewer only at the end, where a caller that compares them finds out.
fn take(answer: &mut impl BufRead, count: u64) -> Result<Vec<u8>, Problem> {
    let mut bytes = Vec::new();
    let read = answer.take(count).read_to_end(&mut bytes);
    read.map_err(crate::no_folder)?;
    Ok(bytes)
}

/// Repositories use one of two kinds of checksums.
fn is_id(text: &[u8]) -> bool {
    let is_digit = |byte: &u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    matches!(text.len(), 40 | 64) && text.iter().all(is_digit)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789012345678901234567890123456789";

    #[test]
    fn tags_are_read() {
        let answer = format!(
            "{ID}\trefs/tags/v1.0.0\n{ID}\trefs/tags/a/1.0\n{ID}\trefs/tags/$(evil)\n{ID}\trefs/tags/\u{e9}\n"
        );
        assert_eq!(tags(answer.as_bytes()).unwrap(), ["v1.0.0", "a/1.0"]);
        assert_eq!(tags(b"").unwrap(), [""; 0]);
        for broken in ["x", "x\trefs/tags/a", &format!("{ID}\trefs/heads/a")] {
            assert!(tags(broken.as_bytes()).is_err(), "{broken}");
        }
    }

    #[test]
    fn entries_are_read() {
        let mut answer = format!(
            "100755 blob {ID}      12\ta\tb\n\0120000 blob {ID}       3\tc\0160000 commit {ID}       -\td\0"
        )
        .into_bytes();
        answer.extend(format!("100644 blob {ID} 0\t").as_bytes());
        answer.extend(b"e\xff\0");
        let file = |path: &str, bytes| Entry {
            path: path.into(),
            kind: Kind::File {
                id: ID.into(),
                bytes,
            },
        };
        let found = entries(&answer).unwrap();
        assert_eq!(found[0], file("a\tb\n", 12));
        assert_eq!(found[1].kind, Kind::Link);
        assert_eq!(found[2].kind, Kind::Repository);
        assert_eq!(found[3], file("e\\xff", 0));
        assert!(entries(&answer[..answer.len() - 1]).is_err());
        assert!(entries(format!("100644 blob {ID} BAD\ta\0").as_bytes()).is_err());
    }

    #[test]
    fn there_is_a_limit_on_entries() {
        let line = format!("100644 blob {ID} 0\ta\0");
        assert!(entries(line.repeat(MAX_ENTRIES).as_bytes()).is_ok());
        let error = entries(line.repeat(MAX_ENTRIES + 1).as_bytes()).unwrap_err();
        assert!(error.message.contains("100000"), "{error}");
    }

    #[test]
    fn contents_must_be_what_was_asked_for() {
        let answer = format!("{ID} blob 2\na\n\n{ID} blob 0\n\n");
        let read = |sizes: &[u64], answer: &str| {
            let expected: Vec<_> = sizes.iter().map(|size| (ID, *size)).collect();
            contents(answer.as_bytes(), &expected)
        };
        assert_eq!(read(&[2, 0], &answer).unwrap(), [&b"a\n"[..], b""]);
        for sizes in [&[2][..], &[2, 1], &[2, 0, 0], &[u64::MAX, 0]] {
            assert!(read(sizes, &answer).is_err(), "{sizes:?}");
        }
        assert!(read(&[2], &format!("{ID} missing\n")).is_err());
        assert!(read(&[2], &format!("{ID} blob 2\na")).is_err());
    }
}
