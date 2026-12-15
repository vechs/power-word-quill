use crate::{exists, invalid, StorageResult};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub fn directory(path: &Path) -> StorageResult<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    Ok(())
}

pub fn read_json(path: &Path) -> StorageResult<Value> {
    let input = match File::open(path) {
        Ok(input) => input,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Value::Null),
        Err(error) => return Err(error.into()),
    };
    Ok(serde_json::from_reader(input)?)
}

pub fn write_json(path: &Path, value: &Value) -> StorageResult<()> {
    let parent = path
        .parent()
        .ok_or_else(|| invalid("Storage path requires a parent directory."))?;
    directory(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(temporary.as_file_mut(), value)?;
    temporary.as_file_mut().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}

pub fn read_complete_lines(path: &Path) -> StorageResult<Vec<String>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let Some(end) = bytes.iter().rposition(|&byte| byte == b'\n') else {
        return Ok(Vec::new());
    };
    bytes[..end]
        .split(|&byte| byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| Ok(String::from_utf8(line.to_vec())?))
        .collect()
}

fn id_string(record: &Value, key: &str) -> Option<String> {
    Uuid::parse_str(record.get(key)?.as_str()?)
        .ok()
        .map(|id| id.to_string())
}

fn legacy_path(folder: &Path, session: Uuid) -> PathBuf {
    folder.join(format!("{}.jsonl", session.to_string().to_uppercase()))
}

pub fn package(folder: &Path, session: Uuid) -> PathBuf {
    folder.join(format!("{}.session", session.to_string().to_uppercase()))
}

pub fn prepare_package(folder: &Path, session: Uuid) -> StorageResult<PathBuf> {
    let destination = package(folder, session);
    directory(&destination)?;
    let original = legacy_path(folder, session);
    if exists(&original)? {
        let new_document = destination.join("transcript.jsonl");
        if exists(&new_document)? {
            return Err(invalid("The session already contains a transcript."));
        }
        fs::rename(original, new_document)?;
    }
    Ok(destination)
}

fn children(path: &Path) -> StorageResult<Vec<PathBuf>> {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    Ok(entries
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<_>>()?)
}

fn extension(path: &Path) -> &str {
    path.extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
}

pub fn list_packages(folder: &Path) -> StorageResult<Vec<PathBuf>> {
    Ok(children(folder)?
        .into_iter()
        .filter(|file| extension(file) == "session" && file.is_dir())
        .collect())
}

pub fn load(folder: &Path) -> StorageResult<Vec<Value>> {
    let mut lines = HashMap::<String, Value>::new();
    for item in children(folder)? {
        let transcript = match extension(&item) {
            "jsonl" if item.is_file() => item,
            "session" if item.is_dir() => item.join("transcript.jsonl"),
            _ => continue,
        };
        let file = match fs::read(&transcript) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        for bytes in file.split(|&byte| byte == b'\n') {
            let Ok(line) = serde_json::from_slice::<Value>(bytes) else {
                continue;
            };
            if let Some(id) = id_string(&line, "id") {
                lines.entry(id).or_insert(line);
            }
        }
    }
    for item in list_packages(folder)? {
        for bytes in read_complete_lines(&item.join("feed-journal.jsonl"))? {
            let entry: Value = serde_json::from_str(&bytes)?;
            let Some(id) = id_string(&entry, "lineID") else {
                continue;
            };
            if let Some(original) = entry.get("line").filter(|line| !line.is_null()) {
                lines.insert(id, original.clone());
            } else if entry["record"]["type"] == "correction" {
                let Some(line) = lines.get_mut(&id) else {
                    continue;
                };
                let correction = &entry["record"];
                if let Some(text) = correction.get("text").filter(|value| value.is_string()) {
                    if line["originalText"].is_null() {
                        line["originalText"] = line["text"].clone();
                    }
                    line["text"] = text.clone();
                } else if let Some(speaker) =
                    correction.get("speaker").filter(|value| value.is_string())
                {
                    line["speaker"] = speaker.clone();
                } else if let Some(actor) = correction.get("actor") {
                    line["actor"] = actor.clone();
                }
            }
        }
    }
    let mut ordered: Vec<Value> = lines.into_values().collect();
    ordered.sort_by(|first, second| {
        first["time"]
            .as_f64()
            .unwrap_or_default()
            .total_cmp(&second["time"].as_f64().unwrap_or_default())
            .then_with(|| first["id"].as_str().cmp(&second["id"].as_str()))
    });
    Ok(ordered)
}

pub fn move_session(folder: &Path, session: Uuid, to_bin: bool) -> StorageResult<()> {
    let bin = folder.join("Bin");
    if to_bin {
        directory(&bin)?;
    }
    let (source, target) = if to_bin {
        (folder, bin.as_path())
    } else {
        (bin.as_path(), folder)
    };
    let destination = package(target, session);
    let legacy = legacy_path(target, session);
    if exists(&destination)? || exists(&legacy)? {
        return Err(invalid(
            "A transcript with the same ID already exists at the destination.",
        ));
    }
    if exists(&package(source, session))? {
        fs::rename(prepare_package(source, session)?, destination)?;
    } else {
        fs::rename(legacy_path(source, session), legacy)?;
    }
    Ok(())
}

pub fn append_line(folder: &Path, session: Uuid, line: &Value) -> StorageResult<()> {
    let session_package = package(folder, session);
    let legacy = legacy_path(folder, session);
    let path = if exists(&session_package)? && !exists(&legacy)? {
        session_package.join("transcript.jsonl")
    } else {
        legacy
    };
    let mut bytes = serde_json::to_vec(line)?;
    bytes.push(b'\n');
    append(&path, &bytes, false)
}

pub fn append(path: &Path, bytes: &[u8], journal: bool) -> StorageResult<()> {
    let mut file = OpenOptions::new()
        .read(journal)
        .append(true)
        .create(true)
        .open(path)?;
    if journal {
        let end = file.seek(SeekFrom::End(0))?;
        if end > 0 {
            file.seek(SeekFrom::End(-1))?;
            let mut last = [0_u8; 1];
            file.read_exact(&mut last)?;
            if last[0] != b'\n' {
                let existing = fs::read(path)?;
                let boundary = existing
                    .iter()
                    .rposition(|&byte| byte == b'\n')
                    .map_or(0, |offset| offset + 1);
                file.set_len(boundary as u64)?;
            }
        }
    }
    file.write_all(bytes)?;
    Ok(())
}
