//! Reads the LG-IPTV app's localStorage straight from WebAppMgr's LevelDB folder, so Luma can
//! offer the user's Live TV favourites and episode progress without a copy made by the app.
//!
//! Read-only: table files (`.ldb`, Snappy-compressed blocks) plus the write-ahead log (`.log`).
//! When one key was written more than once, the highest sequence number wins, as in LevelDB.
//! Corrupt or truncated files produce an error, never a panic: this runs on the TV for hours.

use serde_json::{Map, Value};
use std::{collections::HashMap, fs, path::Path};

/// Where webOS keeps the localStorage of web apps on the TV.
pub const LOCAL_STORAGE: &str = "/var/lib/wam/Default/Local Storage/leveldb";

/// The executable only the native LG-IPTV has; the web version of the app does not ship it.
pub const NATIVE_APP: &str = "/media/developer/apps/usr/palm/applications/com.sharktie.iptv/lgiptv";

/// Where the native LG-IPTV keeps its data: one JSON file for each former localStorage key.
pub const NATIVE_DATA: &str = "/media/developer/com.sharktie.iptv/dados";

/// One write read from a table or a log: user key, sequence number, value (None when deleted).
type Write = (Vec<u8>, u64, Option<Vec<u8>>);

/// One key and value inside a decoded table block.
type BlockEntry = (Vec<u8>, Vec<u8>);

/// localStorage key prefix of the LG-IPTV app: origin, then a NUL and a 0x01 marker.
const IPTV_PREFIX: &[u8] = b"_file://com.sharktie.iptv-webos\x00\x01";

