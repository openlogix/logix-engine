//! The debug session tools: open_debug, read_debug, write_debug and
//! close_debug (docs/debugger.md, Host side). A session holds a board's
//! serial port and the debug map of the build on the board.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::errors::{Category, ToolError};
use crate::serial::{DeviceKey, usb_ports};
use crate::tools::EngineTool;

use super::lock;
use super::protocol::{self, DebugMap};

/// How long a reply may take. A READ of 255 bytes takes about 23 ms at
/// 115200 baud and 270 ms at 9600; USB serial bridges add a few ms.
const REPLY_TIMEOUT: Duration = Duration::from_millis(1000);

struct Session {
    /// The open port; None after the link broke, such as with the board
    /// unplugged, until the next read or write opens it again.
    port: Option<Box<dyn serialport::SerialPort>>,
    port_name: String,
    /// Set when the port was opened again: the board may have restarted,
    /// so once its build is checked, everything is released to match.
    reconnected: bool,
    map: DebugMap,
    /// The write values and the override enables, as the debugger last
    /// reported them (each READ does) or the host last wrote them.
    wr: Vec<bool>,
    en: Vec<bool>,
    /// The port's lock across processes (super::lock), held while the
    /// session is open; None when the lock file couldn't be used.
    _lock: Option<lock::PortLock>,
    /// The port's own key and USB interface, when open_debug had a device:
    /// to find the port again after an unplug, even under another name.
    owner: Option<(DeviceKey, Option<u8>)>,
    /// Set while program_board writes the board: the port stays closed,
    /// and reads and writes are refused, until it's done (Pause).
    paused: bool,
    /// When open_debug opened it: results' time_ms count from here.
    opened: Instant,
    /// Why the session has no link to its debugger, when it has none: it
    /// was opened with allow_no_link, or set_debug_port failed. Reads and
    /// writes are refused with it until set_debug_port links the session.
    link_problem: Option<String>,
    /// Set when link_problem is that the port couldn't be opened, such as
    /// another program having it: reads and writes try it again, at most
    /// once every RETRY_OPEN, so closing that program is enough.
    retry_open: Option<Instant>,
    /// The engine's own serial sessions on the port (a Serial Monitor on
    /// the board's UART), paused while this session uses it, as
    /// program_board pauses them.
    _serial_pause: Option<crate::serial::PauseGuard>,
    /// The build folder open_debug was given, for messages.
    folder: String,
}

/// How often a port that couldn't be opened is tried again.
const RETRY_OPEN: Duration = Duration::from_secs(1);

/// Milliseconds since the session opened, by the host's clock.
fn elapsed_ms(s: &Session) -> u64 {
    s.opened.elapsed().as_millis() as u64
}

fn sessions() -> &'static Mutex<BTreeMap<String, Session>> {
    static S: OnceLock<Mutex<BTreeMap<String, Session>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn with_session<T>(
    id: &str,
    f: impl FnOnce(&mut Session) -> Result<T, ToolError>,
) -> Result<T, ToolError> {
    let mut all = sessions().lock().unwrap_or_else(|e| e.into_inner());
    let s = all.get_mut(id).ok_or_else(|| {
        ToolError::request(format!(
            "session: {id:?} isn't an open debug session. Open one with open_debug."
        ))
    })?;
    f(s)
}

/// The ports of this process's debug sessions.
pub fn session_ports() -> Vec<String> {
    let all = sessions().lock().unwrap_or_else(|e| e.into_inner());
    all.values().map(|s| s.port_name.clone()).collect()
}

/// Pauses this process's sessions on `ports` while program_board writes
/// their board: each closes its port, so the programmer and a restarting
/// board don't meet an open port, and refuses reads and writes. Dropping
/// the guard ends the pause; the next read or write then reopens the port
/// and checks the build ID, as after an unplug.
pub fn pause(ports: &[String]) -> Pause {
    let mut all = sessions().lock().unwrap_or_else(|e| e.into_inner());
    let mut ids = Vec::new();
    for (id, s) in all.iter_mut() {
        if ports.iter().any(|p| lock::same_port(p, &s.port_name)) {
            s.port = None;
            s.paused = true;
            ids.push(id.clone());
            log::info!("Debug session {id} paused for program_board");
        }
    }
    Pause { ids }
}

/// Pauses this process's sessions on `device`'s board while program_board
/// writes it: the sessions opened with that device, and those on one of
/// its serial ports.
pub fn pause_device(device: &crate::devices::Device) -> Pause {
    let key = DeviceKey::of(device);
    let mut ports: Vec<String> = device.serial_ports.iter().map(|p| p.port.clone()).collect();
    ports.extend(device.serial_port.clone());
    let mut all = sessions().lock().unwrap_or_else(|e| e.into_inner());
    let mut ids = Vec::new();
    for (id, s) in all.iter_mut() {
        let owned = key.is_some() && s.owner.as_ref().map(|(k, _)| k) == key.as_ref();
        if owned || ports.iter().any(|p| lock::same_port(p, &s.port_name)) {
            s.port = None;
            s.paused = true;
            ids.push(id.clone());
            log::info!("Debug session {id} paused for program_board");
        }
    }
    Pause { ids }
}

/// Paused sessions, resumed when dropped.
pub struct Pause {
    ids: Vec<String>,
}

impl Drop for Pause {
    fn drop(&mut self) {
        let mut all = sessions().lock().unwrap_or_else(|e| e.into_inner());
        for id in &self.ids {
            if let Some(s) = all.get_mut(id) {
                s.paused = false;
            }
        }
    }
}

/// A frame to send: its command and payload.
type Frame = (u8, Vec<u8>);

/// The most bytes sent in one write. The debugger's receive buffer holds 64
/// while it replies to earlier frames, and has no full check: never more
/// than this may be on the way. A larger frame goes alone (the debugger
/// takes in a frame as fast as it arrives).
const MAX_BATCH: usize = 48;

/// Sends frames and returns each reply's payload, in order, checking their
/// status. The frames go out together, up to MAX_BATCH bytes a write, so a
/// batch pays the link's round trip once: USB serial chips hold received
/// bytes for a while (an FTDI chip, such as the Alhambra II's, for 16 ms).
/// Opens the port again first when the link broke; a link error drops the
/// port, so the next call tries again (the board unplugged and back).
fn transact_many(s: &mut Session, frames: &[Frame]) -> Result<Vec<Vec<u8>>, ToolError> {
    if s.link_problem.is_some()
        && !s.paused
        && s.retry_open.is_some_and(|t| t.elapsed() >= RETRY_OPEN)
    {
        // The port may be free now: connect checks the build and releases
        // everything, as a new link does.
        let _ = connect(s);
    }
    if let Some(problem) = &s.link_problem {
        return Err(ToolError::setup(format!(
            "{problem} Choose the debugger's serial port with set_debug_port, or in the debug panel."
        )));
    }
    if s.paused {
        return Err(ToolError::setup(format!(
            "The board on {} is being programmed (program_board): the session reconnects when it's done.",
            s.port_name
        )));
    }
    if s.port.is_none() {
        follow_device(s)?;
        let port = crate::serial::open(&s.port_name, s.map.baud, Duration::from_millis(20))
            .map_err(|e| {
                ToolError::setup(format!(
                    "The board on {} isn't there ({e}). Plug it back in: the session reconnects at the next read or write.",
                    s.port_name
                ))
            })?;
        s.port = Some(port);
        // A board plugged back in has restarted, with nothing overridden.
        s.wr = vec![false; s.map.write_bits];
        s.en = vec![false; s.map.enables];
        s.reconnected = true;
        log::info!("Debug session reopened {}", s.port_name);
    }
    let result = exchange(s, frames);
    if let Err(e) = &result
        && e.category == Category::Setup
    {
        s.port = None;
    }
    result
}

