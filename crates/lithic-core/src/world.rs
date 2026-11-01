//! Singleplayer worlds in an instance's `Saves` folder.
//!
//! A save is an `SQLite` database whose `gamedata` table holds a single
//! protobuf `SaveGame` record. The name, seed and playstyle shown for a world
//! are read from that record.

use std::{
  cmp::Reverse,
  ffi::OsStr,
  fs,
  io::{self, Read, Seek, SeekFrom},
  path::{Path, PathBuf},
  time::UNIX_EPOCH,
};

use rusqlite::{
  Connection,
  MAIN_DB,
  OpenFlags,
  TransactionBehavior,
  backup::NO_PROGRESS,
};
use tempfile::NamedTempFile;

use crate::{
  Lithic,
  error::{Error, IoContext, Kind, Result},
  fsutil::unique_name,
  instance::Instance,
};

pub const SAVE_EXTENSION: &str = "vcdbs";

/// Files `SQLite` may keep next to a save.
const SIDECARS: [&str; 3] = ["-journal", "-wal", "-shm"];

/// Longest field read into memory. Mod data, which can run to megabytes and
/// comes before the world name, is skipped over instead.
const MAX_TEXT: u64 = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct World {
  pub path:        PathBuf,
  /// File name in the saves folder, including the extension.
  pub file_name:   String,
  pub size:        u64,
  pub modified_ms: Option<i64>,
  /// `None` if the file is not a readable save.
  pub info:        Option<WorldInfo>,
}

impl World {
  /// The world's own name, or its file name if the save could not be read.
  #[must_use]
  pub fn display_name(&self) -> &str {
    self
      .info
      .as_ref()
      .map(|i| i.name.as_str())
      .filter(|n| !n.is_empty())
      .unwrap_or_else(|| {
        Path::new(&self.file_name)
          .file_stem()
          .and_then(OsStr::to_str)
          .unwrap_or(&self.file_name)
      })
  }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorldInfo {
  pub name:            String,
  pub seed:            Option<i32>,
  /// Playstyle code, such as `surviveandbuild` or `exploration`.
  pub playstyle:       Option<String>,
  pub world_type:      Option<String>,
  pub created_by:      Option<String>,
  pub created_version: Option<String>,
  pub saved_version:   Option<String>,
  pub played_seconds:  Option<u64>,
}

impl Lithic {
  /// Worlds in the instance's saves folder, most recently saved first.
  ///
  /// # Errors
  /// Returns an I/O error if the saves folder exists but cannot be listed.
  pub fn worlds(&self, instance: &Instance) -> Result<Vec<World>> {
    let dir = instance.saves_dir();
    if !dir.is_dir() {
      return Ok(Vec::new());
    }
    let mut worlds = Vec::new();
    for entry in fs::read_dir(&dir).at(&dir)? {
      let path = entry.at(&dir)?.path();
      if !is_save(&path) {
        continue;
      }
      let Ok(meta) = fs::metadata(&path) else {
        continue;
      };
      let info = match read_info(&path) {
        Ok(info) => Some(info),
        Err(e) => {
          tracing::debug!("cannot read {}: {e}", path.display());
          None
        },
      };
      worlds.push(World {
        file_name: path
          .file_name()
          .map(|n| n.to_string_lossy().into_owned())
          .unwrap_or_default(),
        size: meta.len(),
        modified_ms: meta
          .modified()
          .ok()
          .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
          .and_then(|d| i64::try_from(d.as_millis()).ok()),
        info,
        path,
      });
    }
    worlds.sort_by_key(|w| Reverse(w.modified_ms));
    Ok(worlds)
  }

  /// Copies a save file into the instance's saves folder, renaming it if the
  /// name is taken.
  ///
  /// # Errors
  /// Returns an error if `source` is not a Vintage Story save, or copying
  /// fails.
  pub fn import_world(
    &self,
    instance: &Instance,
    source: &Path,
  ) -> Result<PathBuf> {
    if !is_save(source) || !has_sqlite_header(source)? {
      return Err(Error::invalid(format!(
        "{} is not a Vintage Story save (.{SAVE_EXTENSION})",
        source.display()
      )));
    }
    let stem = source
      .file_stem()
      .map(|s| s.to_string_lossy().into_owned())
      .unwrap_or_default();
    copy_into_saves(instance, source, &stem)
  }

