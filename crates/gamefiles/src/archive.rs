//! The game's binary `.NOS` container: a table of `(id, offset)` rows followed by records
//! that are stored raw or zlib-compressed.
//!
//! ```text
//! 0x00  16-byte header
//! 0x10  i32 entry count
//! 0x14  u8  direct-index flag
//! 0x15  entries: i32 id, i32 offset of the record
//!
//! record: u32 tag, u32 unpacked size, u32 stored size, u8 compressed, stored bytes
//! ```

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    sync::Mutex,
};

use flate2::read::ZlibDecoder;

use crate::{Error, Result};

const TABLE_OFFSET: usize = 0x15;
const ENTRY_BYTES: usize = 8;
const RECORD_HEADER_BYTES: usize = 13;
/// Far above anything the game ships; guards against reading a corrupt size.
const MAX_ENTRIES: usize = 1 << 20;
const MAX_RECORD_BYTES: usize = 64 << 20;

pub struct Archive {
    path: PathBuf,
    file: Mutex<File>,
    /// In file order, which the game relies on being sorted by id.
    entries: Vec<Entry>,
    /// When set, an id below the entry count is a position in the table.
    direct_index: bool,
}

#[derive(Clone, Copy)]
struct Entry {
    id: u32,
    offset: u32,
}

impl Archive {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let io = |source| Error::Io { path: path.clone(), source };

        let mut file = File::open(&path).map_err(io)?;
        let mut header = [0; TABLE_OFFSET];
        file.read_exact(&mut header).map_err(io)?;
        let count = i32::from_le_bytes(header[0x10..0x14].try_into().unwrap());
        let count = usize::try_from(count).ok().filter(|count| *count <= MAX_ENTRIES);
        let Some(count) = count else {
            return Err(Error::Malformed { path, reason: "implausible entry count" });
        };

        let mut table = vec![0; count * ENTRY_BYTES];
        file.read_exact(&mut table).map_err(io)?;
        let entries = table
            .as_chunks::<ENTRY_BYTES>()
            .0
            .iter()
            .map(|row| Entry {
                id: u32::from_le_bytes(row[..4].try_into().unwrap()),
                offset: u32::from_le_bytes(row[4..].try_into().unwrap()),
            })
            .collect();

        Ok(Self { path, file: Mutex::new(file), entries, direct_index: header[0x14] != 0 })
    }

    /// The unpacked content of the entry with this id, found the way the game finds it.
    pub fn read(&self, id: u32) -> Result<Option<Vec<u8>>> {
        let Some(entry) = self.find(id) else {
            return Ok(None);
        };
        let io = |source| Error::Io { path: self.path.clone(), source };

        let mut file = self.file.lock().unwrap();
        file.seek(SeekFrom::Start(entry.offset.into())).map_err(io)?;
        let mut header = [0; RECORD_HEADER_BYTES];
        file.read_exact(&mut header).map_err(io)?;
        let unpacked_size = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        let stored_size = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
        let compressed = header[12] != 0;
        if unpacked_size > MAX_RECORD_BYTES || stored_size > MAX_RECORD_BYTES {
            return Err(self.malformed("implausible record size"));
        }

        let mut stored = vec![0; stored_size];
        file.read_exact(&mut stored).map_err(io)?;
        drop(file);
        if !compressed {
            return Ok(Some(stored));
        }

        let mut unpacked = Vec::with_capacity(unpacked_size);
        ZlibDecoder::new(stored.as_slice())
            .take(MAX_RECORD_BYTES as u64)
            .read_to_end(&mut unpacked)
            .map_err(|_| self.malformed("corrupt compressed record"))?;
        Ok(Some(unpacked))
    }

    pub(crate) fn malformed(&self, reason: &'static str) -> Error {
        Error::Malformed { path: self.path.clone(), reason }
    }

    fn find(&self, id: u32) -> Option<Entry> {
        if self.direct_index && (id as usize) < self.entries.len() {
            return Some(self.entries[id as usize]);
        }
        let index = self.entries.binary_search_by_key(&id, |entry| entry.id).ok()?;
        Some(self.entries[index])
    }
}
