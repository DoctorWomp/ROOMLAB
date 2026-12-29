//! Attachments (§11). Pictures are stored under a generated id with MIME sniffing, size/dimension
//! limits and a content hash. Never executed. Models that can see get a cleaned copy (`for_model`);
//! the rest get `image_attachment_present`. Text files (.md, .txt) are kept in the database and shown
//! to agents as untrusted data (`context`).

use base64::Engine as _;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::contracts::*;
use crate::error::{reject, CoreError, Result};
use crate::events::{self, NewEvent};
use crate::ids::{new_id, now_utc, sha256_hex};

pub const MAX_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_DIM: u32 = 8192;
pub const MAX_TEXT_BYTES: usize = 500 * 1024;
/// Longest side sent to a model.
pub const MODEL_EDGE: u32 = 1536;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AttachmentInfo {
    pub id: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: i64,
    pub sha256: String,
    pub original_name: String,
}

/// Sniff magic bytes and read dimensions. Returns (mime, ext, w, h).
pub fn sniff(bytes: &[u8]) -> Option<(&'static str, &'static str, u32, u32)> {
    if bytes.len() > 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        return Some(("image/png", "png", w, h));
    }
    if bytes.len() > 4 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        // Walk JPEG segments to the first SOFn marker.
        let mut i = 2usize;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            if (0xC0..=0xCF).contains(&marker) && marker != 0xC4 && marker != 0xC8 && marker != 0xCC {
                let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
                return Some(("image/jpeg", "jpg", w, h));
            }
            let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
            if len < 2 {
                return None;
            }
            i += 2 + len;
        }
        return None;
    }
    if bytes.len() > 30 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let chunk = &bytes[12..16];
        let (w, h) = match chunk {
            b"VP8X" => (1 + u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]), 1 + u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0])),
            b"VP8L" => {
                let b = &bytes[21..25];
                let bits = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                (1 + (bits & 0x3FFF), 1 + ((bits >> 14) & 0x3FFF))
            }
            b"VP8 " => (u16::from_le_bytes([bytes[26], bytes[27]]) as u32 & 0x3FFF, u16::from_le_bytes([bytes[28], bytes[29]]) as u32 & 0x3FFF),
            _ => return None,
        };
        return Some(("image/webp", "webp", w, h));
    }
    if bytes.len() > 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        return Some(("image/gif", "gif", w, h));
    }
    None
}

pub fn safe_name(name: &str) -> String {
    let n: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ')).take(80).collect();
    if n.trim().is_empty() { "image".into() } else { n }
}

pub fn store(conn: &Connection, dir: &std::path::Path, run_id: &str, room_id: &str, uploader: &str, original_name: &str, bytes: &[u8]) -> Result<AttachmentInfo> {
    if is_text_name(original_name) {
        return store_text(conn, run_id, room_id, uploader, original_name, bytes);
    }
    if bytes.len() > MAX_BYTES {
        return reject(ReasonCode::RateLimited, format!("image exceeds {} MB", MAX_BYTES / 1024 / 1024));
    }
    let Some((mime, ext, w, h)) = sniff(bytes) else {
        return reject(ReasonCode::InvalidSchema, "this file type isn't supported. You can add pictures (PNG, JPEG, WebP, GIF) and text files (.md, .txt)");
    };
    if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM {
        return reject(ReasonCode::InvalidSchema, format!("image dimensions {w}x{h} outside limits"));
    }
    let id = new_id("att");
    let stored = format!("{id}.{ext}");
    std::fs::write(dir.join(&stored), bytes)?;
    let hash = sha256_hex(bytes);
    conn.execute(
        "INSERT INTO attachments(run_id, id, room_id, sha256, mime, width, height, size_bytes, original_name, stored_name, uploader_id, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
        params![run_id, id, room_id, hash, mime, w, h, bytes.len() as i64, safe_name(original_name), stored, uploader, now_utc()],
    )?;
    events::append(conn, run_id, NewEvent::new(EventType::AttachmentAdded, OriginKind::Human, uploader, AudienceScope::OperatorOnly, json!({"attachment_id": id, "mime": mime, "w": w, "h": h, "sha256": hash})).room(room_id))?;
    Ok(AttachmentInfo { id, mime: mime.into(), width: w, height: h, size_bytes: bytes.len() as i64, sha256: hash, original_name: safe_name(original_name) })
}

