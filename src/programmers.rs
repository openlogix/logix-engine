//! The programmers the engine runs: one entry per programmer ID a board
//! variant may name (`programmer` in board files), with what the engine knows
//! about running it. A new programmer is one more entry here; nothing else
//! branches on a programmer's ID for these facts.

use std::path::{Path, PathBuf};

use crate::errors::ToolError;

/// One programmer.
#[derive(Debug)]
pub struct Programmer {
    /// Its ID in board files, such as `openfpgaloader`.
    pub id: &'static str,
    /// Its executable in the toolchain package (oss-cad-suite).
    pub executable: &'static str,
    /// Its own flag for printing more, used with `verbose`.
    pub verbose_flag: Option<&'static str>,
    /// The file it's given as `${BITSTREAM}`.
    pub bitstream: BitstreamFile,
}

/// The file a programmer is given as `${BITSTREAM}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitstreamFile {
    /// The build's bitstream, as it is.
    AsBuilt,
    /// A copy of it with a DFU suffix (`DFU_FILE`, next to the bitstream).
    /// dfu-util checks a file's suffix and strips it before sending: a file
    /// without one gets "Invalid DFU suffix signature", with "A valid DFU
    /// suffix will be required in a future dfu-util release".
    WithDfuSuffix,
}

/// The programmers the engine can run, in the order they're listed to users.
pub const PROGRAMMERS: &[Programmer] = &[
    Programmer {
        id: "openfpgaloader",
        executable: "openFPGALoader",
        verbose_flag: Some("--verbose"),
        bitstream: BitstreamFile::AsBuilt,
    },
    Programmer {
        id: "iceprog",
        executable: "iceprog",
        verbose_flag: Some("-v"),
        bitstream: BitstreamFile::AsBuilt,
    },
    Programmer {
        id: "dfu-util",
        executable: "dfu-util",
        verbose_flag: Some("-v"),
        bitstream: BitstreamFile::WithDfuSuffix,
    },
    Programmer {
        id: "icesprog",
        executable: "icesprog",
        verbose_flag: None,
        bitstream: BitstreamFile::AsBuilt,
    },
];

/// The programmer with this ID.
pub fn find(id: &str) -> Option<&'static Programmer> {
    PROGRAMMERS.iter().find(|p| p.id == id)
}

