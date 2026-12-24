//! Line endings and encodings: detected on open, kept on save.

use super::*;

/// The line break Enter inserts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    /// For files without line breaks: the platform's.
    pub const NATIVE: Self = if cfg!(windows) { Self::Crlf } else { Self::Lf };

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::Crlf => "\r\n",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
        }
    }

    /// For new files: `files.eol`, else [`Self::NATIVE`].
    pub fn for_new_files() -> Self {
        match crate::settings::current().eol.as_str() {
            "\n" => Self::Lf,
            "\r\n" => Self::Crlf,
            _ => Self::NATIVE,
        }
    }

    /// The first line break's kind, else [`Self::for_new_files`].
    pub(super) fn detect(text: &Rope) -> Self {
        let mut previous = None;
        for c in text.chars() {
            if c == '\n' {
                return if previous == Some('\r') {
                    Self::Crlf
                } else {
                    Self::Lf
                };
            }
            previous = Some(c);
        }
        Self::for_new_files()
    }
}

/// A file encoding. UTF-16 is written with a BOM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// Byte value is the char.
    Latin1,
    Windows1252,
}

impl Encoding {
    pub const ALL: [Self; 6] = [
        Self::Utf8,
        Self::Utf8Bom,
        Self::Utf16Le,
        Self::Utf16Be,
        Self::Latin1,
        Self::Windows1252,
    ];

    /// Status bar label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 with BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Latin1 => "ISO 8859-1",
            Self::Windows1252 => "Windows 1252",
        }
    }

    /// Encoding picker name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 with BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Latin1 => "Western (ISO 8859-1)",
            Self::Windows1252 => "Western (Windows 1252)",
        }
    }

    /// `files.encoding`'s name for it.
    pub fn setting(self) -> &'static str {
        match self {
            Self::Utf8 => "utf8",
            Self::Utf8Bom => "utf8bom",
            Self::Utf16Le => "utf16le",
            Self::Utf16Be => "utf16be",
            Self::Latin1 => "iso88591",
            Self::Windows1252 => "windows1252",
        }
    }

    /// For new files: `files.encoding` (UTF-8 if unknown).
    pub fn for_new_files() -> Self {
        let name = crate::settings::current().encoding.clone();
        Self::ALL
            .into_iter()
            .find(|e| e.setting() == name)
            .unwrap_or(Self::Utf8)
    }

    /// Detects encoding: BOM, else UTF-16 if every other byte is zero, else
    /// UTF-8 if valid, else ISO 8859-1 if `files.encoding` says so, else
    /// Windows 1252.
    pub fn detect(bytes: &[u8]) -> Self {
        match bytes {
            [0xEF, 0xBB, 0xBF, ..] => return Self::Utf8Bom,
            [0xFF, 0xFE, ..] => return Self::Utf16Le,
            [0xFE, 0xFF, ..] => return Self::Utf16Be,
            _ => {}
        }
        let pairs = bytes.len() / 2;
        if pairs > 0 && bytes.contains(&0) {
            let zeros = |odd: usize| {
                bytes
                    .iter()
                    .skip(odd)
                    .step_by(2)
                    .filter(|&&b| b == 0)
                    .count()
            };
            if zeros(1) * 10 >= pairs * 9 {
                return Self::Utf16Le;
            }
            if zeros(0) * 10 >= pairs * 9 {
                return Self::Utf16Be;
            }
        }
        if std::str::from_utf8(bytes).is_ok() {
            return Self::Utf8;
        }
        match Self::for_new_files() {
            Self::Latin1 => Self::Latin1,
            _ => Self::Windows1252,
        }
    }

    /// Decodes, dropping the BOM; invalid bytes become `U+FFFD`.
    pub fn decode(self, bytes: &[u8]) -> String {
        let strip = |bom: &[u8]| bytes.strip_prefix(bom).unwrap_or(bytes);
        let decode = |encoding: &'static encoding_rs::Encoding, bytes: &[u8]| {
            encoding.decode_without_bom_handling(bytes).0.into_owned()
        };
        match self {
            Self::Utf8 | Self::Utf8Bom => {
                String::from_utf8_lossy(strip(&[0xEF, 0xBB, 0xBF])).into_owned()
            }
            Self::Utf16Le => decode(encoding_rs::UTF_16LE, strip(&[0xFF, 0xFE])),
            Self::Utf16Be => decode(encoding_rs::UTF_16BE, strip(&[0xFE, 0xFF])),
            Self::Latin1 => bytes.iter().map(|&b| b as char).collect(),
            Self::Windows1252 => decode(encoding_rs::WINDOWS_1252, bytes),
        }
    }

    /// Encodes `text`; fails, naming the char, if one isn't representable.
    pub fn encode(self, text: &str) -> io::Result<Vec<u8>> {
        let unmappable = |c: char| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} has no {c:?} (U+{:04X})", self.label(), c as u32),
            )
        };
        Ok(match self {
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Utf8Bom => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
            Self::Utf16Le => [0xFF, 0xFE]
                .into_iter()
                .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
                .collect(),
            Self::Utf16Be => [0xFE, 0xFF]
                .into_iter()
                .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
                .collect(),
            Self::Latin1 => text
                .chars()
                .map(|c| u8::try_from(c as u32).map_err(|_| unmappable(c)))
                .collect::<io::Result<_>>()?,
            Self::Windows1252 => {
                let (bytes, _, errors) = encoding_rs::WINDOWS_1252.encode(text);
                if errors {
                    let bad = text
                        .chars()
                        .find(|c| encoding_rs::WINDOWS_1252.encode(&c.to_string()).2)
                        .unwrap_or('?');
                    return Err(unmappable(bad));
                }
                bytes.into_owned()
            }
        })
    }
}
