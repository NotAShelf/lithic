use std::{
  env,
  fs,
  io::ErrorKind,
  path::{Path, PathBuf},
};

use ini_edit::{
  editor::{EditOptions, Editor, SeparatorSpacing},
  parser::ParseOptions,
};
use lithic_core::fsutil;

use crate::{
  Ctx,
  ui::{Failure, Result, fail},
};

pub const TEMPLATE: &str = include_str!("../../lithic.desktop");

/// Installs a desktop entry for the current user and makes lithic the handler
/// for the `ModDB`'s one-click install links.
pub fn install(ctx: &Ctx) -> Result {
  if !cfg!(all(unix, not(target_os = "macos"))) {
    return fail("desktop entries are only used on Linux and BSD desktops");
  }
  let exe = env::current_exe().map_err(|e| Failure(e.to_string()))?;
  let program = window_binary(&exe)?;

  let applications =
    xdg_dir("XDG_DATA_HOME", ".local/share")?.join("applications");
  let path = applications.join("lithic.desktop");

  let config = xdg_dir("XDG_CONFIG_HOME", ".config")?.join("mimeapps.list");
  let contents = mimeapps(&config)?;
  let desktop = entry(&program)?;
  fsutil::write_atomic(&path, desktop.as_bytes())?;
  ctx.ui.success(format!("wrote {}", path.display()));
  fsutil::write_atomic(&config, contents.as_bytes())?;
  ctx
    .ui
    .success("install buttons on mods.vintagestory.at now open lithic");
  Ok(())
}

fn xdg_dir(variable: &str, fallback: &str) -> Result<PathBuf> {
  env::var_os(variable)
    .map(PathBuf::from)
    .filter(|path| path.is_absolute())
    .or_else(|| {
      env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|home| home.join(fallback))
    })
    .ok_or_else(|| Failure("cannot find your home directory".to_string()))
}

fn mimeapps(config: &Path) -> Result<String> {
  let current = match fs::read_to_string(config) {
    Ok(contents) => contents,
    Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
    Err(e) => return Err(Failure(e.to_string())),
  };
  let mut editor =
    Editor::new(&current, &ParseOptions::default(), &EditOptions {
      separator_spacing: SeparatorSpacing::Compact,
    })
    .map_err(|e| Failure(e.to_string()))?;
  editor
    .section_or_insert("Default Applications")
    .and_then(|mut section| {
      section.set("x-scheme-handler/vintagestorymodinstall", "lithic.desktop;")
    })
    .map_err(|e| Failure(e.to_string()))?;
  Ok(editor.finish())
}

/// The binary that opens the window. The standalone CLI cannot handle links,
/// so a `lithic` next to it is used instead.
fn window_binary(exe: &Path) -> Result<PathBuf> {
  let stem = exe
    .file_stem()
    .map(|s| s.to_string_lossy())
    .unwrap_or_default();
  if stem == "lithic" || stem.ends_with("gui") {
    return Ok(exe.to_path_buf());
  }
  let sibling = exe.with_file_name(if cfg!(windows) {
    "lithic.exe"
  } else {
    "lithic"
  });
  if sibling.is_file() {
    return Ok(sibling);
  }
  fail(format!(
    "{} cannot open the window; run `lithic desktop-entry` from the full \
     lithic binary",
    exe.display()
  ))
}

/// The template with `Exec` pointing at `program`, quoted as the desktop
/// entry specification requires.
fn entry(program: &Path) -> Result<String> {
  let path = program.to_str().ok_or_else(|| {
    Failure("the executable path is not valid UTF-8".to_string())
  })?;
  let mut quoted = String::from("\"");
  for c in path.chars() {
    match c {
      '\\' => quoted.push_str(r"\\\\"),
      '"' | '`' | '$' => {
        quoted.push_str(r"\\");
        quoted.push(c);
      },
      '%' => quoted.push_str("%%"),
      '\n' | '\r' | '\t' => quoted.extend(c.escape_default()),
      '=' => return fail("desktop executable paths cannot contain `=`"),
      c if c.is_control() => {
        return fail(
          "desktop executable paths cannot contain control characters",
        );
      },
      c => quoted.push(c),
    }
  }
  quoted.push('"');
  Ok(TEMPLATE.replace("Exec=lithic %u", &format!("Exec={quoted} %u")))
}

#[cfg(test)]
#[expect(
  clippy::unwrap_used,
  reason = "test setup and assertions intentionally fail on error"
)]
mod tests {
  use super::*;

  #[test]
  fn exec_paths_escape_desktop_syntax() {
    for (path, command) in [
      ("/usr/bin/lithic", r#""/usr/bin/lithic" %u"#),
      ("/opt/my apps/lithic", r#""/opt/my apps/lithic" %u"#),
      ("/opt/a;b&c/lithic", r#""/opt/a;b&c/lithic" %u"#),
      ("/opt/100%/lithic", r#""/opt/100%%/lithic" %u"#),
      ("/opt/a\\b/lithic", r#""/opt/a\\\\b/lithic" %u"#),
      ("/opt/a\"$`/lithic", r#""/opt/a\\"\\$\\`/lithic" %u"#),
      ("/opt/a\nb/lithic", r#""/opt/a\nb/lithic" %u"#),
    ] {
      let desktop = entry(Path::new(path)).unwrap();
      assert!(
        desktop
          .lines()
          .any(|line| line == format!("Exec={command}"))
      );
    }
    assert!(entry(Path::new("/opt/a=b/lithic")).is_err());
    assert!(entry(Path::new("/opt/a\u{1}b/lithic")).is_err());
  }

  #[test]
  fn mime_registration_preserves_other_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mimeapps.list");
    fs::write(
      &path,
      "[Default Applications]\ntext/plain=editor.desktop;\nx-scheme-handler/\
       vintagestorymodinstall=old.desktop;\n\n[Added \
       Associations]\ntext/plain=editor.desktop;\n",
    )
    .unwrap();
    let updated = mimeapps(&path).unwrap();
    assert!(updated.contains("text/plain=editor.desktop;"));
    assert!(updated.contains("[Added Associations]"));
    assert!(
      updated
        .contains("x-scheme-handler/vintagestorymodinstall=lithic.desktop;")
    );
    assert!(!updated.contains("old.desktop"));
  }
}
