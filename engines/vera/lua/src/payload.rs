use std::{
    collections::BTreeMap,
    fs,
    io::{self, Cursor, Read},
    path::Path,
};

use serde::Deserialize;

pub const FILE_BYTES: usize = 128 * 1024;
pub const FILE_COUNT: usize = 256;
pub const TOTAL_BYTES: usize = 1024 * 1024;
pub const PATH_BYTES: usize = 240;
pub const MAX_BYTES: usize = 1280 * 1024;
pub const SDK_VERSION: i32 = 6;
const MAGIC: &[u8; 8] = b"RALUA001";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotMetadata {
    pub name: Option<String>,
    pub version: Option<String>,
    pub entry: Option<String>,
    pub sdk: Option<i32>,
    pub sides: Option<Vec<i32>>,
}

impl BotMetadata {
    pub fn valid_name(value: &str) -> bool {
        (1..=32).contains(&value.len()) && value.chars().all(is_name_char)
    }

    pub fn valid_version(value: Option<&str>) -> bool {
        match value {
            None => true,
            Some(v) => {
                (1..=64).contains(&v.chars().count())
                    && !v.chars().any(char::is_control)
                    && v.len() <= 256
            }
        }
    }

    pub fn valid_segment(value: &str) -> bool {
        !value.is_empty() && value.chars().all(is_name_char)
    }
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

#[derive(Debug, Clone)]
pub struct BotPayload {
    pub metadata: BotMetadata,
    pub entry: String,
    pub sources: BTreeMap<String, String>,
}

impl BotPayload {
    pub fn new(
        metadata: BotMetadata,
        entry: String,
        directory_bot: bool,
        raw_sources: BTreeMap<String, Vec<u8>>,
    ) -> io::Result<Self> {
        if !directory_bot {
            return Err(invalid("Single-file Lua bots are disabled; use a bot directory"));
        }
        if let Some(ref name) = metadata.name
            && !BotMetadata::valid_name(name)
        {
            return Err(invalid("Invalid bot name or version metadata"));
        }
        if !BotMetadata::valid_version(metadata.version.as_deref()) {
            return Err(invalid("Invalid bot name or version metadata"));
        }
        if let Some(sides) = &metadata.sides
            && (sides.is_empty() || sides.len() > 10 || sides.iter().any(|s| !(0..=9).contains(s)))
        {
            return Err(invalid("Invalid bot sides metadata"));
        }
        if let Some(sdk) = metadata.sdk
            && !(1..=SDK_VERSION).contains(&sdk)
        {
            return Err(invalid(&format!(
                "Bot requires unsupported SDK (available: {SDK_VERSION})"
            )));
        }
        if !Self::valid_path(&entry) || !raw_sources.contains_key(&entry) {
            return Err(invalid("Lua bot entry not found"));
        }
        let total: usize = raw_sources.values().map(Vec::len).sum();
        if raw_sources.is_empty() || raw_sources.len() > FILE_COUNT || total > TOTAL_BYTES {
            return Err(invalid("Lua bot exceeds the module count or size limit"));
        }
        let mut sources = BTreeMap::new();
        for (path, bytes) in raw_sources {
            if !Self::valid_path(&path) || bytes.len() > FILE_BYTES {
                return Err(invalid("Invalid Lua module path or size"));
            }
            let text = String::from_utf8(bytes)
                .map_err(|_| invalid("Lua module is not valid UTF-8"))?;
            let stripped = text.strip_prefix('\u{FEFF}').unwrap_or(&text).to_string();
            sources.insert(path, stripped);
        }
        let metadata = BotMetadata {
            entry: None,
            ..metadata
        };
        Ok(Self {
            metadata,
            entry,
            sources,
        })
    }

    pub fn valid_path(path: &str) -> bool {
        path.len() > 4
            && path.len() <= PATH_BYTES
            && path.ends_with(".lua")
            && path[..path.len() - 4]
                .split('/')
                .all(BotMetadata::valid_segment)
    }

    pub fn text(&self, path: &str) -> Option<&str> {
        self.sources.get(path).map(String::as_str)
    }

    /// Load a directory bot directly from disk (used by embedded VERA host and tests).
    pub fn load_dir(path: &Path, entry_override: Option<&str>) -> io::Result<Self> {
        let meta = fs::symlink_metadata(path)?;
        if meta.file_type().is_symlink() {
            return Err(invalid("Lua bots cannot include symlinks or reparse points"));
        }
        if !meta.is_dir() {
            return Err(invalid(
                "Lua bots must be a directory containing main.lua (single-file bots are disabled)",
            ));
        }
        let mut files = BTreeMap::new();
        let mut total = 0usize;
        let mut metadata = BotMetadata::default();
        visit_dir(path, "", &mut files, &mut total, &mut metadata)?;
        let entry = entry_override
            .map(str::to_string)
            .or_else(|| metadata.entry.clone())
            .unwrap_or_else(|| "main.lua".to_string());
        Self::new(metadata, entry, true, files)
    }