fn is_text_name(name: &str) -> bool {
    let n = name.to_lowercase();
    [".md", ".markdown", ".txt"].iter().any(|e| n.ends_with(e))
}

/// Text from UTF-8, or from UTF-16 with a byte order mark (Notepad's "Unicode").
fn decode_text(bytes: &[u8]) -> Option<String> {
    let utf16 = |b: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = b.chunks_exact(2).map(|c| unit([c[0], c[1]])).collect();
        (b.len() % 2 == 0).then(|| String::from_utf16(&units).ok()).flatten()
    };
    let s = match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => std::str::from_utf8(rest).ok()?.to_string(),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes)?,
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes)?,
        _ => std::str::from_utf8(bytes).ok()?.to_string(),
    };
    (!s.contains('\0')).then(|| crate::comms::sanitize_text(&s))
}

fn store_text(conn: &Connection, run_id: &str, room_id: &str, uploader: &str, original_name: &str, bytes: &[u8]) -> Result<AttachmentInfo> {
    if bytes.len() > MAX_TEXT_BYTES {
        return reject(ReasonCode::RateLimited, format!("text file is larger than {} KB", MAX_TEXT_BYTES / 1024));
    }
    let Some(body) = decode_text(bytes) else {
        return reject(ReasonCode::InvalidSchema, "this file couldn't be read as text. Save it as UTF-8 and add it again");
    };
    if body.trim().is_empty() {
        return reject(ReasonCode::InvalidSchema, "this file is empty");
    }
    let id = new_id("att");
    let hash = sha256_hex(body.as_bytes());
    let mime = if original_name.to_lowercase().ends_with(".txt") { "text/plain" } else { "text/markdown" };
    let name = safe_name(original_name);
    conn.execute(
        "INSERT INTO attachments(run_id, id, room_id, sha256, mime, width, height, size_bytes, original_name, stored_name, uploader_id, created_at, body) VALUES (?1,?2,?3,?4,?5,0,0,?6,?7,'',?8,?9,?10)",
        params![run_id, id, room_id, hash, mime, body.len() as i64, name, uploader, now_utc(), body],
    )?;
    events::append(conn, run_id, NewEvent::new(EventType::AttachmentAdded, OriginKind::Human, uploader, AudienceScope::OperatorOnly, json!({"attachment_id": id, "mime": mime, "bytes": body.len(), "sha256": hash})).room(room_id))?;
    Ok(AttachmentInfo { id, mime: mime.into(), width: 0, height: 0, size_bytes: body.len() as i64, sha256: hash, original_name: name })
}

/// The web page a text was taken from.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Source {
    /// The address that was asked for. It may have led on to `url`.
    pub asked: String,
    pub url: String,
    pub title: String,
    pub read_at: String,
    /// Named by an agent as the source of what it says. Otherwise the page was shared for everyone to read.
    pub cited: bool,
    /// The page is longer than what was kept.
    pub cut: bool,
}

impl Source {
    pub fn of(asked: &str, p: &crate::web::Page, cited: bool) -> Source {
        Source { asked: asked.into(), url: p.url.clone(), title: p.title.clone(), read_at: now_utc(), cited, cut: p.cut }
    }
}

