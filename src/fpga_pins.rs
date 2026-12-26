//! The package pins of a catalog FPGA: the names a board's pin fields and
//! constraint files may use, read from the FPGA tools' own device
//! databases in logix-core, the ones place and route checks pins against.
//!
//! - iCE40: icebox's `chipdb-<size>.txt`, its `.pins <package>` section,
//!   with functions from its `.gbufpin` section and PLL cells.
//! - ECP5: Project Trellis's `ECP5/<device>/iodb.json`, `packages`.
//! - Gowin: Apicula's `<packer_device>.msgpack.xz`, `pinout`, with each
//!   pin's I/O name and functions.
//! - Xilinx: Project X-Ray's `<family>/<device>/package_pins.csv`, with
//!   each pin's function.
//!
//! Only pins an FPGA's I/O can use are listed (power and ground pins are in
//! none of these databases).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::catalog::{FpgaDefinition, Toolchain};
use crate::errors::ToolError;

/// One package pin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FpgaPin {
    /// The pin's name in the package, as board files and constraint files
    /// name it, such as 35 (iCE40 QFN), B2 (a BGA ball) or P1.
    pub pin: String,
    /// What the pin is, when the device database says: for Gowin its I/O
    /// and functions as the database names them (IOL5A/JTAGSEL_N/LPLL_T_IN),
    /// for Xilinx its function (IO_L1P_T0_34, MGTPTXN1_216). For iCE40,
    /// whose database has no names, the engine's own: GBIN for a global
    /// buffer input and PLL_PAD for a PLL's input pad, joined by /
    /// (GBIN/PLL_PAD); absent for other pins. Absent for ECP5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub function: Option<String>,
}

/// The FPGA's package pins, in natural order (A2 before A10), from the
/// logix-core folder `core`.
pub fn read(core: &Path, fpga: &FpgaDefinition) -> Result<Vec<FpgaPin>, ToolError> {
    let toolchain = fpga.family.toolchain();
    let mut pins = match toolchain {
        Toolchain::Ice40 => ice40(&core.join(crate::build::TOOLCHAIN), fpga)?,
        Toolchain::Ecp5 => ecp5(&core.join(crate::build::TOOLCHAIN), fpga)?,
        Toolchain::Gowin => gowin(&core.join(crate::build::TOOLCHAIN), fpga)?,
        Toolchain::Openxc7 => xilinx(&core.join(crate::build::XILINX_TOOLCHAIN), fpga)?,
    };
    if pins.is_empty() {
        return Err(ToolError::engine(format!(
            "The FPGA tools' database lists no pins for {} ({}).",
            fpga.part_number, fpga.nextpnr_device
        )));
    }
    pins.sort_by(|a, b| natural(&a.pin, &b.pin));
    pins.dedup_by(|a, b| a.pin == b.pin);
    Ok(pins)
}

/// Each package pin's I/O bank, for pins the board doesn't describe: a
/// bank's pins share their supply. Empty for iCE40, whose pin files name no
/// voltage.
pub fn banks(core: &Path, fpga: &FpgaDefinition) -> Result<HashMap<String, String>, ToolError> {
    match fpga.family.toolchain() {
        Toolchain::Ice40 => Ok(HashMap::new()),
        Toolchain::Ecp5 => ecp5_banks(&core.join(crate::build::TOOLCHAIN), fpga),
        Toolchain::Gowin => {
            let db = gowin_db(&core.join(crate::build::TOOLCHAIN), fpga)?.1;
            Ok(gowin(&core.join(crate::build::TOOLCHAIN), fpga)?
                .into_iter()
                .filter_map(|p| {
                    let function = p.function?;
                    let bank = db.banks.get(function.split('/').next()?)?;
                    Some((p.pin, bank.to_string()))
                })
                .collect())
        }
        Toolchain::Openxc7 => {
            let rows = xilinx_rows(&core.join(crate::build::XILINX_TOOLCHAIN), fpga)?;
            Ok(rows
                .into_iter()
                .filter(|r| !r.1.is_empty())
                .map(|r| (r.0, r.1))
                .collect())
        }
    }
}