    /// Decode the `RALUA001` binary payload written by .NET `BotPayload.Encode()`.
    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() > MAX_BYTES {
            return Err(invalid("Oversized Lua payload"));
        }
        let mut cur = Cursor::new(bytes);
        let mut magic = [0u8; 8];
        cur.read_exact(&mut magic)
            .map_err(|_| invalid("Unknown Lua payload format"))?;
        if &magic != MAGIC {
            return Err(invalid("Unknown Lua payload format"));
        }
        let directory = read_bool(&mut cur)?;
        let name = read_dotnet_string(&mut cur)?;
        let version = read_dotnet_string(&mut cur)?;
        let sdk = read_i32_le(&mut cur)?;
        let entry = read_dotnet_string(&mut cur)?;
        let count = read_i32_le(&mut cur)?;
        if !(1..=FILE_COUNT as i32).contains(&count) {
            return Err(invalid("Invalid Lua module count"));
        }
        let mut sources = BTreeMap::new();
        for _ in 0..count {
            let path = read_dotnet_string(&mut cur)?;
            let size = read_i32_le(&mut cur)?;
            let remaining = bytes.len().saturating_sub(cur.position() as usize);
            if size < 0 || (size as usize) > FILE_BYTES || (size as usize) > remaining {
                return Err(invalid("Invalid Lua module record"));
            }
            let mut buf = vec![0u8; size as usize];
            cur.read_exact(&mut buf)?;
            if sources.insert(path, buf).is_some() {
                return Err(invalid("Invalid Lua module record"));
            }
        }
        if cur.position() as usize != bytes.len() {
            return Err(invalid("Unexpected data after Lua payload"));
        }
        let metadata = BotMetadata {
            name: (!name.is_empty()).then_some(name),
            version: (!version.is_empty()).then_some(version),
            entry: None,
            sdk: (sdk != 0).then_some(sdk),
            sides: None,
        };
        Self::new(metadata, entry, directory, sources)
    }
}

fn visit_dir(
    dir: &Path,
    prefix: &str,
    files: &mut BTreeMap<String, Vec<u8>>,
    total: &mut usize,
    metadata: &mut BotMetadata,
) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let child = entry.path();
        let meta = fs::symlink_metadata(&child)?;
        if meta.file_type().is_symlink() {
            return Err(invalid("Lua bots cannot include symlinks or reparse points"));
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| invalid("Invalid Lua bot filename"))?;
        let relative = format!("{prefix}{name}");
        if meta.is_dir() {
            if !BotMetadata::valid_segment(&name) || relative.len() >= PATH_BYTES {
                return Err(invalid("Invalid Lua bot directory name"));
            }
            visit_dir(&child, &format!("{relative}/"), files, total, metadata)?;
        } else if relative == "bot.json" {
            let data = read_bounded(&child, 4096)?;
            let text = String::from_utf8(data).map_err(|_| invalid("bot.json is not valid UTF-8"))?;
            let text = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
            *metadata = serde_json::from_str(text)
                .map_err(|e| invalid(&format!("Invalid bot.json: {e}")))?;
        } else if name.ends_with(".lua") {
            if files.len() >= FILE_COUNT || !BotPayload::valid_path(&relative) {
                return Err(invalid("Invalid Lua module name or too many Lua files"));
            }
            let data = read_bounded(&child, FILE_BYTES)?;
            *total += data.len();
            if *total > TOTAL_BYTES {
                return Err(invalid("Lua modules exceed 1 MiB"));
            }
            files.insert(relative, data);
        }
    }
    Ok(())
}

fn read_bounded(path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
    let meta = fs::metadata(path)?;
    if meta.len() > max_bytes as u64 {
        return Err(invalid(&format!("Bot input exceeds {max_bytes} bytes")));
    }
    let data = fs::read(path)?;
    if data.len() > max_bytes {
        return Err(invalid(&format!("Bot input exceeds {max_bytes} bytes")));
    }
    Ok(data)
}

fn read_bool(cur: &mut Cursor<&[u8]>) -> io::Result<bool> {
    let mut b = [0u8; 1];
    cur.read_exact(&mut b)?;
    Ok(b[0] != 0)
}

fn read_i32_le(cur: &mut Cursor<&[u8]>) -> io::Result<i32> {
    let mut b = [0u8; 4];
    cur.read_exact(&mut b)?;
    Ok(i32::from_le_bytes(b))
}

fn read_7bit_u32(cur: &mut Cursor<&[u8]>) -> io::Result<usize> {
    let mut value: u32 = 0;
    let mut shift: u32 = 0;
    for _ in 0..5 {
        let mut b = [0u8; 1];
        cur.read_exact(&mut b)?;
        let byte = b[0];
        value |= u32::from(byte & 0x7F) << shift;
        if (byte & 0x80) == 0 {
            return Ok(value as usize);
        }
        shift += 7;
    }
    Err(invalid("Invalid 7-bit string length"))
}

fn read_dotnet_string(cur: &mut Cursor<&[u8]>) -> io::Result<String> {
    let len = read_7bit_u32(cur)?;
    let remaining = cur.get_ref().len().saturating_sub(cur.position() as usize);
    if len > remaining || len > MAX_BYTES {
        return Err(invalid("Invalid string length in Lua payload"));
    }
    let mut buf = vec![0u8; len];
    cur.read_exact(&mut buf)?;
    String::from_utf8(buf).map_err(|_| invalid("Invalid UTF-8 string in Lua payload"))
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}