  /// Copies a world within the saves folder, under the first free name.
  ///
  /// # Errors
  /// Returns an error if the world does not exist or copying fails.
  pub fn duplicate_world(
    &self,
    instance: &Instance,
    file_name: &str,
  ) -> Result<PathBuf> {
    let source = world_path(instance, file_name)?;
    let stem = source
      .file_stem()
      .map(|s| s.to_string_lossy().into_owned())
      .unwrap_or_default();
    copy_into_saves(instance, &source, &stem)
  }

  /// Deletes a world and the files `SQLite` keeps next to it.
  ///
  /// # Errors
  /// Returns an error if the world does not exist or cannot be removed.
  pub fn delete_world(
    &self,
    instance: &Instance,
    file_name: &str,
  ) -> Result<()> {
    let path = world_path(instance, file_name)?;
    fs::remove_file(&path).at(&path)?;
    for suffix in SIDECARS {
      let mut sidecar = path.clone().into_os_string();
      sidecar.push(suffix);
      let sidecar = PathBuf::from(sidecar);
      if sidecar.is_file() {
        fs::remove_file(&sidecar).at(&sidecar)?;
      }
    }
    Ok(())
  }

  /// Updates the world's display name and seed in its save record.
  ///
  /// The rest of the protobuf record is retained byte-for-byte, including
  /// fields Lithic does not know about.
  ///
  /// # Errors
  /// Returns an error if the world is missing, corrupt, or cannot be written.
  pub fn update_world(
    &self,
    instance: &Instance,
    file_name: &str,
    name: &str,
    seed: i32,
  ) -> Result<()> {
    let path = world_path(instance, file_name)?;
    let corrupt = |e: rusqlite::Error| {
      Error::Corrupt {
        path:    path.clone(),
        message: e.to_string(),
      }
    };
    let mut conn =
      Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(corrupt)?;
    let tx = conn
      .transaction_with_behavior(TransactionBehavior::Immediate)
      .map_err(|e| Error::io(&path, io::Error::other(e)))?;
    let (row, data): (i64, Vec<u8>) = tx
      .query_row("SELECT rowid, data FROM gamedata LIMIT 1", [], |r| {
        Ok((r.get(0)?, r.get(1)?))
      })
      .map_err(corrupt)?;
    let replacement = rewrite_save_game(&data, name, seed)?;
    tx.execute(
      "UPDATE gamedata SET data = ?1 WHERE rowid = ?2",
      (&replacement, row),
    )
    .map_err(|e| Error::io(&path, io::Error::other(e)))?;
    tx.commit()
      .map_err(|e| Error::io(&path, io::Error::other(e)))?;
    Ok(())
  }
}

fn rewrite_save_game(data: &[u8], name: &str, seed: i32) -> Result<Vec<u8>> {
  let mut replacement = Vec::with_capacity(data.len());
  let mut end = 0;
  let mut found_name = false;
  let mut found_seed = false;
  for field in Fields::new(io::Cursor::new(data), 0) {
    let original = data.get(field.start..field.end).ok_or_else(|| {
      Error::invalid("world save has a truncated protobuf field")
    })?;
    match (field.number, &field.value) {
      (7, Value::Varint(_)) => {
        write_seed(seed, &mut replacement);
        found_seed = true;
      },
      (13, Value::Skipped | Value::Bytes(_)) => {
        write_name(name, &mut replacement)?;
        found_name = true;
      },
      _ => replacement.extend_from_slice(original),
    }
    end = field.end;
  }
  if end != data.len() {
    return Err(Error::invalid("world save has a malformed protobuf field"));
  }
  if !found_name {
    write_name(name, &mut replacement)?;
  }
  if !found_seed {
    write_seed(seed, &mut replacement);
  }
  Ok(replacement)
}

fn write_name(name: &str, out: &mut Vec<u8>) -> Result<()> {
  write_varint((13 << 3) | 2, out);
  write_varint(
    u64::try_from(name.len())
      .map_err(|_| Error::invalid("world name is too large"))?,
    out,
  );
  out.extend_from_slice(name.as_bytes());
  Ok(())
}

fn write_seed(seed: i32, out: &mut Vec<u8>) {
  write_varint(7 << 3, out);
  write_varint(u64::from_ne_bytes(i64::from(seed).to_ne_bytes()), out);
}

fn write_varint(mut value: u64, out: &mut Vec<u8>) {
  loop {
    let mut byte = (value & 0x7F) as u8;
    value >>= 7;
    if value != 0 {
      byte |= 0x80;
    }
    out.push(byte);
    if value == 0 {
      return;
    }
  }
}

fn is_save(path: &Path) -> bool {
  path.is_file()
    && path
      .extension()
      .is_some_and(|e| e.eq_ignore_ascii_case(SAVE_EXTENSION))
}

fn has_sqlite_header(path: &Path) -> Result<bool> {
  let mut header = [0; 16];
  let mut file = fs::File::open(path).at(path)?;
  Ok(file.read_exact(&mut header).is_ok() && &header == b"SQLite format 3\0")
}

/// Path of the save called `file_name`. Names containing a path separator are
/// rejected, so callers cannot reach outside the saves folder.
fn world_path(instance: &Instance, file_name: &str) -> Result<PathBuf> {
  let name = Path::new(file_name);
  let plain = name.file_name() == Some(name.as_os_str());
  let path = instance.saves_dir().join(name);
  if !plain || !is_save(&path) {
    return Err(Error::not_found(Kind::World, file_name));
  }
  let root = fs::canonicalize(instance.saves_dir()).at(instance.saves_dir())?;
  let resolved = fs::canonicalize(&path).at(&path)?;
  if resolved.parent() != Some(root.as_path()) {
    return Err(Error::not_found(Kind::World, file_name));
  }
  Ok(path)
}

fn copy_into_saves(
  instance: &Instance,
  source: &Path,
  stem: &str,
) -> Result<PathBuf> {
  let dir = instance.saves_dir();
  fs::create_dir_all(&dir).at(&dir)?;
  let file = |stem: &str| dir.join(format!("{stem}.{SAVE_EXTENSION}"));
  let target = file(&unique_name(stem, |s| file(s).exists()));
  let temporary = NamedTempFile::new_in(&dir).at(&dir)?;
  let connection =
    Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
      .map_err(|e| {
        Error::Corrupt {
          path:    source.to_path_buf(),
          message: e.to_string(),
        }
      })?;
  connection
    .backup(MAIN_DB, temporary.path(), NO_PROGRESS)
    .map_err(|e| Error::io(source, io::Error::other(e)))?;
  temporary.as_file().sync_all().at(temporary.path())?;
  temporary
    .persist_noclobber(&target)
    .map_err(|e| Error::io(&target, e.error))?;
  Ok(target)
}

fn read_info(path: &Path) -> Result<WorldInfo> {
  let corrupt = |e: rusqlite::Error| {
    Error::Corrupt {
      path:    path.to_path_buf(),
      message: e.to_string(),
    }
  };
  let conn = Connection::open_with_flags(
    immutable_uri(path),
    OpenFlags::SQLITE_OPEN_READ_ONLY
      | OpenFlags::SQLITE_OPEN_NO_MUTEX
      | OpenFlags::SQLITE_OPEN_URI,
  )
  .map_err(corrupt)?;
  let row: i64 = conn
    .query_row("SELECT rowid FROM gamedata LIMIT 1", [], |row| row.get(0))
    .map_err(corrupt)?;
  let record = conn
    .blob_open(MAIN_DB, c"gamedata", c"data", row, true)
    .map_err(corrupt)?;
  Ok(parse_save_game(record))
}

/// Builds a `file:` URI that opens `path` as immutable.
///
/// Some saves use WAL mode, and a plain read-only connection to one leaves
/// `-shm` and `-wal` files behind. An immutable connection takes no locks and
/// writes nothing, at the cost of missing changes the game has not yet
/// checkpointed.
fn immutable_uri(path: &Path) -> String {
  let mut uri = String::from("file:");
  if cfg!(windows) {
    uri.push('/');
  }
  for c in path.to_string_lossy().chars() {
    match c {
      '%' => uri.push_str("%25"),
      '?' => uri.push_str("%3f"),
      '#' => uri.push_str("%23"),
      '\\' if cfg!(windows) => uri.push('/'),
      c => uri.push(c),
    }
  }
  uri.push_str("?immutable=1");
  uri
}

/// Reads the top-level `SaveGame` fields the world list uses. Parsing stops at
/// the first truncated or malformed field.
fn parse_save_game(record: impl Read + Seek) -> WorldInfo {
  let text = |b: Vec<u8>| {
    Some(String::from_utf8_lossy(&b).into_owned()).filter(|s| !s.is_empty())
  };
  let mut info = WorldInfo::default();
  for field in Fields::new(record, MAX_TEXT) {
    match (field.number, field.value) {
      (7, Value::Varint(v)) => {
        // int32 is sign-extended to 64 bits on the wire.
        info.seed = i32::try_from(i64::from_ne_bytes(v.to_ne_bytes())).ok();
      },
      (13, Value::Bytes(b)) => info.name = text(b).unwrap_or_default(),
      (14, Value::Varint(v)) => info.played_seconds = Some(v),
      (18, Value::Bytes(b)) => info.created_version = text(b),
      (21, Value::Bytes(b)) => info.saved_version = text(b),
      (22, Value::Bytes(b)) => info.created_by = text(b),
      (29, Value::Bytes(b)) => info.playstyle = text(b),
      (30, Value::Bytes(b)) => info.world_type = text(b),
      _ => {},
    }
  }
  info
}

enum Value {
  Varint(u64),
  Bytes(Vec<u8>),
  Skipped,
}

struct Field {
  number: u64,
  value:  Value,
  start:  usize,
  end:    usize,
}

struct Fields<R> {
  reader:    R,
  max_bytes: u64,
  position:  usize,
}

impl<R: Read + Seek> Fields<R> {
  const fn new(reader: R, max_bytes: u64) -> Self {
    Self {
      reader,
      max_bytes,
      position: 0,
    }
  }