/// With a device, the port's name now: found again by the port's key and
/// interface, as the engine's serial sessions do, since a board plugged
/// back in may get another name. The lock moves to the new name.
fn follow_device(s: &mut Session) -> Result<(), ToolError> {
    let Some((key, interface)) = &s.owner else {
        return Ok(());
    };
    let Some((_, p)) = usb_ports()
        .into_iter()
        .find(|(k, p)| k == key && p.interface == *interface)
    else {
        return Ok(()); // Not back yet: opening the old name says so.
    };
    if lock::same_port(&p.port, &s.port_name) {
        return Ok(());
    }
    let new_lock = lock::take(&p.port).map_err(|h| {
        ToolError::setup(format!(
            "The board is back as {}, which is in a debug session in another program{}.",
            p.port,
            h.process()
        ))
    })?;
    log::info!(
        "Debug session's board moved from {} to {}",
        s.port_name,
        p.port
    );
    s._lock = new_lock;
    s.port_name = p.port;
    Ok(())
}

/// A device ID's USB IDs and serial number (the engine's format,
/// usb:<location>:<vid>:<pid>:<serial>), as the engine's open_serial reads it.
fn device_key(id: &str) -> Result<DeviceKey, ToolError> {
    let parts: Option<Vec<&str>> = id
        .strip_prefix("usb:")
        .map(|rest| rest.splitn(4, ':').collect());
    let bad = || {
        ToolError::request(format!(
            "device: {id:?} isn't a device ID. Use the id of a device from list_devices."
        ))
    };
    let Some([_location, vid, pid, serial]) = parts.as_deref() else {
        return Err(bad());
    };
    Ok(DeviceKey {
        vid: u16::from_str_radix(vid, 16).map_err(|_| bad())?,
        pid: u16::from_str_radix(pid, 16).map_err(|_| bad())?,
        serial_number: (!serial.is_empty()).then(|| serial.to_string()),
    })
}

/// One frame and its reply's payload.
fn transact(s: &mut Session, command: u8, payload: &[u8]) -> Result<Vec<u8>, ToolError> {
    Ok(transact_many(s, &[(command, payload.to_vec())])?.remove(0))
}

/// Frames and their replies, on the open port. A refused frame doesn't stop
/// the rest of its batch from being read, so no late reply is left on the
/// line for the next request.
fn exchange(s: &mut Session, frames: &[Frame]) -> Result<Vec<Vec<u8>>, ToolError> {
    let name = s.port_name.clone();
    let Some(port) = s.port.as_mut() else {
        return Err(ToolError::engine("The debug session has no open port."));
    };
    let link = |e: String| {
        ToolError::new(
            Category::Setup,
            format!("The debugger on {name} didn't answer: {e}"),
        )
        .with_details(
            "Check that the board runs this debug build (program_board), and that no other \
             program, such as a serial session, uses the port.",
        )
    };
    let _ = port.clear(serialport::ClearBuffer::Input);
    let mut payloads = Vec::with_capacity(frames.len());
    let mut refused: Option<ToolError> = None;
    let mut next = 0;
    while next < frames.len() {
        // As many frames as fit in one write.
        let mut bytes = Vec::new();
        let mut commands = Vec::new();
        while next < frames.len() {
            let f = protocol::frame(frames[next].0, &frames[next].1);
            if !commands.is_empty() && bytes.len() + f.len() > MAX_BATCH {
                break;
            }
            bytes.extend(f);
            commands.push(frames[next].0);
            next += 1;
        }
        port.write_all(&bytes)
            .and_then(|_| port.flush())
            .map_err(|e| link(e.to_string()))?;
        let deadline = Instant::now() + REPLY_TIMEOUT;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 256];
        for command in commands {
            loop {
                match protocol::parse_reply(&buf).map_err(link)? {
                    Some((reply, used)) => {
                        buf.drain(..used);
                        if reply.command != command {
                            return Err(link(format!(
                                "it answered command {:02x} to command {command:02x}",
                                reply.command
                            )));
                        }
                        if reply.status != 0 && refused.is_none() {
                            refused = Some(ToolError::engine(format!(
                                "The debugger refused command {command:02x}: {}.",
                                protocol::status_text(reply.status)
                            )));
                        }
                        payloads.push(reply.payload);
                        break;
                    }
                    None if Instant::now() >= deadline => {
                        return Err(link(format!(
                            "no reply in {} ms",
                            REPLY_TIMEOUT.as_millis()
                        )));
                    }
                    None => match port.read(&mut chunk) {
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        Err(e)
                            if e.kind() == ErrorKind::TimedOut
                                || e.kind() == ErrorKind::Interrupted => {}
                        Err(e) => return Err(link(e.to_string())),
                    },
                }
            }
        }
    }
    match refused {
        Some(e) => Err(e),
        None => Ok(payloads),
    }
}

/// The WRITE frame that sets the write values and the enables to the
/// session's copy.
fn write_frame(s: &Session) -> Frame {
    let bits: Vec<bool> = s.wr.iter().chain(&s.en).copied().collect();
    (protocol::WRITE, protocol::pack(&bits))
}

/// The READ frame.
fn read_frame() -> Frame {
    (protocol::READ, vec![])
}

/// Takes a READ reply: the read nets' bytes, packed, for get_bits; the
/// write values and the enables go into the session's copy, so what it
/// reports is the board's.
fn take_read(s: &mut Session, reply: &[u8]) -> Result<Vec<u8>, ToolError> {
    if reply.len() != s.map.read_reply_bytes() {
        return Err(ToolError::engine(
            "A debugger READ reply has the wrong length.",
        ));
    }
    let (r, w, e) = (s.map.read_bits, s.map.write_bits, s.map.enables);
    s.wr = protocol::get_bits(reply, r, w);
    s.en = protocol::get_bits(reply, r + w, e);
    Ok(protocol::pack(&protocol::get_bits(reply, 0, r)))
}