fn read_file(path: &Path) -> Result<Vec<u8>, ToolError> {
    std::fs::read(path).map_err(|e| {
        ToolError::setup(format!(
            "Can't read the FPGA tools' device database {}: {e}. The logix-core package may be damaged.",
            path.display()
        ))
    })
}

fn bad_database(path: &Path, what: &str) -> ToolError {
    ToolError::engine(format!(
        "The FPGA tools' device database {} {what}.",
        path.display()
    ))
}

/// icebox's chip database for an iCE40 nextpnr device.
fn ice40_chipdb(device: &str) -> Option<&'static str> {
    Some(match device {
        "lp384" => "384",
        "hx1k" | "lp1k" => "1k",
        "hx4k" | "lp4k" | "hx8k" | "lp8k" => "8k",
        "up3k" | "up5k" => "5k",
        "u1k" | "u2k" | "u4k" => "u4k",
        _ => return None,
    })
}

/// A device database read once and kept by its path, since several FPGAs
/// share one and a host asks for the same FPGA again. A newer logix-core
/// is in another folder, so a kept database never goes stale.
type FileCache<T> = OnceLock<Mutex<HashMap<PathBuf, Arc<T>>>>;

fn cached<T>(
    cache: &'static FileCache<T>,
    path: &Path,
    parse: impl FnOnce(&Path) -> Result<T, ToolError>,
) -> Result<Arc<T>, ToolError> {
    let cache = cache.get_or_init(Default::default);
    if let Some(db) = cache.lock().unwrap().get(path) {
        return Ok(db.clone());
    }
    let db = Arc::new(parse(path)?);
    cache.lock().unwrap().insert(path.to_path_buf(), db.clone());
    Ok(db)
}

fn ice40(oss: &Path, fpga: &FpgaDefinition) -> Result<Vec<FpgaPin>, ToolError> {
    static CACHE: FileCache<Ice40Db> = OnceLock::new();
    let device = &fpga.nextpnr_device;
    let db = ice40_chipdb(device)
        .ok_or_else(|| ToolError::engine(format!("No icebox chip database for iCE40 {device}.")))?;
    let path = oss.join(format!("share/icebox/chipdb-{db}.txt"));
    let parsed = cached(&CACHE, &path, |path| {
        Ok(ice40_parse(&String::from_utf8_lossy(&read_file(path)?)))
    })?;
    let package = fpga.nextpnr_package.clone().unwrap_or_default();
    // The 4k devices are 8k dies; icebox names their packages with a :4k
    // suffix, which a catalog entry may leave out.
    let package = if parsed.packages.contains_key(&package) || package.contains(':') || db != "8k" {
        package
    } else {
        format!("{package}:4k")
    };
    let pins = parsed.packages.get(&package);
    Ok(pins
        .into_iter()
        .flatten()
        .map(|(pin, at)| FpgaPin {
            pin: pin.clone(),
            function: parsed.function(&package, at),
        })
        .collect())
}

/// An I/O's place in an icebox chip database: its tile's x and y, and its
/// I/O in the tile.
type Ice40Place = [String; 3];

/// What an icebox chip database says of package pins: each package's
/// pins with their places, and the places with a function.
#[derive(Debug, Default)]
struct Ice40Db {
    /// The global buffer inputs (`.gbufpin x y z network`).
    gbin: Vec<Ice40Place>,
    /// The PLL pads, the I/Os a PLL takes its input from (`PLLOUT_A x y z`
    /// in an `.extra_cell x y PLL` section), each with the packages whose
    /// PLL is locked (its `LOCKED` line, such as the HX1K's VQ100 and the
    /// LP1K's CM36: Lattice turns it off there, and nextpnr can't place it,
    /// so their pad is no PLL pad).
    pll_pads: Vec<(Ice40Place, Vec<String>)>,
    /// Each package's pins (`.pins <package>`, lines `<pin> x y z`).
    packages: HashMap<String, Vec<(String, Ice40Place)>>,
}

