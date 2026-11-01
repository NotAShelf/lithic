//! Instances: a game version, a data directory the game runs against, and the
//! mods inside it.
//!
//! Layout of `<data>/instances/<id>/`:
//!
//! ```text
//! instance.toml     settings, see [`Instance`]
//! data/             passed to the game as --dataPath (unless data_dir is set)
//! data/Mods/        mods the game loads
//! disabled-mods/    mods switched off in lithic
//! mods.json         what lithic installed, pins; see crate::mods::lock
//! logs/             output of each launch
//! ```

use std::{
  cmp::Ordering,
  collections::BTreeMap,
  fs,
  io::ErrorKind,
  path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
  Lithic,
  error::{Error, IoContext, Kind, Result},
  fsutil::{self, now_ms},
  pack::CONFIG_DIRS,
  paths::expand_home,
};

pub const INSTANCE_FILE: &str = "instance.toml";

#[derive(
  Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum InstanceSort {
  #[default]
  Recent,
  Name,
  Created,
  PlayTime,
  Group,
}

impl InstanceSort {
  #[must_use]
  pub fn compare(self, a: &Instance, b: &Instance) -> Ordering {
    let folded = |a: &str, b: &str| {
      a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
    };
    let primary = match self {
      Self::Recent => b.stats.last_played_at.cmp(&a.stats.last_played_at),
      Self::Name => Ordering::Equal,
      Self::Created => b.stats.created_at.cmp(&a.stats.created_at),
      Self::PlayTime => b.stats.play_time_ms.cmp(&a.stats.play_time_ms),
      Self::Group => folded(&a.group, &b.group),
    };
    primary
      .then_with(|| folded(&a.name, &b.name))
      .then_with(|| a.id.cmp(&b.id))
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instance {
  /// Directory name under `instances/`. Not stored in the file.
  #[serde(skip)]
  pub id:  String,
  /// The instance directory. Not stored in the file.
  #[serde(skip)]
  pub dir: PathBuf,

  pub name:         String,
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub group:        String,
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub notes:        String,
  /// Game version this instance plays, such as `1.21.5`. Mods are chosen to
  /// match it and it selects the game build used for launching.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub game_version: Option<String>,
  /// A data directory outside the instance, for example the stock launcher's
  /// `VintagestoryData`. Lithic never deletes it.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub data_dir:     Option<PathBuf>,
  /// An extra mod folder outside the data directory, passed to the game with
  /// `--addModPath`. When set, lithic manages mods there instead of in
  /// `<data>/Mods`.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub mods_dir:     Option<PathBuf>,
  /// Account uid to launch with. Falls back to the active account.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub account:      Option<String>,
  #[serde(default)]
  pub launch:       LaunchOptions,
  #[serde(default)]
  pub stats:        Stats,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LaunchOptions {
  /// Extra arguments for the game, one per entry.
  pub args:       Vec<String>,
  pub env:        BTreeMap<String, String>,
  /// Program the game is started through, such as `gamemoderun` or
  /// `prime-run`, with its own arguments.
  pub wrapper:    Vec<String>,
  pub pre_launch: Vec<String>,
  pub post_exit:  Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
  pub created_at:     i64,
  pub last_played_at: Option<i64>,
  pub play_time_ms:   i64,
}

impl Instance {
  #[must_use]
  pub fn data_dir(&self) -> PathBuf {
    self
      .data_dir
      .clone()
      .unwrap_or_else(|| self.dir.join("data"))
  }

  /// Where the game looks for this instance's mods and where lithic installs
  /// them.
  #[must_use]
  pub fn mods_dir(&self) -> PathBuf {
    self
      .mods_dir
      .clone()
      .unwrap_or_else(|| self.data_dir().join("Mods"))
  }

  #[must_use]
  pub fn disabled_mods_dir(&self) -> PathBuf {
    self.dir.join("disabled-mods")
  }

  #[must_use]
  pub fn lock_file(&self) -> PathBuf {
    self.dir.join("mods.json")
  }

  #[must_use]
  pub fn logs_dir(&self) -> PathBuf {
    self.dir.join("logs")
  }

  /// Log directory the game itself writes to.
  #[must_use]
  pub fn game_logs_dir(&self) -> PathBuf {
    self.data_dir().join("Logs")
  }

  /// Where the game keeps singleplayer worlds.
  #[must_use]
  pub fn saves_dir(&self) -> PathBuf {
    self.data_dir().join("Saves")
  }

  #[must_use]
  pub const fn has_external_data(&self) -> bool {
    self.data_dir.is_some()
  }

  fn file(&self) -> PathBuf {
    self.dir.join(INSTANCE_FILE)
  }
}

#[derive(Debug, Clone, Copy)]
#[expect(
  clippy::struct_excessive_bools,
  reason = "independent datasets selected for copying"
)]
pub struct CloneOptions {
  pub mods:          bool,
  pub game_settings: bool,
  pub mod_config:    bool,
  pub saves:         bool,
  pub other_data:    bool,
}

impl Default for CloneOptions {
  fn default() -> Self {
    Self {
      mods:          true,
      game_settings: true,
      mod_config:    true,
      saves:         false,
      other_data:    true,
    }
  }
}

#[derive(Debug, Clone, Default)]
pub struct NewInstance {
  pub name:         String,
  pub group:        String,
  pub notes:        String,
  /// Derived from the name when not given.
  pub id:           Option<String>,
  pub game_version: Option<String>,
  pub data_dir:     Option<PathBuf>,
  pub mods_dir:     Option<PathBuf>,
}

/// Result of scanning the instances directory. Instances whose file cannot be
/// read are reported instead of hidden.
#[derive(Debug, Default)]
pub struct Listing {
  pub instances: Vec<Instance>,
  pub broken:    Vec<(String, Error)>,
}

impl Lithic {
  /// # Errors
  /// Returns an error if the instances directory or one of its entries cannot
  /// be read.
  pub fn list_instances(&self) -> Result<Listing> {
    let root = self.paths.instances_dir();
    let mut listing = Listing::default();
    let entries = match fs::read_dir(&root) {
      Ok(entries) => entries,
      Err(e) if e.kind() == ErrorKind::NotFound => return Ok(listing),
      Err(e) => return Err(Error::io(&root, e)),
    };
    for entry in entries {
      let entry = entry.at(&root)?;
      let dir = entry.path();
      if !dir.join(INSTANCE_FILE).is_file() {
        continue;
      }
      let id = entry.file_name().to_string_lossy().into_owned();
      match load(&id, &dir) {
        Ok(instance) => listing.instances.push(instance),
        Err(e) => listing.broken.push((id, e)),
      }
    }
    listing
      .instances
      .sort_unstable_by(|a, b| InstanceSort::Recent.compare(a, b));
    Ok(listing)
  }

