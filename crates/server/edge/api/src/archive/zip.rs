//! Reading a zip archive of files, for a folder a person zipped and posted from a page.
//!
//! The reader trusts nothing. It reads the central directory, which is the only place a size is
//! said once, refuses what a folder does not need (encryption, a second disk, `zip64`, a link, a
//! method other than stored or deflate) with a typed error that names the entry, and counts every
//! byte as it inflates: a header that says a file is small does not make a bomb small, because
//! the inflater is given the limit and stops there. Every name goes through [`ContentPath`], the
//! sizes and the checksum of each file are checked against what its entry says, and the
//! folders of version control are left out as `ink push` leaves them out.

use std::collections::BTreeMap;
use std::fmt;

use miniz_oxide::inflate::{TINFLStatus, decompress_to_vec_with_limit};
use model::{ContentPath, PathError};

use super::{Limits, Tree};

/// A zip archive that cannot be taken, and the fact that makes it wrong.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ZipError {
    /// No end-of-directory record: the bytes are no zip archive, or it is cut short.
    NoEnd,
    /// The archive ends inside a record, at this offset.
    Truncated {
        /// Where.
        at: usize,
    },
    /// An archive spread over several disks.
    Disks,
    /// An archive that uses the 64-bit extension, which a folder under the limits does not need.
    Wide,
    /// An entry that is encrypted.
    Encrypted {
        /// The entry.
        name: String,
    },
    /// An entry that is compressed with a method that is not stored or deflate.
    Method {
        /// The entry.
        name: String,
        /// The method number it says.
        method: u16,
    },
    /// An entry that is a symbolic link.
    Link {
        /// The entry.
        name: String,
    },
    /// An entry whose name is not text, or not a path in a folder.
    Name {
        /// Which entry, counting from zero.
        index: usize,
        /// Why, when it is text.
        source: Option<PathError>,
    },
    /// Two entries with one name.
    Duplicate {
        /// The name.
        name: String,
    },
    /// More files than the limit.
    Files {
        /// The limit.
        limit: u64,
    },
    /// A file larger than the limit once inflated.
    File {
        /// The entry.
        name: String,
        /// The limit.
        limit: u64,
    },
    /// All files together larger than the limit once inflated.
    Total {
        /// The limit.
        limit: u64,
    },
    /// A name longer than the limit.
    Long {
        /// How long.
        size: usize,
        /// The limit.
        limit: usize,
    },
    /// An entry whose compressed bytes do not inflate.
    Corrupt {
        /// The entry.
        name: String,
    },
    /// An entry that inflates to another size than its record says.
    Size {
        /// The entry.
        name: String,
        /// What the record says.
        declared: u64,
        /// What it inflated to.
        found: u64,
    },
    /// An entry whose bytes do not match its checksum.
    Checksum {
        /// The entry.
        name: String,
    },
}

impl fmt::Display for ZipError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoEnd => out.write_str("the file is no zip archive: it has no end-of-directory record"),
            Self::Truncated { at } => write!(out, "the archive ends early, at byte {at}"),
            Self::Disks => out.write_str("the archive is spread over several disks"),
            Self::Wide => {
                out.write_str("the archive uses the 64-bit extension, which a folder under the limits does not need")
            }
            Self::Encrypted { name } => write!(out, "{name} is encrypted"),
            Self::Method { name, method } => {
                write!(out, "{name} is compressed with method {method}: only stored and deflate are read")
            }
            Self::Link { name } => write!(out, "{name} is a link: only files and folders are taken"),
            Self::Name { index, .. } => write!(out, "entry {index} has a name that is no path in a folder"),
            Self::Duplicate { name } => write!(out, "the archive holds {name} twice"),
            Self::Files { limit } => write!(out, "the archive holds more than {limit} files"),
            Self::File { name, limit } => write!(out, "{name} inflates to more than the limit of {limit} bytes a file"),
            Self::Total { limit } => write!(out, "the files inflate to more than the limit of {limit} bytes"),
            Self::Long { size, limit } => write!(out, "a name of {size} bytes is over the limit of {limit}"),
            Self::Corrupt { name } => write!(out, "{name} does not inflate: its compressed bytes are damaged"),
            Self::Size { name, declared, found } => {
                write!(out, "{name} is recorded as {declared} bytes and inflates to {found}")
            }
            Self::Checksum { name } => write!(out, "{name} does not match its checksum"),
        }
    }
}

impl std::error::Error for ZipError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Name { source: Some(source), .. } => Some(source),
            _ => None,
        }
    }
}