impl Ice40Db {
    /// A pin's function, in the engine's own names, since icebox has none
    /// (docs/tool-api.md, get_fpga_pins): GBIN for a global buffer input,
    /// PLL_PAD for the pad of a PLL the package doesn't lock, joined by /
    /// as Gowin's are. `package` is the `.pins` section's name.
    fn function(&self, package: &str, at: &Ice40Place) -> Option<String> {
        let mut names = Vec::new();
        if self.gbin.contains(at) {
            names.push("GBIN");
        }
        if self
            .pll_pads
            .iter()
            .any(|(pad, locked)| pad == at && !locked.iter().any(|l| l == package))
        {
            names.push("PLL_PAD");
        }
        (!names.is_empty()).then(|| names.join("/"))
    }
}

/// Reads the parts of an icebox chip database that say what package pins
/// are.
fn ice40_parse(text: &str) -> Ice40Db {
    let mut db = Ice40Db::default();
    enum On {
        Nothing,
        Gbuf,
        Pll,
        Pins(String),
    }
    let place = |x: &str, y: &str, z: &str| [x.to_string(), y.to_string(), z.to_string()];
    let mut on = On::Nothing;
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if line.starts_with('.') {
            on = match words.as_slice() {
                [".pins", package, ..] => On::Pins(package.to_string()),
                [".gbufpin", ..] => On::Gbuf,
                [".extra_cell", _, _, "PLL", ..] => {
                    db.pll_pads.push(Default::default());
                    On::Pll
                }
                _ => On::Nothing,
            };
            continue;
        }
        match (&on, words.as_slice()) {
            (On::Gbuf, [x, y, z, _]) => db.gbin.push(place(x, y, z)),
            // A PLL section's lines come in any order: its entry, pushed
            // when the section starts, gets its pad and its locked packages.
            (On::Pll, ["PLLOUT_A", x, y, z]) => {
                if let Some(pll) = db.pll_pads.last_mut() {
                    pll.0 = place(x, y, z);
                }
            }
            (On::Pll, ["LOCKED", packages @ ..]) => {
                if let Some(pll) = db.pll_pads.last_mut() {
                    pll.1 = packages.iter().map(|p| p.to_string()).collect();
                }
            }
            (On::Pins(package), [pin, x, y, z, ..]) => db
                .packages
                .entry(package.clone())
                .or_default()
                .push((pin.to_string(), place(x, y, z))),
            _ => {}
        }
    }
    db
}

/// Project Trellis's device folder for an ECP5 nextpnr device: 25k is
/// LFE5U-25F, um-25k LFE5UM-25F, um5g-25k LFE5UM5G-25F.
fn ecp5_device(device: &str) -> Option<String> {
    let (kind, size) = match device.rsplit_once('-') {
        Some((kind, size)) => (kind, size),
        None => ("", device),
    };
    let prefix = match kind {
        "" => "LFE5U",
        "um" => "LFE5UM",
        "um5g" => "LFE5UM5G",
        _ => return None,
    };
    let size = size.strip_suffix('k')?;
    Some(format!("{prefix}-{size}F"))
}

fn ecp5_db(
    oss: &Path,
    fpga: &FpgaDefinition,
) -> Result<(PathBuf, Arc<serde_json::Value>), ToolError> {
    static CACHE: FileCache<serde_json::Value> = OnceLock::new();
    let device = &fpga.nextpnr_device;
    let folder = ecp5_device(device)
        .ok_or_else(|| ToolError::engine(format!("No Trellis database for ECP5 {device}.")))?;
    let path = oss
        .join("share/trellis/database/ECP5")
        .join(folder)
        .join("iodb.json");
    let json = cached(&CACHE, &path, |path| {
        serde_json::from_slice(&read_file(path)?)
            .map_err(|e| bad_database(path, &format!("isn't valid JSON: {e}")))
    })?;
    Ok((path, json))
}

