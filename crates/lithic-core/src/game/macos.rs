//! macOS disk-image builds: mount, copy the game app, and detach.
//!
//! The official release list only ships `.dmg` installers for newer builds
//! (for example `1.23.0-rc.1`), so those cannot be unpacked like the tarballs.

use std::{
  fs,
  path::{Path, PathBuf},
};

use tokio::process::Command;

use crate::error::{Error, IoContext, Result};

/// Extracts the game application bundle from a `.dmg` into `dest`.
pub async fn extract_dmg(archive: &Path, dest: &Path) -> Result<()> {
  fs::create_dir_all(dest).at(dest)?;
  let mount = dest.join(".dmg-mount");
  let _ = fs::remove_dir_all(&mount);
  fs::create_dir_all(&mount).at(&mount)?;

  let output = Command::new("hdiutil")
    .args([
      "attach",
      "-nobrowse",
      "-readonly",
      "-noverify",
      "-mountpoint",
    ])
    .arg(&mount)
    .arg(archive)
    .output()
    .await
    .map_err(|e| Error::invalid(format!("cannot run hdiutil: {e}")))?;
  if !output.status.success() {
    let message = String::from_utf8_lossy(&output.stderr);
    return Err(Error::invalid(format!(
      "could not mount {}: {}",
      archive.display(),
      message.trim()
    )));
  }

  let result = async {
    let app = fs::read_dir(&mount)
      .at(&mount)?
      .flatten()
      .map(|entry| entry.path())
      .find(|path| {
        path
          .extension()
          .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
          && path.is_dir()
      })
      .ok_or_else(|| {
        Error::invalid(format!(
          "{} does not contain a Vintage Story app",
          archive.display()
        ))
      })?;

    let name = app
      .file_name()
      .ok_or_else(|| Error::invalid("the app bundle has no file name"))?;
    let target = dest.join(name);
    let status = Command::new("ditto")
      .arg(&app)
      .arg(&target)
      .status()
      .await
      .map_err(|e| Error::invalid(format!("cannot copy the game app: {e}")))?;
    if !status.success() {
      return Err(Error::invalid(format!(
        "copying the game app exited with {status}"
      )));
    }
    Ok(())
  }
  .await;

  let _ = Command::new("hdiutil")
    .arg("detach")
    .arg("-force")
    .arg(&mount)
    .output()
    .await;
  let _ = fs::remove_dir_all(&mount);
  result
}

/// The executable inside a macOS `.app` bundle, if `dir` is one.
#[must_use]
pub fn app_executable(dir: &Path) -> Option<PathBuf> {
  if !dir
    .extension()
    .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
  {
    return None;
  }
  let contents = dir.join("Contents").join("MacOS");
  let entries = fs::read_dir(&contents).ok()?;
  let mut fallback = None;
  for entry in entries.flatten() {
    let path = entry.path();
    if !path.is_file() {
      continue;
    }
    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
    if name == "vintagestory" || name == "vintage story" {
      return Some(path);
    }
    if fallback.is_none() && name.starts_with("vintagestory") {
      fallback = Some(path);
    }
  }
  fallback
}

#[cfg(test)]
#[expect(
  clippy::unwrap_used,
  reason = "test setup and assertions intentionally fail on error"
)]
mod tests {
  use super::*;

  #[test]
  fn finds_executable_inside_an_app_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("Vintage Story.app");
    let binaries = app.join("Contents").join("MacOS");
    fs::create_dir_all(&binaries).unwrap();
    let exe = binaries.join("Vintagestory");
    fs::write(&exe, "").unwrap();
    assert_eq!(app_executable(&app), Some(exe));
  }
}
