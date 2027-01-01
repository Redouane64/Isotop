// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The strict kind of ZIP file that `docs/packages.md` describes, whatever is in it.

use std::borrow::Borrow;
use std::io::{self, Read, Write};

use assets::{Entry, Name, Source, Stamp, list_names};
use project::Error;
use rawzip::{
    CompressionMethod, RECOMMENDED_BUFFER_SIZE, ReaderAt, ZipArchive, ZipArchiveEntryWayfinder,
    ZipArchiveWriter, ZipEntry,
};

use crate::{PACK_AGAIN, PACKAGE, WithFix, error_in, names, too_large, too_many};

// Sizes of the parts of a ZIP file, without the names in them.
const FILE_START: u64 = 30;
const FILE_END: u64 = 16;
const LIST_ENTRY: u64 = 46;
const LIST_END: u64 = 22;

/// The most that is read.
pub struct Limits {
    pub files: usize,
    pub file_bytes: u64,
    /// For the whole archive.
    pub bytes: u64,
}

/// `R` holds its bytes.
pub struct Archive<R> {
    zip: ZipArchive<R>,
    /// Sorted by name.
    files: Vec<(Name, ZipArchiveEntryWayfinder)>,
}

impl<R: ReaderAt> Archive<R> {
    pub fn open(reader: R, length: u64, limits: &Limits) -> Result<Self, Error> {
        if length > limits.bytes {
            return Err(too_large(limits.bytes));
        }
        let mut buffer = vec![0; RECOMMENDED_BUFFER_SIZE];
        let zip = ZipArchive::with_max_search_space(LIST_END)
            .locate_in_reader(reader, &mut buffer, length)
            .map_err(|_| {
                error_in(PACKAGE, "is not a package, or a part of it is missing")
                    .fix("copy or download it again")
            })?;
        let files = read_list(&zip, length, limits, &mut buffer)?;
        Ok(Self { zip, files })
    }

    /// The names and sizes of its files, sorted by name.
    pub fn files(&self) -> impl Iterator<Item = (&Name, u64)> {
        let files = self.files.iter();
        files.map(|(name, place)| (name, place.uncompressed_size_hint()))
    }

    /// Where the bytes of a file start, and how many there are.
    pub fn place(&self, name: &Name) -> Result<(u64, u64), assets::Error> {
        let (start, end) = self.find(name)?.0.compressed_data_range();
        Ok((start, end - start))
    }

    fn find(&self, name: &Name) -> Result<(ZipEntry<'_, R>, u64), assets::Error> {
        let found = self
            .files
            .binary_search_by(|(own, _)| own.as_str().cmp(name.as_str()));
        let (_, place) = &self.files[found.map_err(|_| assets::Error::Missing)?];
        let file = self.zip.get_entry(*place).map_err(damaged)?;
        // Much is there a second time, and some programs only look at that. The sizes
        // come after the content, as `pack` writes them.
        let mut buffer = [0; 256];
        let start = file.local_header(&mut buffer).map_err(damaged)?;
        let sizes = (start.compressed_size_hint(), start.uncompressed_size_hint());
        if start.file_path().as_ref() != name.as_str().as_bytes()
            || start.extra_fields().next().is_some()
            || start.compression_method() != CompressionMethod::STORE
            || start.flags().is_encrypted()
            || !start.flags().has_data_descriptor()
            || sizes != (0, 0)
        {
            return Err("is described in two ways in the package".to_string().into());
        }
        Ok((file, place.uncompressed_size_hint()))
    }
}

impl<R: ReaderAt + Send + Sync> Source for Archive<R> {
    fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, assets::Error> {
        let (file, size) = self.find(name)?;
        if size > max as u64 {
            return Err(format!("is larger than {max} bytes").into());
        }
        let mut bytes = Vec::with_capacity(size as usize);
        file.verifying_reader(file.reader())
            .read_to_end(&mut bytes)
            .map_err(|error| match error.kind() {
                io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => damaged(error.into()),
                kind => assets::Error::Unreadable(kind.to_string()),
            })?;
        Ok(bytes)
    }

    fn stamp(&self, _: &Name) -> Option<Stamp> {
        None
    }

