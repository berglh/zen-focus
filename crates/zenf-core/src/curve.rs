//! The Curve Optimizer offset of each core, read from and written to the SMU.
//!
//! Both need an SMU mailbox command, so they need root: the app runs `zenf curve read` and
//! `zenf curve write` through `pkexec`. Only the two commands verified on a 5950X are ever sent
//! (see the plan), and only on that kind of CPU. The same IDs mean other things on other
//! generations: on Zen 2, `0x35` sets every core. Unknown command IDs can freeze the SMU.
//!
//! A written offset replaces what the BIOS set until the next reboot.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::{cores, smu};

/// Get the DLDO PSM margin of a core, on the MP1 mailbox
const GET_MARGIN: u32 = 0x48;
/// Set the DLDO PSM margin of one core, on the MP1 mailbox. The argument is the core mask with
/// the margin in the low 16 bits, as ZenStates-Core and `ruv.py` send it.
const SET_MARGIN: u32 = 0x35;
pub(crate) const STATUS_OK: u32 = 1;
/// The driver's number for Vermeer (Ryzen 5000)
const VERMEER_CODENAME: &str = "12";
/// Only parts with all cores: fused-off cores change the core numbering
const CORES: usize = 16;
/// The range the firmware accepts
pub const MAX_OFFSET: i32 = 30;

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

/// A change as an argument of `zenf curve write`, `core:offset`
pub fn format_change(core: usize, offset: i32) -> String {
    format!("{core}:{offset}")
}

/// Read back an argument made by [`format_change`]
pub fn parse_change(argument: &str) -> Option<(usize, i32)> {
    let (core, offset) = argument.split_once(':')?;
    Some((core.parse().ok()?, offset.parse().ok()?))
}

/// Sends one command with one argument, and returns the status and the first result
pub(crate) trait Mailbox {
    fn send(&mut self, command: u32, argument: u32) -> io::Result<(u32, u32)>;
}

/// A mailbox of the `ryzen_smu` driver: MP1, or RSMU with its command file
pub(crate) struct Mp1 {
    pub(crate) args: PathBuf,
    pub(crate) command: PathBuf,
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

/// The MP1 mailbox, after checking that this CPU is one the commands were verified on
pub(crate) fn mailbox(smu_root: &Path, cpu_dir: &Path) -> io::Result<Mp1> {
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
    Ok(Mp1 {
        args: smu_root.join("smu_args"),
        command: smu_root.join("mp1_smu_cmd"),
    })
}

/// Read the offset of every core. Needs root.
pub fn read_offsets(smu_root: &Path, cpu_dir: &Path) -> io::Result<Vec<i32>> {
    read_from(&mut mailbox(smu_root, cpu_dir)?)
}

/// Set the offsets of some cores, as `(core, offset)`, and return the offsets of every core as
/// read back afterwards. Needs root.
pub fn write_offsets(
    smu_root: &Path,
    cpu_dir: &Path,
    changes: &[(usize, i32)],
) -> io::Result<Vec<i32>> {
    write_to(&mut mailbox(smu_root, cpu_dir)?, changes)
}

fn write_to(mailbox: &mut impl Mailbox, changes: &[(usize, i32)]) -> io::Result<Vec<i32>> {
    // Everything is checked before the first write, since this runs as root on input from an
    // unprivileged program
    let valid = !changes.is_empty()
        && changes.iter().enumerate().all(|(index, &(core, offset))| {
            core < CORES
                && offset.unsigned_abs() <= MAX_OFFSET.unsigned_abs()
                && !changes[..index].iter().any(|&(other, _)| other == core)
        });
    if !valid {
        return Err(io::Error::other(format!(
            "each core from 0 to {} can be set once, to -{MAX_OFFSET} to +{MAX_OFFSET}",
            CORES - 1
        )));
    }
    // Nothing is written unless the current offsets read as expected (see `read_from`)
    read_from(mailbox)?;
    for &(core, offset) in changes {
        let margin = offset.cast_unsigned() & 0xffff;
        let (status, _) = mailbox.send(SET_MARGIN, core_mask(core) | margin)?;
        if status != STATUS_OK {
            return Err(io::Error::other(format!(
                "the SMU refused to set core {core} (status {status:#04x})"
            )));
        }
    }
    let offsets = read_from(mailbox)?;
    for &(core, offset) in changes {
        if offsets[core] != offset {
            return Err(io::Error::other(format!(
                "core {core} reads {} after setting {offset}",
                offsets[core]
            )));
        }
    }
    Ok(offsets)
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
            // Some older firmware for Vermeer answered with a value that is not a signed offset
            if offset.unsigned_abs() > MAX_OFFSET.unsigned_abs() {
                return Err(io::Error::other(format!(
                    "core {core} reads {offset}, outside -{MAX_OFFSET} to +{MAX_OFFSET}. The BIOS \
                     (AGESA version) may be out of date: update it before using the Curve Optimizer."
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

    /// An SMU that remembers what is written
    struct Simulated {
        offsets: [i32; CORES],
        written: Vec<u32>,
    }

    impl Mailbox for Simulated {
        fn send(&mut self, command: u32, argument: u32) -> io::Result<(u32, u32)> {
            let core = ((argument >> 28) * 8 + (argument >> 20 & 0xf)) as usize;
            if command == SET_MARGIN {
                self.written.push(argument);
                self.offsets[core] = i32::from(argument as u16 as i16);
            }
            Ok((STATUS_OK, self.offsets[core].cast_unsigned()))
        }
    }

    fn simulated() -> Simulated {
        Simulated {
            offsets: [-10; CORES],
            written: Vec::new(),
        }
    }

    #[test]
    fn writes_only_the_changed_cores_and_reads_them_back() {
        let mut smu = simulated();
        let offsets = write_to(&mut smu, &[(1, -15), (8, 5)]).unwrap();
        assert_eq!(smu.written, [0x0010_fff1, 0x1000_0005]);
        assert_eq!((offsets[0], offsets[1], offsets[8]), (-10, -15, 5));
    }

    #[test]
    fn writes_nothing_for_bad_input_or_odd_firmware() {
        let mut smu = simulated();
        let bad: [&[(usize, i32)]; 4] = [&[], &[(16, 0)], &[(0, 31)], &[(0, -1), (0, -2)]];
        for changes in bad {
            assert!(write_to(&mut smu, changes).is_err());
        }
        smu.offsets[3] = 4096;
        assert!(write_to(&mut smu, &[(0, -1)]).is_err());
        assert!(smu.written.is_empty());
    }

    #[test]
    fn parses_the_changes_it_formats() {
        assert_eq!(parse_change(&format_change(3, -15)), Some((3, -15)));
        assert_eq!(parse_change("3"), None);
        assert_eq!(parse_change("a:1"), None);
    }
}
