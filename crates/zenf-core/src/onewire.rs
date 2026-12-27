//! A DS18B20 temperature sensor on a 1-Wire bus driven by a serial port, to track the air
//! temperature while testing. A development aid: nothing opens a port unless the user turns
//! it on.
//!
//! The UART makes the 1-Wire time slots: one byte at 9600 baud is the reset pulse, and each
//! byte at 115200 baud is one bit. References: Maxim application note 214, "Using a UART to
//! Implement a 1-Wire Bus Master", and the DS18B20 data sheet.
//!
//! Only one sensor on the bus is supported, so it is addressed with Skip ROM.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::thread;
use std::time::Duration;

use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::termios::{
    self, ControlModes, InputModes, OptionalActions, QueueSelector, SpecialCodeIndex,
};

const RESET_BAUD: u32 = 9600;
const SLOT_BAUD: u32 = 115_200;

const RESET_PULSE: u8 = 0xf0;
const ONE: u8 = 0xff;
const ZERO: u8 = 0x00;

const READ_ROM: u8 = 0x33;
const SKIP_ROM: u8 = 0xcc;
const CONVERT_T: u8 = 0x44;
const READ_SCRATCHPAD: u8 = 0xbe;

const FAMILY_DS18B20: u8 = 0x28;
/// The longest a conversion takes, at 12 bits. The line idles high meanwhile, which also
/// powers a sensor wired for parasite power.
const CONVERSION_TIME: Duration = Duration::from_millis(750);
/// The scratchpad reads 85 °C until the first conversion, so that value means the sensor
/// did not measure (for example it lost power). It is no plausible air temperature.
const POWER_ON_VALUE: i16 = 0x0550;

/// The serial line the bus hangs on
trait Uart {
    fn set_baud(&mut self, baud: u32) -> io::Result<()>;
    /// Send `out` and read back the same number of bytes
    fn exchange(&mut self, out: &[u8], back: &mut [u8]) -> io::Result<()>;
}

struct SerialPort(File);

impl SerialPort {
    fn open(path: &Path) -> io::Result<Self> {
        // Non-blocking, so that opening does not wait for a carrier signal
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags((OFlags::NOCTTY | OFlags::NONBLOCK).bits().cast_signed())
            .open(path)?;
        // The advisory lock pydigitemp takes too, so the two never talk over each other
        file.try_lock()?;

        let mut settings = termios::tcgetattr(&file)?;
        settings.make_raw();
        settings.control_modes |= ControlModes::CLOCAL | ControlModes::CREAD;
        settings.control_modes -= ControlModes::CSTOPB | ControlModes::CRTSCTS;
        settings.input_modes -= InputModes::IXOFF;
        // A read returns as soon as there is a byte, or empty after 1 s
        settings.special_codes[SpecialCodeIndex::VMIN] = 0;
        settings.special_codes[SpecialCodeIndex::VTIME] = 10;
        termios::tcsetattr(&file, OptionalActions::Now, &settings)?;

        let flags = fcntl_getfl(&file)?;
        fcntl_setfl(&file, flags - OFlags::NONBLOCK)?;
        Ok(Self(file))
    }
}

impl Uart for SerialPort {
    fn set_baud(&mut self, baud: u32) -> io::Result<()> {
        let mut settings = termios::tcgetattr(&self.0)?;
        settings.set_speed(baud)?;
        termios::tcsetattr(&self.0, OptionalActions::Drain, &settings)?;
        Ok(())
    }

    fn exchange(&mut self, out: &[u8], back: &mut [u8]) -> io::Result<()> {
        termios::tcflush(&self.0, QueueSelector::IOFlush)?;
        self.0.write_all(out)?;
        self.0.read_exact(back).map_err(|error| match error.kind() {
            io::ErrorKind::UnexpectedEof => failure("The serial adapter echoed nothing back"),
            _ => error,
        })
    }
}

/// An open, identified sensor
pub(crate) struct Thermometer(Sensor<SerialPort>);

impl Thermometer {
    /// Open the serial port and check that a DS18B20 answers
    pub(crate) fn open(port: &Path) -> io::Result<Self> {
        Sensor::connect(SerialPort::open(port)?).map(Self)
    }

