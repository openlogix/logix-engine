//! Serial ports (docs/tool-api.md, Serial ports; docs/requirements.md,
//! Serial Monitor): finding a connected board's serial ports, and serial
//! sessions, for the open_serial, read_serial, write_serial and
//! close_serial tools.
//!
//! A session is the engine's one piece of state that outlives a request
//! (the user's decision, 2026-11-19, for the Serial Monitor): a port stays
//! open between calls, read by a thread of its own into a buffer that
//! read_serial empties. Sessions live until close_serial or until the
//! engine exits. While program_board writes a board, its sessions are
//! paused (the port closed) and reopened after; a board that's unplugged
//! is reopened when it's back, found again by its USB IDs, serial number
//! and USB interface, since the port's name may change.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::devices::Device;
use crate::errors::{ActionCode, ToolError};

/// One serial port of a connected USB device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DevicePort {
    /// The port's name, to pass to open_serial: such as COM5 on Windows,
    /// /dev/cu.usbserial-A10 on macOS, /dev/ttyUSB1 on Linux.
    pub port: String,
    /// The USB interface it's on, when the system says, such as 1 for an
    /// FTDI chip's second channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<u8>,
    /// What it's for, by the device's board (list_devices): uart, the
    /// board's serial port, to open; programmer, the interface its
    /// programmer uses (such as an FTDI chip's first channel), not a serial
    /// port for the design. Omitted when not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<PortRole>,
    /// The port for people, in a phrase: "The Alhambra II's serial port",
    /// "The Alhambra II's programming port", or "A serial port of <the
    /// device>". Empty until list_devices names it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Where its USB device is plugged in, when the system says: matches
    /// it to its device (ports_of_devices). Not in results.
    #[serde(skip)]
    #[schemars(skip)]
    pub location: Option<PortLocation>,
    /// Its USB device's name for people, from the system's serial port
    /// list, such as "USB Serial (1a86:7523)" (usb_ports). Not in results.
    #[serde(skip)]
    #[schemars(skip)]
    pub device_name: String,
}

/// Where a serial port's USB device is plugged in, as the system's serial
/// port list gives it: the bus, when it's the number the USB listing uses
/// (macOS and Linux; Windows names its buses another way), and the port
/// path, such as 1.4.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortLocation {
    pub bus: Option<u8>,
    pub ports: Vec<u8>,
}

impl PortLocation {
    /// Whether this is the USB listing's `location` (devices.rs, such as
    /// 1-1.4.2): the same port path, and the same bus when both are known.
    /// A location without a port path (bus and address) never matches.
    pub fn is(&self, location: &str) -> bool {
        let Some((bus, path)) = location.split_once('-') else {
            return false;
        };
        let ports: Option<Vec<u8>> = path.split('.').map(|p| p.parse().ok()).collect();
        let Some(ports) = ports else {
            return false;
        };
        !self.ports.is_empty()
            && self.ports == ports
            && self.bus.is_none_or(|b| bus.parse() == Ok(b))
    }
}

/// What a serial port is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PortRole {
    /// The board's UART: the one to open.
    Uart,
    /// The interface the board's programmer uses.
    Programmer,
}

/// A port's phrase for people, by its role and the device's `who` (such as
/// "the Alhambra II").
pub fn port_description(role: Option<PortRole>, who: &str) -> String {
    let mut chars = who.chars();
    let who_cap = match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    };
    match role {
        Some(PortRole::Uart) => format!("{who_cap}'s serial port"),
        Some(PortRole::Programmer) => format!("{who_cap}'s programming port"),
        None => format!("A serial port of {who}"),
    }
}

/// What identifies a USB device across unplugging: its USB IDs and serial
/// number (its bus address and port name may change).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceKey {
    pub vid: u16,
    pub pid: u16,
    pub serial_number: Option<String>,
}

impl DeviceKey {
    pub fn of(device: &Device) -> Option<DeviceKey> {
        Some(DeviceKey {
            vid: u16::from_str_radix(&device.vid, 16).ok()?,
            pid: u16::from_str_radix(&device.pid, 16).ok()?,
            serial_number: device.serial_number.clone(),
        })
    }
}

/// The system's serial ports that are on a USB device, with that device's
/// key as the system's serial port list reports it (system ports and
/// Bluetooth ports are left out). Each has a description from the names
/// that list gives, "A serial port of <the device>", which list_devices
/// replaces for the ports it ties to a device.
pub fn usb_ports() -> Vec<(DeviceKey, DevicePort)> {
    let Ok(ports) = serialport::available_ports() else {
        return Vec::new();
    };
    // Only macOS numbers a CDC port by its data interface.
    let cdc = if cfg!(target_os = "macos") {
        crate::devices::cdc_interfaces()
    } else {
        Vec::new()
    };
    ports
        .into_iter()
        .filter_map(|p| match p.port_type {
            serialport::SerialPortType::UsbPort(u) => {
                let name = crate::devices::label(
                    u.manufacturer.as_deref(),
                    u.product.as_deref(),
                    &format!("{:04x}", u.vid),
                    &format!("{:04x}", u.pid),
                );
                Some((
                    DeviceKey {
                        vid: u.vid,
                        pid: u.pid,
                        serial_number: u.serial_number,
                    },
                    DevicePort {
                        port: macos_callout(p.port_name),
                        interface: control_interface(
                            &cdc,
                            u.vid,
                            u.pid,
                            u.location
                                .as_ref()
                                .map(|l| (l.bus_id().parse().ok(), l.port_chain())),
                            u.interface,
                        ),
                        role: None,
                        location: u.location.as_ref().map(|l| PortLocation {
                            bus: l.bus_id().parse().ok(),
                            ports: l.port_chain().to_vec(),
                        }),
                        description: port_description(None, &name),
                        device_name: name,
                    },
                ))
            }
            _ => None,
        })
        .collect()
}

/// A port's USB interface as Linux and Windows number it: for a CDC
/// serial port that macOS lists under its data interface, the function's
/// control interface, from its device's descriptors (`cdc`, found by its
/// USB location, else by its USB IDs when only one device has them). Any
/// other interface as it is.
fn control_interface(
    cdc: &[crate::devices::CdcInterfaces],
    vid: u16,
    pid: u16,
    location: Option<(Option<u8>, &[u8])>,
    interface: Option<u8>,
) -> Option<u8> {
    let i = interface?;
    let same_ids = || cdc.iter().filter(|c| c.vid == vid && c.pid == pid);
    let device = match location {
        Some((bus, ports)) => {
            same_ids().find(|c| c.ports == ports && bus.is_none_or(|b| b == c.bus))
        }
        None => match same_ids().collect::<Vec<_>>().as_slice() {
            [only] => Some(*only),
            _ => None,
        },
    };
    Some(
        device
            .and_then(|c| c.data_to_control.iter().find(|(d, _)| *d == i))
            .map_or(i, |(_, control)| *control),
    )
}

/// On macOS, the callout device (/dev/cu.*), which opens without waiting
/// for a modem's carrier line, rather than the dial-in one (/dev/tty.*).
fn macos_callout(name: String) -> String {
    match name.strip_prefix("/dev/tty.") {
        Some(rest) if cfg!(target_os = "macos") => format!("/dev/cu.{rest}"),
        _ => name,
    }
}