/// Releases every override and clears the write values, in one frame.
fn reset(s: &mut Session) -> Result<(), ToolError> {
    s.en = vec![false; s.map.enables];
    s.wr = vec![false; s.map.write_bits];
    let frame = write_frame(s);
    transact_many(s, &[frame]).map(|_| ())
}

/// Asks the debugger for its build: Ok(Ok(id)) when it is the session's
/// map's build, Ok(Err(id)) when it is another.
fn board_build(s: &mut Session) -> Result<Result<String, String>, ToolError> {
    let info = transact(s, protocol::INFO, &[])?;
    info_build(s, &info)
}

/// An INFO reply's build: Ok(id) when it is the session's map's, Err(id)
/// when it is another.
fn info_build(s: &Session, info: &[u8]) -> Result<Result<String, String>, ToolError> {
    if info.len() != protocol::INFO_BYTES {
        return Err(ToolError::engine(
            "The debugger's INFO reply has the wrong length.",
        ));
    }
    let id = format!(
        "{:08x}",
        u32::from_le_bytes([info[1], info[2], info[3], info[4]])
    );
    // The build ID covers the map, sizes and all.
    let same = info[0] == protocol::PROTOCOL_VERSION && id == s.map.build_id;
    Ok(if same { Ok(id) } else { Err(id) })
}

/// Before each read and write: the board may have been programmed with
/// another build since open_debug, and the map would then be wrong.
fn same_build(s: &mut Session) -> Result<(), ToolError> {
    let build = board_build(s)?;
    build_ok(s, build)
}

/// The board's build checked against the session's map, from an INFO
/// reply: an error when it is another build. After a reconnect, a matching
/// board is reset to match the session's copy.
fn build_ok(s: &mut Session, build: Result<String, String>) -> Result<(), ToolError> {
    match build {
        Ok(_) => {
            if s.reconnected {
                s.reconnected = false;
                reset(s)?;
            }
            Ok(())
        }
        Err(board_id) => Err(ToolError::new(
            Category::Setup,
            format!(
                "The board now runs another build (ID {board_id}), not this session's (ID {}): it was programmed after open_debug. Close this session, and open one with the build folder of the build on the board.",
                s.map.build_id
            ),
        )
        .with_data("board_build_id", &board_id)
        .with_data("map_build_id", &s.map.build_id)),
    }
}

/// An error when a debug session of this process, other than `except`,
/// has the port.
fn port_in_session(port: &str, except: Option<&str>) -> Option<ToolError> {
    let all = sessions().lock().unwrap_or_else(|e| e.into_inner());
    all.iter()
        .find(|(id, s)| Some(id.as_str()) != except && lock::same_port(&s.port_name, port))
        .map(|(id, _)| {
            ToolError::request(format!(
                "Debug session {id} already has {port}: use it, or close it first."
            ))
        })
}

/// Links a session to the debugger on its port: takes the port's lock,
/// opens it, checks that the board runs the session's build and releases
/// every override. On failure the session keeps no port, and its
/// link_problem says why.
fn connect(s: &mut Session) -> Result<(), ToolError> {
    s.port = None;
    s._lock = None;
    s.link_problem = None;
    s.retry_open = None;
    s.reconnected = false;
    let mut opening = true;
    let result = (|| {
        let name = s.port_name.clone();
        if s._serial_pause.is_none() {
            s._serial_pause = Some(crate::serial::sessions().pause_port(&name));
        }
        s._lock = lock::take(&name).map_err(|h| {
            ToolError::setup(format!(
                "{name} is in a debug session in another program{}.",
                h.process()
            ))
            .with_details(
                "Close that session first: press Enter in the terminal of debug_run.py or \
                 debug_panel.py, or call close_debug in the program that opened it.",
            )
        })?;
        let port = crate::serial::open(&name, s.map.baud, Duration::from_millis(20))
            .map_err(|e| {
                ToolError::setup(format!(
                    "Can't open {name}: {e}. If another program has it, close it: the debugger tries again."
                ))
                .with_details(
                    "Check the port with list_devices, and that no other program has it. The \
                     engine's own serial sessions on it are paused while the debug session uses it.",
                )
            })?;
        opening = false;
        s.port = Some(port);
        if let Err(board_id) = board_build(s)? {
            return Err(ToolError::new(
                Category::Setup,
                format!(
                    "The board runs another debug build (ID {board_id}), not the one in {} (ID {}). Program this build with program_board, or open the build folder of the one on the board.",
                    s.folder, s.map.build_id
                ),
            )
            .with_data("board_build_id", &board_id)
            .with_data("map_build_id", &s.map.build_id));
        }
        reset(s)
    })();
    if let Err(e) = &result {
        s.port = None;
        s._lock = None;
        s.link_problem = Some(e.message.clone());
        if opening {
            s.retry_open = Some(Instant::now());
        } else {
            // Not the debugger's port, it seems: the serial sessions on it
            // go on.
            s._serial_pause = None;
        }
    }
    result
}

// --- open_debug -------------------------------------------------------------

pub struct DebugOpen;