  /// # Errors
  /// Returns an error if the id is invalid, the instance is missing, or its
  /// file cannot be read or parsed.
  pub fn instance(&self, id: &str) -> Result<Instance> {
    let dir = self.paths.instance_dir(id);
    if !valid_id(id) || !dir.join(INSTANCE_FILE).is_file() {
      return Err(Error::not_found(Kind::Instance, id));
    }
    load(id, &dir)
  }

  /// The instance named by `id`, or the active one when `id` is `None`.
  ///
  /// # Errors
  /// Returns an error if no instance is selected, settings cannot be read, or
  /// the selected instance cannot be loaded.
  pub fn resolve_instance(&self, id: Option<&str>) -> Result<Instance> {
    if let Some(id) = id {
      return self.instance(id);
    }
    self.settings()?.active_instance.map_or_else(
      || {
        Err(Error::invalid(
          "no instance selected; pass one explicitly or select one first",
        ))
      },
      |active| self.instance(&active),
    )
  }

  /// # Errors
  /// Returns an error if settings or the active instance's file cannot be read
  /// or parsed.
  pub fn active_instance(&self) -> Result<Option<Instance>> {
    let Some(id) = self.settings()?.active_instance else {
      return Ok(None);
    };
    match self.instance(&id) {
      Ok(instance) => Ok(Some(instance)),
      Err(Error::NotFound { .. }) => Ok(None),
      Err(e) => Err(e),
    }
  }

