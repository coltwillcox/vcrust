//! Opening, reloading and saving: the file on disk and its fingerprint.

use super::*;

/// The file on disk vs. what the buffer last saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskState {
    Same,
    /// Written by another program; the new fingerprint.
    Changed(u64),
    Deleted,
}

/// Reads a file in `encoding` or the detected one, with its fingerprint; `None`
/// if missing.
fn read(path: &Path, encoding: Option<Encoding>) -> io::Result<Option<(Rope, Encoding, u64)>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let disk = fingerprint([bytes.as_slice()]);
    let encoding = encoding.unwrap_or_else(|| Encoding::detect(&bytes));
    let text = encoding.decode(&bytes);
    Ok(Some((Rope::from_str(&text), encoding, disk)))
}

/// Fingerprint of a file's bytes, in pieces.
fn fingerprint<'a>(pieces: impl IntoIterator<Item = &'a [u8]>) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    let mut len = 0;
    for piece in pieces {
        hasher.write(piece);
        len += piece.len();
    }
    hasher.write_usize(len);
    hasher.finish()
}

impl Buffer {
    /// Opens `path`; a missing file becomes an empty buffer, created on save.
    pub fn open(path: &Path) -> io::Result<Self> {
        let (text, encoding, disk) = match read(path, None)? {
            Some((text, encoding, disk)) => (text, encoding, Some(disk)),
            None => (Rope::new(), Encoding::for_new_files(), None),
        };
        let mut buffer = Self::from_rope(text);
        buffer.encoding = encoding;
        buffer.large = buffer.text.len_bytes() > LARGE_FILE;
        buffer.path = Some(path.to_path_buf());
        buffer.disk = disk;
        Ok(buffer)
    }

    /// After a reload: over [`LARGE_FILE`] or not, as opening decides.
    /// Returns whether that changed.
    pub fn recheck_large(&mut self) -> bool {
        let large = self.text.len_bytes() > LARGE_FILE;
        std::mem::replace(&mut self.large, large) != large
    }

    /// Compares the file on disk with what the buffer last saw.
    pub fn disk_state(&self) -> DiskState {
        let Some(path) = &self.path else {
            return DiskState::Same;
        };
        match fs::read(path) {
            Ok(bytes) => {
                let disk = fingerprint([bytes.as_slice()]);
                if self.disk == Some(disk) {
                    DiskState::Same
                } else {
                    DiskState::Changed(disk)
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                if self.disk.is_some() {
                    DiskState::Deleted
                } else {
                    DiskState::Same
                }
            }
            // Unreadable now: wait for the next change.
            Err(_) => DiskState::Same,
        }
    }

    /// Accepts the disk state without loading it.
    pub fn acknowledge_disk(&mut self, disk: Option<u64>) {
        self.deleted = disk.is_none() && self.disk.is_some();
        self.disk = disk;
    }

    /// Reads the file now, in `encoding` or the detected one: text,
    /// fingerprint, encoding and line endings.
    pub fn read_disk(&self, encoding: Option<Encoding>) -> io::Result<Option<(Self, u64)>> {
        let Some(path) = &self.path else {
            return Ok(None);
        };
        // Never guess Latin-1: keep it on reload.
        let encoding = encoding.or((self.encoding == Encoding::Latin1).then_some(Encoding::Latin1));
        Ok(read(path, encoding)?.map(|(text, encoding, disk)| {
            let mut buffer = Self::from_rope(text);
            buffer.encoding = encoding;
            (buffer, disk)
        }))
    }

    pub fn save(&mut self) -> io::Result<()> {
        let path = self
            .path
            .as_ref()
            .ok_or_else(|| io::Error::other("buffer has no file name"))?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        // Encode first, so unrepresentable chars fail before touching the file.
        let bytes = match self.encoding {
            Encoding::Utf8 => None,
            encoding => Some(encoding.encode(&self.text.to_string())?),
        };
        let mut writer = BufWriter::new(File::create(path)?);
        match &bytes {
            Some(bytes) => writer.write_all(bytes)?,
            None => self.text.write_to(&mut writer)?,
        }
        writer.flush()?;
        self.disk = Some(match &bytes {
            Some(bytes) => fingerprint([bytes.as_slice()]),
            None => fingerprint(self.text.chunks().map(str::as_bytes)),
        });
        self.deleted = false;
        self.dirty = false;
        Ok(())
    }
}