/// The serial ports of each device in `devices`, by index, from the
/// system's USB ports: first those with the device's USB IDs at its USB
/// location (the port path, where it's plugged in), which tells apart
/// devices with the same USB IDs whatever their serial numbers; else those
/// with its USB IDs and serial number. A device with no serial number and
/// no location match gets ports only when no other listed device has its
/// USB IDs, since they couldn't be told apart.
///
/// Some devices give the USB listing and the serial port list different
/// serial numbers (the Tang Nano 9K's BL702 debugger, 2026-11-25: its
/// listing reads `FactoryAIOT Pro"3DUal`, macOS's port list `FactoryAIOT
/// Pro`). The location finds their ports beside another device with the
/// same USB IDs (an Alhambra II, 2026-12-05). Without a location, such a
/// device takes the ports with its USB IDs anyway when they can only be its
/// own: no other listed device has its USB IDs, they all report one serial
/// number, and no USB interface comes twice (two such devices would give
/// each interface twice).
pub fn ports_of_devices(
    devices: &[Device],
    ports: &[(DeviceKey, DevicePort)],
) -> Vec<Vec<DevicePort>> {
    let keys: Vec<Option<DeviceKey>> = devices.iter().map(DeviceKey::of).collect();
    keys.iter()
        .enumerate()
        .map(|(i, key)| {
            let Some(key) = key else {
                return Vec::new();
            };
            let same_ids = |k: &DeviceKey| k.vid == key.vid && k.pid == key.pid;
            let twins: Vec<usize> = keys
                .iter()
                .enumerate()
                .filter(|(_, k)| k.as_ref().is_some_and(same_ids))
                .map(|(j, _)| j)
                .collect();
            // At the device's location, and at no other twin's (on Windows,
            // where only the port path is compared, two buses could have the
            // same one).
            let mut found: Vec<DevicePort> = ports
                .iter()
                .filter(|(k, p)| {
                    same_ids(k)
                        && p.location.as_ref().is_some_and(|l| {
                            l.is(&devices[i].location)
                                && twins.iter().all(|&j| j == i || !l.is(&devices[j].location))
                        })
                })
                .map(|(_, p)| p.clone())
                .collect();
            if found.is_empty() {
                if key.serial_number.is_none() && twins.len() > 1 {
                    return Vec::new();
                }
                found = ports
                    .iter()
                    .filter(|(k, _)| {
                        same_ids(k)
                            && (key.serial_number.is_none()
                                || same_serial_number(&k.serial_number, &key.serial_number))
                    })
                    .map(|(_, p)| p.clone())
                    .collect();
            }
            if found.is_empty() && twins.len() == 1 {
                found = only_ports_of(key, ports);
            }
            found.sort_by(|a, b| (a.interface, &a.port).cmp(&(b.interface, &b.port)));
            found.dedup();
            found
        })
        .collect()
}

/// Whether two serial numbers are the same, in any case: Windows' port list
/// reads them from the device instance ID, which Windows keeps in capitals
/// (the iCESugar v1.5's `…a5a5a5a5…` is `…A5A5A5A5…` there, 2026-11-26), while
/// the USB listing reads the device's own.
fn same_serial_number(a: &Option<String>, b: &Option<String>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => a == b,
    }
}

/// The ports with `key`'s USB IDs, when they can only be that device's
/// (ports_of_devices, which checks no other listed device has its USB IDs):
/// they all report one serial number, and no USB interface comes twice.
fn only_ports_of(key: &DeviceKey, ports: &[(DeviceKey, DevicePort)]) -> Vec<DevicePort> {
    // Each port once: macOS lists each as /dev/tty.* and /dev/cu.*, which
    // usb_ports gives the same name.
    let mut same_ids: Vec<&(DeviceKey, DevicePort)> = Vec::new();
    for entry in ports
        .iter()
        .filter(|(k, _)| k.vid == key.vid && k.pid == key.pid)
    {
        if !same_ids.iter().any(|(_, p)| p.port == entry.1.port) {
            same_ids.push(entry);
        }
    }
    let Some((first, _)) = same_ids.first() else {
        return Vec::new();
    };
    let one_serial = same_ids
        .iter()
        .all(|(k, _)| k.serial_number == first.serial_number);
    let mut interfaces: Vec<Option<u8>> = same_ids.iter().map(|(_, p)| p.interface).collect();
    interfaces.sort();
    let unique_interfaces = interfaces.windows(2).all(|w| w[0] != w[1])
        && (interfaces.iter().all(Option::is_some) || interfaces.len() == 1);
    if one_serial && unique_interfaces {
        same_ids.iter().map(|(_, p)| p.clone()).collect()
    } else {
        Vec::new()
    }
}

/// A USB serial port that list_devices couldn't tie to a listed device
/// (ListDevicesOutput.other_serial_ports), such as one whose device gives
/// the serial port list another serial number than its USB listing, two
/// adapters without serial numbers that look the same, or a device the
/// engine can't open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OtherSerialPort {
    /// The port's name, to pass to open_serial (without device).
    pub port: String,
    /// The USB vendor ID of the device it's on, as the system's serial port
    /// list reports it: 4 lowercase hex digits, such as 0403.
    pub vid: String,
    /// The USB product ID, the same way, such as 6010.
    pub pid: String,
    /// The device's serial number, as the serial port list reports it.
    /// Omitted when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial_number: Option<String>,
    /// The USB interface it's on, when the system says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<u8>,
    /// Its USB device's name for people, as the system's serial port list
    /// gives it, such as "USB Serial (1a86:7523)": what a menu of ports
    /// shows for it.
    pub device_name: String,
    /// The port for people, in a phrase: "A serial port of <the device>",
    /// such as "A serial port of USB Serial (1a86:7523)".
    pub description: String,
}

/// The USB serial ports in `ports` that aren't among `taken` (the listed
/// devices' ports), by USB IDs, interface and name.
pub fn other_ports(
    taken: &[Vec<DevicePort>],
    ports: &[(DeviceKey, DevicePort)],
) -> Vec<OtherSerialPort> {
    let mut out: Vec<OtherSerialPort> = ports
        .iter()
        .filter(|(_, p)| !taken.iter().flatten().any(|t| t.port == p.port))
        .map(|(k, p)| OtherSerialPort {
            port: p.port.clone(),
            vid: format!("{:04x}", k.vid),
            pid: format!("{:04x}", k.pid),
            serial_number: k.serial_number.clone(),
            interface: p.interface,
            device_name: p.device_name.clone(),
            description: p.description.clone(),
        })
        .collect();
    out.sort_by(|a, b| {
        (&a.vid, &a.pid, a.interface, &a.port).cmp(&(&b.vid, &b.pid, b.interface, &b.port))
    });
    out.dedup_by(|a, b| a.port == b.port);
    out
}

/// The port of a board's UART among a device's ports: the one on the
/// UART's USB interface when the board's data gives it, else the device's
/// only port. None when it can't be told.
pub fn uart_port(ports: &[DevicePort], usb_interface: Option<u8>) -> Option<String> {
    match usb_interface {
        Some(i) => ports
            .iter()
            .find(|p| p.interface == Some(i))
            .map(|p| p.port.clone()),
        None if ports.len() == 1 => Some(ports[0].port.clone()),
        None => None,
    }
}

// ---- Sessions ----

/// Something that happened to a session's port, in the order it happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SerialEvent {
    /// What happened: paused (program_board is writing the board, so the
    /// port is closed), resumed (reopened after that), disconnected (the
    /// port went away, such as the board being unplugged), reconnected
    /// (reopened when it came back), or overflow (data arrived faster than
    /// it was read, and the oldest was dropped).
    pub kind: SerialEventKind,
    /// The same for people, such as "Closing the serial port while the
    /// board is programmed.".
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SerialEventKind {
    Paused,
    Resumed,
    Disconnected,
    Reconnected,
    Overflow,
}

/// What a session's reader has gathered since the last read.
#[derive(Default)]
struct Inbox {
    bytes: Vec<u8>,
    events: Vec<SerialEvent>,
    overflowed: bool,
}

/// The most a session keeps unread; older data is dropped first.
const INBOX_LIMIT: usize = 1 << 20;

/// How long the reader waits for data in one read, and so how soon it
/// notices a pause or a close.
const READ_SLICE: Duration = Duration::from_millis(20);

/// On Windows, how often the reader looks for data while there's none
/// (nothing_to_read).
const POLL: Duration = Duration::from_millis(4);

/// On Windows, how often the reader reads anyway while there's no data, to
/// find out that the port went away should its driver not say so.
const PROBE: Duration = Duration::from_millis(500);

/// How often a closed port is tried again.
const RETRY: Duration = Duration::from_millis(300);

/// How long a pause waits, at most, for the sessions to let go of their
/// ports. Opening a port, which it may have to wait for, can be slow.
const LET_GO: Duration = Duration::from_secs(2);

/// How long what arrives is ignored once a port is opened
/// (discard_leftovers).
const SETTLE: Duration = Duration::from_millis(100);