/// Keep a web page like a text file, and remember where it came from.
pub fn store_page(conn: &Connection, run_id: &str, room_id: &str, by: &str, s: &Source, text: &str) -> Result<AttachmentInfo> {
    let id = new_id("att");
    let text = crate::comms::sanitize_text(text);
    let hash = sha256_hex(text.as_bytes());
    let name = if s.title.chars().any(char::is_alphanumeric) { safe_name(&s.title) } else { safe_name(&crate::web::site(&s.url)) };
    let mime = "text/plain";
    conn.execute(
        "INSERT INTO attachments(run_id, id, room_id, sha256, mime, width, height, size_bytes, original_name, stored_name, uploader_id, created_at, body, source_json) VALUES (?1,?2,?3,?4,?5,0,0,?6,?7,'',?8,?9,?10,?11)",
        params![run_id, id, room_id, hash, mime, text.len() as i64, name, by, now_utc(), text, serde_json::to_string(s)?],
    )?;
    let from = if by == crate::HUMAN_ID { OriginKind::Human } else { OriginKind::Agent };
    events::append(conn, run_id, NewEvent::new(EventType::AttachmentAdded, from, by, AudienceScope::OperatorOnly, json!({"attachment_id": id, "mime": mime, "bytes": text.len(), "sha256": hash, "url": s.url})).room(room_id))?;
    Ok(AttachmentInfo { id, mime: mime.into(), width: 0, height: 0, size_bytes: text.len() as i64, sha256: hash, original_name: name })
}

/// Where an attachment came from, if it is a web page.
pub fn source(conn: &Connection, run_id: &str, id: &str) -> Result<Option<Source>> {
    let j: Option<String> = conn.query_row("SELECT source_json FROM attachments WHERE run_id=?1 AND id=?2", params![run_id, id], |r| r.get(0)).optional()?.flatten();
    Ok(j.map(|j| serde_json::from_str(&j)).transpose()?)
}

/// What an attachment is to an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    Picture,
    /// A text file or a shared page: its contents are part of the chat.
    Text,
    /// A source someone cites. The others see that it is there, not all that is in it.
    Cited,
}

pub fn what(conn: &Connection, run_id: &str, id: &str) -> Result<Is> {
    Ok(match (text_name(conn, run_id, id)?, source(conn, run_id, id)?) {
        (None, _) => Is::Picture,
        (_, Some(s)) if s.cited => Is::Cited,
        _ => Is::Text,
    })
}

/// A text file sent with a message.
#[derive(Clone, Debug)]
pub struct TextFile {
    pub id: String,
    pub name: String,
    pub body: String,
    /// For a web page.
    pub source: Option<Source>,
}

/// The text file with this id, or None for a picture (or an id that is no longer known).
pub fn text_file(conn: &Connection, run_id: &str, id: &str) -> Result<Option<TextFile>> {
    let f: Option<(String, String)> = conn.query_row("SELECT original_name, body FROM attachments WHERE run_id=?1 AND id=?2 AND body IS NOT NULL", params![run_id, id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((name, body)) = f else { return Ok(None) };
    Ok(Some(TextFile { id: id.into(), name, body, source: source(conn, run_id, id)? }))
}

/// Name of a text file, or None for a picture.
pub fn text_name(conn: &Connection, run_id: &str, id: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT original_name FROM attachments WHERE run_id=?1 AND id=?2 AND body IS NOT NULL", params![run_id, id], |r| r.get(0)).optional()?)
}

/// Only someone who received a message carrying the attachment may open it (None = operator).
fn check_viewer(conn: &Connection, run_id: &str, id: &str, viewer: Option<&str>) -> Result<()> {
    let Some(v) = viewer else { return Ok(()) };
    let ok: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM messages m JOIN observations o ON o.run_id=m.run_id AND o.observer_id=?3 AND o.kind='MESSAGE' AND json_extract(o.data_json,'$.message_id')=m.message_id
             WHERE m.run_id=?1 AND EXISTS (SELECT 1 FROM json_each(m.attachments_json) a WHERE a.value=?2) LIMIT 1",
            params![run_id, id, v],
            |r| r.get(0),
        )
        .optional()?;
    if ok.is_none() {
        return Err(CoreError::NotFound("attachment".into()));
    }
    Ok(())
}

/// What the chat needs to show an attachment.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Shown {
    pub name: String,
    pub mime: String,
    /// Contents of a text file.
    pub text: Option<String>,
    /// Data URL of a picture.
    pub url: Option<String>,
    /// Where a web page came from.
    pub source: Option<Source>,
}