    /// Measure and return the temperature in °C. This takes about 0.8 s.
    pub(crate) fn read(&mut self) -> io::Result<f64> {
        self.0.temperature()
    }
}

struct Sensor<U: Uart> {
    uart: U,
}

impl<U: Uart> Sensor<U> {
    fn connect(uart: U) -> io::Result<Self> {
        let mut sensor = Self { uart };
        sensor.reset()?;
        sensor.write_byte(READ_ROM)?;
        let rom: [u8; 8] = sensor.read_bytes()?;
        // With more than one device on the bus the answers collide and the CRC fails. A
        // CRC over data and its own CRC is 0, as it is for all zeros.
        if crc8(&rom) != 0 || rom == [0; 8] {
            return Err(failure(
                "Bad sensor ID. Only one 1-Wire device is supported.",
            ));
        }
        if rom[0] != FAMILY_DS18B20 {
            return Err(failure("The 1-Wire device is not a DS18B20"));
        }
        Ok(sensor)
    }

    fn temperature(&mut self) -> io::Result<f64> {
        self.reset()?;
        self.write_byte(SKIP_ROM)?;
        self.write_byte(CONVERT_T)?;
        thread::sleep(CONVERSION_TIME);
        self.reset()?;
        self.write_byte(SKIP_ROM)?;
        self.write_byte(READ_SCRATCHPAD)?;
        decode(&self.read_bytes()?)
    }

    /// Reset the bus and check that a device answers with a presence pulse
    fn reset(&mut self) -> io::Result<()> {
        self.uart.set_baud(RESET_BAUD)?;
        let mut back = [0];
        let exchanged = self.uart.exchange(&[RESET_PULSE], &mut back);
        self.uart.set_baud(SLOT_BAUD)?;
        exchanged?;
        match back[0] {
            RESET_PULSE => Err(failure("No 1-Wire sensor answers")),
            0x10..=0xe0 => Ok(()),
            _ => Err(failure("The 1-Wire bus is shorted or noisy")),
        }
    }

    /// Send a byte, least significant bit first
    fn write_byte(&mut self, byte: u8) -> io::Result<()> {
        let slots: [u8; 8] =
            std::array::from_fn(|bit| if byte >> bit & 1 == 1 { ONE } else { ZERO });
        let mut back = [0; 8];
        self.uart.exchange(&slots, &mut back)?;
        if back != slots {
            return Err(failure("Noise on the 1-Wire bus"));
        }
        Ok(())
    }

    /// Read a byte: a device sends a 0 by pulling a slot low
    fn read_byte(&mut self) -> io::Result<u8> {
        let mut back = [0; 8];
        self.uart.exchange(&[ONE; 8], &mut back)?;
        Ok((0..8).fold(0, |byte, bit| byte | (u8::from(back[bit] == ONE) << bit)))
    }

    fn read_bytes<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        for byte in &mut bytes {
            *byte = self.read_byte()?;
        }
        Ok(bytes)
    }
}

fn failure(message: &'static str) -> io::Error {
    io::Error::other(message)
}

/// The temperature in °C from the sensor's scratchpad
fn decode(scratchpad: &[u8; 9]) -> io::Result<f64> {
    if crc8(scratchpad) != 0 || *scratchpad == [0; 9] {
        return Err(failure("Bad checksum from the 1-Wire sensor"));
    }
    let raw = i16::from_le_bytes([scratchpad[0], scratchpad[1]]);
    if raw == POWER_ON_VALUE {
        return Err(failure("The 1-Wire sensor did not measure"));
    }
    // Below 12 bits the lowest bits are undefined: the configuration byte gives how many
    let undefined_bits = 3 - (scratchpad[4] >> 5 & 0b11);
    let mask = !((1_i16 << undefined_bits) - 1);
    Ok(f64::from(raw & mask) / 16.0)
}