struct Session {
    id: String,
    baud: u32,
    /// The port's name now: it may change when the board comes back.
    port_name: Mutex<String>,
    /// The device it belongs to, when open_serial named one: which
    /// program_board pauses it, and how to find the port again.
    owner: Option<PortOwner>,
    /// The open port's handle for writing (the reader has its own); None
    /// while paused or gone.
    port: Mutex<Option<Box<dyn serialport::SerialPort>>>,
    /// Whether the reader has the port, from before it starts opening it
    /// until every handle is closed: `port` is None while it's being opened,
    /// and a pause that went by it returned too soon, so a debugger opening
    /// the port right after an upload found it busy (2026-12-24).
    held: AtomicBool,
    inbox: Mutex<Inbox>,
    arrived: tokio::sync::Notify,
    /// How many pauses hold it now: program_board calls, and debug sessions
    /// on its port.
    pauses: AtomicUsize,
    /// Why it's paused, for its messages: "while the board is programmed",
    /// set by the latest pause.
    pause_why: Mutex<&'static str>,
    closed: AtomicBool,
    /// The reader thread, which close waits for: the port is free only
    /// once it has let go of its handle.
    reader: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Session {
    fn push_event(&self, kind: SerialEventKind, message: &str) {
        log::info!("Serial session {}: {message}", self.id);
        self.inbox.lock().unwrap().events.push(SerialEvent {
            kind,
            message: message.to_string(),
        });
        self.arrived.notify_waiters();
    }

    fn push_bytes(&self, data: &[u8]) {
        let mut inbox = self.inbox.lock().unwrap();
        inbox.bytes.extend_from_slice(data);
        if inbox.bytes.len() > INBOX_LIMIT {
            let extra = inbox.bytes.len() - INBOX_LIMIT;
            inbox.bytes.drain(..extra);
            if !inbox.overflowed {
                inbox.overflowed = true;
                inbox.events.push(SerialEvent {
                    kind: SerialEventKind::Overflow,
                    message: "Data arrived faster than it was read: the oldest was dropped.".into(),
                });
            }
        }
        drop(inbox);
        self.arrived.notify_waiters();
    }

    fn is_open(&self) -> bool {
        self.port.lock().unwrap().is_some()
    }

    /// The port's name now: found again by the port's own key and interface
    /// when the session has a device, else the name it was opened with.
    fn current_name(&self) -> String {
        if let Some(owner) = &self.owner
            && let Some((_, p)) = usb_ports()
                .into_iter()
                .find(|(k, p)| *k == owner.port_key && p.interface == owner.interface)
        {
            *self.port_name.lock().unwrap() = p.port.clone();
            return p.port;
        }
        self.port_name.lock().unwrap().clone()
    }
}

fn open_port(name: &str, baud: u32) -> serialport::Result<Box<dyn serialport::SerialPort>> {
    open(name, baud, READ_SLICE)
}

/// Opens a serial port, for the engine's serial sessions and its debug
/// sessions alike, and asks a USB serial bridge to pass on what it receives
/// at once. FTDI chips otherwise hold a few received bytes for up to their
/// latency timer, 16 ms by default, which made each of the debugger's round
/// trips take 16 ms on FTDI boards against 2 ms on the iCESugar's iCELink
/// (measured on macOS, 2026-12-06); with 1 ms they take 2 ms too. macOS
/// (Apple's FTDI driver, IOSSDATALAT) and Linux (ftdi_sio, the low-latency
/// flag, which any user may set) set the chip's timer to 1 ms, and the chip
/// keeps it until it's unplugged. Other bridges ignore it, and a failure
/// is only logged. On Windows, FTDI's driver keeps the timer in the
/// registry, which only an admin can change: 16 ms stays (the user's
/// decision, 2026-12-06).
pub fn open(
    name: &str,
    baud: u32,
    timeout: Duration,
) -> serialport::Result<Box<dyn serialport::SerialPort>> {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let port = serialport::new(name, baud).timeout(timeout).open_native()?;
        if let Err(e) = termios_speed(port.as_raw_fd(), baud) {
            log::debug!("{name}: couldn't set {baud} baud through termios: {e}");
        }
        if let Err(e) = low_latency(port.as_raw_fd()) {
            log::debug!("{name}: couldn't ask for low latency: {e}");
        }
        Ok(Box::new(port))
    }
    #[cfg(not(unix))]
    serialport::new(name, baud).timeout(timeout).open()
}