/// One movie or episode the LG-IPTV app has progress for.
#[derive(Debug, Clone, PartialEq)]
pub struct Watched {
    /// The movie title, or the series name for an episode.
    pub title: String,
    /// The id LG-IPTV plays the title by: the stream id for a movie, the episode id otherwise.
    pub id: String,
    pub extension: Option<String>,
    /// Set for an episode.
    pub episode: Option<SeriesEpisode>,
    pub position: f64,
    pub duration: f64,
    /// When the app last saved progress, in milliseconds since the epoch.
    pub watched_at: u64,
    /// The cover LG-IPTV saved for the title, when it had one.
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SeriesEpisode {
    pub series_id: String,
    pub season: u32,
    pub number: u32,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct IptvStore {
    /// Live channel ids the user starred in the Live TV tab.
    pub favourites: Vec<String>,
    /// Most recently watched first.
    pub watched: Vec<Watched>,
}

/// Reads whichever LG-IPTV is installed: the native app's files, or the web app's localStorage,
/// which stays behind, no longer updated, after the native app replaced the web one.
pub fn read_installed(app: &Path, data: &Path, web: &Path) -> Result<IptvStore, String> {
    if app.is_file() && data.is_dir() {
        read_native(data)
    } else {
        read(web)
    }
}

/// Reads the native app's values. The app replaces each file atomically, so none is half-written.
fn read_native(folder: &Path) -> Result<IptvStore, String> {
    let mut values = HashMap::new();
    for entry in fs::read_dir(folder).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.extension().is_none_or(|kind| kind != "json") {
            continue;
        }
        // Only these keys matter here; the others include the account's credentials.
        let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        if matches!(name, "iptv_favourites" | "vod_progress") || name.starts_with("vod_covers_v1_")
        {
            let text = fs::read_to_string(&path).map_err(|error| error.to_string())?;
            values.insert(name.as_bytes().to_vec(), text);
        }
    }
    Ok(store_from_values(&values))
}

/// Reads the LG-IPTV values from a LevelDB folder.
pub fn read(folder: &Path) -> Result<IptvStore, String> {
    let mut newest: HashMap<Vec<u8>, (u64, Option<Vec<u8>>)> = HashMap::new();
    let names = fs::read_dir(folder).map_err(|error| error.to_string())?;
    for entry in names {
        let path = entry.map_err(|error| error.to_string())?.path();
        let name = path.to_string_lossy().into_owned();
        let entries = if name.ends_with(".ldb") {
            table_entries(&fs::read(&path).map_err(|error| error.to_string())?)?
        } else if name.ends_with(".log") {
            log_entries(&fs::read(&path).map_err(|error| error.to_string())?)?
        } else {
            continue;
        };
        for (user_key, sequence, value) in entries {
            if newest
                .get(&user_key)
                .is_none_or(|(seen, _)| sequence >= *seen)
            {
                newest.insert(user_key, (sequence, value));
            }
        }
    }
    let values: HashMap<Vec<u8>, String> = newest
        .into_iter()
        .filter_map(|(key, (_, value))| {
            let name = key.strip_prefix(IPTV_PREFIX)?.to_vec();
            Some((name, decode_value(&value?)?))
        })
        .collect();
    Ok(store_from_values(&values))
}

fn store_from_values(values: &HashMap<Vec<u8>, String>) -> IptvStore {
    let text = |name: &[u8]| values.get(name).map(String::as_str);
    let favourites = text(b"iptv_favourites")
        .and_then(|raw| serde_json::from_str::<Vec<Value>>(raw).ok())
        .map(|ids| ids.iter().filter_map(text_of).collect())
        .unwrap_or_default();
    let mut watched: Vec<Watched> = text(b"vod_progress")
        .and_then(|raw| serde_json::from_str::<Map<String, Value>>(raw).ok())
        .map(|map| map.values().filter_map(watched_item).collect())
        .unwrap_or_default();
    // LGIPTV repairs missing covers separately from playback progress.
    // Only use an unambiguous profile cache, never mix ids from different servers.
    let mut caches = values
        .iter()
        .filter(|(key, _)| key.starts_with(b"vod_covers_v1_"));
    if let Some((_, raw)) = caches.next()
        && caches.next().is_none()
        && let Ok(covers) = serde_json::from_str::<Map<String, Value>>(raw)
    {
        for item in &mut watched {
            if item
                .icon
                .as_deref()
                .and_then(crate::tmdb_images::key)
                .is_some()
            {
                continue;
            }
            let id = match &item.episode {
                Some(ep) => format!("s:{}", ep.series_id),
                None => format!("m:{}", item.id),
            };
            if let Some(icon) = covers.get(&id).and_then(Value::as_str)
                && (crate::tmdb_images::key(icon).is_some()
                    || crate::tmdb_images::cover_key(icon).is_some())
            {
                item.icon = Some(icon.to_owned());
            }
        }
    }
    watched.sort_by(|a, b| b.watched_at.cmp(&a.watched_at));
    IptvStore {
        favourites,
        watched,
    }
}

fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn number_of(value: &Value) -> Option<u32> {
    match value {
        Value::Number(number) => number.as_u64().and_then(|n| u32::try_from(n).ok()),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn watched_item(entry: &Value) -> Option<Watched> {
    let episode = match entry.get("type")?.as_str()? {
        "episode" => Some(SeriesEpisode {
            series_id: text_of(entry.get("series_id")?)?,
            season: number_of(entry.get("season")?)?,
            number: number_of(entry.get("episode")?)?,
        }),
        "movie" => None,
        _ => return None,
    };
    let title = if episode.is_some() {
        episode_series_title(entry)?
    } else {
        entry.get("name")?.as_str()?.to_owned()
    };
    Some(Watched {
        title,
        id: text_of(entry.get("id")?)?,
        extension: entry.get("ext").and_then(Value::as_str).map(str::to_owned),
        episode,
        position: entry.get("pos").and_then(Value::as_f64).unwrap_or(0.),
        duration: entry.get("dur").and_then(Value::as_f64).unwrap_or(0.),
        watched_at: entry.get("ts").and_then(Value::as_u64).unwrap_or(0),
        icon: entry
            .get("icon")
            .and_then(Value::as_str)
            .filter(|cover| !cover.is_empty())
            .map(str::to_owned),
    })
}

/// The series title of an episode. LG-IPTV sometimes stores a placeholder such as "T1:E1" as the
/// series name, so then the title comes from the episode's own name, which reads like
/// "T1:E1 · Black Clover (2017) S01 E01".
fn episode_series_title(entry: &Value) -> Option<String> {
    let stored = entry
        .get("series_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty() && !is_episode_placeholder(name));
    if let Some(stored) = stored {
        return Some(stored.to_owned());
    }
    let name = entry.get("name")?.as_str()?;
    let after_dot = name.rsplit(" · ").next().unwrap_or(name);
    let title = strip_episode_suffix(after_dot.trim());
    (!title.is_empty()).then(|| title.to_owned())
}

/// "T1:E1", "T2:E10" and similar: a season and episode label rather than a series name.
fn is_episode_placeholder(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('T') else {
        return false;
    };
    let Some((season, episode)) = rest.split_once(":E") else {
        return false;
    };
    let digits = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
    digits(season) && digits(episode)
}

/// Drops a trailing " S01 E01" from an episode name, leaving the series title.
fn strip_episode_suffix(text: &str) -> &str {
    let Some(index) = text.rfind(" S") else {
        return text;
    };
    let mut parts = text[index + 2..].split(' ');
    let (Some(season), Some(episode), None) = (parts.next(), parts.next(), parts.next()) else {
        return text;
    };
    let number = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
    let episode_number = episode.strip_prefix('E').is_some_and(number);
    if number(season) && episode_number {
        text[..index].trim_end()
    } else {
        text
    }
}

/// A bounds-checked reader over a byte slice.
struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(count).ok_or("length overflow")?;
        let bytes = self.data.get(self.pos..end).ok_or("truncated data")?;
        self.pos = end;
        Ok(bytes)
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn fixed(&mut self, count: usize) -> Result<u64, String> {
        let bytes = self.take(count)?;
        Ok(bytes
            .iter()
            .rev()
            .fold(0u64, |acc, byte| (acc << 8) | u64::from(*byte)))
    }

    fn varint(&mut self) -> Result<u64, String> {
        let mut result = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            result |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(result);
            }
        }
        Err("varint too long".into())
    }
}

fn varint_at(data: &[u8], pos: &mut usize) -> Result<u64, String> {
    let mut cursor = Cursor { data, pos: *pos };
    let value = cursor.varint()?;
    *pos = cursor.pos;
    Ok(value)
}

/// Decodes a raw Snappy block: a varint length, then literal and copy elements.
pub fn snappy_decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut cursor = Cursor::new(data);
    let expected = usize::try_from(cursor.varint()?).map_err(|_| "snappy length")?;
    if expected > 64 * 1024 * 1024 {
        return Err("snappy block too large".into());
    }
    let mut out = Vec::with_capacity(expected);
    while cursor.pos < data.len() {
        let tag = cursor.byte()?;
        match tag & 3 {
            0 => {
                let mut length = usize::from(tag >> 2) + 1;
                if length > 60 {
                    let extra = length - 60;
                    length =
                        usize::try_from(cursor.fixed(extra)?).map_err(|_| "snappy literal")? + 1;
                }
                out.extend_from_slice(cursor.take(length)?);
            }
            kind => {
                let (length, offset) = match kind {
                    1 => {
                        let length = usize::from((tag >> 2) & 7) + 4;
                        let offset = (usize::from(tag >> 5) << 8) | usize::from(cursor.byte()?);
                        (length, offset)
                    }
                    2 => (
                        usize::from(tag >> 2) + 1,
                        usize::try_from(cursor.fixed(2)?).map_err(|_| "snappy offset")?,
                    ),
                    _ => (
                        usize::from(tag >> 2) + 1,
                        usize::try_from(cursor.fixed(4)?).map_err(|_| "snappy offset")?,
                    ),
                };
                if offset == 0 || offset > out.len() {
                    return Err("snappy copy outside the output".into());
                }
                let start = out.len() - offset;
                for index in 0..length {
                    let byte = out[start + index];
                    out.push(byte);
                }
            }
        }
    }
    Ok(out)
}

