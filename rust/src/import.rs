use crate::sqlite::{self, Database, Value};
use crate::{Error, ImportItem, Result};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const TEXT_UTI: &str = "public.utf8-plain-text";
pub(super) const TRANSFER_BUFFER: usize = 64 * 1024;

enum Payload {
    Text(String),
    Image {
        data: File,
        thumbnail: Option<File>,
        uti: String,
        width: i64,
        height: i64,
    },
}

pub(super) struct Staged {
    pub(super) ordinal: i64,
    pub(super) hash: [u8; 32],
    size: u64,
    payload: Payload,
}

impl Staged {
    pub(super) fn new(item: ImportItem) -> Result<Self> {
        let mut hash = Sha256::new();
        let (ordinal, size, payload) = match item {
            ImportItem::Text { ordinal, text } => {
                hash.update(b"text\0");
                hash.update(text.as_bytes());
                (ordinal, text.len() as u64, Payload::Text(text))
            }
            ImportItem::Image {
                ordinal,
                path,
                thumbnail_path,
                uti,
                width,
                height,
            } => {
                let mut data = File::open(path)?;
                let size = data.metadata()?.len();
                hash.update(b"image\0");
                hash.update(uti.as_bytes());
                hash.update(b"\0");
                let mut buffer = vec![0; TRANSFER_BUFFER];
                loop {
                    let count = data.read(&mut buffer)?;
                    if count == 0 {
                        break;
                    }
                    hash.update(&buffer[..count]);
                }
                data.seek(SeekFrom::Start(0))?;
                let thumbnail = thumbnail_path.map(File::open).transpose()?;
                (
                    ordinal,
                    size,
                    Payload::Image {
                        data,
                        thumbnail,
                        uti,
                        width,
                        height,
                    },
                )
            }
        };
        Ok(Self {
            ordinal,
            hash: hash.finalize().into(),
            size,
            payload,
        })
    }

    pub(super) fn save_payload(&mut self, db: &Database) -> Result<i64> {
        let existing = {
            let mut row = db.prepare(
                "SELECT id FROM clip_payload WHERE fingerprint = ?1",
                &[Value::Blob(&self.hash)],
            )?;
            row.step()?.then(|| row.integer(0))
        };
        if let Some(id) = existing {
            return Ok(id);
        }

        let bytes = i64::try_from(self.size)
            .map_err(|_| Error::new("tooLarge", "payload size exceeds storage limit"))?;
        match &mut self.payload {
            Payload::Text(text) => {
                let preview: String = text.chars().take(160).collect();
                let search_text = text.to_lowercase();
                db.run(
                    "INSERT INTO clip_payload (kind, fingerprint, uti, size_bytes, preview, search_text, text_body) VALUES ('text', ?1, ?2, ?3, ?4, ?5, ?6)",
                    &[Value::Blob(&self.hash), Value::Text(TEXT_UTI), Value::Integer(bytes), Value::Text(&preview), Value::Text(&search_text), Value::Text(text)],
                )?;
                Ok(db.last_id())
            }
            Payload::Image {
                data,
                thumbnail,
                uti,
                width,
                height,
            } => {
                db.run(
                    "INSERT INTO clip_payload (kind, fingerprint, uti, size_bytes, preview, width, height) VALUES ('image', ?1, ?2, ?3, '', ?4, ?5)",
                    &[Value::Blob(&self.hash), Value::Text(uti), Value::Integer(bytes), Value::Integer(*width), Value::Integer(*height)],
                )?;
                let id = db.last_id();
                let thumbnail_size = thumbnail
                    .as_ref()
                    .map(|file| file.metadata().map(|info| info.len()))
                    .transpose()?;
                db.run(
                    "INSERT INTO clip_image (payload_id, original_blob, thumbnail_blob) VALUES (?1, ?2, ?3)",
                    &[Value::Integer(id), Value::ZeroBlob(self.size), thumbnail_size.map_or(Value::Null, Value::ZeroBlob)],
                )?;
                write_blob(
                    &mut db.blob(c"clip_image", c"original_blob", id, true)?,
                    data,
                )?;
                if let Some(thumbnail) = thumbnail {
                    write_blob(
                        &mut db.blob(c"clip_image", c"thumbnail_blob", id, true)?,
                        thumbnail,
                    )?;
                }
                Ok(id)
            }
        }
    }
}

fn write_blob(blob: &mut sqlite::Blob<'_>, file: &mut File) -> Result<()> {
    let mut buffer = vec![0; TRANSFER_BUFFER];
    for offset in (0..blob.len()).step_by(buffer.len()) {
        let count = (blob.len() - offset).min(buffer.len());
        file.read_exact(&mut buffer[..count])?;
        blob.write(offset, &buffer[..count])?;
    }
    Ok(())
}