fn ecp5(oss: &Path, fpga: &FpgaDefinition) -> Result<Vec<FpgaPin>, ToolError> {
    let (path, json) = ecp5_db(oss, fpga)?;
    let package = fpga.nextpnr_package.clone().unwrap_or_default();
    let pins = json["packages"][&package]
        .as_object()
        .ok_or_else(|| bad_database(&path, &format!("has no package {package}")))?;
    Ok(pins
        .keys()
        .map(|pin| FpgaPin {
            pin: pin.clone(),
            function: None,
        })
        .collect())
}

/// Each package pin's bank: iodb.json gives the pin's I/O, and each I/O's
/// bank in pio_metadata.
fn ecp5_banks(oss: &Path, fpga: &FpgaDefinition) -> Result<HashMap<String, String>, ToolError> {
    let (_, json) = ecp5_db(oss, fpga)?;
    let at = |v: &serde_json::Value| {
        Some((
            v["col"].as_i64()?,
            v["row"].as_i64()?,
            v["pio"].as_str()?.to_string(),
        ))
    };
    let banks: HashMap<_, _> = json["pio_metadata"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| Some((at(m)?, m["bank"].as_i64()?.to_string())))
        .collect();
    let package = fpga.nextpnr_package.clone().unwrap_or_default();
    Ok(json["packages"][&package]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(pin, v)| Some((pin.clone(), banks.get(&at(v)?)?.clone())))
        .collect())
}

/// Each row of a Project X-Ray package_pins.csv: pin, bank and function.
type XilinxRows = Vec<(String, String, String)>;

fn xilinx_rows(openxc7: &Path, fpga: &FpgaDefinition) -> Result<XilinxRows, ToolError> {
    let path = openxc7
        .join("share/nextpnr/external/prjxray-db")
        .join(fpga.family.prjxray_family().unwrap_or_default())
        .join(&fpga.nextpnr_device)
        .join("package_pins.csv");
    let text = String::from_utf8_lossy(&read_file(&path)?).into_owned();
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap_or_default().split(',').collect();
    let column = |name: &str| {
        header
            .iter()
            .position(|h| h.trim() == name)
            .ok_or_else(|| bad_database(&path, &format!("has no {name} column")))
    };
    let (pin, bank, function) = (column("pin")?, column("bank")?, column("pin_function")?);
    Ok(lines
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| {
            let cells: Vec<&str> = l.split(',').map(str::trim).collect();
            let cell = |i: usize| cells.get(i).map_or(String::new(), |c| c.to_string());
            Some((cells.get(pin)?.to_string(), cell(bank), cell(function)))
        })
        .collect())
}

fn xilinx(openxc7: &Path, fpga: &FpgaDefinition) -> Result<Vec<FpgaPin>, ToolError> {
    Ok(xilinx_rows(openxc7, fpga)?
        .into_iter()
        .map(|(pin, _, function)| FpgaPin {
            pin,
            function: (!function.is_empty()).then_some(function),
        })
        .collect())
}

/// What get_fpga_pins needs of an Apicula database: each device's package
/// and variant, and each variant's and package's pins.
struct GowinDb {
    devices: HashMap<String, (String, String)>,
    pinout: HashMap<(String, String), Vec<FpgaPin>>,
    /// Each I/O's bank, by its name, such as IOL5A.
    banks: HashMap<String, i64>,
}

