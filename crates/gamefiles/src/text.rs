//! The game's text `.NOS` containers (`NSgtdData.NOS`, `NSlangData_<code>.NOS`) and the
//! compact DAT encoding of their records. See taletool's `docs/formats/nos-text-archives.md`
//! and `docs/formats/text.md`.
//!
//! ```text
//! i32 record count
//! record: i32 id, i32 name length, name, i32 packed flag, i32 payload length, payload
//! ```

use std::path::Path;

use crate::{Error, Result};

/// The payloads of the records of a text archive whose names `wanted` accepts, with their
/// names, in stored order.
pub fn read_records(path: &Path, wanted: impl Fn(&str) -> bool) -> Result<Vec<(String, Vec<u8>)>> {
    let bytes = std::fs::read(path).map_err(|source| Error::Io { path: path.to_owned(), source })?;
    let malformed = |reason| Error::Malformed { path: path.to_owned(), reason };

    let mut reader = Reader { bytes: &bytes, offset: 0 };
    let count = reader.i32().ok_or_else(|| malformed("no record count"))?;
    let mut records = Vec::new();
    for _ in 0..count {
        let truncated = || malformed("truncated record");
        let _id = reader.i32().ok_or_else(truncated)?;
        let name_length = reader.length().ok_or_else(truncated)?;
        let name = String::from_utf8_lossy(reader.take(name_length).ok_or_else(truncated)?).into_owned();
        let _packed = reader.i32().ok_or_else(truncated)?;
        let payload_length = reader.length().ok_or_else(truncated)?;
        let payload = reader.take(payload_length).ok_or_else(truncated)?;
        if wanted(&name) {
            records.push((name, payload.to_vec()));
        }
    }
    Ok(records)
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let taken = self.bytes.get(self.offset..self.offset.checked_add(length)?)?;
        self.offset += length;
        Some(taken)
    }

    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn length(&mut self) -> Option<usize> {
        usize::try_from(self.i32()?).ok()
    }
}

/// The characters of the packed runs, by their 4-bit value; 0 stands for none.
const PACKED: [u8; 16] = [0, b' ', b'-', b'.', b'0', b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', b'\n', 0];

/// The rows of a DAT payload, as bytes in the record's encoding.
///
/// `0xFF` ends a row; another control byte starts a run whose length is its low seven bits:
/// with the high bit set, of characters packed two to a byte (see `PACKED`); otherwise of
/// bytes XORed with `0x33`. A truncated run ends the payload. Some installations (NosBreak's)
/// also put a line break around each row; it is left out.
pub fn dat_rows(payload: &[u8]) -> Vec<Vec<u8>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut offset = 0;
    while let Some(&control) = payload.get(offset) {
        offset += 1;
        if control == 0xff {
            rows.push(without_line_breaks(std::mem::take(&mut row)));
            continue;
        }
        let length = usize::from(control & 0x7f);
        if control & 0x80 != 0 {
            let Some(packed) = payload.get(offset..offset + length.div_ceil(2)) else { break };
            offset += packed.len();
            let values = packed.iter().flat_map(|byte| [byte >> 4, byte & 0x0f]).take(length);
            row.extend(values.map(|value| PACKED[usize::from(value)]).filter(|&character| character != 0));
        } else {
            let Some(raw) = payload.get(offset..offset + length) else { break };
            offset += length;
            row.extend(raw.iter().map(|byte| byte ^ 0x33));
        }
    }
    let row = without_line_breaks(row);
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

fn without_line_breaks(mut row: Vec<u8>) -> Vec<u8> {
    let line_break = |byte: &u8| matches!(byte, b'\r' | b'\n');
    let end = row.iter().rposition(|byte| !line_break(byte)).map_or(0, |at| at + 1);
    row.truncate(end);
    let start = row.iter().position(|byte| !line_break(byte)).unwrap_or(row.len());
    row.drain(..start);
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_raw_and_packed_runs() {
        // "AB", then the packed "1 2" (values 5, 1, 6), then a second row "A".
        let payload = [2, b'A' ^ 0x33, b'B' ^ 0x33, 0x83, 0x51, 0x60, 0xff, 1, b'A' ^ 0x33, 0xff];
        assert_eq!(dat_rows(&payload), [b"AB1 2".to_vec(), b"A".to_vec()]);
    }

    #[test]
    fn leaves_out_the_line_breaks_around_rows() {
        // "\nA\r", then the packed "\n1" (values 14, 5).
        let payload = [3, b'\n' ^ 0x33, b'A' ^ 0x33, b'\r' ^ 0x33, 0xff, 0x82, 0xe5, 0xff];
        assert_eq!(dat_rows(&payload), [b"A".to_vec(), b"1".to_vec()]);
    }
}