/// A little-endian cursor over the bytes of an archive.
#[derive(Clone, Copy, Debug)]
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn range(self, from: usize, len: usize) -> Result<Self, ZipError> {
        let end = from.checked_add(len).ok_or(ZipError::Truncated { at: self.0.len() })?;
        let inner = self.0.get(from..end).ok_or(ZipError::Truncated { at: self.0.len() })?;
        Ok(Bytes(inner))
    }

    fn short(self, at: usize) -> Result<u16, ZipError> {
        let bytes: [u8; 2] = self.range(at, 2)?.0.try_into().map_err(|_| ZipError::Truncated { at })?;
        Ok(u16::from_le_bytes(bytes))
    }

    fn word(self, at: usize) -> Result<u32, ZipError> {
        let bytes: [u8; 4] = self.range(at, 4)?.0.try_into().map_err(|_| ZipError::Truncated { at })?;
        Ok(u32::from_le_bytes(bytes))
    }
}

/// One entry of the central directory.
struct Entry<'a> {
    name: &'a [u8],
    method: u16,
    flags: u16,
    crc: u32,
    packed: u32,
    size: u32,
    local: u32,
    attributes: u32,
    made: u16,
}

/// The unix mode of a link in the high half of an entry's external attributes.
const LINK: u32 = 0o12_0000;

/// The mask of a unix file type.
const KIND: u32 = 0o17_0000;

/// A zip archive being read: its bytes, the limits and what has been inflated so far.
#[derive(Debug)]
pub struct Zip<'a> {
    bytes: Bytes<'a>,
    limits: &'a Limits,
    total: u64,
}

impl<'a> Zip<'a> {
    /// The archive in `bytes`, to be read within `limits`.
    pub const fn new(bytes: &'a [u8], limits: &'a Limits) -> Self {
        Self { bytes: Bytes(bytes), limits, total: 0 }
    }

    /// The files of the archive, a single folder that holds them all taken off.
    pub fn read(mut self) -> Result<Tree, ZipError> {
        let (count, mut at) = self.directory()?;
        let mut taken: BTreeMap<ContentPath, Vec<u8>> = BTreeMap::new();
        for index in 0..count {
            let (entry, next) = self.entry(at)?;
            at = next;
            let Some(path) = self.path(&entry, index)? else { continue };
            if taken.len() as u64 >= self.limits.files {
                return Err(ZipError::Files { limit: self.limits.files });
            }
            let data = self.inflate(&entry, path.as_str())?;
            if taken.insert(path.clone(), data).is_some() {
                return Err(ZipError::Duplicate { name: path.as_str().to_owned() });
            }
        }
        Ok(Tree::of(Self::unrooted(taken)))
    }

    /// How many entries the directory holds and where it starts.
    fn directory(&self) -> Result<(usize, usize), ZipError> {
        let bytes = self.bytes;
        let last = bytes.0.len().checked_sub(22).ok_or(ZipError::NoEnd)?;
        let first = last.saturating_sub(usize::from(u16::MAX));
        let end = (first..=last).rev().find(|at| bytes.word(*at).is_ok_and(|word| word == 0x0605_4b50));
        let end = end.ok_or(ZipError::NoEnd)?;
        let (disk, with, here, total) =
            (bytes.short(end + 4)?, bytes.short(end + 6)?, bytes.short(end + 8)?, bytes.short(end + 10)?);
        if disk != 0 || with != 0 || here != total {
            return Err(ZipError::Disks);
        }
        let (size, start) = (bytes.word(end + 12)?, bytes.word(end + 16)?);
        if total == u16::MAX || size == u32::MAX || start == u32::MAX {
            return Err(ZipError::Wide);
        }
        Ok((usize::from(total), usize::try_from(start).map_err(|_| ZipError::Wide)?))
    }

    /// The entry of the central directory at `at`, and where the next one starts.
    fn entry(&self, at: usize) -> Result<(Entry<'a>, usize), ZipError> {
        let bytes = self.bytes;
        if bytes.word(at)? != 0x0201_4b50 {
            return Err(ZipError::Truncated { at });
        }
        let (name, extra, comment) = (bytes.short(at + 28)?, bytes.short(at + 30)?, bytes.short(at + 32)?);
        let (name, extra, comment) = (usize::from(name), usize::from(extra), usize::from(comment));
        let entry = Entry {
            made: bytes.short(at + 4)?,
            flags: bytes.short(at + 8)?,
            method: bytes.short(at + 10)?,
            crc: bytes.word(at + 16)?,
            packed: bytes.word(at + 20)?,
            size: bytes.word(at + 24)?,
            attributes: bytes.word(at + 38)?,
            local: bytes.word(at + 42)?,
            name: bytes.range(at + 46, name)?.0,
        };
        Ok((entry, at + 46 + name + extra + comment))
    }

