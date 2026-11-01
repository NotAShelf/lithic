//! Mod configuration files stored below an instance's `data/ModConfig` folder.

use std::{
  fs,
  path::{Component, Path, PathBuf},
  time::UNIX_EPOCH,
};

use crate::{
  Lithic,
  error::{Error, IoContext, Kind, Result},
  fsutil,
  instance::Instance,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
  Json,
  Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModConfig {
  /// Path relative to the instance's `ModConfig` directory.
  pub path:        PathBuf,
  pub format:      Format,
  pub size:        u64,
  pub modified_ms: Option<i64>,
}

impl Lithic {
  /// Lists files below an instance's mod configuration directory.
  ///
  /// Files are returned in relative-path order. Symbolic links are excluded.
  ///
  /// # Errors
  /// Returns an I/O error if the configuration directory cannot be read.
  pub fn mod_configs(&self, instance: &Instance) -> Result<Vec<ModConfig>> {
    let root = instance.data_dir().join("ModConfig");
    if !root.is_dir() {
      return Ok(Vec::new());
    }
    let mut files = Vec::new();
    collect(&root, &root, &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
  }

  /// Reads a mod configuration file by its path relative to `ModConfig`.
  ///
  /// # Errors
  /// Returns an error if the file is missing, outside `ModConfig`, or
  /// unreadable.
  pub fn read_mod_config(
    &self,
    instance: &Instance,
    relative: &Path,
  ) -> Result<String> {
    let path = config_path(instance, relative)?;
    fs::read_to_string(&path).at(&path)
  }

  /// Atomically writes a mod configuration file by its path relative to
  /// `ModConfig`. JSON files are validated before they replace the original.
  ///
  /// # Errors
  /// Returns an error if the file is missing, outside `ModConfig`, invalid
  /// JSON, or cannot be written atomically.
  pub fn write_mod_config(
    &self,
    instance: &Instance,
    relative: &Path,
    contents: &str,
  ) -> Result<()> {
    let path = config_path(instance, relative)?;
    if is_json(relative) {
      serde_json::from_str::<serde_json::Value>(contents).map_err(|e| {
        Error::Corrupt {
          path:    path.clone(),
          message: e.to_string(),
        }
      })?;
    }
    fsutil::write_atomic(&path, contents.as_bytes())
  }
}

fn collect(root: &Path, dir: &Path, files: &mut Vec<ModConfig>) -> Result<()> {
  for entry in fs::read_dir(dir).at(dir)? {
    let path = entry.at(dir)?.path();
    let metadata = fs::symlink_metadata(&path).at(&path)?;
    if metadata.is_dir() {
      collect(root, &path, files)?;
      continue;
    }
    if !metadata.is_file() {
      continue;
    }
    let relative = path
      .strip_prefix(root)
      .map_err(|_| Error::invalid("mod configuration path escaped its folder"))?
      .to_path_buf();
    files.push(ModConfig {
      format:      if is_json(&relative) {
        Format::Json
      } else {
        Format::Text
      },
      path:        relative,
      size:        metadata.len(),
      modified_ms: metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|duration| i64::try_from(duration.as_millis()).ok()),
    });
  }
  Ok(())
}

fn config_path(instance: &Instance, relative: &Path) -> Result<PathBuf> {
  let valid = !relative.as_os_str().is_empty()
    && relative
      .components()
      .all(|component| matches!(component, Component::Normal(_)));
  let root = instance.data_dir().join("ModConfig");
  let path = root.join(relative);
  if !valid || !path.is_file() {
    return Err(Error::not_found(Kind::Mod, relative.display().to_string()));
  }
  let root = fs::canonicalize(&root).at(&root)?;
  let resolved = fs::canonicalize(&path).at(&path)?;
  if !resolved.starts_with(root) {
    return Err(Error::not_found(Kind::Mod, relative.display().to_string()));
  }
  Ok(resolved)
}

fn is_json(path: &Path) -> bool {
  path
    .extension()
    .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
}

#[expect(
  clippy::unwrap_used,
  reason = "test setup and assertions intentionally fail on error"
)]
#[cfg(test)]
mod tests {
  use std::fs;
  #[cfg(unix)] use std::os::unix::fs::symlink;

  use super::*;
  use crate::{Lithic, Paths, instance::NewInstance};

  #[test]
  fn lists_nested_configs_and_preserves_invalid_json() {
    let dir = tempfile::tempdir().unwrap();
    let lithic = Lithic::new(Paths::rooted(dir.path())).unwrap();
    let instance = lithic
      .create_instance(NewInstance {
        name: "configs".into(),
        ..Default::default()
      })
      .unwrap();
    let nested = instance.data_dir().join("ModConfig/nested");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("settings.json"), "{\"enabled\":true}").unwrap();
    fs::write(nested.join("options.ini"), "enabled=true\n").unwrap();

    let configs = lithic.mod_configs(&instance).unwrap();
    assert_eq!(configs.len(), 2);
    assert_eq!(
      lithic
        .read_mod_config(&instance, Path::new("nested/settings.json"))
        .unwrap(),
      "{\"enabled\":true}"
    );
    lithic
      .write_mod_config(
        &instance,
        Path::new("nested/settings.json"),
        "{\n  \"enabled\": false\n}\n",
      )
      .unwrap();
    assert!(
      lithic
        .read_mod_config(&instance, Path::new("nested/settings.json"))
        .unwrap()
        .contains("false")
    );
    let saved = lithic
      .read_mod_config(&instance, Path::new("nested/settings.json"))
      .unwrap();
    assert!(
      lithic
        .write_mod_config(
          &instance,
          Path::new("nested/settings.json"),
          "{ invalid",
        )
        .is_err()
    );
    assert_eq!(
      lithic
        .read_mod_config(&instance, Path::new("nested/settings.json"))
        .unwrap(),
      saved
    );
    assert!(
      lithic
        .read_mod_config(&instance, Path::new("../settings.json"))
        .is_err()
    );
  }
  #[cfg(unix)]
  #[test]
  fn refuses_symlinks_outside_mod_config() {
    let dir = tempfile::tempdir().unwrap();
    let lithic = Lithic::new(Paths::rooted(dir.path())).unwrap();
    let instance = lithic
      .create_instance(NewInstance {
        name: "configs".into(),
        ..Default::default()
      })
      .unwrap();
    let root = instance.data_dir().join("ModConfig");
    fs::create_dir_all(&root).unwrap();
    let outside = dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let external = outside.join("settings.ini");
    fs::write(&external, "original=true\n").unwrap();
    symlink(&external, root.join("file.ini")).unwrap();
    symlink(&outside, root.join("directory")).unwrap();

    assert!(lithic.mod_configs(&instance).unwrap().is_empty());
    for relative in ["file.ini", "directory/settings.ini"] {
      let relative = Path::new(relative);
      assert!(lithic.read_mod_config(&instance, relative).is_err());
      assert!(
        lithic
          .write_mod_config(&instance, relative, "changed")
          .is_err()
      );
    }
    assert_eq!(fs::read_to_string(&external).unwrap(), "original=true\n");
  }
}