  /// # Errors
  /// Returns an error if the given instance cannot be loaded or settings cannot
  /// be saved.
  pub fn set_active_instance(&self, id: Option<&str>) -> Result<()> {
    if let Some(id) = id {
      self.instance(id)?;
    }
    self.update_settings(|s| s.active_instance = id.map(ToString::to_string))
  }

  /// # Errors
  /// Returns an error for an empty name, an invalid or occupied id, shared data
  /// directories, or a failure to create and save the instance.
  pub fn create_instance(&self, new: NewInstance) -> Result<Instance> {
    let name = new.name.trim().to_string();
    if name.is_empty() {
      return Err(Error::invalid("an instance needs a name"));
    }
    let root = self.paths.instances_dir();
    fs::create_dir_all(&root).at(&root)?;
    let _lock = fsutil::FileLock::acquire(&root.join(INSTANCE_FILE))?;

    let id = if let Some(id) = new.id {
      if !valid_id(&id) {
        return Err(Error::invalid(format!(
          "`{id}` is not a valid instance id; use lowercase letters, digits \
           and dashes"
        )));
      }
      if root.join(&id).exists() {
        return Err(Error::AlreadyExists {
          kind: Kind::Instance,
          id,
        });
      }
      id
    } else {
      available_id(&root, &name)
    };

    let data_dir = new.data_dir.map(expand_home);
    let mods_dir = new.mods_dir.map(expand_home);
    if let Some(dir) = &data_dir {
      self.ensure_data_dir_unshared(dir, None)?;
    }

    let dir = root.join(&id);
    let instance = Instance {
      id,
      dir: dir.clone(),
      name,
      group: new.group.trim().to_string(),
      notes: new.notes,
      game_version: new.game_version.filter(|v| !v.trim().is_empty()),
      data_dir,
      mods_dir,
      account: None,
      launch: LaunchOptions::default(),
      stats: Stats {
        created_at: now_ms(),
        ..Stats::default()
      },
    };

    fs::create_dir(&dir).at(&dir)?;
    let result = (|| {
      let mods = instance.mods_dir();
      fs::create_dir_all(&mods).at(&mods)?;
      fsutil::write_toml(&instance.file(), &instance)
    })();
    if let Err(e) = result {
      let _ = fsutil::remove_path(&dir);
      return Err(e);
    }
    Ok(instance)
  }

  /// Applies `f` to the instance as it is on disk right now.
  ///
  /// # Errors
  /// Returns errors from loading or locking the instance, from `f`, from an
  /// empty name or shared data directory, or from saving the updated file.
  pub fn update_instance<R>(
    &self,
    id: &str,
    f: impl FnOnce(&mut Instance) -> Result<R>,
  ) -> Result<R> {
    let current = self.instance(id)?;
    let _lock = fsutil::FileLock::acquire(&current.file())?;
    let mut instance = load(id, &current.dir)?;
    let before = instance.clone();
    let out = f(&mut instance)?;

    instance.name = instance.name.trim().to_string();
    if instance.name.is_empty() {
      return Err(Error::invalid("an instance needs a name"));
    }
    instance.game_version = instance
      .game_version
      .take()
      .filter(|v| !v.trim().is_empty());
    if instance.data_dir != before.data_dir
      && let Some(dir) = &instance.data_dir
    {
      self.ensure_data_dir_unshared(dir, Some(id))?;
    }
    instance.id = before.id;
    instance.dir = before.dir;
    fsutil::write_toml(&instance.file(), &instance)?;
    Ok(out)
  }