    /// The path an entry is taken at, or `None` for a folder and for version control.
    fn path(&self, entry: &Entry<'_>, index: usize) -> Result<Option<ContentPath>, ZipError> {
        let text = std::str::from_utf8(entry.name).map_err(|_| ZipError::Name { index, source: None })?;
        if entry.name.len() > self.limits.name {
            return Err(ZipError::Long { size: entry.name.len(), limit: self.limits.name });
        }
        let unix = entry.made >> 8 == 3;
        if unix && ((entry.attributes >> 16) & KIND) == LINK {
            return Err(ZipError::Link { name: text.to_owned() });
        }
        if text.ends_with('/') {
            return Ok(None);
        }
        let text = text.strip_prefix("./").unwrap_or(text);
        let path = ContentPath::parse(text).map_err(|source| ZipError::Name { index, source: Some(source) })?;
        let kept = path.as_str().split('/').all(|part| !matches!(part, ".git" | ".jj" | ".uses"));
        Ok(kept.then_some(path))
    }

    /// The bytes of the entry called `name`, checked against its record.
    fn inflate(&mut self, entry: &Entry<'_>, name: &str) -> Result<Vec<u8>, ZipError> {
        let named = || name.to_owned();
        if entry.flags & 1 != 0 {
            return Err(ZipError::Encrypted { name: named() });
        }
        if entry.packed == u32::MAX || entry.size == u32::MAX {
            return Err(ZipError::Wide);
        }
        let room = self.limits.total.saturating_sub(self.total).min(self.limits.file);
        let packed = self.packed(entry)?;
        let data = match entry.method {
            0 => packed.to_vec(),
            8 => self.deflated(packed, room, name)?,
            method => return Err(ZipError::Method { name: named(), method }),
        };
        if data.len() as u64 > room {
            return Err(self.over(name));
        }
        if data.len() as u64 != u64::from(entry.size) {
            return Err(ZipError::Size { name: named(), declared: u64::from(entry.size), found: data.len() as u64 });
        }
        if Crc::of(&data) != entry.crc {
            return Err(ZipError::Checksum { name: named() });
        }
        self.total = self.total.saturating_add(data.len() as u64);
        Ok(data)
    }

    /// The compressed bytes of an entry, from after its local header.
    fn packed(&self, entry: &Entry<'_>) -> Result<&'a [u8], ZipError> {
        let local = usize::try_from(entry.local).map_err(|_| ZipError::Wide)?;
        let (long, extra) = (self.bytes.short(local + 26)?, self.bytes.short(local + 28)?);
        let from = local + 30 + usize::from(long) + usize::from(extra);
        let len = usize::try_from(entry.packed).map_err(|_| ZipError::Wide)?;
        Ok(self.bytes.range(from, len)?.0)
    }

    /// Inflates `packed` to at most `room` bytes: the inflater stops there.
    fn deflated(&self, packed: &[u8], room: u64, name: &str) -> Result<Vec<u8>, ZipError> {
        let cap = usize::try_from(room).unwrap_or(usize::MAX);
        decompress_to_vec_with_limit(packed, cap).map_err(|error| match error.status {
            TINFLStatus::HasMoreOutput => self.over(name),
            _ => ZipError::Corrupt { name: name.to_owned() },
        })
    }

    /// The limit a file went over: its own, or the files' together.
    fn over(&self, name: &str) -> ZipError {
        if self.limits.file <= self.limits.total.saturating_sub(self.total) {
            ZipError::File { name: name.to_owned(), limit: self.limits.file }
        } else {
            ZipError::Total { limit: self.limits.total }
        }
    }

    /// The files without the one folder they all sit in, when there is one and no file beside it.
    fn unrooted(files: BTreeMap<ContentPath, Vec<u8>>) -> BTreeMap<ContentPath, Vec<u8>> {
        let root = |path: &ContentPath| path.as_str().split_once('/').map(|(root, _)| root.to_owned());
        let mut roots = files.keys().map(root);
        let first = roots.next().flatten();
        let shared = first.filter(|first| roots.all(|other| other.as_deref() == Some(first.as_str())));
        let Some(shared) = shared else { return files };
        let cut = shared.len() + 1;
        let moved: Option<BTreeMap<ContentPath, Vec<u8>>> = files
            .iter()
            .map(|(path, bytes)| {
                let inner = path.as_str().get(cut..)?;
                Some((ContentPath::parse(inner).ok()?, bytes.clone()))
            })
            .collect();
        moved.unwrap_or(files)
    }
}

/// The CRC-32 of the zip format (the reflected polynomial `0xEDB88320`).
struct Crc;

impl Crc {
    fn of(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0_u32, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 })
        })
    }
}