fn gowin_db(oss: &Path, fpga: &FpgaDefinition) -> Result<(PathBuf, Arc<GowinDb>), ToolError> {
    static CACHE: FileCache<GowinDb> = OnceLock::new();
    let packer = fpga.packer_device.clone().unwrap_or_default();
    let path = apicula_folder(oss)?.join(format!("{packer}.msgpack.xz"));
    let db = cached(&CACHE, &path, gowin_read)?;
    Ok((path, db))
}

fn gowin(oss: &Path, fpga: &FpgaDefinition) -> Result<Vec<FpgaPin>, ToolError> {
    let (path, db) = gowin_db(oss, fpga)?;
    let device = &fpga.nextpnr_device;
    let bad = |what: &str| bad_database(&path, what);
    let (package, variant) = db
        .devices
        .get(device)
        .ok_or_else(|| bad(&format!("has no device {device}")))?;
    db.pinout
        .get(&(variant.clone(), package.clone()))
        .cloned()
        .ok_or_else(|| bad(&format!("has no pinout for {variant} {package}")))
}

/// Apicula's package folder, `lib/python3.*/site-packages/apycula`.
fn apicula_folder(oss: &Path) -> Result<PathBuf, ToolError> {
    let lib = oss.join("lib");
    let entries = std::fs::read_dir(&lib).map_err(|e| {
        ToolError::setup(format!(
            "Can't read {}: {e}. The logix-core package may be damaged.",
            lib.display()
        ))
    })?;
    for entry in entries.flatten() {
        let folder = entry.path().join("site-packages/apycula");
        if entry.file_name().to_string_lossy().starts_with("python3") && folder.is_dir() {
            return Ok(folder);
        }
    }
    Err(ToolError::setup(format!(
        "The FPGA tools have no Apicula database in {}. The logix-core package may be damaged.",
        lib.display()
    )))
}

fn gowin_read(path: &Path) -> Result<GowinDb, ToolError> {
    let packed = read_file(path)?;
    let mut data = Vec::new();
    lzma_rs::xz_decompress(&mut std::io::BufReader::new(&packed[..]), &mut data)
        .map_err(|e| bad_database(path, &format!("can't be unpacked: {e}")))?;
    let bad = |what: &str| bad_database(path, what);
    let mut reader = msgpack::Reader::new(&data);
    let (mut packages, mut pinout, mut pin_bank) = (None, None, None);
    let count = reader.map_len().ok_or_else(|| bad("isn't a msgpack map"))?;
    for _ in 0..count {
        let key = reader.value().ok_or_else(|| bad("is cut short"))?;
        match key.as_str() {
            Some("packages") => packages = reader.value(),
            Some("pinout") => pinout = reader.value(),
            Some("pin_bank") => pin_bank = reader.value(),
            _ => reader.skip().ok_or_else(|| bad("is cut short"))?,
        }
    }
    let packages = packages.ok_or_else(|| bad("has no packages"))?;
    let pinout = pinout.ok_or_else(|| bad("has no pinout"))?;
    // packages: device -> (package, variant, speed).
    let devices = packages
        .as_map()
        .ok_or_else(|| bad("has no packages map"))?
        .iter()
        .filter_map(|(device, entry)| match entry.as_array()? {
            [package, variant, ..] => Some((
                device.as_str()?.to_string(),
                (package.as_str()?.to_string(), variant.as_str()?.to_string()),
            )),
            _ => None,
        })
        .collect();
    // pinout: variant -> package -> pin -> (I/O name, (functions...)).
    let mut pins = HashMap::new();
    for (variant, packages) in pinout.as_map().ok_or_else(|| bad("has no pinout map"))? {
        let (Some(variant), Some(packages)) = (variant.as_str(), packages.as_map()) else {
            continue;
        };
        for (package, list) in packages {
            let (Some(package), Some(list)) = (package.as_str(), list.as_map()) else {
                continue;
            };
            pins.insert((variant.to_string(), package.to_string()), gowin_pins(list));
        }
    }
    let banks = pin_bank
        .iter()
        .filter_map(|b| b.as_map())
        .flatten()
        .filter_map(|(io, bank)| Some((io.as_str()?.to_string(), bank.as_int()?)))
        .collect();
    Ok(GowinDb {
        devices,
        pinout: pins,
        banks,
    })
}