  fn bytes(&mut self) -> Option<Value> {
    let len = self.varint()?;
    if len > self.max_bytes {
      return self.skip(len);
    }
    let len = usize::try_from(len).ok()?;
    let mut bytes = vec![0; len];
    self.reader.read_exact(&mut bytes).ok()?;
    self.position = self.position.checked_add(len)?;
    Some(Value::Bytes(bytes))
  }

  fn varint(&mut self) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
      let mut byte = [0];
      self.reader.read_exact(&mut byte).ok()?;
      self.position = self.position.checked_add(1)?;
      if shift == 63 && byte[0] > 1 {
        return None;
      }
      value |= u64::from(byte[0] & 0x7F) << shift;
      if byte[0] & 0x80 == 0 {
        return Some(value);
      }
    }
    None
  }

  fn skip(&mut self, len: u64) -> Option<Value> {
    let len = i64::try_from(len).ok()?;
    let bytes = usize::try_from(len).ok()?;
    self.reader.seek(SeekFrom::Current(len)).ok()?;
    self.position = self.position.checked_add(bytes)?;
    Some(Value::Skipped)
  }
}

impl<R: Read + Seek> Iterator for Fields<R> {
  type Item = Field;

  fn next(&mut self) -> Option<Self::Item> {
    let start = self.position;
    let key = self.varint()?;
    if !(1..(1 << 29)).contains(&(key >> 3)) {
      return None;
    }
    let value = match key & 7 {
      0 => Value::Varint(self.varint()?),
      1 => self.skip(8)?,
      2 => self.bytes()?,
      5 => self.skip(4)?,
      _ => return None,
    };
    Some(Field {
      number: key >> 3,
      value,
      start,
      end: self.position,
    })
  }
}