#[cfg(test)]
mod test {
    #![allow(
        clippy::cast_possible_truncation,
        clippy::too_many_lines,
        reason = "tests write small archives with lengths that fit"
    )]

    use super::*;

    fn limits() -> Limits {
        Limits { files: 10, file: 1000, total: 2000, name: 100 }
    }

    /// One entry to write: its method, its compressed bytes, and the size and checksum it claims.
    struct Raw<'a> {
        name: &'a str,
        method: u16,
        packed: &'a [u8],
        size: u32,
        crc: u32,
    }

    impl<'a> Raw<'a> {
        fn stored(name: &'a str, data: &'a [u8]) -> Self {
            Self { name, method: 0, packed: data, size: data.len() as u32, crc: Crc::of(data) }
        }
    }

    fn archive(files: &[Raw<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for file in files {
            let at = out.len() as u32;
            let name = file.name.as_bytes();
            let words = [file.crc, file.packed.len() as u32, file.size];
            out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
            out.extend_from_slice(&[20, 0, 0, 0]);
            out.extend_from_slice(&file.method.to_le_bytes());
            out.extend_from_slice(&[0; 4]);
            for word in words {
                out.extend_from_slice(&word.to_le_bytes());
            }
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(name);
            out.extend_from_slice(file.packed);
            central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
            central.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
            central.extend_from_slice(&file.method.to_le_bytes());
            central.extend_from_slice(&[0; 4]);
            for word in words {
                central.extend_from_slice(&word.to_le_bytes());
            }
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0; 12]);
            central.extend_from_slice(&at.to_le_bytes());
            central.extend_from_slice(name);
        }
        let start = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&start.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    fn read(files: &[Raw<'_>], limits: &Limits) -> Result<Tree, ZipError> {
        Zip::new(&archive(files), limits).read()
    }

    #[test]
    fn stored_files_are_read_and_the_crc_is_the_formats() {
        assert_eq!(Crc::of(b"123456789"), 0xCBF4_3926);
        let tree = read(&[Raw::stored("a.md", b"# a"), Raw::stored("notes/b.md", b"b")], &limits()).unwrap();
        assert_eq!(tree.len(), 2);
        assert_eq!(tree.get(&ContentPath::parse("a.md").unwrap()), Some(&b"# a"[..]));
    }

    #[test]
    fn one_folder_around_everything_is_taken_off() {
        let around = [Raw::stored("vault/a.md", b"a"), Raw::stored("vault/n/b.md", b"b")];
        assert!(read(&around, &limits()).unwrap().get(&ContentPath::parse("n/b.md").unwrap()).is_some());
        let beside = [Raw::stored("vault/a.md", b"a"), Raw::stored("b.md", b"b")];
        assert!(read(&beside, &limits()).unwrap().get(&ContentPath::parse("vault/a.md").unwrap()).is_some());
    }

    #[test]
    fn version_control_is_left_out_and_a_bad_name_is_refused() {
        let tree = read(&[Raw::stored(".git/config", b"x"), Raw::stored("a.md", b"a")], &limits()).unwrap();
        assert_eq!(tree.len(), 1);
        let bad = read(&[Raw::stored("../a.md", b"a")], &limits());
        assert!(matches!(bad, Err(ZipError::Name { index: 0, .. })), "{bad:?}");
    }

    #[test]
    fn a_limit_and_a_damaged_checksum_are_refused() {
        let big = vec![b'x'; 1001];
        assert!(matches!(read(&[Raw::stored("a", &big)], &limits()), Err(ZipError::File { .. })));
        let few = Limits { files: 1, ..limits() };
        assert_eq!(read(&[Raw::stored("a", b"a"), Raw::stored("b", b"b")], &few), Err(ZipError::Files { limit: 1 }));
        let damaged = Raw { crc: 1, ..Raw::stored("a", b"abc") };
        assert!(matches!(read(&[damaged], &limits()), Err(ZipError::Checksum { .. })));
        assert_eq!(Zip::new(b"not a zip at all, not a zip at all", &limits()).read(), Err(ZipError::NoEnd));
    }

    #[test]
    fn a_small_header_over_a_large_inflate_stops_at_the_limit() {
        let zeros = miniz_oxide::deflate::compress_to_vec(&vec![0_u8; 100_000], 6);
        let bomb = Raw { method: 8, packed: &zeros, size: 10, crc: 0, ..Raw::stored("a", b"") };
        let read = read(&[bomb], &limits());
        assert!(matches!(read, Err(ZipError::File { .. })), "{read:?}");
    }

    #[test]
    fn what_a_folder_does_not_need_is_refused_by_name() {
        let other = Raw { method: 12, ..Raw::stored("a", b"a") };
        assert!(matches!(read(&[other], &limits()), Err(ZipError::Method { method: 12, .. })));
    }
}
