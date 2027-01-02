use std::{collections::BTreeMap, path::PathBuf, result::Result as StdResult};

use comfy_table::Cell;
use lithic_core::{
  Error,
  Settings,
  fsutil,
  instance::InstanceSort,
  paths::expand_home,
};
use pound::FromArg;
use toml::Value;

use crate::{
  Ctx,
  args::{
    InstanceSortArg,
    SettingsCommand,
    TableCommand,
    TableName,
    TablePart,
  },
  style::{CellAttr, CellColor, TableStyle},
  ui::{Result, Ui, fail},
};

/// Settings that can be read and changed from the command line.
const KEYS: &[(&str, &str)] = &[
  (
    "mods.allow_prerelease",
    "offer -dev, -pre and -rc mod releases (true/false)",
  ),
  (
    "mods.index_max_age_hours",
    "hours before ModDB lists and browsing details are fetched again",
  ),
  ("mods.concurrency", "parallel downloads"),
  (
    "backups.enabled",
    "keep a copy of mods before replacing or removing them (true/false)",
  ),
  ("backups.dir", "where backups go"),
  ("backups.keep", "backups kept per mod"),
  ("game.install_dir", "where game versions are installed"),
  (
    "game.download_dir",
    "where `lithic game download` saves files",
  ),
  ("game.log_history", "launch logs per instance; 0 keeps all"),
  (
    "game.shader_cache",
    "give the game its own GL shader cache on Linux and BSD (true/false)",
  ),
  (
    "game.show_unstable",
    "include pre-release game versions (true/false)",
  ),
  ("gui.theme_mode", "system, light, dark or preset"),
  ("gui.theme_preset", "theme used when theme_mode is preset"),
  ("gui.initial_page", "page the GUI opens on"),
  (
    "gui.instance_sort",
    "recent, name, created, play-time or group",
  ),
  (
    "gui.console_font_size",
    "console text size, from 8 to 48 pixels",
  ),
  (
    "gui.console_max_kib",
    "log-view tail in KiB; 0 reads the whole file",
  ),
];

#[expect(
  clippy::print_stdout,
  reason = "a queried setting value is CLI output"
)]
pub fn run(ctx: &Ctx, cmd: SettingsCommand) -> Result {
  match cmd {
    SettingsCommand::Show => {
      let settings = ctx.lithic.settings()?;
      if ctx.ui.json {
        return Ui::print_json(&settings);
      }
      let mut table = ctx.ui.table();
      table.set_header(vec!["Key", "Value", "Meaning"]);
      for (key, meaning) in KEYS {
        table.add_row(vec![
          Cell::new(key),
          Cell::new(get(&settings, key)),
          Cell::new(meaning),
        ]);
      }
      Ui::print_table(&table);
      Ok(())
    },
    SettingsCommand::Get { key } => {
      check_key(&key)?;
      println!("{}", get(&ctx.lithic.settings()?, &key));
      Ok(())
    },
    SettingsCommand::Set { key, value } => {
      check_key(&key)?;
      fsutil::update_toml(&ctx.lithic.paths.settings_file(), |s| {
        set(s, &key, Some(&value)).map_err(Error::invalid)
      })?;
      ctx
        .ui
        .success(format!("{key} = {}", get(&ctx.lithic.settings()?, &key)));
      Ok(())
    },
    SettingsCommand::Unset { key } => {
      check_key(&key)?;
      fsutil::update_toml(&ctx.lithic.paths.settings_file(), |s| {
        set(s, &key, None).map_err(Error::invalid)
      })?;
      ctx.ui.success(format!(
        "{key} reset to {}",
        get(&ctx.lithic.settings()?, &key)
      ));
      Ok(())
    },
    SettingsCommand::Paths => {
      let p = &ctx.lithic.paths;
      let settings = ctx.lithic.settings()?;
      let rows = [
        ("Settings", p.settings_file()),
        ("Accounts", p.accounts_file()),
        ("Instances", p.instances_dir()),
        (
          "Game versions",
          settings
            .game
            .install_dir
            .map_or_else(|| p.game_dir(), expand_home),
        ),
        (
          "Backups",
          settings
            .backups
            .dir
            .map_or_else(|| p.backups_dir(), expand_home),
        ),
        ("Cache", p.cache.clone()),
        ("Shader cache", p.shader_cache_dir()),
      ];
      if ctx.ui.json {
        let map: BTreeMap<&str, &PathBuf> =
          rows.iter().map(|(k, v)| (*k, v)).collect();
        return Ui::print_json(&map);
      }
      let mut table = ctx.ui.table();
      for (k, v) in rows {
        table.add_row(vec![Cell::new(k), Cell::new(v.display())]);
      }
      Ui::print_table(&table);
      Ok(())
    },
    SettingsCommand::Table { command: cmd } => table(ctx, cmd),
  }
}