/// The programmer IDs, for messages: "openfpgaloader, iceprog, ...".
pub fn known() -> String {
    PROGRAMMERS
        .iter()
        .map(|p| p.id)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The copy of the bitstream with a DFU suffix, in the build folder. A
/// build deletes it with its other outputs; each upload writes it again.
pub const DFU_FILE: &str = "hardware.dfu";

impl Programmer {
    /// The file to give the programmer as `${BITSTREAM}` for this build's
    /// bitstream, written first when the programmer needs a copy.
    pub fn bitstream_file(&self, bitstream: &Path) -> Result<PathBuf, ToolError> {
        match self.bitstream {
            BitstreamFile::AsBuilt => Ok(bitstream.to_path_buf()),
            BitstreamFile::WithDfuSuffix => {
                let data = std::fs::read(bitstream).map_err(|e| {
                    ToolError::request(format!(
                        "Couldn't read the bitstream {}: {e}.",
                        bitstream.display()
                    ))
                })?;
                let out = bitstream.with_file_name(DFU_FILE);
                std::fs::write(&out, with_dfu_suffix(&data)).map_err(|e| {
                    ToolError::request(format!("Couldn't write {}: {e}.", out.display()))
                })?;
                Ok(out)
            }
        }
    }
}

/// The DFU suffix's length, in bytes (DFU 1.1, Appendix B).
const DFU_SUFFIX_LEN: usize = 16;

/// The data with a DFU 1.1 suffix appended, as dfu-suffix writes it: device
/// release, product and vendor IDs (all 0xFFFF: any device; the engine has
/// already checked that the device matches the board's USB filter, and a
/// board's bootloader may have other IDs than its filter), DFU version 1.0,
/// "UFD", the suffix's length, then the CRC of everything before the CRC.
/// Data that already ends with a valid suffix is kept as it is.
pub fn with_dfu_suffix(data: &[u8]) -> Vec<u8> {
    if has_dfu_suffix(data) {
        return data.to_vec();
    }
    let mut out = Vec::with_capacity(data.len() + DFU_SUFFIX_LEN);
    out.extend_from_slice(data);
    out.extend_from_slice(&0xffffu16.to_le_bytes()); // bcdDevice
    out.extend_from_slice(&0xffffu16.to_le_bytes()); // idProduct
    out.extend_from_slice(&0xffffu16.to_le_bytes()); // idVendor
    out.extend_from_slice(&0x0100u16.to_le_bytes()); // bcdDFU
    out.extend_from_slice(b"UFD"); // ucDfuSignature, reversed
    out.push(DFU_SUFFIX_LEN as u8); // bLength
    let crc = dfu_crc(&out);
    out.extend_from_slice(&crc.to_le_bytes()); // dwCRC
    out
}

/// Whether the data ends with a valid DFU suffix.
fn has_dfu_suffix(data: &[u8]) -> bool {
    let Some(start) = data.len().checked_sub(DFU_SUFFIX_LEN) else {
        return false;
    };
    let suffix = &data[start..];
    let crc_at = data.len() - 4;
    &suffix[8..11] == b"UFD"
        && usize::from(suffix[11]) == DFU_SUFFIX_LEN
        && dfu_crc(&data[..crc_at]).to_le_bytes() == data[crc_at..]
}

/// The DFU suffix's CRC: CRC-32 without its final inversion, as dfu-util
/// checks it.
fn dfu_crc(data: &[u8]) -> u32 {
    !crc32fast::hash(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_programmer_once() {
        let mut ids: Vec<&str> = PROGRAMMERS.iter().map(|p| p.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), PROGRAMMERS.len());
        assert_eq!(known(), "openfpgaloader, iceprog, dfu-util, icesprog");
        assert_eq!(find("dfu-util").unwrap().executable, "dfu-util");
        assert!(find("dfu_util").is_none());
    }

    /// dfu-util's own CRC (dfu_file.c): a byte at a time from 0xffffffff,
    /// with no final inversion.
    fn dfu_util_crc(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        crc
    }

    #[test]
    fn a_dfu_suffix_as_dfu_util_reads_it() {
        // The standard CRC-32 check value, inverted.
        assert_eq!(dfu_crc(b"123456789"), !0xcbf4_3926);
        assert_eq!(dfu_crc(b"123456789"), dfu_util_crc(b"123456789"));
        let data = b"a bitstream".to_vec();
        let out = with_dfu_suffix(&data);
        assert_eq!(out.len(), data.len() + 16);
        assert_eq!(&out[..data.len()], &data[..]);
        assert_eq!(
            &out[data.len()..data.len() + 12],
            &[
                0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x01, b'U', b'F', b'D', 16
            ]
        );
        let crc = u32::from_le_bytes(out[out.len() - 4..].try_into().unwrap());
        assert_eq!(crc, dfu_util_crc(&out[..out.len() - 4]));
        assert!(has_dfu_suffix(&out));
        // Added once only.
        assert_eq!(with_dfu_suffix(&out), out);
        assert!(!has_dfu_suffix(&data));
        assert!(!has_dfu_suffix(b""));
    }

    #[test]
    fn dfu_util_gets_a_copy_with_the_suffix() {
        let tmp = tempfile::tempdir().unwrap();
        let bitstream = tmp.path().join("hardware.bin");
        std::fs::write(&bitstream, b"bits").unwrap();
        let file = find("dfu-util")
            .unwrap()
            .bitstream_file(&bitstream)
            .unwrap();
        assert_eq!(file, tmp.path().join(DFU_FILE));
        assert_eq!(std::fs::read(&file).unwrap(), with_dfu_suffix(b"bits"));
        // The bitstream itself is unchanged.
        assert_eq!(std::fs::read(&bitstream).unwrap(), b"bits");
        let file = find("iceprog").unwrap().bitstream_file(&bitstream).unwrap();
        assert_eq!(file, bitstream);
    }
}