fn gowin_pins(list: &[(msgpack::Value, msgpack::Value)]) -> Vec<FpgaPin> {
    list.iter()
        .filter_map(|(pin, info)| {
            let pin = pin.as_str()?.to_string();
            let mut names: Vec<&str> = Vec::new();
            if let Some([io, functions, ..]) = info.as_array() {
                names.extend(io.as_str());
                if let Some(functions) = functions.as_array() {
                    names.extend(functions.iter().filter_map(|f| f.as_str()));
                }
            }
            Some(FpgaPin {
                pin,
                function: (!names.is_empty()).then(|| names.join("/")),
            })
        })
        .collect()
}

/// Natural order: digits compare as numbers, so A2 comes before A10.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    loop {
        match (a.first(), b.first()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let n = |s: &[u8]| s.iter().take_while(|c| c.is_ascii_digit()).count();
                let (na, nb) = (n(a), n(b));
                let (da, db) = (&a[..na], &b[..nb]);
                let strip = |d: &[u8]| -> usize { d.iter().take_while(|&&c| c == b'0').count() };
                let (ta, tb) = (&da[strip(da)..], &db[strip(db)..]);
                let order = ta.len().cmp(&tb.len()).then(ta.cmp(tb)).then(na.cmp(&nb));
                if order != Ordering::Equal {
                    return order;
                }
                a = &a[na..];
                b = &b[nb..];
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(y);
                }
                a = &a[1..];
                b = &b[1..];
            }
        }
    }
}

/// Just enough msgpack to read Apicula's chip databases: values of every
/// type can be skipped, and maps, arrays and strings read.
mod msgpack {
    use std::convert::TryInto;

    #[derive(Debug, Clone, PartialEq)]
    pub enum Value {
        Nil,
        Str(String),
        Int(i64),
        Array(Vec<Value>),
        Map(Vec<(Value, Value)>),
        /// Anything else (floats, booleans, binary, extensions), not needed.
        Other,
    }

    impl Value {
        pub fn as_str(&self) -> Option<&str> {
            match self {
                Value::Str(s) => Some(s),
                _ => None,
            }
        }
        pub fn as_array(&self) -> Option<&[Value]> {
            match self {
                Value::Array(a) => Some(a),
                _ => None,
            }
        }
        pub fn as_map(&self) -> Option<&[(Value, Value)]> {
            match self {
                Value::Map(m) => Some(m),
                _ => None,
            }
        }
        pub fn as_int(&self) -> Option<i64> {
            match self {
                Value::Int(i) => Some(*i),
                _ => None,
            }
        }
        /// A map's value for a string key.
        #[cfg(test)]
        pub fn get(&self, key: &str) -> Option<&Value> {
            self.as_map()?
                .iter()
                .find(|(k, _)| k.as_str() == Some(key))
                .map(|(_, v)| v)
        }
    }