/// Sets a standard speed through termios on macOS, after serialport has
/// set it with IOSSIOSPEED, which serialport always uses there. Some USB
/// serial bridges ignore IOSSIOSPEED and keep the termios speed: the Tang
/// Nano 9K's BL702, which emulates an FT2232D with Apple's FTDI driver,
/// stayed at serialport's 9600 termios base whatever speed was asked
/// (found 2026-12-12; Windows and Linux were fine). Speeds termios can't
/// name (above 230400) keep IOSSIOSPEED alone. A failure is only logged.
#[cfg(target_os = "macos")]
fn termios_speed(fd: std::os::fd::RawFd, baud: u32) -> std::io::Result<()> {
    const STANDARD: [u32; 18] = [
        50, 75, 110, 134, 150, 200, 300, 600, 1200, 1800, 2400, 4800, 9600, 19200, 38400, 57600,
        115200, 230400,
    ];
    if !STANDARD.contains(&baud) {
        return Ok(());
    }
    // SAFETY: fd is an open serial port; termios is plain data that
    // tcgetattr fills before it's read.
    unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut t) == -1 {
            return Err(std::io::Error::last_os_error());
        }
        // On macOS a speed_t is the speed itself (B115200 is 115200).
        if libc::cfsetspeed(&mut t, libc::speed_t::from(baud)) == -1
            || libc::tcsetattr(fd, libc::TCSANOW, &t) == -1
        {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn termios_speed(_fd: std::os::fd::RawFd, _baud: u32) -> std::io::Result<()> {
    Ok(())
}

/// The latency timer of Apple's FTDI driver: IOSSDATALAT,
/// _IOW('T', 0, unsigned long) in IOKit/serial/ioss.h. The driver takes the
/// value as the chip's timer in milliseconds (1000 gave 232 ms: its low
/// byte).
#[cfg(target_os = "macos")]
fn low_latency(fd: std::os::fd::RawFd) -> std::io::Result<()> {
    const IOSSDATALAT: libc::c_ulong = 0x8008_5400;
    let ms: libc::c_ulong = 1;
    // SAFETY: fd is an open serial port, and the ioctl reads one c_ulong.
    if unsafe { libc::ioctl(fd, IOSSDATALAT, &ms) } == -1 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// ftdi_sio sets the chip's latency timer to 1 ms while the port has
/// ASYNC_LOW_LATENCY, a flag any user may set (setserial's low_latency).
#[cfg(target_os = "linux")]
fn low_latency(fd: std::os::fd::RawFd) -> std::io::Result<()> {
    /// struct serial_struct, from linux/serial.h.
    #[repr(C)]
    struct SerialStruct {
        type_: libc::c_int,
        line: libc::c_int,
        port: libc::c_uint,
        irq: libc::c_int,
        flags: libc::c_int,
        xmit_fifo_size: libc::c_int,
        custom_divisor: libc::c_int,
        baud_base: libc::c_int,
        close_delay: libc::c_ushort,
        io_type: libc::c_char,
        reserved_char: [libc::c_char; 1],
        hub6: libc::c_int,
        closing_wait: libc::c_ushort,
        closing_wait2: libc::c_ushort,
        iomem_base: *mut libc::c_uchar,
        iomem_reg_shift: libc::c_ushort,
        port_high: libc::c_uint,
        iomap_base: libc::c_ulong,
    }
    const ASYNC_LOW_LATENCY: libc::c_int = 1 << 13;
    // SAFETY: an all-zero serial_struct is valid (a null pointer included),
    // and both ioctls take a pointer to one.
    unsafe {
        let mut ss: SerialStruct = std::mem::zeroed();
        if libc::ioctl(fd, libc::TIOCGSERIAL, &mut ss) == -1 {
            return Err(std::io::Error::last_os_error());
        }
        if ss.flags & ASYNC_LOW_LATENCY != 0 {
            return Ok(());
        }
        ss.flags |= ASYNC_LOW_LATENCY;
        if libc::ioctl(fd, libc::TIOCSSERIAL, &ss) == -1 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
fn low_latency(_fd: std::os::fd::RawFd) -> std::io::Result<()> {
    Ok(())
}

/// Whether a read would only wait, on Windows; false elsewhere. The serial
/// library opens ports for synchronous I/O (serialport-rs#55), and Windows
/// runs one such operation at a time on a port, through any of its handles:
/// a write waits for a read under way, up to READ_SLICE, and may lose its
/// turn to the reader's next one, again and again. So each key typed in a
/// Serial Monitor could go out late, by a different time each (the user's
/// report, 2026-12-22, of slow and uneven echo; this cause is from reading
/// the code). Without waiting reads, a write goes out at once.
fn nothing_to_read(port: &dyn serialport::SerialPort) -> bool {
    // An error is for the read to report.
    cfg!(windows) && matches!(port.bytes_to_read(), Ok(0))
}

/// The reader: moves what arrives into the inbox, closes the port while
/// paused, and reopens it when the pause ends or the port comes back.
///
/// It reads its own handle to the port (`reader`), and write_serial uses
/// another (`Session::port`, a clone): with one handle under one lock, a
/// write waited for the reader to let go, and on macOS (whose locks don't
/// queue) that took a second or more per keystroke (the user's report,
/// 2026-11-19).
fn read_loop(s: Arc<Session>, mut reader: Option<Box<dyn serialport::SerialPort>>) {
    let mut buf = [0u8; 4096];
    // Why the port is closed, if it is: paused or gone. A session started
    // while its board is programmed has no port yet (Sessions::open).
    let mut paused = reader.is_none();
    let mut gone = false;
    let mut never_opened = reader.is_none();
    let mut last_read = std::time::Instant::now();
    let close = |s: &Session, reader: &mut Option<Box<dyn serialport::SerialPort>>| {
        reader.take();
        s.port.lock().unwrap().take();
        s.held.store(false, Ordering::SeqCst);
    };
    while !s.closed.load(Ordering::SeqCst) {
        if s.pauses.load(Ordering::SeqCst) > 0 {
            if reader.is_some() {
                close(&s, &mut reader);
                let why = *s.pause_why.lock().unwrap();
                s.push_event(
                    SerialEventKind::Paused,
                    &format!("Closing the serial port {why}."),
                );
            }
            paused = true;
            std::thread::sleep(READ_SLICE);
            continue;
        }
        let Some(port) = reader.as_mut() else {
            let name = s.current_name();
            // Held first, then the pauses looked at again: a pause starting
            // now either is seen here or waits for this opening.
            s.held.store(true, Ordering::SeqCst);
            if s.pauses.load(Ordering::SeqCst) > 0 {
                s.held.store(false, Ordering::SeqCst);
                continue;
            }
            match open_port(&name, s.baud).and_then(|p| Ok((p.try_clone()?, p))) {
                Ok((writer, mut p)) => {
                    *s.port.lock().unwrap() = Some(writer);
                    // Not when the board is back after an unplug: what it
                    // says then is the design's first output.
                    if paused {
                        discard_leftovers(&s.id, p.as_mut(), || {
                            s.closed.load(Ordering::SeqCst) || s.pauses.load(Ordering::SeqCst) > 0
                        });
                    }
                    reader = Some(p);
                    if gone {
                        s.push_event(
                            SerialEventKind::Reconnected,
                            &format!("The serial port {name} is back: reopened."),
                        );
                    } else if paused {
                        s.push_event(
                            SerialEventKind::Resumed,
                            &format!(
                                "{} the serial port {name}.",
                                if never_opened { "Opened" } else { "Reopened" }
                            ),
                        );
                    }
                    paused = false;
                    gone = false;
                    never_opened = false;
                }
                Err(e) => {
                    s.held.store(false, Ordering::SeqCst);
                    // The first opening's problem, such as a port another
                    // program holds: open_serial couldn't report it. Not a
                    // port that isn't there: the board is still starting.
                    if never_opened && !gone && port_listed(&name) {
                        gone = true;
                        s.push_event(
                            SerialEventKind::Disconnected,
                            &open_error(&name, &e).message,
                        );
                    }
                    std::thread::sleep(RETRY);
                }
            }
            continue;
        };
        if last_read.elapsed() < PROBE && nothing_to_read(port.as_ref()) {
            std::thread::sleep(POLL);
            continue;
        }
        last_read = std::time::Instant::now();
        match port.read(&mut buf) {
            Ok(0) => std::thread::sleep(READ_SLICE),
            Ok(n) => s.push_bytes(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => {
                close(&s, &mut reader);
                gone = true;
                s.push_event(
                    SerialEventKind::Disconnected,
                    &format!(
                        "The serial port went away ({e}): it's reopened when the board is back."
                    ),
                );
            }
        }
    }
    close(&s, &mut reader);
}

/// Discards what a port holds when it's opened, and what arrives in its
/// first moment (SETTLE), or until `stop`, and logs it: it's from before
/// the session, such as the messages of the board's programmer (on Windows,
/// the iCESugar v1.5's port gave lines such as "@reset" and "@cdone:0"
/// after an upload; the user's report, 2026-12-20) or a debugger's traffic.
/// Done at every opening but the one after an unplug (the user's decision,
/// 2026-12-20). Clearing the system's buffer isn't enough if the board
/// holds them.
fn discard_leftovers(id: &str, port: &mut dyn serialport::SerialPort, stop: impl Fn() -> bool) {
    let start = std::time::Instant::now();
    let mut dropped = Vec::new();
    let mut buf = [0u8; 4096];
    while start.elapsed() < SETTLE && !stop() {
        match port.read(&mut buf) {
            Ok(0) => std::thread::sleep(READ_SLICE),
            Ok(n) => dropped.extend_from_slice(&buf[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted
                ) => {}
            // The port went away: the reader's next read finds out.
            Err(_) => break,
        }
    }
    if !dropped.is_empty() {
        log::info!(
            "Serial session {id}: discarded {} bytes from before the port was opened: {:?}",
            dropped.len(),
            String::from_utf8_lossy(&dropped)
        );
    }
}

/// The engine's serial sessions.
pub struct Sessions {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    /// The program_board calls writing a board now. A session is added, and
    /// a pause starts, under this lock, so neither misses the other.
    programming: ProgrammingCalls,
    next: AtomicU64,
}

/// A program_board call writing a board: the sessions it pauses, those
/// opened meanwhile included.
struct Programming {
    device: DeviceKey,
    paused: Mutex<Vec<Arc<Session>>>,
}

/// The calls writing a board now, shared with the guards that end them.
type ProgrammingCalls = Arc<Mutex<Vec<Arc<Programming>>>>;

impl Programming {
    fn writes(&self, owner: Option<&PortOwner>) -> bool {
        owner.is_some_and(|o| o.device == self.device)
    }
}

/// The process's sessions.
pub fn sessions() -> &'static Sessions {
    static SESSIONS: OnceLock<Sessions> = OnceLock::new();
    SESSIONS.get_or_init(|| Sessions {
        sessions: Mutex::new(HashMap::new()),
        programming: Arc::default(),
        next: AtomicU64::new(1),
    })
}

/// What a read returns.
pub struct ReadResult {
    /// Exactly the bytes received.
    pub bytes: Vec<u8>,
    pub events: Vec<SerialEvent>,
    pub open: bool,
    pub port: String,
}

fn no_session(id: &str) -> ToolError {
    ToolError::request(format!(
        "session: there's no open serial session {id:?}. Open one with open_serial."
    ))
}

/// The device a session's port is on (open_serial's device).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortOwner {
    /// The device's key from its ID (the USB listing's), which program_board
    /// pauses by.
    pub device: DeviceKey,
    /// The port's own key and USB interface, as the system's serial port
    /// list reports them, to find the port again after an unplug: the two
    /// lists may give different serial numbers (ports_of_devices).
    pub port_key: DeviceKey,
    pub interface: Option<u8>,
}

impl Sessions {
    /// Opens a port. `owner`, its device, lets the session find the port
    /// again after the board is unplugged, and pause it while program_board
    /// writes that board. Opened during such a write, the session starts
    /// paused, with its port untouched: it opened the port in the middle of
    /// an upload, and showed what the iCESugar v1.5's programmer writes
    /// there, "@start" and "@cdone:1" (the user's report, 2026-12-23).
    pub fn open(
        &self,
        name: &str,
        baud: u32,
        owner: Option<PortOwner>,
    ) -> Result<(String, String), ToolError> {
        if let Some(other) = self
            .sessions
            .lock()
            .unwrap()
            .values()
            .find(|s| *s.port_name.lock().unwrap() == name)
        {
            return Err(ToolError::request(format!(
                "port: {name} is open already, in session {}. Read it there, or close it first.",
                other.id
            )));
        }
        let programming = self
            .programming
            .lock()
            .unwrap()
            .iter()
            .any(|p| p.writes(owner.as_ref()));
        let port = if programming {
            None
        } else {
            Some(open_port(name, baud).map_err(|e| open_error(name, &e))?)
        };
        self.start(name, port, baud, owner)
    }

    /// Starts a session on a port already open (open; tests give a
    /// pseudo-terminal), with what it holds discarded first, so everything
    /// read, and every answer to a write, is from after the opening. With
    /// no port, the board is being programmed: the reader opens it after.
    fn start(
        &self,
        name: &str,
        mut port: Option<Box<dyn serialport::SerialPort>>,
        baud: u32,
        owner: Option<PortOwner>,
    ) -> Result<(String, String), ToolError> {
        // The writer's own handle (read_loop says why).
        let writer = port
            .as_ref()
            .map(|p| p.try_clone())
            .transpose()
            .map_err(|e| ToolError::engine(format!("Can't use the serial port {name}: {e}")))?;
        let id = format!("serial-{}", self.next.fetch_add(1, Ordering::SeqCst));
        if let Some(port) = port.as_mut() {
            discard_leftovers(&id, port.as_mut(), || false);
        }
        let opened = port.is_some();
        let session = Arc::new(Session {
            id: id.clone(),
            baud,
            port_name: Mutex::new(name.to_string()),
            owner,
            port: Mutex::new(writer),
            held: AtomicBool::new(opened),
            inbox: Mutex::new(Inbox::default()),
            arrived: tokio::sync::Notify::new(),
            pauses: AtomicUsize::new(0),
            pause_why: Mutex::new(PROGRAMMING),
            closed: AtomicBool::new(false),
            reader: Mutex::new(None),
        });
        // Paused by the programming going on, whether it was before the port
        // was opened or since.
        let programming = self.programming.lock().unwrap();
        for p in programming
            .iter()
            .filter(|p| p.writes(session.owner.as_ref()))
        {
            session.pauses.fetch_add(1, Ordering::SeqCst);
            p.paused.lock().unwrap().push(session.clone());
        }
        if !opened {
            session.push_event(
                SerialEventKind::Paused,
                "The board is being programmed: the serial port opens after that.",
            );
        }
        let session_for_reader = session.clone();
        let reader = std::thread::Builder::new()
            .name(format!("serial {id}"))
            .spawn(move || read_loop(session_for_reader, port))
            .map_err(|e| ToolError::engine(format!("Can't start reading {name}: {e}")))?;
        *session.reader.lock().unwrap() = Some(reader);
        self.sessions.lock().unwrap().insert(id.clone(), session);
        drop(programming);
        if opened {
            log::info!("Serial session {id}: opened {name} at {baud} baud");
        }
        Ok((id, name.to_string()))
    }

    fn get(&self, id: &str) -> Result<Arc<Session>, ToolError> {
        self.sessions
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| no_session(id))
    }

    /// What arrived since the last read, exactly. Waits up to `wait` for
    /// data or an event (or, with `until`, for those bytes), then returns
    /// what there is.
    pub async fn read(
        &self,
        id: &str,
        wait: Duration,
        until: Option<&[u8]>,
    ) -> Result<ReadResult, ToolError> {
        let s = self.get(id)?;
        let deadline = tokio::time::Instant::now() + wait;
        let mut received = Vec::new();
        let mut events = Vec::new();
        loop {
            // Registered before taking the inbox, so data that arrives in
            // between still wakes the wait below.
            let arrived = s.arrived.notified();
            tokio::pin!(arrived);
            arrived.as_mut().enable();
            let (bytes, new_events) = {
                let mut inbox = s.inbox.lock().unwrap();
                inbox.overflowed = false;
                (
                    std::mem::take(&mut inbox.bytes),
                    std::mem::take(&mut inbox.events),
                )
            };
            received.extend_from_slice(&bytes);
            events.extend(new_events);
            let done = match until {
                Some(u) => received.windows(u.len()).any(|w| w == u),
                None => !received.is_empty() || !events.is_empty(),
            };
            if done || tokio::time::Instant::now() >= deadline || s.closed.load(Ordering::SeqCst) {
                break;
            }
            if tokio::time::timeout_at(deadline, arrived).await.is_err() {
                continue; // Take what came at the last moment, then stop.
            }
            // Data has started to arrive: give the rest of a line a moment.
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Ok(ReadResult {
            bytes: received,
            events,
            open: s.is_open(),
            port: s.port_name.lock().unwrap().clone(),
        })
    }

    /// Sends bytes to the port, exactly as given.
    pub fn write(&self, id: &str, data: &[u8]) -> Result<usize, ToolError> {
        let s = self.get(id)?;
        let mut port = s.port.lock().unwrap();
        let Some(p) = port.as_mut() else {
            let why = if s.pauses.load(Ordering::SeqCst) > 0 {
                *s.pause_why.lock().unwrap()
            } else {
                "since the board went away"
            };
            return Err(ToolError::setup(format!(
                "The serial port {} is closed {why}: nothing was sent.",
                s.port_name.lock().unwrap()
            )));
        };
        // No flush: it waits until every byte has left (tcdrain), which a
        // monitor doesn't need.
        p.write_all(data).map_err(|e| {
            ToolError::setup(format!(
                "Can't send to {}: {e}",
                s.port_name.lock().unwrap()
            ))
        })?;
        Ok(data.len())
    }

    /// Closes a session and its port. Returns once the port is free, so
    /// it can be opened again at once, such as at another baud rate (the
    /// reader lets go within a read slice, or a retry's wait).
    pub fn close(&self, id: &str) -> Result<(), ToolError> {
        let s = self
            .sessions
            .lock()
            .unwrap()
            .remove(id)
            .ok_or_else(|| no_session(id))?;
        s.closed.store(true, Ordering::SeqCst);
        s.port.lock().unwrap().take();
        s.arrived.notify_waiters();
        if let Some(reader) = s.reader.lock().unwrap().take() {
            let _ = reader.join();
        }
        log::info!("Serial session {id}: closed");
        Ok(())
    }

    /// Pauses the sessions on a device (its key), those opened meanwhile
    /// included, until the guard is dropped: program_board, while it writes
    /// the board. Waits briefly for their ports to close.
    pub fn pause(&self, device: &Device) -> PauseGuard {
        self.pause_device(DeviceKey::of(device))
    }

    fn pause_device(&self, device: Option<DeviceKey>) -> PauseGuard {
        let Some(device) = device else {
            return PauseGuard {
                paused: Vec::new(),
                programming: None,
            };
        };
        let p = Arc::new(Programming {
            device,
            paused: Mutex::default(),
        });
        let mut programming = self.programming.lock().unwrap();
        programming.push(p.clone());
        let mut guard = self.pause_where(PROGRAMMING, |s| p.writes(s.owner.as_ref()));
        p.paused.lock().unwrap().append(&mut guard.paused);
        drop(programming);
        guard.programming = Some((self.programming.clone(), p));
        guard
    }

    /// Pauses the sessions on a serial port, until the guard is dropped: a
    /// debug session, while it uses the port, as a Serial Monitor open on
    /// the board's UART would keep the debugger from opening it.
    pub fn pause_port(&self, port: &str) -> PauseGuard {
        self.pause_where(DEBUGGING, |s| {
            crate::debug::lock::same_port(&s.port_name.lock().unwrap(), port)
        })
    }

    fn pause_where(&self, why: &'static str, which: impl Fn(&Session) -> bool) -> PauseGuard {
        let paused: Vec<Arc<Session>> = self
            .sessions
            .lock()
            .unwrap()
            .values()
            .filter(|s| which(s))
            .cloned()
            .collect();
        for s in &paused {
            *s.pause_why.lock().unwrap() = why;
            s.pauses.fetch_add(1, Ordering::SeqCst);
        }
        let start = std::time::Instant::now();
        while paused.iter().any(|s| s.held.load(Ordering::SeqCst)) && start.elapsed() < LET_GO {
            std::thread::sleep(Duration::from_millis(5));
        }
        PauseGuard {
            paused,
            programming: None,
        }
    }
}

/// Why a session is paused, in its messages.
const PROGRAMMING: &str = "while the board is programmed";
const DEBUGGING: &str = "while the debugger uses it";

/// Ends a pause when dropped.
pub struct PauseGuard {
    paused: Vec<Arc<Session>>,
    /// For program_board's: where it's listed, and its sessions.
    programming: Option<(ProgrammingCalls, Arc<Programming>)>,
}

impl Drop for PauseGuard {
    fn drop(&mut self) {
        if let Some((all, p)) = self.programming.take() {
            all.lock().unwrap().retain(|x| !Arc::ptr_eq(x, &p));
            self.paused.append(&mut p.paused.lock().unwrap());
        }
        for s in &self.paused {
            s.pauses.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Whether the system lists a serial port by this name.
fn port_listed(name: &str) -> bool {
    serialport::available_ports().is_ok_and(|ports| {
        ports
            .into_iter()
            .any(|p| p.port_name == name || macos_callout(p.port_name) == name)
    })
}

fn open_error(name: &str, e: &serialport::Error) -> ToolError {
    // serialport's NoDevice is also a port another program holds (EBUSY on
    // macOS and Linux, access denied on Windows): a port the system lists
    // is there, so it's in use.
    let missing = matches!(
        e.kind(),
        serialport::ErrorKind::NoDevice | serialport::ErrorKind::Io(std::io::ErrorKind::NotFound)
    );
    match e.kind() {
        _ if missing && port_listed(name) => ToolError::setup(format!(
            "Can't open the serial port {name}: it's in use. Another program may have it open: close it, then try again."
        )),
        _ if missing => ToolError::setup(format!(
            "Can't open the serial port {name}: it isn't there. Is the board plugged in?"
        ))
        .with_action(
            ActionCode::ConnectBoard,
            "Connect the board by USB, list the devices again and choose its serial port.",
        )
        .for_people("Connect the board by USB, then choose its serial port."),
        serialport::ErrorKind::Io(std::io::ErrorKind::PermissionDenied) if cfg!(target_os = "linux") => {
            ToolError::setup(format!(
                "Can't open the serial port {name}: permission denied. Another program may have it open, or the board's udev rule is missing or older than its serial ports (added 2026-11-19)."
            ))
            .with_action(
                ActionCode::FixDevicePermissions,
                "Close other programs using the port; else add the board's udev rule (install_driver), removing an older one first (uninstall_driver).",
            )
            .for_people("Close other programs using the port, or add the board's udev rule, removing an older one first.")
        }
        _ => ToolError::setup(format!(
            "Can't open the serial port {name}: {e}. Another program may have it open: close it, then try again."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cdc_ports_get_their_control_interface() {
        let cdc = vec![crate::devices::CdcInterfaces {
            vid: 0x1209,
            pid: 0xb1c0,
            bus: 1,
            ports: vec![2, 3],
            data_to_control: vec![(1, 0), (3, 2)],
        }];
        let at = Some((Some(1), &[2u8, 3][..]));
        assert_eq!(
            control_interface(&cdc, 0x1209, 0xb1c0, at, Some(1)),
            Some(0)
        );
        assert_eq!(
            control_interface(&cdc, 0x1209, 0xb1c0, at, Some(3)),
            Some(2)
        );
        // Already a control interface (Linux, Windows): unchanged.
        assert_eq!(
            control_interface(&cdc, 0x1209, 0xb1c0, at, Some(2)),
            Some(2)
        );
        // Without a location, by its IDs alone.
        assert_eq!(
            control_interface(&cdc, 0x1209, 0xb1c0, None, Some(3)),
            Some(2)
        );
        // Another place, other IDs, no interface: unchanged.
        let elsewhere = Some((Some(1), &[4u8][..]));
        assert_eq!(
            control_interface(&cdc, 0x1209, 0xb1c0, elsewhere, Some(3)),
            Some(3)
        );
        assert_eq!(
            control_interface(&cdc, 0x0403, 0x6010, at, Some(1)),
            Some(1)
        );
        assert_eq!(control_interface(&cdc, 0x1209, 0xb1c0, at, None), None);
    }
    use crate::devices::tests::device;

    fn key(vid: u16, pid: u16, serial: Option<&str>) -> DeviceKey {
        DeviceKey {
            vid,
            pid,
            serial_number: serial.map(Into::into),
        }
    }

    fn port(name: &str, interface: Option<u8>) -> DevicePort {
        DevicePort {
            port: name.into(),
            interface,
            role: None,
            description: String::new(),
            location: None,
            device_name: String::new(),
        }
    }

    #[test]
    fn ports_go_to_their_device() {
        let alhambra = device("0403", "6010", Some("Alhambra II"), Some("A1"), 3);
        let other = device("1a86", "7523", Some("USB Serial"), None, 4);
        let ports = vec![
            (
                key(0x0403, 0x6010, Some("A1")),
                port("/dev/ttyUSB1", Some(1)),
            ),
            (
                key(0x0403, 0x6010, Some("A1")),
                port("/dev/ttyUSB0", Some(0)),
            ),
            (
                key(0x0403, 0x6010, Some("B2")),
                port("/dev/ttyUSB2", Some(1)),
            ),
            (key(0x1a86, 0x7523, None), port("/dev/ttyUSB3", Some(0))),
        ];
        let found = ports_of_devices(&[alhambra, other], &ports);
        assert_eq!(
            found[0],
            vec![port("/dev/ttyUSB0", Some(0)), port("/dev/ttyUSB1", Some(1))]
        );
        assert_eq!(found[1], vec![port("/dev/ttyUSB3", Some(0))]);
    }

    #[test]
    fn devices_without_serial_numbers_that_look_the_same_get_none() {
        let a = device("1a86", "7523", None, None, 4);
        let b = device("1a86", "7523", None, None, 5);
        let ports = vec![(key(0x1a86, 0x7523, None), port("/dev/ttyUSB3", Some(0)))];
        assert_eq!(ports_of_devices(&[a, b], &ports), vec![vec![], vec![]]);
    }

    /// Windows' port list gives serial numbers in capitals: two iCESugar
    /// v1.5s each still get their own port.
    #[test]
    fn serial_numbers_match_in_any_case() {
        let a = device(
            "1d50",
            "602b",
            Some("DAPLink CMSIS-DAP"),
            Some("0700a5a5"),
            3,
        );
        let b = device(
            "1d50",
            "602b",
            Some("DAPLink CMSIS-DAP"),
            Some("0700b6b6"),
            4,
        );
        let ports = vec![
            (key(0x1d50, 0x602b, Some("0700B6B6")), port("COM9", Some(1))),
            (key(0x1d50, 0x602b, Some("0700A5A5")), port("COM8", Some(1))),
        ];
        assert_eq!(
            ports_of_devices(&[a, b], &ports),
            vec![vec![port("COM8", Some(1))], vec![port("COM9", Some(1))]]
        );
    }

    /// A device whose serial number no port has (the Tang Nano 9K's BL702)
    /// takes the ports with its USB IDs when they can only be its own.
    fn port_at(name: &str, interface: u8, bus: Option<u8>, ports: &[u8]) -> DevicePort {
        DevicePort {
            location: Some(PortLocation {
                bus,
                ports: ports.to_vec(),
            }),
            ..port(name, Some(interface))
        }
    }

    #[test]
    fn port_locations_match_the_usb_listing() {
        let at = |bus, ports: &[u8]| PortLocation {
            bus,
            ports: ports.to_vec(),
        };
        assert!(at(Some(1), &[1, 4, 2]).is("1-1.4.2"));
        assert!(!at(Some(2), &[1, 4, 2]).is("1-1.4.2"));
        assert!(!at(Some(1), &[1, 4]).is("1-1.4.2"));
        assert!(!at(Some(1), &[1, 4, 2, 1]).is("1-1.4.2"));
        // Windows: no bus number, the port path alone.
        assert!(at(None, &[1, 4, 2]).is("3-1.4.2"));
        // A device without a port path (bus and address) never matches.
        assert!(!at(Some(1), &[7]).is("1-a7"));
        assert!(!at(Some(1), &[]).is("1-"));
    }

    #[test]
    fn ports_at_a_devices_location_are_its_own_beside_its_twins() {
        // A Tang Nano 9K, whose serial number differs between the USB
        // listing and the serial port list, beside an Alhambra II, with the
        // same USB IDs (2026-12-05).
        let mut nano = device(
            "0403",
            "6010",
            Some("JTAG Debugger"),
            Some("FactoryAIOT Pro\"3DUal"),
            3,
        );
        nano.location = "1-1.4.2".into();
        let mut alhambra = device("0403", "6010", Some("Alhambra II"), Some("FTATANKC"), 4);
        alhambra.location = "1-1.3".into();
        let ports = vec![
            (
                key(0x0403, 0x6010, Some("FactoryAIOT Pro")),
                port_at("/dev/cu.usbserial-114200", 0, Some(1), &[1, 4, 2]),
            ),
            (
                key(0x0403, 0x6010, Some("FactoryAIOT Pro")),
                port_at("/dev/cu.usbserial-114201", 1, Some(1), &[1, 4, 2]),
            ),
            (
                key(0x0403, 0x6010, Some("FTATANKC")),
                port_at("/dev/cu.usbserial-FTATANKC0", 0, Some(1), &[1, 3]),
            ),
            (
                key(0x0403, 0x6010, Some("FTATANKC")),
                port_at("/dev/cu.usbserial-FTATANKC1", 1, Some(1), &[1, 3]),
            ),
        ];
        let found = ports_of_devices(&[nano.clone(), alhambra.clone()], &ports);
        assert_eq!(
            found[0].iter().map(|p| p.port.as_str()).collect::<Vec<_>>(),
            ["/dev/cu.usbserial-114200", "/dev/cu.usbserial-114201"]
        );
        assert_eq!(
            found[1].iter().map(|p| p.port.as_str()).collect::<Vec<_>>(),
            ["/dev/cu.usbserial-FTATANKC0", "/dev/cu.usbserial-FTATANKC1"]
        );
        // Without locations, as before: the 9K's ports can't be told apart.
        let unlocated: Vec<_> = ports
            .iter()
            .map(|(k, p)| {
                (
                    k.clone(),
                    DevicePort {
                        location: None,
                        ..p.clone()
                    },
                )
            })
            .collect();
        let found = ports_of_devices(&[nano.clone(), alhambra.clone()], &unlocated);
        assert!(found[0].is_empty());
        assert_eq!(found[1].len(), 2);
        // Two devices without serial numbers, told apart by location.
        nano.serial_number = None;
        alhambra.serial_number = None;
        let found = ports_of_devices(&[nano.clone(), alhambra.clone()], &ports);
        assert_eq!(found[0].len(), 2);
        assert_eq!(found[1][0].port, "/dev/cu.usbserial-FTATANKC0");
        // Windows: port paths only; the same path on two buses tells
        // neither device, so each falls back to its serial number.
        alhambra.location = "2-1.4.2".into();
        let windows: Vec<_> = ports
            .iter()
            .map(|(k, p)| {
                let mut p = p.clone();
                p.location = Some(PortLocation {
                    bus: None,
                    ports: vec![1, 4, 2],
                });
                (k.clone(), p)
            })
            .collect();
        let found = ports_of_devices(&[nano, alhambra], &windows);
        assert!(found[0].is_empty() && found[1].is_empty());
    }

    #[test]
    fn ports_with_another_serial_number_go_to_the_only_device_they_can_be() {
        let nano = || {
            device(
                "0403",
                "6010",
                Some("JTAG Debugger"),
                Some("FactoryAIOT Pro\"3DUal"),
                3,
            )
        };
        let one = vec![
            (
                key(0x0403, 0x6010, Some("FactoryAIOT Pro")),
                port("/dev/cu.usbserial-1100", Some(0)),
            ),
            (
                key(0x0403, 0x6010, Some("FactoryAIOT Pro")),
                port("/dev/cu.usbserial-1101", Some(1)),
            ),
        ];
        // As on macOS: each port twice (tty and cu), under one name.
        let mut one_twice = one.clone();
        one_twice.extend(one.clone());
        assert_eq!(
            ports_of_devices(&[nano()], &one_twice),
            ports_of_devices(&[nano()], &one)
        );
        assert_eq!(
            ports_of_devices(&[nano()], &one),
            vec![vec![
                port("/dev/cu.usbserial-1100", Some(0)),
                port("/dev/cu.usbserial-1101", Some(1))
            ]]
        );
        // Two such boards, one unlisted: each interface twice, so none.
        let mut two = one.clone();
        two.push((
            key(0x0403, 0x6010, Some("FactoryAIOT Pro")),
            port("/dev/cu.usbserial-2100", Some(0)),
        ));
        assert_eq!(
            ports_of_devices(&[nano()], &two),
            vec![Vec::<DevicePort>::new()]
        );
        // Ports with two serial numbers: two devices, so none.
        let mut mixed = one.clone();
        mixed[1].0 = key(0x0403, 0x6010, Some("B2"));
        assert_eq!(
            ports_of_devices(&[nano()], &mixed),
            vec![Vec::<DevicePort>::new()]
        );
        // Two listed devices with those USB IDs: none either.
        let other = device("0403", "6010", Some("JTAG Debugger"), Some("X"), 4);
        assert_eq!(
            ports_of_devices(&[nano(), other], &one),
            vec![vec![], vec![]]
        );
    }

    #[test]
    fn ports_no_device_took_are_the_other_ports() {
        let mut adapter = port("/dev/ttyUSB3", Some(0));
        adapter.description = "A serial port of USB Serial (1a86:7523)".into();
        adapter.device_name = "USB Serial (1a86:7523)".into();
        let ports = vec![
            (
                key(0x0403, 0x6010, Some("A1")),
                port("/dev/ttyUSB0", Some(0)),
            ),
            (key(0x1a86, 0x7523, None), adapter),
        ];
        let others = other_ports(&[vec![port("/dev/ttyUSB0", Some(0))]], &ports);
        assert_eq!(
            others,
            [OtherSerialPort {
                port: "/dev/ttyUSB3".into(),
                vid: "1a86".into(),
                pid: "7523".into(),
                serial_number: None,
                interface: Some(0),
                device_name: "USB Serial (1a86:7523)".into(),
                description: "A serial port of USB Serial (1a86:7523)".into(),
            }]
        );
    }

    #[test]
    fn port_descriptions() {
        assert_eq!(
            port_description(Some(PortRole::Uart), "the Alhambra II"),
            "The Alhambra II's serial port"
        );
        assert_eq!(
            port_description(Some(PortRole::Programmer), "the Alhambra II"),
            "The Alhambra II's programming port"
        );
        assert_eq!(
            port_description(None, "USB device (1a86:7523)"),
            "A serial port of USB device (1a86:7523)"
        );
    }

    #[test]
    fn the_uarts_port() {
        let ports = vec![port("COM4", Some(0)), port("COM5", Some(1))];
        assert_eq!(uart_port(&ports, Some(1)).as_deref(), Some("COM5"));
        assert_eq!(uart_port(&ports, None), None, "two ports: can't tell");
        assert_eq!(uart_port(&ports, Some(2)), None);
        let one = vec![port("/dev/cu.usbmodem1", None)];
        assert_eq!(uart_port(&one, None).as_deref(), Some("/dev/cu.usbmodem1"));
    }

    #[test]
    fn unknown_sessions_are_request_errors() {
        let err = sessions().write("serial-999", b"x").unwrap_err();
        assert_eq!(err.category, crate::errors::Category::Request);
        assert!(sessions().close("serial-999").is_err());
    }

    /// A real session on a pseudo-terminal pair: what the other end writes
    /// is read, and what's written reaches the other end.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_session_reads_and_writes() {
        use serialport::SerialPort;
        let (mut board, mut computer) = serialport::TTYPort::pair().expect("a pty pair");
        let name = computer.name().expect("the pty's name");
        computer.set_timeout(READ_SLICE).unwrap();
        let s = sessions();
        let (id, _) = s
            .start(&name, Some(Box::new(computer)), 115_200, None)
            .unwrap();
        // The board talks: read it, waiting for the whole line.
        board.write_all(b"Hello from your FPGA board\r\n").unwrap();
        let r = s
            .read(&id, Duration::from_secs(5), Some(b"\r\n"))
            .await
            .unwrap();
        assert_eq!(r.bytes, b"Hello from your FPGA board\r\n");
        assert!(r.open);
        // The computer talks: the board reads it.
        assert_eq!(s.write(&id, b"A").unwrap(), 1);
        let mut got = [0u8; 1];
        board.set_timeout(Duration::from_secs(5)).unwrap();
        board.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"A");
        // Any byte goes out and comes in exactly, text or not.
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(s.write(&id, &all).unwrap(), 256);
        let mut echoed = vec![0u8; 256];
        board.read_exact(&mut echoed).unwrap();
        assert_eq!(echoed, all);
        board.write_all(&all).unwrap();
        let mut got = Vec::new();
        while got.len() < 256 {
            let r = s.read(&id, Duration::from_secs(5), None).await.unwrap();
            assert!(!r.bytes.is_empty(), "timed out after {} bytes", got.len());
            got.extend(r.bytes);
        }
        assert_eq!(got, all);
        // Nothing more: an empty read after the wait.
        let r = s.read(&id, Duration::from_millis(50), None).await.unwrap();
        assert!(r.bytes.is_empty());
        // Writing never waits for the reader: keys typed one by one go out
        // at once (each took a second or more when the two shared a lock).
        for _ in 0..20 {
            let started = std::time::Instant::now();
            s.write(&id, b"k").unwrap();
            assert!(
                started.elapsed() < Duration::from_millis(100),
                "{:?}",
                started.elapsed()
            );
        }
        let mut keys = [0u8; 20];
        board.read_exact(&mut keys).unwrap();
        assert_eq!(&keys, b"kkkkkkkkkkkkkkkkkkkk");
        // The same port can't be opened twice.
        assert!(s.open(&name, 115_200, None).is_err());
        // Closing returns once the reader has let go of its handle, so the
        // port can be opened again at once (such as at another baud rate:
        // it was refused as busy, the user's report, 2026-11-20).
        let session = s.get(&id).unwrap();
        s.close(&id).unwrap();
        assert_eq!(Arc::strong_count(&session), 1, "the reader still runs");
        assert!(session.port.lock().unwrap().is_none());
        assert!(s.read(&id, Duration::ZERO, None).await.is_err());
    }

    #[cfg(unix)]
    impl Sessions {
        /// Reads until an event of this kind; returns the bytes read.
        async fn read_event(&self, id: &str, kind: SerialEventKind) -> Vec<u8> {
            let mut bytes = Vec::new();
            for _ in 0..50 {
                let r = self
                    .read(id, Duration::from_millis(100), None)
                    .await
                    .unwrap();
                bytes.extend(r.bytes);
                if r.events.iter().any(|e| e.kind == kind) {
                    return bytes;
                }
            }
            panic!("no {kind:?} event");
        }
    }

    /// What a port holds when a session opens it, or reopens it after a
    /// pause, is dropped, and what arrives later is kept; after an unplug
    /// nothing is dropped.
    #[cfg(unix)]
    #[tokio::test]
    async fn old_text_is_discarded_except_after_an_unplug() {
        use serialport::SerialPort;
        let wait = Duration::from_secs(5);
        let (mut board, mut computer) = serialport::TTYPort::pair().expect("a pty pair");
        let name = computer.name().expect("the pty's name");
        computer.set_timeout(READ_SLICE).unwrap();
        // Keeps the pty open while the session's end is closed, so what's
        // written then stays.
        let holder = std::fs::File::open(&name).unwrap();
        // macOS reopens a pty by name only without a baud rate (0).
        let baud = if cfg!(target_os = "macos") {
            0
        } else {
            115_200
        };
        // Opened: what was there is dropped.
        board.write_all(b"@reset\r\n@cdone:1\r\n").unwrap();
        let s = sessions();
        let (id, _) = s
            .start(&name, Some(Box::new(computer)), baud, None)
            .unwrap();
        board.write_all(b"one\r\n").unwrap();
        let r = s.read(&id, wait, Some(b"\r\n")).await.unwrap();
        assert_eq!(String::from_utf8_lossy(&r.bytes), "one\r\n");
        // Reopened after a pause: dropped too.
        let session = s.get(&id).unwrap();
        let pause = s.pause_port(&name);
        assert!(!session.is_open());
        board.write_all(b"@cdone:0\r\n").unwrap();
        drop(pause);
        let r = s.read_event(&id, SerialEventKind::Resumed).await;
        assert!(r.is_empty(), "{:?}", String::from_utf8_lossy(&r));
        board.write_all(b"two\r\n").unwrap();
        let r = s.read(&id, wait, Some(b"\r\n")).await.unwrap();
        assert_eq!(String::from_utf8_lossy(&r.bytes), "two\r\n");
        // Unplugged, then back under another name: everything is kept.
        let (mut board2, computer2) = serialport::TTYPort::pair().expect("a pty pair");
        board2.write_all(b"Hello\r\n").unwrap();
        *session.port_name.lock().unwrap() = computer2.name().unwrap();
        drop(holder);
        drop(board);
        let r = s.read(&id, wait, Some(b"Hello\r\n")).await.unwrap();
        assert_eq!(String::from_utf8_lossy(&r.bytes), "Hello\r\n");
        s.close(&id).unwrap();
    }

    /// A pause waits for a port that's being opened, not only for one that's
    /// open: the debugger opens it as soon as the pause returns.
    #[cfg(unix)]
    #[test]
    fn a_pause_waits_for_a_port_being_opened() {
        let (_board, computer) = serialport::TTYPort::pair().expect("a pty pair");
        let name = serialport::SerialPort::name(&computer).unwrap();
        let s = sessions();
        let (id, _) = s
            .start(&name, Some(Box::new(computer)), 115_200, None)
            .unwrap();
        let session = s.get(&id).unwrap();
        assert!(session.held.load(Ordering::SeqCst));
        // An ordinary pause: the port is free when it returns.
        let pause = s.pause_port(&name);
        assert!(!session.is_open());
        drop(pause);
        // The reader stopped, in its place: opening the port takes 200 ms,
        // with no handle to it yet.
        session.closed.store(true, Ordering::SeqCst);
        let reader = session.reader.lock().unwrap().take().unwrap();
        reader.join().unwrap();
        assert!(!session.held.load(Ordering::SeqCst));
        session.held.store(true, Ordering::SeqCst);
        let opening = session.clone();
        let started = std::time::Instant::now();
        let done = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            opening.held.store(false, Ordering::SeqCst);
        });
        let pause = s.pause_port(&name);
        assert!(started.elapsed() >= Duration::from_millis(200));
        done.join().unwrap();
        drop(pause);
        s.close(&id).unwrap();
    }

    /// A session opened while program_board writes its board leaves the port
    /// alone until that's done, and shows none of the programmer's messages;
    /// another board's session opens as always.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_session_opened_while_programming_waits() {
        use serialport::SerialPort;
        let (mut board, computer) = serialport::TTYPort::pair().expect("a pty pair");
        let name = computer.name().expect("the pty's name");
        // Keeps the pty open while no session has it.
        let _holder = std::fs::File::open(&name).unwrap();
        drop(computer);
        // macOS reopens a pty by name only without a baud rate (0).
        let baud = if cfg!(target_os = "macos") {
            0
        } else {
            115_200
        };
        let owner = |serial| {
            let k = key(0x1d50, 0x602b, Some(serial));
            Some(PortOwner {
                device: k.clone(),
                port_key: k,
                interface: Some(1),
            })
        };
        let s = sessions();
        let programming = s.pause_device(Some(key(0x1d50, 0x602b, Some("OPEN1"))));
        let (id, _) = s.open(&name, baud, owner("OPEN1")).unwrap();
        let session = s.get(&id).unwrap();
        board.write_all(b"@start\r\n@cdone:1\r\n").unwrap();
        let r = s.read(&id, Duration::from_millis(200), None).await.unwrap();
        assert!(!r.open && r.bytes.is_empty());
        assert_eq!(r.events.len(), 1, "{:?}", r.events);
        assert_eq!(r.events[0].kind, SerialEventKind::Paused);
        let e = s.write(&id, b"x").unwrap_err();
        assert!(e.message.contains(PROGRAMMING), "{}", e.message);
        // Another board of the same kind isn't held.
        let (_board2, computer2) = serialport::TTYPort::pair().expect("a pty pair");
        let name2 = computer2.name().unwrap();
        let (id2, _) = s
            .start(&name2, Some(Box::new(computer2)), baud, owner("OPEN2"))
            .unwrap();
        assert!(s.get(&id2).unwrap().is_open());
        s.close(&id2).unwrap();
        // The board is written: the port opens, without what came before.
        // It has no USB listing to be found by, so its name is kept.
        drop(programming);
        let r = s.read_event(&id, SerialEventKind::Resumed).await;
        assert!(r.is_empty(), "{:?}", String::from_utf8_lossy(&r));
        assert!(session.is_open());
        assert_eq!(session.pauses.load(Ordering::SeqCst), 0);
        board.write_all(b"Hello\r\n").unwrap();
        let r = s
            .read(&id, Duration::from_secs(5), Some(b"\r\n"))
            .await
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&r.bytes), "Hello\r\n");
        // The next write pauses it as any other, and a session closed while
        // it's paused leaves nothing behind.
        let programming = s.pause_device(Some(key(0x1d50, 0x602b, Some("OPEN1"))));
        assert!(!session.is_open());
        s.close(&id).unwrap();
        drop(programming);
        assert_eq!(Arc::strong_count(&session), 1);
    }

    /// A port that isn't listed is missing, not busy.
    #[test]
    fn a_missing_port_isnt_called_busy() {
        let e = serialport::Error::new(serialport::ErrorKind::NoDevice, "busy");
        let message = open_error("/dev/no-such-port", &e).message;
        assert!(message.contains("it isn't there"), "{message}");
    }
}
