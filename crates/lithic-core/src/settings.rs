use std::{collections::BTreeSet, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::instance::InstanceSort;

/// Contents of `settings.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
  pub active_instance: Option<String>,
  pub mods:            ModSettings,
  pub backups:         BackupSettings,
  pub game:            GameSettings,
  pub gui:             GuiSettings,
  pub cli:             CliSettings,
  /// Keys this version does not know about. Kept so that editing settings
  /// with an older lithic does not drop what a newer one wrote.
  #[serde(flatten)]
  pub extra:           toml::Table,
}

impl Default for Settings {
  fn default() -> Self {
    Self {
      active_instance: None,
      mods:            ModSettings::default(),
      backups:         BackupSettings::default(),
      game:            GameSettings::default(),
      gui:             GuiSettings::default(),
      cli:             CliSettings::default(),
      extra:           toml::Table::new(),
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModSettings {
  /// Offer `-dev`, `-pre` and `-rc` mod releases when a stable one exists.
  pub allow_prerelease:    bool,
  /// How old cached `ModDB` lists and browsing details may get before refresh.
  pub index_max_age_hours: u32,
  /// Parallel downloads and API requests.
  pub concurrency:         usize,
}

impl Default for ModSettings {
  fn default() -> Self {
    Self {
      allow_prerelease:    false,
      index_max_age_hours: 6,
      concurrency:         6,
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupSettings {
  /// Copy a mod's old file aside before replacing or removing it.
  pub enabled: bool,
  /// Defaults to `<data>/backups`.
  pub dir:     Option<PathBuf>,
  /// Old files kept per mod.
  pub keep:    usize,
}

impl Default for BackupSettings {
  fn default() -> Self {
    Self {
      enabled: false,
      dir:     None,
      keep:    3,
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
  /// Where downloaded game builds are unpacked. Defaults to `<data>/game`.
  pub install_dir:   Option<PathBuf>,
  /// Where `lithic game download` saves archives. Defaults to the user's
  /// download directory.
  pub download_dir:  Option<PathBuf>,
  /// Launch logs kept per instance, including the current launch; zero keeps
  /// all.
  pub log_history:   usize,
  /// Give the GL driver a shader cache under lithic's cache directory.
  pub shader_cache:  bool,
  /// Include pre-release game versions in version menus and `game available`.
  pub show_unstable: bool,
}

impl Default for GameSettings {
  fn default() -> Self {
    Self {
      install_dir:   None,
      download_dir:  None,
      log_history:   10,
      shader_cache:  true,
      show_unstable: false,
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GuiSettings {
  /// `system`, `light`, `dark`, or `preset`.
  pub theme_mode:        String,
  pub theme_preset:      String,
  pub initial_page:      String,
  pub favorites:         BTreeSet<String>,
  pub instance_sort:     InstanceSort,
  pub console_font_size: u16,
  /// Maximum log-view tail in KiB; zero reads the whole file.
  pub console_max_kib:   u32,
}

impl Default for GuiSettings {
  fn default() -> Self {
    Self {
      theme_mode:        "system".to_string(),
      theme_preset:      String::new(),
      initial_page:      "instances".to_string(),
      favorites:         BTreeSet::new(),
      instance_sort:     InstanceSort::default(),
      console_font_size: 12,
      console_max_kib:   512,
    }
  }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CliSettings {
  /// Per-column table colours. Interpreted by the CLI only.
  pub table: toml::Table,
}

#[cfg(test)]
#[expect(
  clippy::unwrap_used,
  reason = "test setup and assertions intentionally fail on error"
)]
mod tests {
  use super::*;

  #[test]
  fn empty_file_gives_defaults() {
    let s: Settings = toml::from_str("").unwrap();
    assert_eq!(s, Settings::default());
  }

  #[test]
  fn unknown_keys_survive_a_round_trip() {
    let text = "future_flag = true\n[future_section]\nx = \
                1\n[mods]\nconcurrency = 2\nnew_mod_key = \"y\"\n";
    let s: Settings = toml::from_str(text).unwrap();
    assert_eq!(s.mods.concurrency, 2);
    let out = toml::to_string(&s).unwrap();
    let back: Settings = toml::from_str(&out).unwrap();
    assert_eq!(
      back.extra.get("future_flag"),
      Some(&toml::Value::Boolean(true))
    );
    assert!(back.extra.contains_key("future_section"));
  }
}