#[cfg(test)]
#[expect(
  clippy::unwrap_used,
  reason = "test setup and assertions intentionally fail on error"
)]
mod tests {
  use std::io::Cursor;
  #[cfg(unix)] use std::os::unix::fs::symlink;

  use super::*;
  use crate::{Paths, instance::NewInstance};

  fn varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
      let byte = u8::try_from(v & 0x7F).unwrap();
      v >>= 7;
      if v == 0 {
        out.push(byte);
        return;
      }
      out.push(byte | 0x80);
    }
  }

  fn record(name: &str, seed: i32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut bytes = |field: u64, value: &[u8]| {
      varint((field << 3) | 2, &mut out);
      varint(u64::try_from(value.len()).unwrap(), &mut out);
      out.extend_from_slice(value);
    };
    bytes(11, &[1, 2, 3]);
    bytes(11, &[7; 10_000]);
    bytes(13, name.as_bytes());
    bytes(29, b"exploration");
    varint(7 << 3, &mut out);
    varint(u64::from_ne_bytes(i64::from(seed).to_ne_bytes()), &mut out);
    varint((25 << 3) | 5, &mut out);
    out.extend_from_slice(&24f32.to_le_bytes());
    varint(14 << 3, &mut out);
    varint(3600, &mut out);
    out
  }

  fn save(path: &Path, data: &[u8]) {
    let conn = Connection::open(path).unwrap();
    conn
      .execute_batch(
        "CREATE TABLE gamedata (savegameid integer PRIMARY KEY, data BLOB);",
      )
      .unwrap();
    conn
      .execute("INSERT INTO gamedata VALUES (1, ?1)", [data])
      .unwrap();
  }

  fn setup() -> (tempfile::TempDir, Lithic, Instance) {
    let d = tempfile::tempdir().unwrap();
    let l = Lithic::new(Paths::rooted(d.path())).unwrap();
    let i = l
      .create_instance(NewInstance {
        name: "worlds".into(),
        ..Default::default()
      })
      .unwrap();
    (d, l, i)
  }

  #[test]
  fn reading_a_wal_save_leaves_no_files_behind() {
    let (_d, l, i) = setup();
    fs::create_dir_all(i.saves_dir()).unwrap();
    let path = i.saves_dir().join("100% #1?.vcdbs");
    let conn = Connection::open(&path).unwrap();
    let mode: String = conn
      .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
      .unwrap();
    assert_eq!(mode, "wal");
    drop(conn);
    save(&path, &record("Walled", 3));

    let worlds = l.worlds(&i).unwrap();
    assert_eq!(worlds[0].display_name(), "Walled");
    let mut names: Vec<String> = fs::read_dir(i.saves_dir())
      .unwrap()
      .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
      .collect();
    names.sort();
    assert_eq!(names, ["100% #1?.vcdbs"]);
  }

  #[test]
  fn parses_known_fields_past_large_ones() {
    let info = parse_save_game(Cursor::new(record("Adventure #1", -42)));
    assert_eq!(info.name, "Adventure #1");
    assert_eq!(info.seed, Some(-42));
    assert_eq!(info.playstyle.as_deref(), Some("exploration"));
    assert_eq!(info.played_seconds, Some(3600));
  }

  #[test]
  fn truncated_record_keeps_earlier_fields() {
    let mut bytes = record("Cut", 7);
    bytes.extend_from_slice(&[0x9A, 0x01, 0xFF, 0x7F]);
    let info = parse_save_game(Cursor::new(bytes));
    assert_eq!(info.name, "Cut");
    assert_eq!(info.seed, Some(7));
  }

  #[test]
  fn lists_imports_duplicates_and_deletes() {
    let (d, l, i) = setup();
    assert!(l.worlds(&i).unwrap().is_empty());

    let outside = d.path().join("Valhalla.vcdbs");
    save(&outside, &record("Valhalla", 1));
    let imported = l.import_world(&i, &outside).unwrap();
    assert_eq!(imported, i.saves_dir().join("Valhalla.vcdbs"));
    fs::write(i.saves_dir().join("notes.txt"), "x").unwrap();

    let copy = l.duplicate_world(&i, "Valhalla.vcdbs").unwrap();
    assert_eq!(copy, i.saves_dir().join("Valhalla-2.vcdbs"));

    let worlds = l.worlds(&i).unwrap();
    assert_eq!(worlds.len(), 2);
    assert!(worlds.iter().all(|w| w.display_name() == "Valhalla"));

    fs::write(i.saves_dir().join("Valhalla-2.vcdbs-journal"), "j").unwrap();
    l.delete_world(&i, "Valhalla-2.vcdbs").unwrap();
    assert!(!copy.exists());
    assert!(!i.saves_dir().join("Valhalla-2.vcdbs-journal").exists());
    assert_eq!(l.worlds(&i).unwrap().len(), 1);
  }

  #[test]
  fn updates_name_and_seed_without_dropping_unknown_fields() {
    let (_d, l, i) = setup();
    fs::create_dir_all(i.saves_dir()).unwrap();
    let path = i.saves_dir().join("edit.vcdbs");
    save(&path, &record("Before", 1));

    l.update_world(&i, "edit.vcdbs", "After", -9).unwrap();
    let world = l.worlds(&i).unwrap().remove(0);
    let info = world.info.unwrap();
    assert_eq!(info.name, "After");
    assert_eq!(info.seed, Some(-9));
    assert_eq!(info.playstyle.as_deref(), Some("exploration"));
    let conn = Connection::open(path).unwrap();
    let stored: Vec<u8> = conn
      .query_row("SELECT data FROM gamedata", [], |r| r.get(0))
      .unwrap();
    assert_eq!(stored, record("After", -9));
  }

  #[test]
  fn malformed_records_are_not_overwritten() {
    let (_d, l, i) = setup();
    fs::create_dir_all(i.saves_dir()).unwrap();
    let malformed: &[&[u8]] =
      &[&[0x38], &[0x6A], &[0x6A, 2, b'X'], &[0x09], &[0x00], &[
        0x38, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 2,
      ]];
    for (index, suffix) in malformed.iter().enumerate() {
      let file_name = format!("malformed-{index}.vcdbs");
      let path = i.saves_dir().join(&file_name);
      let mut original = record("Original", 1);
      original.extend_from_slice(suffix);
      save(&path, &original);
      assert!(l.update_world(&i, &file_name, "Changed", 2).is_err());
      let conn = Connection::open(path).unwrap();
      let stored: Vec<u8> = conn
        .query_row("SELECT data FROM gamedata", [], |r| r.get(0))
        .unwrap();
      assert_eq!(stored, original, "case {index}");
    }
  }

  #[test]
  fn unreadable_save_falls_back_to_file_name() {
    let (_d, l, i) = setup();
    fs::create_dir_all(i.saves_dir()).unwrap();
    fs::write(i.saves_dir().join("broken.vcdbs"), "not sqlite").unwrap();
    let worlds = l.worlds(&i).unwrap();
    assert_eq!(worlds.len(), 1);
    assert!(worlds[0].info.is_none());
    assert_eq!(worlds[0].display_name(), "broken");
  }

  #[test]
  fn importing_a_wal_world_preserves_committed_changes() {
    let (d, l, i) = setup();
    let source = d.path().join("live.vcdbs");
    let conn = Connection::open(&source).unwrap();
    conn
      .execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")
      .unwrap();
    save(&source, &record("Initial", 1));
    let current = record("Latest", 9);
    conn
      .execute("UPDATE gamedata SET data = ?1", [&current])
      .unwrap();

    let imported = l.import_world(&i, &source).unwrap();
    let snapshot = Connection::open(imported).unwrap();
    let stored: Vec<u8> = snapshot
      .query_row("SELECT data FROM gamedata", [], |r| r.get(0))
      .unwrap();
    assert_eq!(stored, current);
  }

  #[cfg(unix)]
  #[test]
  fn symlinked_worlds_cannot_modify_external_saves() {
    let (d, l, i) = setup();
    let outside = d.path().join("outside.vcdbs");
    let original = record("External", 1);
    save(&outside, &original);
    fs::create_dir_all(i.saves_dir()).unwrap();
    let linked = i.saves_dir().join("linked.vcdbs");
    symlink(&outside, &linked).unwrap();
    assert!(l.update_world(&i, "linked.vcdbs", "Changed", 9).is_err());
    assert!(l.duplicate_world(&i, "linked.vcdbs").is_err());
    assert!(l.delete_world(&i, "linked.vcdbs").is_err());
    let conn = Connection::open(outside).unwrap();
    let stored: Vec<u8> = conn
      .query_row("SELECT data FROM gamedata", [], |r| r.get(0))
      .unwrap();
    assert_eq!(stored, original);
    assert!(linked.is_symlink());
  }

  #[test]
  fn refuses_paths_outside_saves_and_non_saves() {
    let (d, l, i) = setup();
    let outside = d.path().join("other.vcdbs");
    save(&outside, &record("Other", 1));
    assert!(l.delete_world(&i, "../../other.vcdbs").is_err());
    assert!(outside.exists());

    let fake = d.path().join("fake.vcdbs");
    fs::write(&fake, "plain text").unwrap();
    assert!(l.import_world(&i, &fake).is_err());
  }
}