    pub struct Reader<'a> {
        data: &'a [u8],
        at: usize,
    }

    enum Head {
        Nil,
        Int(i64),
        Str(usize),
        Bytes(usize),
        Array(usize),
        Map(usize),
        Ext(usize),
        Fixed(usize),
    }

    impl<'a> Reader<'a> {
        pub fn new(data: &'a [u8]) -> Self {
            Reader { data, at: 0 }
        }

        fn take(&mut self, n: usize) -> Option<&'a [u8]> {
            let end = self.at.checked_add(n)?;
            let out = self.data.get(self.at..end)?;
            self.at = end;
            Some(out)
        }

        fn uint(&mut self, n: usize) -> Option<u64> {
            Some(
                self.take(n)?
                    .iter()
                    .fold(0u64, |acc, &b| (acc << 8) | u64::from(b)),
            )
        }

        fn len(&mut self, n: usize) -> Option<usize> {
            self.uint(n)?.try_into().ok()
        }

        fn head(&mut self) -> Option<Head> {
            let b = *self.take(1)?.first()?;
            Some(match b {
                0x00..=0x7f => Head::Int(i64::from(b)),
                0x80..=0x8f => Head::Map(usize::from(b & 0x0f)),
                0x90..=0x9f => Head::Array(usize::from(b & 0x0f)),
                0xa0..=0xbf => Head::Str(usize::from(b & 0x1f)),
                0xc0 => Head::Nil,
                0xc2 | 0xc3 => Head::Fixed(0),
                0xc4 => Head::Bytes(self.len(1)?),
                0xc5 => Head::Bytes(self.len(2)?),
                0xc6 => Head::Bytes(self.len(4)?),
                0xc7 => Head::Ext(self.len(1)? + 1),
                0xc8 => Head::Ext(self.len(2)? + 1),
                0xc9 => Head::Ext(self.len(4)? + 1),
                0xca => Head::Fixed(4),
                0xcb => Head::Fixed(8),
                0xcc => Head::Int(self.uint(1)? as i64),
                0xcd => Head::Int(self.uint(2)? as i64),
                0xce => Head::Int(self.uint(4)? as i64),
                0xcf => Head::Int(self.uint(8)? as i64),
                0xd0 => Head::Int(i64::from(self.uint(1)? as u8 as i8)),
                0xd1 => Head::Int(i64::from(self.uint(2)? as u16 as i16)),
                0xd2 => Head::Int(i64::from(self.uint(4)? as u32 as i32)),
                0xd3 => Head::Int(self.uint(8)? as i64),
                0xd4 => Head::Ext(2),
                0xd5 => Head::Ext(3),
                0xd6 => Head::Ext(5),
                0xd7 => Head::Ext(9),
                0xd8 => Head::Ext(17),
                0xd9 => Head::Str(self.len(1)?),
                0xda => Head::Str(self.len(2)?),
                0xdb => Head::Str(self.len(4)?),
                0xdc => Head::Array(self.len(2)?),
                0xdd => Head::Array(self.len(4)?),
                0xde => Head::Map(self.len(2)?),
                0xdf => Head::Map(self.len(4)?),
                0xc1 => return None,
                0xe0..=0xff => Head::Int(i64::from(b as i8)),
            })
        }

        /// The length of the map that comes next.
        pub fn map_len(&mut self) -> Option<usize> {
            match self.head()? {
                Head::Map(n) => Some(n),
                _ => None,
            }
        }

        /// Skips the next value.
        pub fn skip(&mut self) -> Option<()> {
            // Values still to skip, so deep nesting needs no recursion.
            let mut left: usize = 1;
            while left > 0 {
                left -= 1;
                match self.head()? {
                    Head::Nil | Head::Int(_) => {}
                    Head::Str(n) | Head::Bytes(n) | Head::Ext(n) | Head::Fixed(n) => {
                        self.take(n)?;
                    }
                    Head::Array(n) => left = left.checked_add(n)?,
                    Head::Map(n) => left = left.checked_add(n.checked_mul(2)?)?,
                }
            }
            Some(())
        }

        /// Reads the next value.
        pub fn value(&mut self) -> Option<Value> {
            Some(match self.head()? {
                Head::Nil => Value::Nil,
                Head::Int(i) => Value::Int(i),
                Head::Str(n) => Value::Str(String::from_utf8_lossy(self.take(n)?).into_owned()),
                Head::Bytes(n) | Head::Ext(n) | Head::Fixed(n) => {
                    self.take(n)?;
                    Value::Other
                }
                Head::Array(n) => {
                    let mut items = Vec::with_capacity(n.min(4096));
                    for _ in 0..n {
                        items.push(self.value()?);
                    }
                    Value::Array(items)
                }
                Head::Map(n) => {
                    let mut items = Vec::with_capacity(n.min(4096));
                    for _ in 0..n {
                        let k = self.value()?;
                        let v = self.value()?;
                        items.push((k, v));
                    }
                    Value::Map(items)
                }
            })
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_and_skips() {
            // {"a": [1, -1, "x"], "b": {"c": 1.5}, "pinout": {"3": ["IOL5A", ["TMS"]]}}
            let data = [
                0x83, 0xa1, b'a', 0x93, 0x01, 0xff, 0xa1, b'x', 0xa1, b'b', 0x81, 0xa1, b'c', 0xcb,
                0, 0, 0, 0, 0, 0, 0xf8, 0x3f, 0xa6, b'p', b'i', b'n', b'o', b'u', b't', 0x81, 0xa1,
                b'3', 0x92, 0xa5, b'I', b'O', b'L', b'5', b'A', 0x91, 0xa3, b'T', b'M', b'S',
            ];
            let mut r = Reader::new(&data);
            assert_eq!(r.map_len(), Some(3));
            assert_eq!(r.value(), Some(Value::Str("a".into())));
            assert_eq!(
                r.value(),
                Some(Value::Array(vec![
                    Value::Int(1),
                    Value::Int(-1),
                    Value::Str("x".into())
                ]))
            );
            assert_eq!(r.value(), Some(Value::Str("b".into())));
            r.skip().unwrap();
            assert_eq!(r.value(), Some(Value::Str("pinout".into())));
            let v = r.value().unwrap();
            assert_eq!(
                v.get("3").and_then(|p| p.as_array()).map(|a| a.len()),
                Some(2)
            );
            assert_eq!(r.value(), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut pins = vec!["A10", "B1", "A2", "10", "9", "P1", "A02"];
        pins.sort_by(|a, b| natural(a, b));
        assert_eq!(pins, ["9", "10", "A2", "A02", "A10", "B1", "P1"]);
    }

    #[test]
    fn ecp5_devices() {
        assert_eq!(ecp5_device("25k").as_deref(), Some("LFE5U-25F"));
        assert_eq!(ecp5_device("um-45k").as_deref(), Some("LFE5UM-45F"));
        assert_eq!(ecp5_device("um5g-85k").as_deref(), Some("LFE5UM5G-85F"));
        assert_eq!(ecp5_device("xx-85k"), None);
    }

    #[test]
    fn ice40_pins_and_functions() {
        let text = ".pins sg48\n2 8 0 0\n35 12 31 1\n37 13 31 0\n\n.pins tq144:4k\n1 0 1 0\n\
            .io_tile 1 0\n3 4\n.gbufpin\n12 31 1 7\n13 31 0 2\n.extra_cell 12 31 PLL\n\
            BYPASS 15 31 fabout\nPLLOUT_A 12 31 1\nPLLOUT_B 13 31 0\nLOCKED vq100 cm36\n\
            .extra_cell 0 0 WARMBOOT\nPLLOUT_A 1 1 1\n.pins vq100\n33 12 31 1\n";
        let db = ice40_parse(text);
        assert_eq!(db.packages.len(), 3);
        assert_eq!(db.packages["tq144:4k"].len(), 1);
        let function = |pin: &str| {
            let (_, at) = db.packages["sg48"].iter().find(|(p, _)| p == pin).unwrap();
            db.function("sg48", at)
        };
        assert_eq!(function("35").as_deref(), Some("GBIN/PLL_PAD"));
        assert_eq!(function("37").as_deref(), Some("GBIN"));
        assert_eq!(function("2"), None);
        // A package whose PLL is locked has no PLL pad.
        let (_, at) = &db.packages["vq100"][0];
        assert_eq!(db.function("vq100", at).as_deref(), Some("GBIN"));
    }
}