  /// Copies selected instance data into an independent data directory.
  /// Logs, caches and backups are never copied.
  ///
  /// # Errors
  /// Returns an error if the source cannot be loaded, the destination cannot
  /// be created, or its files and settings cannot be copied.
  pub fn clone_instance(
    &self,
    id: &str,
    name: &str,
    options: &CloneOptions,
  ) -> Result<Instance> {
    let source = self.instance(id)?;
    let mut copy = self.create_instance(NewInstance {
      name: name.to_string(),
      game_version: source.game_version.clone(),
      group: source.group.clone(),
      notes: source.notes.clone(),
      ..NewInstance::default()
    })?;

    let result = (|| {
      let skip = |rel: &Path| {
        let first = rel.components().next();
        let first = first.as_ref().map(|c| c.as_os_str().to_string_lossy());
        match first.as_deref() {
          Some("Logs" | "Cache" | "Backups" | "Mods") => true,
          Some("Saves") => !options.saves,
          Some(name) if CONFIG_DIRS.contains(&name) => !options.mod_config,
          Some(name)
            if ["clientsettings.", "serverconfig.", "servermagicnumbers."]
              .iter()
              .any(|prefix| name.starts_with(prefix)) =>
          {
            !options.game_settings
          },
          _ => !options.other_data,
        }
      };
      let from = source.data_dir();
      if from.is_dir() {
        fsutil::copy_dir(&from, &copy.data_dir(), &skip)?;
      }
      let mods = source.mods_dir();
      if options.mods && mods.is_dir() {
        fsutil::copy_dir(&mods, &copy.mods_dir(), &|_| false)?;
      }
      let disabled = source.disabled_mods_dir();
      if options.mods && disabled.is_dir() {
        fsutil::copy_dir(&disabled, &copy.disabled_mods_dir(), &|_| false)?;
      }
      if options.mods && source.lock_file().is_file() {
        fs::copy(source.lock_file(), copy.lock_file())
          .at(source.lock_file())?;
      }
      self.update_instance(&copy.id, |c| {
        c.account.clone_from(&source.account);
        c.launch.clone_from(&source.launch);
        Ok(())
      })
    })();
    if let Err(e) = result {
      let _ = fsutil::remove_path(&copy.dir);
      return Err(e);
    }
    copy = self.instance(&copy.id)?;
    Ok(copy)
  }

  /// Deletes an instance directory. A `data_dir` or `mods_dir` outside the
  /// instance is left alone.
  ///
  /// # Errors
  /// Returns an error if the instance cannot be loaded or removed, or settings
  /// cannot be updated after deletion.
  pub fn delete_instance(&self, id: &str) -> Result<()> {
    let instance = self.instance(id)?;
    fsutil::remove_path(&instance.dir)?;
    self.update_settings(|s| {
      if s.active_instance.as_deref() == Some(id) {
        s.active_instance = None;
      }
    })
  }

  /// Adds elapsed play time and stamps the last-played time.
  ///
  /// # Errors
  /// Returns an error if the instance cannot be loaded, locked, or saved.
  pub fn record_play_session(
    &self,
    id: &str,
    started_ms: i64,
    ended_ms: i64,
  ) -> Result<()> {
    self.update_instance(id, |i| {
      i.stats.last_played_at = Some(ended_ms.max(started_ms));
      i.stats.play_time_ms = i
        .stats
        .play_time_ms
        .saturating_add(ended_ms.saturating_sub(started_ms).max(0));
      Ok(())
    })
  }