fn check_key(key: &str) -> Result {
  if KEYS.iter().any(|(k, _)| *k == key) {
    Ok(())
  } else {
    let known: Vec<&str> = KEYS.iter().map(|(k, _)| *k).collect();
    fail(format!(
      "unknown setting `{key}`; known settings: {}",
      known.join(", ")
    ))
  }
}

fn get(s: &Settings, key: &str) -> String {
  let path = |p: &Option<PathBuf>| {
    p.as_ref()
      .map(|p| p.display().to_string())
      .unwrap_or_default()
  };
  match key {
    "mods.allow_prerelease" => s.mods.allow_prerelease.to_string(),
    "mods.index_max_age_hours" => s.mods.index_max_age_hours.to_string(),
    "mods.concurrency" => s.mods.concurrency.to_string(),
    "backups.enabled" => s.backups.enabled.to_string(),
    "backups.dir" => path(&s.backups.dir),
    "backups.keep" => s.backups.keep.to_string(),
    "game.install_dir" => path(&s.game.install_dir),
    "game.download_dir" => path(&s.game.download_dir),
    "game.log_history" => s.game.log_history.to_string(),
    "game.shader_cache" => s.game.shader_cache.to_string(),
    "game.show_unstable" => s.game.show_unstable.to_string(),
    "gui.theme_mode" => s.gui.theme_mode.clone(),
    "gui.theme_preset" => s.gui.theme_preset.clone(),
    "gui.initial_page" => s.gui.initial_page.clone(),
    "gui.instance_sort" => {
      match s.gui.instance_sort {
        InstanceSort::Recent => "recent",
        InstanceSort::Name => "name",
        InstanceSort::Created => "created",
        InstanceSort::PlayTime => "play-time",
        InstanceSort::Group => "group",
      }
      .into()
    },
    "gui.console_font_size" => s.gui.console_font_size.to_string(),
    "gui.console_max_kib" => s.gui.console_max_kib.to_string(),
    _ => String::new(),
  }
}

/// Sets `key` from text, or back to its default when `value` is `None`.
fn set(
  s: &mut Settings,
  key: &str,
  value: Option<&str>,
) -> StdResult<(), String> {
  let d = Settings::default();
  let flag = |v: Option<&str>, default: bool| -> StdResult<bool, String> {
    match v.map(|v| v.trim().to_ascii_lowercase()) {
      None => Ok(default),
      Some(v) if ["true", "yes", "on", "1"].contains(&v.as_str()) => Ok(true),
      Some(v) if ["false", "no", "off", "0"].contains(&v.as_str()) => Ok(false),
      Some(v) => Err(format!("`{v}` is not true or false")),
    }
  };
  let number =
    |v: Option<&str>, default: u64, min: u64| -> StdResult<u64, String> {
      v.map_or(Ok(default), |v| {
        match v.trim().parse::<u64>() {
          Ok(n) if n >= min => Ok(n),
          _ => Err(format!("`{v}` must be a whole number of at least {min}")),
        }
      })
    };
  let dir = |v: Option<&str>| {
    v.filter(|v| !v.trim().is_empty())
      .map(|v| expand_home(v.trim()))
  };
  let text = |v: Option<&str>, default: &str| {
    v.map_or_else(|| default.to_string(), |v| v.trim().to_string())
  };

  match key {
    "mods.allow_prerelease" => {
      s.mods.allow_prerelease = flag(value, d.mods.allow_prerelease)?;
    },
    "mods.index_max_age_hours" => {
      let n = number(value, u64::from(d.mods.index_max_age_hours), 1)?;
      s.mods.index_max_age_hours =
        u32::try_from(n).map_err(|_| "too large".to_string())?;
    },
    "mods.concurrency" => {
      let n = number(value, d.mods.concurrency as u64, 1)?;
      s.mods.concurrency = usize::try_from(n.min(32)).unwrap_or(32);
    },
    "backups.enabled" => s.backups.enabled = flag(value, d.backups.enabled)?,
    "backups.dir" => s.backups.dir = dir(value),
    "backups.keep" => {
      let n = number(value, d.backups.keep as u64, 1)?;
      s.backups.keep = usize::try_from(n).unwrap_or(usize::MAX);
    },
    "game.install_dir" => s.game.install_dir = dir(value),
    "game.download_dir" => s.game.download_dir = dir(value),
    "game.log_history" => {
      let n = number(value, d.game.log_history as u64, 0)?;
      s.game.log_history =
        usize::try_from(n).map_err(|_| "too large".to_string())?;
    },
    "game.shader_cache" => {
      s.game.shader_cache = flag(value, d.game.shader_cache)?;
    },
    "game.show_unstable" => {
      s.game.show_unstable = flag(value, d.game.show_unstable)?;
    },
    "gui.theme_mode" => {
      let mode = text(value, &d.gui.theme_mode).to_ascii_lowercase();
      if !["system", "light", "dark", "preset"].contains(&mode.as_str()) {
        return Err(format!("`{mode}` is not system, light, dark or preset"));
      }
      s.gui.theme_mode = mode;
    },
    "gui.theme_preset" => s.gui.theme_preset = text(value, &d.gui.theme_preset),
    "gui.initial_page" => s.gui.initial_page = text(value, &d.gui.initial_page),
    "gui.instance_sort" => {
      s.gui.instance_sort = value
        .map(|v| {
          InstanceSortArg::from_arg(v.trim())
            .map_err(|e| e.msg)
            .map(InstanceSortArg::core)
        })
        .transpose()?
        .unwrap_or(d.gui.instance_sort);
    },
    "gui.console_font_size" => {
      let n = number(value, u64::from(d.gui.console_font_size), 8)?;
      if n > 48 {
        return Err("console font size must be between 8 and 48".into());
      }
      s.gui.console_font_size =
        u16::try_from(n).map_err(|_| "too large".to_string())?;
    },
    "gui.console_max_kib" => {
      let n = number(value, u64::from(d.gui.console_max_kib), 0)?;
      s.gui.console_max_kib =
        u32::try_from(n).map_err(|_| "too large".to_string())?;
    },
    _ => return Err(format!("unknown setting `{key}`")),
  }
  Ok(())
}