/// Decodes one block: restart-point-compressed key/value entries.
fn block_entries(block: &[u8]) -> Result<Vec<BlockEntry>, String> {
    if block.len() < 4 {
        return Err("block too short".into());
    }
    let restarts = cursor_u32(block, block.len() - 4)? as usize;
    let end = block
        .len()
        .checked_sub(4 + 4 * restarts)
        .ok_or("bad restart count")?;
    let mut entries = Vec::new();
    let mut key: Vec<u8> = Vec::new();
    let mut pos = 0;
    while pos < end {
        let shared = varint_at(block, &mut pos)? as usize;
        let unshared = varint_at(block, &mut pos)? as usize;
        let value_len = varint_at(block, &mut pos)? as usize;
        let mut cursor = Cursor { data: block, pos };
        let delta = cursor.take(unshared)?;
        let value = cursor.take(value_len)?.to_vec();
        pos = cursor.pos;
        key.truncate(shared);
        key.extend_from_slice(delta);
        entries.push((key.clone(), value));
    }
    Ok(entries)
}

fn cursor_u32(data: &[u8], at: usize) -> Result<u32, String> {
    let bytes = data.get(at..at + 4).ok_or("truncated block")?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Reads a block that a table index or footer points at, checking its trailer byte.
fn read_block(raw: &[u8], offset: u64, size: u64) -> Result<Vec<u8>, String> {
    let offset = usize::try_from(offset).map_err(|_| "block offset")?;
    let size = usize::try_from(size).map_err(|_| "block size")?;
    let end = offset.checked_add(size).ok_or("block out of range")?;
    let block = raw.get(offset..end).ok_or("block out of range")?;
    let kind = *raw.get(end).ok_or("missing block trailer")?;
    match kind {
        0 => Ok(block.to_vec()),
        1 => snappy_decompress(block),
        other => Err(format!("unknown block compression {other}")),
    }
}

fn block_handle(data: &[u8], pos: &mut usize) -> Result<(u64, u64), String> {
    let offset = varint_at(data, pos)?;
    let size = varint_at(data, pos)?;
    Ok((offset, size))
}

/// All entries of a table file as (user key, sequence, value); deletions carry no value.
fn table_entries(raw: &[u8]) -> Result<Vec<Write>, String> {
    const FOOTER: usize = 48;
    let footer = raw
        .len()
        .checked_sub(FOOTER)
        .map(|start| &raw[start..])
        .ok_or("table too short")?;
    let mut pos = 0;
    let _metaindex = block_handle(footer, &mut pos)?;
    let (index_offset, index_size) = block_handle(footer, &mut pos)?;
    let index = block_entries(&read_block(raw, index_offset, index_size)?)?;
    let mut out = Vec::new();
    for (_, handle) in index {
        let mut handle_pos = 0;
        let (offset, size) = block_handle(&handle, &mut handle_pos)?;
        for (internal, value) in block_entries(&read_block(raw, offset, size)?)? {
            let split = internal.len().checked_sub(8).ok_or("short internal key")?;
            let trailer = cursor_u64(&internal, split)?;
            let sequence = trailer >> 8;
            let user = internal[..split].to_vec();
            let live = (trailer & 0xff) == 1;
            out.push((user, sequence, live.then_some(value)));
        }
    }
    Ok(out)
}

fn cursor_u64(data: &[u8], at: usize) -> Result<u64, String> {
    let bytes = data.get(at..at + 8).ok_or("truncated key")?;
    let mut buf = [0u8; 8];
    buf.copy_from_slice(bytes);
    Ok(u64::from_le_bytes(buf))
}

/// All writes in a write-ahead log as (user key, sequence, value); deletions carry no value.
fn log_entries(data: &[u8]) -> Result<Vec<Write>, String> {
    const BLOCK: usize = 32768;
    const HEADER: usize = 7;
    let mut out = Vec::new();
    let mut record = Vec::new();
    let mut pos = 0;
    while pos + HEADER <= data.len() {
        let left_in_block = BLOCK - pos % BLOCK;
        if left_in_block < HEADER {
            pos += left_in_block;
            continue;
        }
        let length = usize::from(u16::from_le_bytes([data[pos + 4], data[pos + 5]]));
        let kind = data[pos + 6];
        let payload = data
            .get(pos + HEADER..pos + HEADER + length)
            .ok_or("truncated log record")?;
        pos += HEADER + length;
        match kind {
            // FULL or FIRST starts a logical record; MIDDLE and LAST continue it.
            1 | 2 => {
                record.clear();
                record.extend_from_slice(payload);
            }
            3 | 4 => record.extend_from_slice(payload),
            _ => continue,
        }
        // FULL or LAST completes the logical record: one write batch.
        if kind == 1 || kind == 4 {
            out.extend(write_batch(&record)?);
            record.clear();
        }
    }
    Ok(out)
}

/// A write batch: sequence (8 bytes), count (4 bytes), then put or delete entries.
fn write_batch(record: &[u8]) -> Result<Vec<Write>, String> {
    if record.len() < 12 {
        return Err("short write batch".into());
    }
    let sequence = cursor_u64(record, 0)?;
    let count = cursor_u32(record, 8)?;
    let mut pos = 12;
    let mut out = Vec::new();
    for index in 0..count {
        let tag = *record.get(pos).ok_or("truncated batch")?;
        pos += 1;
        let key_len = varint_at(record, &mut pos)? as usize;
        let key = record
            .get(pos..pos + key_len)
            .ok_or("truncated batch key")?
            .to_vec();
        pos += key_len;
        let value = if tag == 1 {
            let value_len = varint_at(record, &mut pos)? as usize;
            let value = record
                .get(pos..pos + value_len)
                .ok_or("truncated batch value")?
                .to_vec();
            pos += value_len;
            Some(value)
        } else {
            None
        };
        out.push((key, sequence + u64::from(index), value));
    }
    Ok(out)
}

/// localStorage values start with an encoding byte: 0x00 is UTF-16LE, 0x01 is Latin-1.
fn decode_value(value: &[u8]) -> Option<String> {
    let (&encoding, body) = value.split_first()?;
    match encoding {
        0 => {
            let units: Vec<u16> = body
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
        1 => Some(body.iter().map(|&byte| char::from(byte)).collect()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snappy_copies_repeat_earlier_output() {
        // Literal "abc" (length 3), then a copy of 3 bytes from 3 back: "abcabc".
        let block = [6u8, 0x08, b'a', b'b', b'c', 0x0a, 3, 0];
        assert_eq!(snappy_decompress(&block).unwrap(), b"abcabc");
    }

    #[test]
    fn snappy_rejects_a_copy_before_the_output() {
        let block = [3u8, 0x0a, 9, 0];
        assert!(snappy_decompress(&block).is_err());
    }

    #[test]
    fn a_log_write_batch_yields_its_put_with_the_batch_sequence() {
        let mut batch = Vec::new();
        batch.extend_from_slice(&7u64.to_le_bytes());
        batch.extend_from_slice(&2u32.to_le_bytes());
        batch.extend_from_slice(&[1, 1, b'a', 1, b'1']);
        batch.extend_from_slice(&[0, 1, b'b']);
        let entries = write_batch(&batch).unwrap();
        assert_eq!(
            entries,
            vec![
                (b"a".to_vec(), 7, Some(b"1".to_vec())),
                (b"b".to_vec(), 8, None),
            ]
        );
    }

    #[test]
    fn favourites_and_watched_titles_come_from_the_app_values_newest_first() {
        let mut values = HashMap::new();
        values.insert(
            b"iptv_favourites".to_vec(),
            r#"["303283", 214626]"#.to_owned(),
        );
        values.insert(
            b"vod_progress".to_vec(),
            r#"{"e:807835":{"type":"episode","id":"807835","ext":"mp4","series_id":"15664","series_name":"One Piece","season":"1","episode":1,"pos":94.236,"dur":1477.035,"ts":100},"m:1":{"type":"movie","id":"1","name":"Filme","ext":"mkv","pos":1,"dur":2,"ts":200},"x:1":{"type":"live","id":"9","ts":300}}"#
                .to_owned(),
        );
        let store = store_from_values(&values);
        assert_eq!(store.favourites, vec!["303283", "214626"]);
        assert_eq!(
            store.watched,
            vec![
                Watched {
                    title: "Filme".into(),
                    id: "1".into(),
                    extension: Some("mkv".into()),
                    episode: None,
                    position: 1.,
                    duration: 2.,
                    watched_at: 200,
                    icon: None,
                },
                Watched {
                    title: "One Piece".into(),
                    id: "807835".into(),
                    extension: Some("mp4".into()),
                    episode: Some(SeriesEpisode {
                        series_id: "15664".into(),
                        season: 1,
                        number: 1,
                    }),
                    position: 94.236,
                    duration: 1477.035,
                    watched_at: 100,
                    icon: None,
                },
            ]
        );
    }

    #[test]
    fn an_episode_keeps_its_series_title_even_when_lg_iptv_stored_a_placeholder() {
        let stored = serde_json::json!({
            "type": "episode",
            "name": "T1:E1 · Black Clover (2017) S01 E01",
            "series_name": "T1:E1",
        });
        assert_eq!(
            episode_series_title(&stored).as_deref(),
            Some("Black Clover (2017)")
        );
        let named = serde_json::json!({
            "type": "episode",
            "name": "T1:E2 · One Piece [L] S01 E02",
            "series_name": "One Piece",
        });
        assert_eq!(episode_series_title(&named).as_deref(), Some("One Piece"));
        let bare = serde_json::json!({
            "type": "episode",
            "name": "Black Clover · Black Clover (2017) S01 E04",
        });
        assert_eq!(
            episode_series_title(&bare).as_deref(),
            Some("Black Clover (2017)")
        );
    }

    #[test]
    fn brasa_uses_series_cover_for_episode_without_icon() {
        let mut values = HashMap::new();
        values.insert(b"vod_progress".to_vec(), r#"{"e:8":{"type":"episode","id":"8","series_id":"31","series_name":"Series","season":1,"episode":2}}"#.into());
        values.insert(
            b"vod_covers_v1_xt:one".to_vec(),
            r#"{"s:31":"https://image.tmdb.org/t/p/w500/series.jpg?v=2","m:8":"/wrong.jpg"}"#
                .into(),
        );
        let store = store_from_values(&values);
        assert_eq!(
            crate::tmdb_images::key(store.watched[0].icon.as_ref().unwrap()),
            crate::tmdb_images::key("/series.jpg")
        );
        // A provider's own cover is the last resort, so it is kept too.
        values.insert(
            b"vod_covers_v1_xt:one".to_vec(),
            r#"{"s:31":"http://img.example/series.jpg"}"#.into(),
        );
        assert_eq!(
            store_from_values(&values).watched[0].icon.as_deref(),
            Some("http://img.example/series.jpg")
        );
        values.insert(b"vod_covers_v1_xt:two".to_vec(), "{}".into());
        assert!(store_from_values(&values).watched[0].icon.is_none());
    }

    #[test]
    fn the_native_app_files_win_over_the_web_storage_it_left_behind() {
        let root = std::env::temp_dir().join(format!("luma-native-iptv-{}", std::process::id()));
        let (app, data, web) = (root.join("lgiptv"), root.join("dados"), root.join("web"));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&web).unwrap();
        fs::write(data.join("iptv_favourites.json"), r#"["12",7]"#).unwrap();
        fs::write(data.join("iptv_favourites.tmp1"), "[").unwrap();
        fs::write(
            data.join("vod_progress.json"),
            r#"{"m:3":{"type":"movie","id":3,"name":"Filme","pos":5,"dur":10,"ts":9}}"#,
        )
        .unwrap();

        // Data without the native app installed (after going back to the web app) is ignored.
        let old = read_installed(&app, &data, &web).unwrap();
        assert!(old.favourites.is_empty() && old.watched.is_empty());

        fs::write(&app, "").unwrap();
        let store = read_installed(&app, &data, &web).unwrap();
        assert_eq!(store.favourites, ["12", "7"]);
        assert_eq!(store.watched[0].id, "3");

        // Nothing starred yet: no favourites, and no error.
        fs::remove_file(data.join("iptv_favourites.json")).unwrap();
        assert!(
            read_installed(&app, &data, &web)
                .unwrap()
                .favourites
                .is_empty()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn latin1_and_utf16_values_decode() {
        assert_eq!(decode_value(b"\x01caf\xe9").as_deref(), Some("café"));
        assert_eq!(decode_value(b"\x00h\x00i\x00").as_deref(), Some("hi"));
        assert_eq!(decode_value(b"\x02x"), None);
    }

    /// Reads a real localStorage copy when one is named: `LUMA_TEST_LOCAL_STORAGE=<folder>`.
    #[test]
    fn a_real_local_storage_folder_reads_when_configured() {
        let Ok(folder) = std::env::var("LUMA_TEST_LOCAL_STORAGE") else {
            return;
        };
        let store = read(Path::new(&folder)).expect("folder reads");
        assert!(!store.favourites.is_empty() || !store.watched.is_empty());
    }
}