/// The 1-Wire CRC-8 (polynomial x^8 + x^5 + x^4 + 1, bit reversed)
fn crc8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ byte, |crc, _| {
            if crc & 1 == 1 {
                (crc >> 1) ^ 0x8c
            } else {
                crc >> 1
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    /// A serial port with one device on the bus
    struct FakeBus {
        baud: u32,
        present: bool,
        rom: [u8; 8],
        scratchpad: [u8; 9],
        /// The bits the device still has to send
        sending: VecDeque<bool>,
    }

    fn with_crc<const N: usize>(mut bytes: [u8; N]) -> [u8; N] {
        bytes[N - 1] = crc8(&bytes[..N - 1]);
        bytes
    }

    /// A DS18B20 holding this temperature register and configuration byte
    fn bus(raw: i16, config: u8) -> FakeBus {
        let [low, high] = raw.to_le_bytes();
        FakeBus {
            baud: 0,
            present: true,
            rom: with_crc([0x28, 0xe9, 0x1e, 0xa1, 0x0b, 0x00, 0x00, 0]),
            scratchpad: with_crc([low, high, 0x4b, 0x46, config, 0xff, 0x0c, 0x10, 0]),
            sending: VecDeque::new(),
        }
    }

    impl FakeBus {
        fn send(&mut self, bytes: &[u8]) {
            self.sending = bytes
                .iter()
                .flat_map(|byte| (0..8).map(move |bit| byte >> bit & 1 == 1))
                .collect();
        }
    }

    impl Uart for FakeBus {
        fn set_baud(&mut self, baud: u32) -> io::Result<()> {
            self.baud = baud;
            Ok(())
        }

        fn exchange(&mut self, out: &[u8], back: &mut [u8]) -> io::Result<()> {
            if self.baud == RESET_BAUD {
                assert_eq!(out, [RESET_PULSE]);
                back[0] = if self.present { 0xe0 } else { RESET_PULSE };
                self.sending.clear();
                return Ok(());
            }
            assert_eq!(self.baud, SLOT_BAUD);
            if !self.sending.is_empty() {
                for slot in back {
                    *slot = if self.sending.pop_front().unwrap() {
                        ONE
                    } else {
                        0xfe
                    };
                }
                return Ok(());
            }
            back.copy_from_slice(out);
            let command = (0..8).fold(0, |byte, bit| byte | (u8::from(out[bit] == ONE) << bit));
            match command {
                READ_ROM => self.send(&self.rom.clone()),
                READ_SCRATCHPAD => self.send(&self.scratchpad.clone()),
                _ => {}
            }
            Ok(())
        }
    }

    fn measure(bus: FakeBus) -> io::Result<f64> {
        Sensor::connect(bus)?.temperature()
    }

    #[test]
    fn reads_temperatures_above_and_below_zero() {
        assert_eq!(measure(bus(0x01bb, 0x7f)).unwrap(), 27.6875);
        assert_eq!(measure(bus(-162, 0x7f)).unwrap(), -10.125);
    }

    #[test]
    fn drops_the_undefined_bits_of_a_lower_resolution() {
        // 9 bits: the three lowest bits mean nothing
        assert_eq!(measure(bus(0x01bf, 0x1f)).unwrap(), 27.5);
    }

    #[test]
    fn rejects_values_that_are_not_measurements() {
        assert!(measure(bus(POWER_ON_VALUE, 0x7f)).is_err());

        let mut corrupt = bus(0x01bb, 0x7f);
        corrupt.scratchpad[0] ^= 1;
        assert!(measure(corrupt).is_err());

        let mut silent = bus(0x01bb, 0x7f);
        silent.scratchpad = [0; 9];
        assert!(measure(silent).is_err());
    }

    #[test]
    fn only_accepts_a_ds18b20_that_answers() {
        let mut absent = bus(0x01bb, 0x7f);
        absent.present = false;
        assert!(measure(absent).is_err());

        // A DS18S20 has another family code and another scale
        let mut other = bus(0x01bb, 0x7f);
        other.rom = with_crc([0x10, 1, 2, 3, 4, 5, 6, 0]);
        assert!(measure(other).is_err());

        let mut collision = bus(0x01bb, 0x7f);
        collision.rom[1] ^= 1;
        assert!(measure(collision).is_err());
    }
}