    fn list(&self, folder: &Name, max: usize) -> Result<Vec<Entry>, assets::Error> {
        list_names(self.files().map(|(name, _)| name.as_str()), folder, max)
    }

    fn real_name(&self, name: &Name) -> Option<String> {
        let lower = name.as_str().to_lowercase();
        let mut names = self.files().map(|(own, _)| own.as_str());
        let real = names.find(|own| own.to_lowercase() == lower)?;
        (real != name.as_str()).then(|| real.into())
    }
}

/// Makes an archive of files that are sorted by name. Fails before it gets larger
/// than `max` bytes.
pub fn pack<N: Borrow<Name>>(
    files: impl IntoIterator<Item = (N, Result<Vec<u8>, Error>)>,
    max: u64,
) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    let mut zip = ZipArchiveWriter::new(&mut bytes);
    for (name, content) in files {
        let content = content?;
        if zip.stream_offset() + content.len() as u64 > max {
            return Err(too_large(max));
        }
        write(&mut zip, name.borrow(), &content)
            .map_err(|error| error_in(PACKAGE, error.kind()))?;
    }
    zip.finish().map_err(|error| error_in(PACKAGE, error))?;
    Ok(bytes)
}

fn write(zip: &mut ZipArchiveWriter<&mut Vec<u8>>, name: &Name, content: &[u8]) -> io::Result<()> {
    let (mut file, config) = zip
        .new_file(name.as_str())
        .start()
        .map_err(io::Error::other)?;
    let mut writer = config.wrap(&mut file);
    writer.write_all(content)?;
    let (_, end) = writer.finish().map_err(io::Error::other)?;
    file.finish(end).map_err(io::Error::other)?;
    Ok(())
}

fn damaged(_: rawzip::Error) -> assets::Error {
    "is damaged in the package".to_string().into()
}

/// Reads the list of files, and checks that they fill the package without gaps
/// or overlaps. So nothing is hidden in it, and what it holds is never larger
/// than the package itself.
fn read_list<R: ReaderAt>(
    zip: &ZipArchive<R>,
    length: u64,
    limits: &Limits,
    buffer: &mut [u8],
) -> Result<Vec<(Name, ZipArchiveEntryWayfinder)>, Error> {
    let damaged = |_| error_in(PACKAGE, "its list of files is damaged").fix(PACK_AGAIN);
    let strange = |file: &str, what| error_in(file, what).fix(PACK_AGAIN);
    let mut files: Vec<(Name, ZipArchiveEntryWayfinder)> = Vec::new();
    let mut entries = zip.entries(buffer);
    let (mut files_end, mut list_length) = (0, LIST_END);
    while let Some(entry) = entries.next_entry().map_err(damaged)? {
        if files.len() == limits.files {
            return Err(too_many(limits.files));
        }
        let path = entry.file_path();
        let path = std::str::from_utf8(path.as_ref())
            .map_err(|_| strange(PACKAGE, "has a file whose name is not UTF-8"))?;
        let name = names::parse(path)?;
        if let Some((last, _)) = files.last() {
            if *last == name {
                return Err(strange(path, "is there twice"));
            }
            if last.as_str() > name.as_str() {
                return Err(strange(path, "the files are not sorted by name"));
            }
        }
        let size = entry.uncompressed_size_hint();
        if size > limits.file_bytes {
            let message = format!("is larger than {} bytes", limits.file_bytes);
            return Err(error_in(path, message));
        }
        if entry.compression_method() != CompressionMethod::STORE
            || entry.compressed_size_hint() != size
            || entry.flags().is_encrypted()
        {
            return Err(strange(path, "is compressed or encrypted"));
        }
        if entry.external_attributes() != 0 {
            return Err(strange(path, "is a link or has permissions"));
        }
        if entry.local_header_offset() != files_end {
            return Err(strange(path, "does not follow the file before it"));
        }
        let name_length = name.as_str().len() as u64;
        files_end += FILE_START + name_length + size + FILE_END;
        list_length += LIST_ENTRY + name_length;
        files.push((name, entry.wayfinder()));
    }
    if zip.directory_offset() != files_end || files_end + list_length != length {
        return Err(strange(PACKAGE, "holds something that is not in its list"));
    }
    Ok(files)
}