pub fn show(conn: &Connection, dir: &std::path::Path, run_id: &str, id: &str, viewer: Option<&str>) -> Result<Shown> {
    check_viewer(conn, run_id, id, viewer)?;
    let (name, mime): (String, String) =
        conn.query_row("SELECT original_name, mime FROM attachments WHERE run_id=?1 AND id=?2", params![run_id, id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or_else(|| CoreError::NotFound("attachment".into()))?;
    let (text, source) = text_file(conn, run_id, id)?.map(|f| (f.body, f.source)).unzip();
    let url = if text.is_none() { Some(data_url(conn, dir, run_id, id, viewer)?) } else { None };
    Ok(Shown { name, mime, text, url, source: source.flatten() })
}

/// Returns a data URL if `viewer` (None = operator) observed a message carrying the attachment.
pub fn data_url(conn: &Connection, dir: &std::path::Path, run_id: &str, id: &str, viewer: Option<&str>) -> Result<String> {
    let row: Option<(String, String)> = conn
        .query_row("SELECT mime, stored_name FROM attachments WHERE run_id=?1 AND id=?2", params![run_id, id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((mime, stored)) = row else { return Err(CoreError::NotFound("attachment".into())) };
    check_viewer(conn, run_id, id, viewer)?;
    if stored.contains(['/', '\\']) || stored.contains("..") {
        return Err(CoreError::Invalid("bad stored name".into()));
    }
    let bytes = std::fs::read(dir.join(stored))?;
    Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// Read a stored picture and prepare it for a model. The file must still match its recorded hash.
pub fn load_for_model(dir: &std::path::Path, stored: &str, sha256: &str) -> Result<String> {
    if stored.contains(['/', '\\']) || stored.contains("..") {
        return Err(CoreError::Invalid("bad stored name".into()));
    }
    let bytes = std::fs::read(dir.join(stored))?;
    if sha256_hex(&bytes) != sha256 {
        return Err(CoreError::Invalid("picture file has changed since it was attached".into()));
    }
    for_model(&bytes)
}

/// Decode and re-encode as PNG or JPEG, the formats every server accepts. This turns the picture the
/// right way up, shrinks it, flattens transparency onto white and drops hidden data such as a
/// phone's GPS location. Animations become their first frame. Returns a data URL.
pub fn for_model(bytes: &[u8]) -> Result<String> {
    use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
    let bad = |e: image::ImageError| CoreError::Invalid(format!("picture could not be read: {e}"));
    let mut r = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIM);
    limits.max_image_height = Some(MAX_DIM);
    limits.max_alloc = Some(512 * 1024 * 1024);
    r.limits(limits);
    let photo = r.format() == Some(ImageFormat::Jpeg);
    let mut dec = r.into_decoder().map_err(bad)?;
    let turn = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(dec).map_err(bad)?;
    if img.width().max(img.height()) > MODEL_EDGE {
        img = img.resize(MODEL_EDGE, MODEL_EDGE, image::imageops::FilterType::Triangle);
    }
    img.apply_orientation(turn);
    let rgb = if img.color().has_alpha() {
        let src = img.to_rgba8();
        image::RgbImage::from_fn(src.width(), src.height(), |x, y| {
            let [r, g, b, a] = src.get_pixel(x, y).0;
            let on_white = |c: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8;
            image::Rgb([on_white(r), on_white(g), on_white(b)])
        })
    } else {
        img.to_rgb8()
    };
    let mut out = std::io::Cursor::new(vec![]);
    let mime = if photo {
        rgb.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)).map_err(bad)?;
        "image/jpeg"
    } else {
        rgb.write_to(&mut out, ImageFormat::Png).map_err(bad)?;
        "image/png"
    };
    Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(out.into_inner())))
}

/// A simple picture for the scripted image scenario: a red circle beside a blue square.
pub fn sample_picture() -> Result<Vec<u8>> {
    let img = image::RgbImage::from_fn(320, 200, |x, y| {
        let (dx, dy) = (x as i32 - 90, y as i32 - 100);
        if dx * dx + dy * dy < 55 * 55 {
            image::Rgb([215, 40, 40])
        } else if (185..285).contains(&x) && (50..150).contains(&y) {
            image::Rgb([40, 70, 210])
        } else {
            image::Rgb([250, 250, 250])
        }
    });
    let mut out = std::io::Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| CoreError::Invalid(e.to_string()))?;
    Ok(out.into_inner())
}