  fn ensure_data_dir_unshared(
    &self,
    dir: &Path,
    except: Option<&str>,
  ) -> Result<()> {
    let wanted = normalize(dir);
    for other in self.list_instances()?.instances {
      if Some(other.id.as_str()) == except {
        continue;
      }
      if normalize(&other.data_dir()) == wanted {
        return Err(Error::InUse {
          what:  dir.display().to_string(),
          users: vec![other.name],
        });
      }
    }
    Ok(())
  }
}

fn load(id: &str, dir: &Path) -> Result<Instance> {
  let file = dir.join(INSTANCE_FILE);
  let mut instance: Instance = fsutil::read_toml(&file)?
    .ok_or_else(|| Error::not_found(Kind::Instance, id))?;
  instance.id = id.to_string();
  instance.dir = dir.to_path_buf();
  Ok(instance)
}

#[must_use]
pub fn valid_id(id: &str) -> bool {
  !id.is_empty()
    && id.len() <= 64
    && id.chars().all(|c| {
      c.is_ascii_lowercase()
        || c.is_ascii_digit()
        || c == '-'
        || c == '_'
        || c == '.'
    })
    && !id.starts_with('.')
}

fn available_id(root: &Path, name: &str) -> String {
  let mut base = fsutil::slugify(name);
  if base.is_empty() {
    base.push_str("instance");
  }
  base.truncate(64);
  if !root.join(&base).exists() {
    return base;
  }
  (2..=u64::MAX)
    .map(|n| {
      let suffix = format!("-{n}");
      format!("{}{}", &base[..base.len().min(64 - suffix.len())], suffix)
    })
    .find(|id| !root.join(id).exists())
    .unwrap_or(base)
}

fn normalize(path: &Path) -> PathBuf {
  fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
#[expect(
  clippy::unwrap_used,
  reason = "test setup and assertions intentionally fail on error"
)]
mod tests {
  use super::*;
  use crate::Paths;

  fn lithic() -> (tempfile::TempDir, Lithic) {
    let dir = tempfile::tempdir().unwrap();
    let lithic = Lithic::new(Paths::rooted(dir.path())).unwrap();
    (dir, lithic)
  }

  #[test]
  fn create_derives_unique_ids() {
    let (_d, l) = lithic();
    let a = l
      .create_instance(NewInstance {
        name: "My Pack".into(),
        ..Default::default()
      })
      .unwrap();
    let b = l
      .create_instance(NewInstance {
        name: "My Pack".into(),
        ..Default::default()
      })
      .unwrap();
    assert_eq!(a.id, "my-pack");
    assert_eq!(b.id, "my-pack-2");
    assert!(a.mods_dir().is_dir());
    assert_eq!(l.list_instances().unwrap().instances.len(), 2);
  }

  #[test]
  fn long_names_produce_loadable_unique_instances() {
    let (_dir, lithic) = lithic();
    let name = "a".repeat(100);
    let first = lithic
      .create_instance(NewInstance {
        name: name.clone(),
        ..Default::default()
      })
      .unwrap();
    let second = lithic
      .create_instance(NewInstance {
        name: name.clone(),
        ..Default::default()
      })
      .unwrap();

    assert_eq!(first.id, "a".repeat(64));
    assert_eq!(second.id, format!("{}-2", "a".repeat(62)));
    assert_eq!(lithic.instance(&first.id).unwrap().name, name);
    assert_eq!(lithic.instance(&second.id).unwrap().name, name);
  }