fn table(ctx: &Ctx, cmd: TableCommand) -> Result {
  match cmd {
    TableCommand::Show => {
      let settings = ctx.lithic.settings()?;
      if ctx.ui.json {
        return Ui::print_json(&settings.cli.table);
      }
      let columns = [
        (
          "list",
          ["name", "mod_id", "version", "state", "update", "filename"]
            .as_slice(),
        ),
        (
          "search",
          ["mod_id", "name", "author", "downloads", "summary"].as_slice(),
        ),
      ];
      let mut out = ctx.ui.table();
      out.set_header(vec!["Table", "Column", "Header", "Cells"]);
      for (name, cols) in columns {
        let style = TableStyle::load(&settings.cli.table, name);
        for col in cols {
          let describe = |part: &str| {
            let look = style.look(part, col);
            [look.color.map(CellColor::key), look.attr.map(CellAttr::key)]
              .into_iter()
              .flatten()
              .collect::<Vec<_>>()
              .join(" ")
          };
          out.add_row(vec![
            Cell::new(name),
            style.cell(col, col),
            Cell::new(describe("headers")),
            Cell::new(describe("cells")),
          ]);
        }
      }
      Ui::print_table(&out);
      Ok(())
    },
    TableCommand::Set {
      table,
      part,
      column,
      color,
      attribute,
    } => {
      if color.is_none() && attribute.is_none() {
        return fail("give --color, --attribute, or both");
      }
      ctx.lithic.update_settings(|s| {
        let section = section_mut(&mut s.cli.table, table, part);
        if let Some(c) = color {
          section
            .insert(format!("{column}.color"), Value::String(c.key().into()));
        }
        if let Some(a) = attribute {
          section.insert(
            format!("{column}.attribute"),
            Value::String(a.key().into()),
          );
        }
      })?;
      ctx.ui.success(format!(
        "updated the {} {} of {column}",
        table.key(),
        part.key()
      ));
      Ok(())
    },
    TableCommand::Reset { table } => {
      ctx.lithic.update_settings(|s| {
        match table {
          Some(t) => {
            s.cli.table.remove(t.key());
          },
          None => s.cli.table.clear(),
        }
      })?;
      ctx.ui.success("table colours reset");
      Ok(())
    },
  }
}

fn section_mut(
  root: &mut toml::Table,
  table: TableName,
  part: TablePart,
) -> &mut toml::Table {
  let t = root
    .entry(table.key())
    .or_insert_with(|| Value::Table(toml::Table::new()));
  let p = ensure_table(t)
    .entry(part.key())
    .or_insert_with(|| Value::Table(toml::Table::new()));
  ensure_table(p)
}

fn ensure_table(value: &mut Value) -> &mut toml::Table {
  match value {
    Value::Table(table) => table,
    value => {
      *value = Value::Table(toml::Table::new());
      ensure_table(value)
    },
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn bad_values_are_rejected() {
    let mut s = Settings::default();
    assert!(set(&mut s, "mods.concurrency", Some("0")).is_err());
    assert!(set(&mut s, "backups.enabled", Some("maybe")).is_err());
    assert!(set(&mut s, "gui.theme_mode", Some("neon")).is_err());
    let before = s.clone();
    for (key, value) in [
      ("gui.instance_sort", "unknown"),
      ("gui.console_font_size", "7"),
      ("gui.console_font_size", "49"),
      ("gui.console_max_kib", "4294967296"),
      ("game.log_history", "-1"),
    ] {
      assert!(set(&mut s, key, Some(value)).is_err(), "{key}={value}");
      assert_eq!(s, before, "rejected {key} must not change preferences");
    }
  }
}
