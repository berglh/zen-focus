//! The Curve Optimizer offset of each core, read from the SMU.
//!
//! Reading needs an SMU mailbox command, so it needs root: the app runs `zenf curve read`
//! through `pkexec`. Only one command is ever sent, the one verified on a 5950X (see the plan),
//! and only on that kind of CPU. Unknown command IDs can freeze the SMU.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::{cores, smu};

/// Get the DLDO PSM margin of a core, on the MP1 mailbox
const GET_MARGIN: u32 = 0x48;
const STATUS_OK: u32 = 1;
/// The driver's number for Vermeer (Ryzen 5000)
const VERMEER_CODENAME: &str = "12";
/// Only parts with all cores: fused-off cores change the core numbering
const CORES: usize = 16;
/// The range the firmware accepts
pub const MAX_OFFSET: i32 = 30;

/// How the offsets are set, as far as the values show it. The BIOS choice itself cannot be
/// read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Every offset is zero: automatic or turned off
    Unset,
    AllCores,
    PerCore,
}

pub fn mode(offsets: &[i32]) -> Mode {
    match offsets.first() {
        Some(&first) if offsets.iter().any(|&offset| offset != first) => Mode::PerCore,
        Some(&first) if first != 0 => Mode::AllCores,
        _ => Mode::Unset,
    }
}

/// One line per core, `core offset`, which [`parse`] reads back
pub fn format(offsets: &[i32]) -> String {
    offsets
        .iter()
        .enumerate()
        .map(|(core, offset)| format!("{core} {offset}\n"))
        .collect()
}

/// The offsets from the output of [`format`]. `None` unless every core is there, in order,
/// with a value in range.
pub fn parse(text: &str) -> Option<Vec<i32>> {
    let offsets = text
        .lines()
        .enumerate()
        .map(|(index, line)| {
            let (core, offset) = line.split_once(' ')?;
            let offset: i32 = offset.parse().ok()?;
            (core.parse() == Ok(index) && offset.abs() <= MAX_OFFSET).then_some(offset)
        })
        .collect::<Option<Vec<i32>>>()?;
    (offsets.len() == CORES).then_some(offsets)
}

/// Sends one command with one argument, and returns the status and the first result
trait Mailbox {
    fn send(&mut self, command: u32, argument: u32) -> io::Result<(u32, u32)>;
}

/// The MP1 mailbox of the `ryzen_smu` driver
struct Mp1 {
    args: PathBuf,
    command: PathBuf,
}

impl Mailbox for Mp1 {
    fn send(&mut self, command: u32, argument: u32) -> io::Result<(u32, u32)> {
        let mut args = [0; 24];
        args[..4].copy_from_slice(&argument.to_le_bytes());
        write_existing(&self.args, &args)?;
        write_existing(&self.command, &command.to_le_bytes())?;
        Ok((first_u32(&self.command)?, first_u32(&self.args)?))
    }
}

fn write_existing(path: &Path, bytes: &[u8]) -> io::Result<()> {
    OpenOptions::new().write(true).open(path)?.write_all(bytes)
}

fn first_u32(path: &Path) -> io::Result<u32> {
    fs::read(path)?
        .first_chunk()
        .map(|bytes| u32::from_le_bytes(*bytes))
        .ok_or_else(|| io::Error::other("short answer from the SMU driver"))
}

/// The argument that selects a core: its die (CCD) and its number on the die
fn core_mask(core: usize) -> u32 {
    let core = core as u32;
    ((core / 8) << 28) | ((core % 8) << 20)
}

/// Read the offset of every core. Needs root.
pub fn read_offsets(smu_root: &Path, cpu_dir: &Path) -> io::Result<Vec<i32>> {
    let codename = fs::read_to_string(smu_root.join("codename"))?;
    let vermeer =
        matches!(smu::detect(smu_root), smu::Status::Supported(layout) if layout.name == "Vermeer");
    let cores = cores::discover(cpu_dir);
    if !vermeer
        || codename.trim() != VERMEER_CODENAME
        || cores.len() != CORES
        || !cores::ids_are_contiguous(&cores)
    {
        return Err(io::Error::other(
            "Curve Optimizer is only supported on a 16 core Vermeer CPU (Ryzen 9 5950X)",
        ));
    }
    read_from(&mut Mp1 {
        args: smu_root.join("smu_args"),
        command: smu_root.join("mp1_smu_cmd"),
    })
}

fn read_from(mailbox: &mut impl Mailbox) -> io::Result<Vec<i32>> {
    (0..CORES)
        .map(|core| {
            let (status, result) = mailbox.send(GET_MARGIN, core_mask(core))?;
            // Stop at the first refusal rather than send more
            if status != STATUS_OK {
                return Err(io::Error::other(format!(
                    "the SMU refused to read core {core} (status {status:#04x})"
                )));
            }
            let offset = result.cast_signed();
            if offset.abs() > MAX_OFFSET {
                return Err(io::Error::other(format!(
                    "implausible offset {offset} for core {core}"
                )));
            }
            Ok(offset)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        sent: Vec<(u32, u32)>,
        answer: fn(usize) -> (u32, i32),
    }

    impl Mailbox for Fake {
        fn send(&mut self, command: u32, argument: u32) -> io::Result<(u32, u32)> {
            let (status, offset) = (self.answer)(self.sent.len());
            self.sent.push((command, argument));
            Ok((status, offset.cast_unsigned()))
        }
    }

    fn fake(answer: fn(usize) -> (u32, i32)) -> Fake {
        Fake {
            sent: Vec::new(),
            answer,
        }
    }

    #[test]
    fn reads_each_core_with_the_verified_command_and_mask() {
        let mut mailbox = fake(|core| (STATUS_OK, -(core as i32)));
        let offsets = read_from(&mut mailbox).unwrap();
        assert_eq!(offsets[0], 0);
        assert_eq!(offsets[15], -15);
        assert!(mailbox.sent.iter().all(|&(command, _)| command == 0x48));
        assert_eq!(mailbox.sent[1].1, 0x0010_0000);
        assert_eq!(mailbox.sent[8].1, 0x1000_0000);
        assert_eq!(mailbox.sent[15].1, 0x1070_0000);
    }

    #[test]
    fn stops_at_a_refusal_or_an_implausible_value() {
        let mut mailbox = fake(|core| (if core == 2 { 0xfe } else { STATUS_OK }, -10));
        assert!(read_from(&mut mailbox).is_err());
        assert_eq!(mailbox.sent.len(), 3);
        assert!(read_from(&mut fake(|_| (STATUS_OK, 4096))).is_err());
    }

    #[test]
    fn parses_what_it_formats_and_nothing_partial() {
        let offsets: Vec<i32> = (0..16).map(|core| -core).collect();
        assert_eq!(parse(&format(&offsets)), Some(offsets.clone()));
        assert_eq!(parse(&format(&offsets[..15])), None);
        assert_eq!(parse("1 -10\n"), None);
        assert_eq!(parse(&format(&[31; 16])), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn infers_the_mode_from_the_values() {
        assert_eq!(mode(&[0; 16]), Mode::Unset);
        assert_eq!(mode(&[-10; 16]), Mode::AllCores);
        assert_eq!(mode(&[-10, -20]), Mode::PerCore);
    }
}