  #[test]
  fn instance_ordering_uses_the_selected_statistic() {
    let (_dir, lithic) = lithic();
    let mut instances: Vec<Instance> = ["Zulu", "alpha", "Beta"]
      .into_iter()
      .map(|name| {
        lithic
          .create_instance(NewInstance {
            name: name.into(),
            ..Default::default()
          })
          .unwrap()
      })
      .collect();
    for (instance, (group, created, played, recent)) in
      instances.iter_mut().zip([
        ("B", 30, 10, Some(5)),
        ("A", 10, 30, None),
        ("A", 20, 20, Some(10)),
      ])
    {
      instance.group = group.into();
      instance.stats.created_at = created;
      instance.stats.play_time_ms = played;
      instance.stats.last_played_at = recent;
    }
    for (sort, expected) in [
      (InstanceSort::Recent, ["Beta", "Zulu", "alpha"]),
      (InstanceSort::Name, ["alpha", "Beta", "Zulu"]),
      (InstanceSort::Created, ["Zulu", "Beta", "alpha"]),
      (InstanceSort::PlayTime, ["alpha", "Beta", "Zulu"]),
      (InstanceSort::Group, ["alpha", "Beta", "Zulu"]),
    ] {
      instances.sort_unstable_by(|a, b| sort.compare(a, b));
      assert_eq!(
        instances
          .iter()
          .map(|i| i.name.as_str())
          .collect::<Vec<_>>(),
        expected,
        "{sort:?}"
      );
    }
  }

  #[test]
  fn explicit_id_collision_is_an_error() {
    let (_d, l) = lithic();
    let new = || {
      NewInstance {
        name: "x".into(),
        id: Some("x".into()),
        ..Default::default()
      }
    };
    l.create_instance(new()).unwrap();
    assert!(matches!(
      l.create_instance(new()),
      Err(Error::AlreadyExists { .. })
    ));
    assert!(
      l.create_instance(NewInstance {
        name: "y".into(),
        id: Some("../y".into()),
        ..Default::default()
      })
      .is_err()
    );
  }

  #[test]
  fn update_rereads_and_keeps_other_fields() {
    let (_d, l) = lithic();
    let i = l
      .create_instance(NewInstance {
        name: "a".into(),
        ..Default::default()
      })
      .unwrap();
    l.record_play_session(&i.id, 1000, 61_000).unwrap();
    l.update_instance(&i.id, |x| {
      x.name = "renamed".into();
      Ok(())
    })
    .unwrap();
    let got = l.instance(&i.id).unwrap();
    assert_eq!(got.name, "renamed");
    assert_eq!(got.stats.play_time_ms, 60_000);
    assert_eq!(got.stats.last_played_at, Some(61_000));
  }

  #[test]
  fn shared_data_dir_is_refused() {
    let (d, l) = lithic();
    let shared = d.path().join("shared");
    l.create_instance(NewInstance {
      name: "a".into(),
      data_dir: Some(shared.clone()),
      ..Default::default()
    })
    .unwrap();
    let err = l
      .create_instance(NewInstance {
        name: "b".into(),
        data_dir: Some(shared),
        ..Default::default()
      })
      .unwrap_err();
    assert!(matches!(err, Error::InUse { .. }));
  }

  #[test]
  fn delete_keeps_external_data_and_clears_active() {
    let (d, l) = lithic();
    let external = d.path().join("VintagestoryData");
    fs::create_dir_all(external.join("Saves")).unwrap();
    let i = l
      .create_instance(NewInstance {
        name: "adopted".into(),
        data_dir: Some(external.clone()),
        ..Default::default()
      })
      .unwrap();
    l.set_active_instance(Some(&i.id)).unwrap();
    l.delete_instance(&i.id).unwrap();
    assert!(external.join("Saves").is_dir());
    assert!(!i.dir.exists());
    assert_eq!(l.settings().unwrap().active_instance, None);
  }