impl EngineTool for DebugOpen {
    const NAME: &'static str = "open_debug";
    const DESCRIPTION: &'static str = "Opens a debug session with the Logix debugger on a board, \
        for a build made by build with debug_file and programmed with program_board \
        (https://www.openlogix.org/logix-engine/debugger/). Give the build folder (its \
        debug_map.json names the nets) and device, the board's id from list_devices: the engine \
        opens the serial port of the board's UART that the debug file's uplink names, and the \
        result says which. When the uplink is on pins, such as a USB serial adapter's on a \
        header, the engine picks the adapter's port (port_guessed). Give port instead, or too, \
        for another port. With device, the session finds the port again \
        when the board is plugged back in, even under another name. Checks that the board runs \
        that very build, by its build ID, and refuses another. Opening releases every override, \
        so the design runs on its own. The debugger owns the port while the session is open: \
        the engine's serial sessions on it are paused until it closes, and don't open another. \
        program_board on the board pauses the session, \
        which reconnects after and checks the build again. Results' time_ms count \
        milliseconds from the opening, by this computer's clock.";
    const READ_ONLY: bool = false;
    type Input = DebugOpenInput;
    type Output = DebugOpenOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DebugOpenInput {
    /// The debug build's folder, as an absolute path.
    pub build_folder: String,
    /// The serial port, such as /dev/cu.usbmodem1102 or COM5. Omitted means
    /// the port of device's UART that the debug file's uplink names; when
    /// the uplink is on pins (a USB serial adapter's), the first USB serial
    /// port that isn't a listed board's (list_devices' other_serial_ports)
    /// or another debug session's, with or without device, and
    /// port_guessed says so. An empty port, with allow_no_link, opens the
    /// session with no port yet, for set_debug_port or the debug panel's
    /// port menu to give.
    #[serde(default)]
    pub port: Option<String>,
    /// The board's device, by its id from list_devices: the engine opens
    /// its UART when port is omitted, and the session finds the port again
    /// after the board is unplugged, even under another name. Omitted
    /// means port alone.
    #[serde(default)]
    pub device: Option<String>,
    /// Open the session even when there's no port, the port can't be
    /// opened, or the debugger of this build doesn't answer on it (another
    /// build on the board, say), such as a USB serial adapter's port not
    /// known yet: the session then has no link, link_problem says why, and
    /// reads and writes are refused until set_debug_port (or the debug
    /// panel's port menu) links it. Defaults to false: each of those is an
    /// error.
    #[serde(default)]
    pub allow_no_link: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DebugOpenOutput {
    /// The session's ID, for the other debug tools.
    pub session: String,
    /// The serial port the session opened: the request's, or the one the
    /// engine picked for device.
    pub port: String,
    /// True when the engine guessed port as a USB serial adapter's, for an
    /// uplink on pins (see port in the request): a host may let the user
    /// check it. Omitted otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub port_guessed: bool,
    /// The device given, whose port the session follows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// The build ID the board's debugger reported, which matches the map;
    /// the map's own without a link.
    pub build_id: String,
    /// Why the session has no link to its debugger, with allow_no_link;
    /// omitted when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_problem: Option<String>,
    /// What can be driven: each driven net's name and width.
    pub drive: Vec<NetInfo>,
    /// What can be watched: each watched net's name and width.
    pub watch: Vec<NetInfo>,
    /// The test points: nets the debug build wires to FPGA pins, for a scope or a
    /// logic analyzer, as the debug map lists them; omitted when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_point: Vec<super::protocol::MapTestPoint>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct NetInfo {
    pub name: String,
    pub net: String,
    pub width: usize,
    /// The debug file's format for showing it, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// The debug file's color for its row, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

static NEXT: AtomicU32 = AtomicU32::new(1);

/// A USB serial adapter's port, for an uplink on pins: the first USB serial
/// port that isn't a listed board's (list_devices' other_serial_ports) and
/// isn't in a debug session. None when there's none.
fn adapter_port() -> Result<Option<String>, ToolError> {
    let devices = crate::devices::scan()?;
    let usb = usb_ports();
    let boards = crate::serial::ports_of_devices(&devices, &usb);
    Ok(crate::serial::other_ports(&boards, &usb)
        .into_iter()
        .map(|p| p.port)
        .find(|p| port_in_session(p, None).is_none()))
}

/// The serial port of `device`'s UART that the debug map's uplink names,
/// found as list_devices finds a device's serial_port: by the UART's USB
/// interface in the build's board, else the device's only port.
fn device_uart(build_folder: &str, map: &DebugMap, device: &str) -> Result<String, ToolError> {
    let give_port = "Give port: the serial port to use, such as one of the device's \
        serial_ports from list_devices.";
    let Some(resource) = &map.uplink_resource else {
        return Err(ToolError::request(format!(
            "The debug file's uplink is on pins {} and {}, not a UART of the board, so the engine can't tell its serial port. {give_port}",
            map.tx_pin, map.rx_pin
        )));
    };
    let (_, record) = crate::tools::program_board::read_build(build_folder)?;
    let interface = match record.board.resources.get(resource.as_str()) {
        Some(crate::resources::Resource::Uart(u)) => u.usb_interface,
        _ => None,
    };
    let devices = crate::devices::scan()?;
    let Some(index) = devices.iter().position(|d| d.id == device) else {
        return Err(ToolError::setup(format!(
            "device: {device:?} isn't connected. List the devices again with list_devices: the board may have been unplugged, or moved to another USB port."
        )));
    };
    let ports = crate::serial::ports_of_devices(&devices, &usb_ports());
    crate::serial::uart_port(&ports[index], interface).ok_or_else(|| {
        ToolError::setup(format!(
            "Can't tell which serial port of {} is the board's {resource}. {give_port}",
            devices[index].who
        ))
    })
}

pub fn open(input: DebugOpenInput) -> Result<DebugOpenOutput, ToolError> {
    let folder = PathBuf::from(&input.build_folder);
    if !folder.is_absolute() {
        return Err(ToolError::request("build_folder must be an absolute path."));
    }
    let map_path = folder.join(protocol::MAP_FILE);
    let text = std::fs::read_to_string(&map_path).map_err(|e| {
        ToolError::request(format!(
            "Can't read {}: {e}. Build into this folder with build and debug_file first.",
            map_path.display()
        ))
    })?;
    let map: DebugMap = serde_json::from_str(&text).map_err(|e| {
        ToolError::request(format!("{} isn't a debug map: {e}", map_path.display()))
    })?;
    if map.format != protocol::MAP_FORMAT || map.protocol != protocol::PROTOCOL_VERSION {
        return Err(ToolError::request(format!(
            "{} is a {} map for protocol {}; this Logix Engine reads {} for protocol {}. Build again with build and debug_file.",
            map_path.display(),
            map.format,
            map.protocol,
            protocol::MAP_FORMAT,
            protocol::PROTOCOL_VERSION
        )));
    }
    let mut port_guessed = false;
    let port_name = match (&input.port, &input.device) {
        (Some(port), _) => port.clone(),
        (None, _) if map.uplink_resource.is_none() => match adapter_port()? {
            Some(port) => {
                port_guessed = true;
                port
            }
            None if input.allow_no_link => String::new(),
            None => {
                return Err(ToolError::setup(format!(
                    "The debug file's uplink is on pins {} and {}, and no USB serial adapter is connected: connect the adapter, or give port.",
                    map.tx_pin, map.rx_pin
                )));
            }
        },
        (None, Some(device)) => device_uart(&input.build_folder, &map, device)?,
        (None, None) => {
            return Err(ToolError::request(
                "Give device (the board's id from list_devices), or port.",
            ));
        }
    };
    let input = DebugOpenInput {
        port: Some(port_name.clone()),
        ..input
    };
    // The port's own key and USB interface, as the serial port list reports
    // them (its serial number may differ from the device ID's), as the
    // engine's open_serial finds them.
    let owner = match &input.device {
        Some(id) => {
            let device = device_key(id)?;
            usb_ports()
                .into_iter()
                .find(|(k, p)| k.vid == device.vid && k.pid == device.pid && p.port == port_name)
                .map(|(k, p)| (k, p.interface))
        }
        None => None,
    };
    // No port yet (a host that lets the user choose it in the panel, as
    // allow_no_link allows): a session without a link, saying so.
    let taken = if port_name.is_empty() {
        Some(ToolError::request(
            "No serial port is chosen for the debugger.",
        ))
    } else {
        port_in_session(&port_name, None)
    };
    if let Some(e) = &taken
        && !input.allow_no_link
    {
        return Err(e.clone());
    }
    let mut s = Session {
        port: None,
        reconnected: false,
        port_name: port_name.clone(),
        wr: vec![false; map.write_bits],
        en: vec![false; map.enables],
        map,
        _lock: None,
        owner,
        paused: false,
        opened: Instant::now(),
        link_problem: None,
        retry_open: None,
        _serial_pause: None,
        folder: input.build_folder.clone(),
    };
    match taken {
        Some(e) => s.link_problem = Some(e.message),
        None => {
            if let Err(e) = connect(&mut s)
                && !input.allow_no_link
            {
                return Err(e);
            }
        }
    }
    let board_id = s.map.build_id.clone();
    let out = DebugOpenOutput {
        session: String::new(),
        port: port_name.clone(),
        port_guessed,
        device: input.device.clone(),
        build_id: board_id,
        link_problem: s.link_problem.clone(),
        watch: s
            .map
            .watch
            .iter()
            .map(|i| NetInfo {
                name: i.name.clone(),
                net: i.net.clone(),
                width: i.width,
                format: i.format.clone(),
                color: i.color.clone(),
            })
            .collect(),
        drive: s
            .map
            .drive
            .iter()
            .map(|o| NetInfo {
                name: o.name.clone(),
                net: o.net.clone(),
                width: o.width,
                format: o.format.clone(),
                color: o.color.clone(),
            })
            .collect(),
        test_point: s.map.test_point.clone(),
    };
    let id = format!("debug{}", NEXT.fetch_add(1, Ordering::Relaxed));
    sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id.clone(), s);
    Ok(DebugOpenOutput { session: id, ..out })
}

// --- read_debug -------------------------------------------------------------

pub struct DebugRead;

impl EngineTool for DebugRead {
    const NAME: &'static str = "read_debug";
    const DESCRIPTION: &'static str = "Reads nets of the running design through a debug \
        session, all in one snapshot taken in a single clock cycle. Give the watched names to \
        read (from open_debug), or none for all: driven nets can be named too, and come after \
        the watched ones, with driven saying whether the debugger drives them now, read back \
        from the board. Each value comes as bits (most significant first), as hex and, up to \
        53 bits, as a number. time_ms is when the snapshot was \
        read, in milliseconds since open_debug by this computer's clock (within a few \
        milliseconds: the serial link's delay).";
    const READ_ONLY: bool = true;
    type Input = DebugReadInput;
    type Output = DebugReadOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DebugReadInput {
    /// The session, from open_debug.
    pub session: String,
    /// The nets to read, by name: watched nets, and driven nets, whose
    /// state the board reports back (a name both watched and driven reads
    /// the watched one). Omitted means every watched net, then every
    /// driven net.
    #[serde(default)]
    pub names: Option<Vec<String>>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DebugReadOutput {
    /// When the snapshot was read: milliseconds since open_debug, by this
    /// computer's clock.
    pub time_ms: u64,
    pub values: Vec<NetValue>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct NetValue {
    pub name: String,
    pub net: String,
    pub width: usize,
    /// The value as a number, when it has 53 bits or fewer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<u64>,
    /// The value in hex, such as 0x5b8d7f.
    pub hex: String,
    /// The bits, most significant first.
    pub bits: String,
    /// Only for a driven net: true while the debugger drives it, with the
    /// value above; false while the design runs it, and the value is the
    /// one the debugger holds for it, not the net's (watch the net to see
    /// it). Read back from the board. Omitted for a watched net.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub driven: Option<bool>,
}

pub fn read(input: DebugReadInput) -> Result<DebugReadOutput, ToolError> {
    /// A net to read: a watched one, or a driven one, read back.
    enum Wanted {
        Watch(protocol::MapWatch),
        Drive(protocol::MapDrive),
    }
    with_session(&input.session, |s| {
        let wanted: Vec<Wanted> = match &input.names {
            None => s
                .map
                .watch
                .iter()
                .cloned()
                .map(Wanted::Watch)
                .chain(s.map.drive.iter().cloned().map(Wanted::Drive))
                .collect(),
            Some(names) => names
                .iter()
                .map(|n| {
                    if let Some(i) = s.map.watch.iter().find(|i| i.name == *n) {
                        return Ok(Wanted::Watch(i.clone()));
                    }
                    if let Some(o) = s.map.drive.iter().find(|o| o.name == *n) {
                        return Ok(Wanted::Drive(o.clone()));
                    }
                    let known: Vec<&str> = s
                        .map
                        .watch
                        .iter()
                        .map(|i| i.name.as_str())
                        .chain(s.map.drive.iter().map(|o| o.name.as_str()))
                        .collect();
                    Err(ToolError::request(format!(
                        "names: {n:?} isn't watched or driven in this build. Its nets: {}.",
                        known.join(", ")
                    )))
                })
                .collect::<Result<_, _>>()?,
        };
        // The build check and the snapshot, in one batch. The snapshot
        // also gives the driven nets' state, read back from the board.
        let frames: Vec<Frame> = vec![(protocol::INFO, vec![]), read_frame()];
        let replies = transact_many(s, &frames)?;
        let build = info_build(s, &replies[0])?;
        build_ok(s, build)?;
        let time_ms = elapsed_ms(s);
        let bytes = take_read(s, &replies[1])?;
        Ok(DebugReadOutput {
            time_ms,
            values: wanted
                .into_iter()
                .map(|w| match w {
                    Wanted::Watch(i) => {
                        let bits = protocol::get_bits(&bytes, i.offset, i.width);
                        net_value(&i.name, &i.net, &bits)
                    }
                    Wanted::Drive(o) => NetValue {
                        driven: Some(s.en[o.enable_bit]),
                        ..net_value(&o.name, &o.net, &s.wr[o.offset..o.offset + o.width])
                    },
                })
                .collect(),
        })
    })
}

fn net_value(name: &str, net: &str, bits: &[bool]) -> NetValue {
    let msb_first: String = bits
        .iter()
        .rev()
        .map(|&b| if b { '1' } else { '0' })
        .collect();
    let mut hex = String::new();
    for chunk in bits.chunks(4).rev() {
        let nibble = chunk
            .iter()
            .enumerate()
            .fold(0u8, |a, (k, &b)| a | ((b as u8) << k));
        hex.push(char::from_digit(nibble as u32, 16).unwrap_or('0'));
    }
    let value = (bits.len() <= 53).then(|| {
        bits.iter()
            .enumerate()
            .fold(0u64, |a, (k, &b)| a | ((b as u64) << k))
    });
    NetValue {
        name: name.to_string(),
        net: net.to_string(),
        width: bits.len(),
        value,
        hex: format!("0x{hex}"),
        bits: msb_first,
        driven: None,
    }
}

// --- write_debug ------------------------------------------------------------

pub struct DebugWrite;

impl EngineTool for DebugWrite {
    const NAME: &'static str = "write_debug";
    const DESCRIPTION: &'static str = "Drives a net of the running design through a debug \
        session: one of its drive names from open_debug. value takes the net over from the \
        design and holds it at that value until release gives it back. The value is a number, \
        or a string in hex (0x..), binary (0b..) or decimal, and must fit the net's width. \
        pulse, for a one-bit net, inverts the net's value for exactly one clock cycle of the \
        debugger's clock, then leaves it as it was: driven at its value, or released to the \
        design. The result is the net's state after the write: driven, and while driven the \
        value the debugger holds, as read_debug gives values.";
    const READ_ONLY: bool = false;
    type Input = DebugWriteInput;
    type Output = DebugWriteOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DebugWriteInput {
    /// The session, from open_debug.
    pub session: String,
    /// The net to drive, by its name in the debug file's drive list.
    pub name: String,
    /// The value to drive. Required unless release is true.
    #[serde(default)]
    pub value: Option<serde_json::Value>,
    /// Give an override net back to the design. Defaults to false.
    #[serde(default)]
    pub release: bool,
    /// For a one-bit net: invert its value for one clock cycle of the
    /// debugger's clock, driven or released, then leave it as it was.
    /// Defaults to false.
    #[serde(default)]
    pub pulse: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DebugWriteOutput {
    pub name: String,
    pub net: String,
    pub width: usize,
    /// True while the debugger drives the net.
    pub driven: bool,
    /// True when the net was pulsed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pulsed: bool,
    /// The value the debugger drives, read back from it, as a number when
    /// it has 53 bits or fewer; omitted when it doesn't drive the net.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<u64>,
    /// The same in hex; omitted when it doesn't drive the net.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hex: Option<String>,
    /// The same as bits, most significant first; omitted when it doesn't
    /// drive the net.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bits: Option<String>,
    /// When the write was done: milliseconds since open_debug, by this
    /// computer's clock.
    pub time_ms: u64,
}

/// A driven net's state after a write, read back from the debugger.
fn write_output(s: &Session, o: &protocol::MapDrive, pulsed: bool) -> DebugWriteOutput {
    let driven = s.en[o.enable_bit];
    let held = driven.then(|| net_value(&o.name, &o.net, &s.wr[o.offset..o.offset + o.width]));
    DebugWriteOutput {
        name: o.name.clone(),
        net: o.net.clone(),
        width: o.width,
        driven,
        pulsed,
        value: held.as_ref().and_then(|v| v.value),
        hex: held.as_ref().map(|v| v.hex.clone()),
        bits: held.map(|v| v.bits),
        time_ms: elapsed_ms(s),
    }
}

pub fn write(input: DebugWriteInput) -> Result<DebugWriteOutput, ToolError> {
    with_session(&input.session, |s| {
        same_build(s)?;
        let o = s
            .map
            .drive
            .iter()
            .find(|o| o.name == input.name)
            .cloned()
            .ok_or_else(|| {
                let known: Vec<&str> = s.map.drive.iter().map(|o| o.name.as_str()).collect();
                ToolError::request(format!(
                    "name: {:?} isn't driven in this build. It drives: {}.",
                    input.name,
                    if known.is_empty() {
                        "none".into()
                    } else {
                        known.join(", ")
                    }
                ))
            })?;
        let bit = o.enable_bit;
        if input.pulse {
            if input.value.is_some() || input.release {
                return Err(ToolError::request("Give one of value, release and pulse."));
            }
            if o.width != 1 {
                return Err(ToolError::request(format!(
                    "{} is {} bits: only a one-bit net can pulse.",
                    o.name, o.width
                )));
            }
            // The pulse and the read-back, in one batch.
            let mut mask = vec![false; s.map.enables];
            mask[bit] = true;
            let frames: Vec<Frame> = vec![(protocol::PULSE, protocol::pack(&mask)), read_frame()];
            let replies = transact_many(s, &frames)?;
            take_read(s, &replies[1])?;
            return Ok(write_output(s, &o, true));
        }
        if input.release {
            if input.value.is_some() {
                return Err(ToolError::request("Give value or release, not both."));
            }
            s.en[bit] = false;
            // The release and the read-back, in one batch.
            let frames = vec![write_frame(s), read_frame()];
            let replies = transact_many(s, &frames)?;
            take_read(s, &replies[1])?;
            return Ok(write_output(s, &o, false));
        }
        let Some(value) = &input.value else {
            return Err(ToolError::request(
                "value is required, unless release is true.",
            ));
        };
        let bits = parse_value(value, o.width)?;
        s.wr[o.offset..o.offset + o.width].copy_from_slice(&bits);
        s.en[bit] = true;
        // The value and the take-over (one WRITE: both in the same clock),
        // and the read-back, in one batch.
        let frames = vec![write_frame(s), read_frame()];
        let replies = transact_many(s, &frames)?;
        // What the debugger now holds.
        take_read(s, &replies[1])?;
        Ok(write_output(s, &o, false))
    })
}

/// A value for a net of `width` bits, as bits, least significant first.
fn parse_value(value: &serde_json::Value, width: usize) -> Result<Vec<bool>, ToolError> {
    let bad = |why: String| ToolError::request(format!("value: {why}"));
    let text = match value {
        serde_json::Value::Number(n) => n
            .as_u64()
            .map(|v| v.to_string())
            .ok_or_else(|| bad(format!("{n} isn't a whole number of 0 or more")))?,
        serde_json::Value::String(s) => s.trim().replace('_', ""),
        serde_json::Value::Bool(b) => (*b as u8).to_string(),
        other => return Err(bad(format!("{other} isn't a number or a string"))),
    };
    let lower = text.to_ascii_lowercase();
    let (digits, radix) = if let Some(h) = lower.strip_prefix("0x") {
        (h, 16)
    } else if let Some(b) = lower.strip_prefix("0b") {
        (b, 2)
    } else {
        (lower.as_str(), 10)
    };
    if digits.is_empty() {
        return Err(bad(format!("{text:?} has no digits")));
    }
    // Bits, least significant first, for any width.
    let mut bits: Vec<bool> = Vec::new();
    if radix == 10 {
        let v: u128 = digits
            .parse()
            .map_err(|_| bad(format!("{text:?} isn't a number")))?;
        let mut v = v;
        while v > 0 {
            bits.push(v & 1 == 1);
            v >>= 1;
        }
    } else {
        let per = if radix == 16 { 4 } else { 1 };
        for c in digits.chars().rev() {
            let d = c
                .to_digit(radix)
                .ok_or_else(|| bad(format!("{text:?} has the digit {c:?}")))?;
            for k in 0..per {
                bits.push(d >> k & 1 == 1);
            }
        }
    }
    while bits.last() == Some(&false) {
        bits.pop();
    }
    if bits.len() > width {
        return Err(bad(format!(
            "{text} needs {} bits, and the net has {width}",
            bits.len()
        )));
    }
    bits.resize(width, false);
    Ok(bits)
}

// --- set_debug_port ---------------------------------------------------------

pub struct DebugSetPort;

impl EngineTool for DebugSetPort {
    const NAME: &'static str = "set_debug_port";
    const DESCRIPTION: &'static str = "Moves a debug session to another serial port, such as a \
        USB serial adapter's when the debugger's uplink is on header pins and open_debug \
        (with allow_no_link) had the wrong port or none. Releases every override on the old \
        port, frees it, then links the session on the new one as open_debug does: checks that \
        the board runs the session's build and releases every override. On failure the session \
        stays on the new port with no link (its link_problem, in the error and the debug panel), \
        and reads and writes are refused until a port links. The session no longer follows a \
        device's port after an unplug. The debug panel's port menu does the same.";
    const READ_ONLY: bool = false;
    type Input = DebugSetPortInput;
    type Output = DebugSetPortOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DebugSetPortInput {
    /// The session, from open_debug.
    pub session: String,
    /// The serial port, such as /dev/cu.usbserial-A10 or COM7.
    pub port: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DebugSetPortOutput {
    /// The serial port the session is now linked on.
    pub port: String,
}

pub fn set_port(input: DebugSetPortInput) -> Result<DebugSetPortOutput, ToolError> {
    if let Some(e) = port_in_session(&input.port, Some(&input.session)) {
        return Err(e);
    }
    with_session(&input.session, |s| {
        if s.paused {
            return Err(ToolError::setup(format!(
                "The board on {} is being programmed (program_board): choose the port when it's done.",
                s.port_name
            )));
        }
        if s.link_problem.is_none() && s.port.is_some() {
            // The old board shouldn't stay driven by a session that left it.
            let _ = reset(s);
        }
        s.port_name = input.port.clone();
        s.owner = None;
        s._serial_pause = None;
        connect(s)?;
        log::info!("Debug session moved to {}", s.port_name);
        Ok(DebugSetPortOutput { port: input.port })
    })
}

/// The system's USB serial ports, for a port menu: each port's name and its
/// phrase for people.
pub fn serial_ports() -> Vec<(String, String)> {
    let mut ports: Vec<(String, String)> = usb_ports()
        .into_iter()
        .map(|(_, p)| (p.port, p.description))
        .collect();
    ports.sort();
    ports.dedup_by(|a, b| a.0 == b.0);
    ports
}

// --- close_debug ------------------------------------------------------------

pub struct DebugClose;

impl EngineTool for DebugClose {
    const NAME: &'static str = "close_debug";
    const DESCRIPTION: &'static str = "Ends a debug session: releases every override, so the \
        design runs on its own, and frees the serial port.";
    const READ_ONLY: bool = false;
    type Input = DebugCloseInput;
    type Output = DebugCloseOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DebugCloseInput {
    /// The session, from open_debug.
    pub session: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DebugCloseOutput {
    /// False when the overrides couldn't be released, such as with the
    /// board unplugged.
    pub released: bool,
}

pub fn close(input: DebugCloseInput) -> Result<DebugCloseOutput, ToolError> {
    let mut all = sessions().lock().unwrap_or_else(|e| e.into_inner());
    let mut s = all.remove(&input.session).ok_or_else(|| {
        ToolError::request(format!(
            "session: {:?} isn't an open debug session.",
            input.session
        ))
    })?;
    drop(all);
    let released = reset(&mut s).is_ok();
    Ok(DebugCloseOutput { released })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_needs_a_port_or_a_device() {
        let input: DebugOpenInput =
            serde_json::from_value(serde_json::json!({"build_folder": "/b", "device": "usb:1"}))
                .unwrap();
        assert_eq!(input.port, None);
        let map: DebugMap = serde_json::from_value(serde_json::json!({
            "format": "logix-debug-map-v1", "protocol": 1, "build_id": "0000abcd",
            "board": "b", "top_module": "main", "clock": "clk", "clock_mhz": 12.0,
            "baud": 115200, "tx_pin": "6", "rx_pin": "4", "read_bits": 1,
            "write_bits": 1, "enables": 1, "drive": [], "watch": []
        }))
        .unwrap();
        // An uplink on pins can't name a port of the device.
        let e = device_uart("/b", &map, "usb:1").unwrap_err();
        assert_eq!(e.category, crate::errors::Category::Request);
        assert!(e.message.contains("Give port"), "{}", e.message);
    }

    #[test]
    fn a_session_can_open_without_a_link() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(protocol::MAP_FILE),
            serde_json::json!({
                "format": protocol::MAP_FORMAT, "protocol": protocol::PROTOCOL_VERSION,
                "build_id": "0000abcd", "board": "b", "top_module": "main", "clock": "clk",
                "clock_mhz": 12.0, "baud": 115200, "tx_pin": "6", "rx_pin": "4",
                "read_bits": 1, "write_bits": 1, "enables": 1, "drive": [], "watch": []
            })
            .to_string(),
        )
        .unwrap();
        let folder = dir.path().to_string_lossy().to_string();
        let open_input = |allow: bool| -> DebugOpenInput {
            serde_json::from_value(serde_json::json!({
                "build_folder": folder, "port": "/dev/no-such-logix-port", "allow_no_link": allow
            }))
            .unwrap()
        };
        // Without allow_no_link, a port that can't be opened is an error.
        assert!(open(open_input(false)).is_err());
        let out = open(open_input(true)).unwrap();
        let problem = out.link_problem.clone().expect("a link problem");
        assert!(problem.contains("/dev/no-such-logix-port"), "{problem}");
        // Reads are refused with the problem and what to do.
        let e = read(DebugReadInput {
            session: out.session.clone(),
            names: None,
        })
        .unwrap_err();
        assert!(e.message.contains("set_debug_port"), "{}", e.message);
        assert_eq!(info(&out.session).unwrap().link_problem, Some(problem));
        // Another port that doesn't link: the session stays, on that port.
        let e = set_port(DebugSetPortInput {
            session: out.session.clone(),
            port: "/dev/no-such-logix-port-2".into(),
        })
        .unwrap_err();
        assert!(e.message.contains("no-such-logix-port-2"), "{}", e.message);
        let i = info(&out.session).unwrap();
        assert_eq!(i.port, "/dev/no-such-logix-port-2");
        assert!(i.link_problem.is_some());
        assert_eq!(i.build_folder, folder);
        // debug_state lists it, and gives its state when asked.
        let st = state(DebugStateInput { session: None }).unwrap();
        let mine = st
            .sessions
            .iter()
            .find(|x| x.session == out.session)
            .unwrap();
        assert_eq!(mine.port, "/dev/no-such-logix-port-2");
        assert!(mine.link_problem.is_some() && !mine.paused);
        assert!(st.state.is_none());
        let st = state(DebugStateInput {
            session: Some(out.session.clone()),
        })
        .unwrap();
        assert_eq!(st.state.unwrap().build_folder, folder);
        assert!(
            state(DebugStateInput {
                session: Some("debug0".into())
            })
            .is_err()
        );
        close(DebugCloseInput {
            session: out.session,
        })
        .unwrap();
        // No port chosen yet: the same, saying so.
        let none = |allow: bool| -> DebugOpenInput {
            serde_json::from_value(serde_json::json!({
                "build_folder": folder, "port": "", "allow_no_link": allow
            }))
            .unwrap()
        };
        assert!(open(none(false)).is_err());
        let out = open(none(true)).unwrap();
        assert!(out.link_problem.clone().unwrap().contains("No serial port"));
        close(DebugCloseInput {
            session: out.session,
        })
        .unwrap();
    }

    #[test]
    fn values_parse_in_three_bases() {
        let v = |j: serde_json::Value, w| parse_value(&j, w);
        assert_eq!(
            v(serde_json::json!(5), 4).unwrap(),
            vec![true, false, true, false]
        );
        assert_eq!(
            v(serde_json::json!("0x5"), 3).unwrap(),
            vec![true, false, true]
        );
        assert_eq!(
            v(serde_json::json!("0b1_01"), 3).unwrap(),
            vec![true, false, true]
        );
        assert!(v(serde_json::json!(8), 3).is_err());
        assert!(v(serde_json::json!("0xg"), 8).is_err());
    }

    #[test]
    fn values_show_three_ways() {
        let n = net_value("c", "c", &[true, false, true, true, true]);
        assert_eq!(n.bits, "11101");
        assert_eq!(n.hex, "0x1d");
        assert_eq!(n.value, Some(29));
    }
}

// --- For the panel ----------------------------------------------------------

/// A session's driven nets as the host last set them, and its build, for the
/// debug panel.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SessionInfo {
    pub session: String,
    pub port: String,
    /// The debug build's folder, as open_debug got it.
    pub build_folder: String,
    /// True while program_board writes the board: reads and writes wait
    /// until it's done, and the session then reconnects.
    pub paused: bool,
    /// Why the session has no link to its debugger; omitted when it has
    /// one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_problem: Option<String>,
    pub build_id: String,
    pub board: String,
    pub top_module: String,
    /// True when the driven state was just read back from the board (and
    /// the board runs the session's build);
    /// false when it couldn't be, and it is what the host last wrote.
    pub verified: bool,
    pub drive: Vec<OutputState>,
    pub watch: Vec<NetInfo>,
    /// The test points, nets wired to FPGA pins; omitted when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_point: Vec<super::protocol::MapTestPoint>,
    /// The debug file's panel settings, when it has them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel: Option<crate::debug::config::PanelSettings>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct OutputState {
    pub name: String,
    pub net: String,
    pub width: usize,
    /// True while the debugger drives it.
    pub driven: bool,
    /// The value the debugger holds for it, in hex and as bits (most
    /// significant first); read back from the board when `verified`.
    pub hex: String,
    pub bits: String,
    /// The debug file's format for showing it, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// The debug file's color for its row, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

pub fn info(id: &str) -> Result<SessionInfo, ToolError> {
    with_session(id, |s| {
        // The build check and the read-back, in one batch.
        let verified = (|| {
            let frames: Vec<Frame> = vec![(protocol::INFO, vec![]), read_frame()];
            let replies = transact_many(s, &frames)?;
            let build = info_build(s, &replies[0])?;
            build_ok(s, build)?;
            take_read(s, &replies[1]).map(|_| ())
        })()
        .is_ok();
        Ok(SessionInfo {
            verified,
            session: id.to_string(),
            port: s.port_name.clone(),
            build_folder: s.folder.clone(),
            paused: s.paused,
            link_problem: s.link_problem.clone(),
            build_id: s.map.build_id.clone(),
            board: s.map.board.clone(),
            top_module: s.map.top_module.clone(),
            panel: s.map.panel.clone(),
            test_point: s.map.test_point.clone(),
            watch: s
                .map
                .watch
                .iter()
                .map(|i| NetInfo {
                    name: i.name.clone(),
                    net: i.net.clone(),
                    width: i.width,
                    format: i.format.clone(),
                    color: i.color.clone(),
                })
                .collect(),
            drive: s
                .map
                .drive
                .iter()
                .map(|o| {
                    let bits = s.wr[o.offset..o.offset + o.width].to_vec();
                    OutputState {
                        name: o.name.clone(),
                        net: o.net.clone(),
                        width: o.width,
                        driven: s.en[o.enable_bit],
                        hex: net_value(&o.name, &o.net, &bits).hex,
                        bits: bits
                            .iter()
                            .rev()
                            .map(|&b| if b { '1' } else { '0' })
                            .collect(),
                        format: o.format.clone(),
                        color: o.color.clone(),
                    }
                })
                .collect(),
        })
    })
}

// --- debug_state ------------------------------------------------------------

pub struct DebugState;

impl EngineTool for DebugState {
    const NAME: &'static str = "debug_state";
    const DESCRIPTION: &'static str = "Says which debug sessions are open, each with its port, \
        build folder, whether it has a link to its debugger (link_problem says why not) and \
        whether program_board has paused it. With session, also that session's full state, as \
        the debug panel shows it: its board and top module, its nets, and each driven net's \
        state read back from the board (verified false when it couldn't be read). For a host \
        or an AI agent that finds sessions open, such as after a restart of its own, or that \
        shares one with the debug panel.";
    const READ_ONLY: bool = true;
    type Input = DebugStateInput;
    type Output = DebugStateOutput;
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DebugStateInput {
    /// A session, from open_debug, for its full state. Omitted means only
    /// the list of sessions.
    #[serde(default)]
    pub session: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DebugStateOutput {
    /// Every open debug session, in the order they were opened.
    pub sessions: Vec<SessionSummary>,
    /// The full state of the session asked for; omitted without session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<SessionInfo>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SessionSummary {
    pub session: String,
    /// Its serial port; empty when it has none yet.
    pub port: String,
    /// The debug build's folder.
    pub build_folder: String,
    /// Why it has no link to its debugger; omitted when it has one (as
    /// far as the session knows: debug_state with session checks).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_problem: Option<String>,
    /// True while program_board writes the board.
    pub paused: bool,
}

pub fn state(input: DebugStateInput) -> Result<DebugStateOutput, ToolError> {
    let state = match &input.session {
        Some(id) => Some(info(id)?),
        None => None,
    };
    let all = sessions().lock().unwrap_or_else(|e| e.into_inner());
    let mut sessions: Vec<SessionSummary> = all
        .iter()
        .map(|(id, s)| SessionSummary {
            session: id.clone(),
            port: s.port_name.clone(),
            build_folder: s.folder.clone(),
            link_problem: s.link_problem.clone(),
            paused: s.paused,
        })
        .collect();
    // IDs are debug1, debug2, ...: by their number, the order of opening.
    sessions.sort_by_key(|x| {
        x.session
            .trim_start_matches("debug")
            .parse::<u32>()
            .unwrap_or(0)
    });
    Ok(DebugStateOutput { sessions, state })
}

/// The open sessions' IDs.
pub fn ids() -> Vec<String> {
    sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .keys()
        .cloned()
        .collect()
}