  #[test]
  fn clone_copies_mods_and_optionally_saves() {
    let (_d, l) = lithic();
    let src = l
      .create_instance(NewInstance {
        name: "src".into(),
        game_version: Some("1.21.5".into()),
        group: "  Survival  ".into(),
        notes: "Server: example.org\nKeep mod configuration".into(),
        ..Default::default()
      })
      .unwrap();
    fs::write(src.mods_dir().join("a.zip"), "zip").unwrap();
    fs::create_dir_all(src.data_dir().join("Saves")).unwrap();
    fs::write(src.data_dir().join("Saves/w.vcdbs"), "w").unwrap();
    fs::create_dir_all(src.data_dir().join("Logs")).unwrap();
    fs::write(src.data_dir().join("clientsettings.json"), "{}").unwrap();

    let without = l
      .clone_instance(&src.id, "copy", &CloneOptions::default())
      .unwrap();
    assert!(without.mods_dir().join("a.zip").is_file());
    assert!(without.data_dir().join("clientsettings.json").is_file());
    assert!(!without.data_dir().join("Saves").exists());
    assert!(!without.data_dir().join("Logs").exists());
    assert_eq!(without.game_version.as_deref(), Some("1.21.5"));
    assert_eq!(without.group, "Survival");
    assert_eq!(without.notes, src.notes);
    assert_eq!(l.instance(&without.id).unwrap().notes, src.notes);

    let with = l
      .clone_instance(&src.id, "copy", &CloneOptions {
        saves: true,
        ..CloneOptions::default()
      })
      .unwrap();
    assert!(with.data_dir().join("Saves/w.vcdbs").is_file());
  }

  #[test]
  fn clone_selections_do_not_leak_unselected_data_or_pins() {
    let (_dir, lithic) = lithic();
    let source = lithic
      .create_instance(NewInstance {
        name: "source".into(),
        ..Default::default()
      })
      .unwrap();
    for file in [
      "Mods/a.zip",
      "clientsettings.json",
      "clientsettings.json.bkp",
      "serverconfig.json",
      "servermagicnumbers.json",
      "ModConfig/a.json",
      "Saves/world.vcdbs",
      "Maps/map.db",
      "Logs/client.txt",
      "Cache/cache.bin",
      "Backups/world.vcdbs",
    ] {
      let path = source.data_dir().join(file);
      fs::create_dir_all(path.parent().unwrap()).unwrap();
      fs::write(path, file).unwrap();
    }
    fs::create_dir_all(source.disabled_mods_dir()).unwrap();
    fs::write(source.disabled_mods_dir().join("disabled.zip"), "disabled")
      .unwrap();
    fs::write(source.lock_file(), "{}").unwrap();
    for selected in 0..5 {
      let options = CloneOptions {
        mods:          selected == 0,
        game_settings: selected == 1,
        mod_config:    selected == 2,
        saves:         selected == 3,
        other_data:    selected == 4,
      };
      let copy = lithic
        .clone_instance(&source.id, &format!("copy-{selected}"), &options)
        .unwrap();
      for (file, expected) in [
        ("Mods/a.zip", options.mods),
        ("clientsettings.json", options.game_settings),
        ("clientsettings.json.bkp", options.game_settings),
        ("serverconfig.json", options.game_settings),
        ("servermagicnumbers.json", options.game_settings),
        ("ModConfig/a.json", options.mod_config),
        ("Saves/world.vcdbs", options.saves),
        ("Maps/map.db", options.other_data),
      ] {
        assert_eq!(
          copy.data_dir().join(file).exists(),
          expected,
          "selection {selected}: {file}"
        );
      }
      assert_eq!(
        copy.disabled_mods_dir().join("disabled.zip").exists(),
        options.mods
      );
      assert_eq!(copy.lock_file().exists(), options.mods);
      for excluded in ["Logs", "Cache", "Backups"] {
        assert!(!copy.data_dir().join(excluded).exists());
      }
    }
  }

  #[test]
  fn playtime_saturates_instead_of_wrapping() {
    let (_dir, lithic) = lithic();
    let instance = lithic
      .create_instance(NewInstance {
        name: "overflow".into(),
        ..Default::default()
      })
      .unwrap();

    lithic
      .record_play_session(&instance.id, i64::MIN, i64::MAX)
      .unwrap();
    lithic.record_play_session(&instance.id, 0, 1).unwrap();

    let stats = lithic.instance(&instance.id).unwrap().stats;
    assert_eq!(stats.play_time_ms, i64::MAX);
    assert_eq!(stats.last_played_at, Some(1));
  }
}
