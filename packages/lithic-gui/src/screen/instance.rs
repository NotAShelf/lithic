use std::{
  collections::BTreeMap,
  fmt,
  fs,
  path::PathBuf,
  sync::atomic::{AtomicU64, Ordering},
};

use iced::{
  Center,
  Element,
  Fill,
  Font,
  Task,
  clipboard,
  widget::{
    button,
    checkbox,
    column,
    container,
    progress_bar,
    row,
    rule,
    scrollable,
    space,
    text,
    text_editor,
    toggler,
  },
};
use lithic_core::{
  Cancel,
  Instance,
  Lithic,
  Result as CoreResult,
  fsutil::{file_name_string, slugify},
  game::{launchable, needs_download},
  instance::CloneOptions,
  launch::read_tail,
  mods::{self, InstallOptions, InstalledMod, ModRef, Problem, Update},
  pack::ExportOptions,
  world::World,
};
use lithic_icons::Icon;

use super::{
  browse,
  describe_problem,
  format_duration,
  format_size,
  format_time,
  installable_fix,
  instances::{GameChoice, game_choices},
};
use crate::{
  app::{Message as AppMessage, OpKind, Outcome, Page, Shared, Summary},
  i18n::{t, t1, t2},
  style::{self, Kind, Tone},
  task::{blocking, pick_folder, pick_save, save_pack},
  widget,
};
mod settings;
mod worlds;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
  Mods,
  Browse,
  Worlds,
  Logs,
  Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folder {
  Instance,
  Data,
  Mods,
  Logs,
  Saves,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountChoice {
  Active(Option<String>),
  Account { uid: String, name: String },
}

impl fmt::Display for AccountChoice {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Active(Some(name)) => {
        f.write_str(&t1("instance-account-active", "name", name.clone()))
      },
      Self::Active(None) => f.write_str(&t("instance-account-none")),
      Self::Account { name, .. } => f.write_str(name),
    }
  }
}

#[derive(Debug)]
enum Confirm {
  RemoveMod {
    mod_id:     String,
    name:       String,
    dependents: Vec<String>,
  },
  Delete,
  Clone {
    name:    String,
    options: CloneOptions,
  },
  Export {
    config:     bool,
    bundle_all: bool,
  },
  DeleteWorld {
    file_name: String,
    name:      String,
  },
  ForceWorldEdit {
    name: String,
  },
}

static NEXT_FORM_IDENTITY: AtomicU64 = AtomicU64::new(1);

fn next_form_identity() -> u64 {
  NEXT_FORM_IDENTITY.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Default)]
struct Form {
  name:       String,
  group:      String,
  notes:      text_editor::Content,
  game:       Option<GameChoice>,
  account:    Option<AccountChoice>,
  args:       String,
  env:        text_editor::Content,
  wrapper:    String,
  pre_launch: String,
  post_exit:  String,
  mods_dir:   Option<PathBuf>,
  identity:   u64,
  revision:   u64,
  dirty:      bool,
  saving:     bool,
  error:      Option<String>,
}

impl Form {
  fn from(instance: &Instance, shared: &Shared) -> Self {
    let game = instance.game_version.as_ref().map(|v| {
      GameChoice {
        version:   v.clone(),
        installed: shared
          .installs
          .iter()
          .any(|i| i.version == *v && i.is_available()),
      }
    });
    let env = instance
      .launch
      .env
      .iter()
      .map(|(k, v)| format!("{k}={v}"))
      .collect::<Vec<_>>()
      .join("\n");
    Self {
      name: instance.name.clone(),
      group: instance.group.clone(),
      notes: text_editor::Content::with_text(&instance.notes),
      game,
      account: Some(account_choice(instance.account.as_deref(), shared)),
      args: shell_words::join(&instance.launch.args),
      env: text_editor::Content::with_text(&env),
      wrapper: shell_words::join(&instance.launch.wrapper),
      pre_launch: shell_words::join(&instance.launch.pre_launch),
      post_exit: shell_words::join(&instance.launch.post_exit),
      mods_dir: instance.mods_dir.clone(),
      identity: next_form_identity(),
      revision: 0,
      dirty: false,
      saving: false,
      error: None,
    }
  }

  /// Checks the form and turns it into the values to store.
  fn parse(&self) -> Result<Parsed, String> {
    if self.name.trim().is_empty() {
      return Err(t("instance-name-required"));
    }
    let args = shell_words::split(&self.args)
      .map_err(|e| t1("instance-bad-args", "error", e.to_string()))?;
    let wrapper = shell_words::split(&self.wrapper)
      .map_err(|e| t1("instance-bad-wrapper", "error", e.to_string()))?;
    let mut env = BTreeMap::new();
    for line in self
      .env
      .text()
      .lines()
      .map(str::trim)
      .filter(|l| !l.is_empty())
    {
      let Some((k, v)) = line.split_once('=') else {
        return Err(t1("instance-bad-env", "line", line.to_string()));
      };
      env.insert(k.trim().to_string(), v.to_string());
    }
    Ok(Parsed {
      name: self.name.trim().to_string(),
      group: self.group.trim().to_string(),
      notes: self.notes.text(),
      game: self.game.as_ref().map(|g| g.version.clone()),
      account: match &self.account {
        Some(AccountChoice::Account { uid, .. }) => Some(uid.clone()),
        _ => None,
      },
      args,
      env,
      wrapper,
      pre_launch: shell_words::split(&self.pre_launch)
        .map_err(|e| t1("instance-bad-hook", "error", e.to_string()))?,
      post_exit: shell_words::split(&self.post_exit)
        .map_err(|e| t1("instance-bad-hook", "error", e.to_string()))?,
      mods_dir: self.mods_dir.clone(),
    })
  }
}

struct Parsed {
  name:       String,
  group:      String,
  notes:      String,
  game:       Option<String>,
  account:    Option<String>,
  args:       Vec<String>,
  env:        BTreeMap<String, String>,
  wrapper:    Vec<String>,
  pre_launch: Vec<String>,
  post_exit:  Vec<String>,
  mods_dir:   Option<PathBuf>,
}

fn account_choice(uid: Option<&str>, shared: &Shared) -> AccountChoice {
  uid.and_then(|u| shared.accounts.get(u)).map_or_else(
    || {
      AccountChoice::Active(
        shared
          .accounts
          .active
          .as_deref()
          .and_then(|u| shared.accounts.get(u))
          .map(|a| a.playername.clone()),
      )
    },
    |a| {
      AccountChoice::Account {
        uid:  a.uid.clone(),
        name: a.playername.clone(),
      }
    },
  )
}

#[derive(Debug, Default)]
struct Logs {
  files:    Vec<PathBuf>,
  selected: Option<PathBuf>,
  content:  text_editor::Content,
  follow:   bool,
}

#[derive(Debug)]
pub struct State {
  pub id:     String,
  tab:        Tab,
  browse:     browse::State,
  mods:       Option<Result<Vec<InstalledMod>, String>>,
  problems:   Vec<Problem>,
  filter:     String,
  updates:    Option<Vec<Update>>,
  checking:   bool,
  confirm:    Option<Confirm>,
  form:       Form,
  logs:       Logs,
  worlds:     Option<Result<Vec<World>, String>>,
  world_form: Option<worlds::Form>,
  settings:   settings::State,
}

#[derive(Debug, Clone)]
pub enum Message {
  Back,
  Tab(Tab),
  ModsLoaded(Result<Vec<InstalledMod>, String>),
  Filter(String),
  Toggle(String, bool),
  Changed(Result<(), String>),
  CheckUpdates,
  UpdatesChecked(Result<Vec<Update>, String>),
  UpdateOne(String),
  UpdateAll,
  Install(String),
  AskRemove(String),
  Pin(String, Option<String>),
  AddMods,
  Browse(browse::Message),
  Launch,
  Stop,
  Select,
  Open(Folder),
  Cancel,

  AskDelete,
  AskClone,
  CloneName(String),
  CloneSaves(bool),
  CloneMods(bool),
  CloneGameSettings(bool),
  CloneModConfig(bool),
  CloneOtherData(bool),
  AskExport,
  ExportConfig(bool),
  ExportBundle(bool),
  CloseConfirm,
  Confirmed,
  Removed(Result<Vec<String>, String>),
  Deleted(Result<(), String>),
  Cloned(Result<Box<Instance>, String>),
  ExportTo(PathBuf),

  FormName(String),
  FormGroup(String),
  FormNotes(text_editor::Action),
  FormGame(GameChoice),
  FormAccount(AccountChoice),
  FormArgs(String),
  FormEnv(text_editor::Action),
  FormWrapper(String),
  FormPreLaunch(String),
  FormPostExit(String),
  FormPickMods,
  FormModsDir(Option<PathBuf>),
  Save,
  Saved(String, u64, u64, Result<(), String>),
  Revert,

  SelectLog(PathBuf),
  LogLoaded(Result<(Vec<PathBuf>, Option<PathBuf>, String), String>),
  RefreshLog,
  LogAction(text_editor::Action),
  Follow(bool),
  LogFont(u16),

  WorldsLoaded(Result<Vec<World>, String>),
  RefreshWorlds,
  EditWorld(String),
  WorldName(String),
  WorldSeed(String),
  SaveWorld,
  CancelWorldEdit,
  ImportWorld,
  ImportWorldFrom(PathBuf),
  DuplicateWorld(String),
  AskDeleteWorld(String),
  WorldChanged(Result<String, String>),
  CopySeed(i32),
  ModSettings(settings::Message),
}

pub fn load_mods(shared: &Shared, id: &str) -> Task<AppMessage> {
  let lithic = shared.lithic.clone();
  let id = id.to_string();
  Task::perform(
    blocking(move || {
      let instance = lithic.instance(&id)?;
      lithic.installed_mods(&instance)
    }),
    |r| AppMessage::Instance(Message::ModsLoaded(r)),
  )
}

impl State {
  pub fn new(id: &str, shared: &Shared) -> Self {
    let form = shared
      .instance(id)
      .map(|i| Form::from(i, shared))
      .unwrap_or_default();
    Self {
      id: id.to_string(),
      tab: Tab::Mods,
      browse: browse::State::for_instance(id, |m| {
        AppMessage::Instance(Message::Browse(m))
      }),
      mods: None,
      problems: Vec::new(),
      filter: String::new(),
      updates: None,
      checking: false,
      confirm: None,
      form,
      logs: Logs {
        follow: true,
        ..Logs::default()
      },
      worlds: None,
      world_form: None,
      settings: settings::State::default(),
    }
  }

  /// Work to do when the instance page is shown.
  pub fn enter(&self, shared: &Shared) -> Task<AppMessage> {
    let lists = Task::batch([
      load_mods(shared, &self.id),
      self.load_worlds(shared),
      settings::load(shared, &self.id),
    ]);
    match self.tab {
      Tab::Browse => Task::batch([lists, browse::enter(&self.browse, shared)]),
      Tab::Logs => Task::batch([lists, self.refresh_logs(shared)]),
      Tab::Mods | Tab::Worlds | Tab::Settings => lists,
    }
  }

  fn load_worlds(&self, shared: &Shared) -> Task<AppMessage> {
    let lithic = shared.lithic.clone();
    let id = self.id.clone();
    Task::perform(
      blocking(move || lithic.worlds(&lithic.instance(&id)?)),
      |r| AppMessage::Instance(Message::WorldsLoaded(r)),
    )
  }

  fn save_world(
    &self,
    shared: &mut Shared,
    force: bool,
    name: String,
    seed: i32,
  ) -> Task<AppMessage> {
    let Some(form) = &self.world_form else {
      return Task::none();
    };
    let file_name = form.file_name.clone();
    self.world_change_with(shared, force, move |l, i| {
      l.update_world(i, &file_name, &name, seed)?;
      Ok(t("worlds-saved-changes"))
    })
  }

  /// Runs `f` against the instance's saves unless the game is running.
  fn world_change<F>(&self, shared: &mut Shared, f: F) -> Task<AppMessage>
  where
    F: FnOnce(&Lithic, &Instance) -> CoreResult<String> + Send + 'static,
  {
    self.world_change_with(shared, false, f)
  }

  fn world_change_with<F>(
    &self,
    shared: &mut Shared,
    force: bool,
    f: F,
  ) -> Task<AppMessage>
  where
    F: FnOnce(&Lithic, &Instance) -> CoreResult<String> + Send + 'static,
  {
    if shared.is_running(&self.id) && !force {
      return shared.toasts.warning(t("worlds-busy"));
    }
    let lithic = shared.lithic.clone();
    let id = self.id.clone();
    Task::perform(blocking(move || f(&lithic, &lithic.instance(&id)?)), |r| {
      AppMessage::Instance(Message::WorldChanged(r))
    })
  }

  pub fn follows_log(&self) -> bool {
    self.tab == Tab::Logs && self.logs.follow
  }

  /// Called when a background operation on this instance finishes.
  pub fn after_op(&mut self, shared: &Shared) -> Task<AppMessage> {
    self.updates = None;
    Task::batch([
      load_mods(shared, &self.id),
      settings::load(shared, &self.id),
      browse::refresh_installed(&self.browse, shared),
    ])
  }

  pub fn refresh_logs(&self, shared: &Shared) -> Task<AppMessage> {
    let lithic = shared.lithic.clone();
    let id = self.id.clone();
    let wanted = self.logs.selected.clone();
    let limit = shared.settings.gui.console_max_kib;
    let max_bytes = if limit == 0 {
      u64::MAX
    } else {
      u64::from(limit) * 1024
    };
    Task::perform(
      blocking(move || {
        let instance = lithic.instance(&id)?;
        let files = lithic.log_files(&instance);
        let selected = wanted
          .filter(|w| files.contains(w))
          .or_else(|| files.first().cloned());
        let text = match &selected {
          Some(f) => read_tail(f, max_bytes)?,
          None => String::new(),
        };
        Ok((files, selected, text))
      }),
      |r| AppMessage::Instance(Message::LogLoaded(r)),
    )
  }

  fn start_install(
    &self,
    shared: &mut Shared,
    refs: Vec<ModRef>,
    kind: OpKind,
  ) -> Task<AppMessage> {
    let id = self.id.clone();
    shared.start_op(id.clone(), kind, move |lithic, reporter, cancel| {
      async move {
        let instance = lithic.instance(&id).map_err(|e| e.to_string())?;
        let opts = InstallOptions {
          dependencies: true,
          pin_versions: true,
          reporter,
          cancel,
          ..InstallOptions::default()
        };
        lithic
          .install_mods(&instance, &refs, &opts)
          .await
          .map(|r| Outcome::Mods(Summary::from(&r)))
          .map_err(|e| e.to_string())
      }
    })
  }

  fn start_update(
    &self,
    shared: &mut Shared,
    updates: Vec<Update>,
  ) -> Task<AppMessage> {
    let id = self.id.clone();
    shared.start_op(
      id.clone(),
      OpKind::Update,
      move |lithic, reporter, cancel| {
        async move {
          let instance = lithic.instance(&id).map_err(|e| e.to_string())?;
          let opts = InstallOptions {
            dependencies: true,
            reporter,
            cancel,
            ..InstallOptions::default()
          };
          lithic
            .update_mods(&instance, &updates, &opts)
            .await
            .map(|r| Outcome::Mods(Summary::from(&r)))
            .map_err(|e| e.to_string())
        }
      },
    )
  }

  fn blocking_change<F>(&self, shared: &Shared, f: F) -> Task<AppMessage>
  where
    F: FnOnce(&Lithic, &Instance) -> CoreResult<()> + Send + 'static,
  {
    let lithic = shared.lithic.clone();
    let id = self.id.clone();
    Task::perform(
      blocking(move || {
        let instance = lithic.instance(&id)?;
        f(&lithic, &instance)
      }),
      |r| AppMessage::Instance(Message::Changed(r)),
    )
  }

  pub fn update(
    &mut self,
    message: Message,
    shared: &mut Shared,
  ) -> Task<AppMessage> {
    match message {
      Message::Back => {
        return Task::done(AppMessage::Navigate(Page::Instances));
      },
      Message::Tab(tab) => {
        self.tab = tab;
        if tab == Tab::Browse {
          return browse::enter(&self.browse, shared);
        }
        if tab == Tab::Logs {
          return self.refresh_logs(shared);
        }
        if tab == Tab::Worlds {
          return self.load_worlds(shared);
        }
        if tab == Tab::Settings
          && !self.form.dirty
          && let Some(i) = shared.instance(&self.id)
        {
          self.form = Form::from(i, shared);
        }
      },
      Message::ModsLoaded(result) => {
        self.problems = result
          .as_ref()
          .map(|m| mods::problems(m))
          .unwrap_or_default();
        self.mods = Some(result);
      },
      Message::Filter(f) => self.filter = f,
      Message::Toggle(mod_id, enabled) => {
        return self.blocking_change(shared, move |l, i| {
          l.set_mod_enabled(i, &mod_id, enabled)
        });
      },
      Message::Changed(Ok(())) => return load_mods(shared, &self.id),
      Message::Changed(Err(e)) => {
        return Task::batch([
          shared.toasts.error(t("instance-change-failed"), Some(e)),
          load_mods(shared, &self.id),
        ]);
      },
      Message::CheckUpdates => {
        if self.checking {
          return Task::none();
        }
        self.checking = true;
        let lithic = shared.lithic.clone();
        let id = self.id.clone();
        return Task::perform(
          async move {
            let instance = lithic.instance(&id).map_err(|e| e.to_string())?;
            lithic
              .check_updates(&instance, &Cancel::new())
              .await
              .map_err(|e| e.to_string())
          },
          |r| AppMessage::Instance(Message::UpdatesChecked(r)),
        );
      },
      Message::UpdatesChecked(result) => {
        self.checking = false;
        match result {
          Ok(updates) => {
            let toast = if updates.is_empty() {
              shared.toasts.info(t("instance-up-to-date"))
            } else {
              Task::none()
            };
            self.updates = Some(updates);
            return toast;
          },
          Err(e) => {
            return shared
              .toasts
              .error(t("instance-update-check-failed"), Some(e));
          },
        }
      },
      Message::UpdateOne(mod_id) => {
        let chosen: Vec<Update> = self
          .updates
          .iter()
          .flatten()
          .filter(|u| u.mod_id == mod_id)
          .cloned()
          .collect();
        if !chosen.is_empty() {
          return self.start_update(shared, chosen);
        }
      },
      Message::UpdateAll => {
        if let Some(updates) = self.updates.clone().filter(|u| !u.is_empty()) {
          return self.start_update(shared, updates);
        }
      },
      Message::Install(mod_id) => {
        let refs = vec![ModRef {
          id:      mod_id,
          version: None,
        }];
        return self.start_install(shared, refs, OpKind::Install);
      },
      Message::AskRemove(mod_id) => {
        if let Some(Ok(installed)) = &self.mods {
          let name = installed
            .iter()
            .find(|m| m.mod_id() == mod_id)
            .map_or_else(|| mod_id.clone(), |m| m.display_name().to_string());
          let dependents = installed
            .iter()
            .filter(|m| {
              m.mod_id() != mod_id && m.info.dependencies.contains_key(&mod_id)
            })
            .map(|m| m.display_name().to_string())
            .collect();
          self.confirm = Some(Confirm::RemoveMod {
            mod_id,
            name,
            dependents,
          });
        }
      },
      Message::Pin(mod_id, version) => {
        return self.blocking_change(shared, move |l, i| {
          l.set_mod_pin(i, &mod_id, version.as_deref())
        });
      },
      Message::AddMods => {
        return Task::done(AppMessage::Instance(Message::Tab(Tab::Browse)));
      },
      Message::Browse(m) => return self.browse.update(m, shared),
      Message::Launch => {
        return Task::done(AppMessage::Launch(self.id.clone()));
      },
      Message::Stop => return Task::done(AppMessage::Stop(self.id.clone())),
      Message::Cancel => {
        return Task::done(AppMessage::CancelOp(self.id.clone()));
      },
      Message::Select => {
        let lithic = shared.lithic.clone();
        let id = self.id.clone();
        return Task::perform(
          blocking(move || lithic.set_active_instance(Some(&id))),
          |r| {
            match r {
              Ok(()) => AppMessage::Reload,
              Err(e) => AppMessage::Instance(Message::Changed(Err(e))),
            }
          },
        );
      },
      Message::Open(folder) => {
        if let Some(i) = shared.instance(&self.id) {
          let path = match folder {
            Folder::Instance => i.dir.clone(),
            Folder::Data => i.data_dir(),
            Folder::Mods => i.mods_dir(),
            Folder::Logs => i.game_logs_dir(),
            Folder::Saves => i.saves_dir(),
          };
          let _ = fs::create_dir_all(&path);
          return Task::done(AppMessage::Open(path.display().to_string()));
        }
      },

      Message::AskDelete => self.confirm = Some(Confirm::Delete),
      Message::AskClone => {
        let name = shared
          .instance(&self.id)
          .map(|i| t1("instance-copy-name", "name", i.name.clone()))
          .unwrap_or_default();
        self.confirm = Some(Confirm::Clone {
          name,
          options: CloneOptions::default(),
        });
      },
      Message::CloneName(v) => {
        if let Some(Confirm::Clone { name, .. }) = &mut self.confirm {
          *name = v;
        }
      },
      Message::CloneSaves(on) => {
        if let Some(Confirm::Clone { options, .. }) = &mut self.confirm {
          options.saves = on;
        }
      },
      Message::CloneMods(on) => {
        if let Some(Confirm::Clone { options, .. }) = &mut self.confirm {
          options.mods = on;
        }
      },
      Message::CloneGameSettings(on) => {
        if let Some(Confirm::Clone { options, .. }) = &mut self.confirm {
          options.game_settings = on;
        }
      },
      Message::CloneModConfig(on) => {
        if let Some(Confirm::Clone { options, .. }) = &mut self.confirm {
          options.mod_config = on;
        }
      },
      Message::CloneOtherData(on) => {
        if let Some(Confirm::Clone { options, .. }) = &mut self.confirm {
          options.other_data = on;
        }
      },
      Message::AskExport => {
        self.confirm = Some(Confirm::Export {
          config:     true,
          bundle_all: false,
        });
      },
      Message::ExportConfig(on) => {
        if let Some(Confirm::Export { config, .. }) = &mut self.confirm {
          *config = on;
        }
      },
      Message::ExportBundle(on) => {
        if let Some(Confirm::Export { bundle_all, .. }) = &mut self.confirm {
          *bundle_all = on;
        }
      },
      Message::CloseConfirm => self.confirm = None,
      Message::Confirmed => return self.confirmed(shared),
      Message::Removed(Ok(removed)) => {
        return Task::batch([
          shared.toasts.success(t1(
            "instance-removed-mods",
            "names",
            removed.join(", "),
          )),
          load_mods(shared, &self.id),
          Task::done(AppMessage::Reload),
        ]);
      },
      Message::Removed(Err(e)) => {
        return shared.toasts.error(t("instance-remove-failed"), Some(e));
      },
      Message::Deleted(Ok(())) => {
        return Task::batch([
          Task::done(AppMessage::Reload),
          Task::done(AppMessage::Navigate(Page::Instances)),
        ]);
      },
      Message::Deleted(Err(e)) => {
        return shared.toasts.error(t("instance-delete-failed"), Some(e));
      },
      Message::Cloned(Ok(copy)) => {
        let copy = *copy;
        return Task::batch([
          shared.toasts.success(t1(
            "instance-cloned",
            "name",
            copy.name.clone(),
          )),
          Task::done(AppMessage::Reload),
          Task::done(AppMessage::Navigate(Page::Instance(copy.id))),
        ]);
      },
      Message::Cloned(Err(e)) => {
        return shared.toasts.error(t("instance-clone-failed"), Some(e));
      },
      Message::ExportTo(path) => {
        let Some(Confirm::Export { config, bundle_all }) = self.confirm.take()
        else {
          return Task::none();
        };
        let id = self.id.clone();
        return shared.start_op(
          id.clone(),
          OpKind::Export,
          move |lithic, _reporter, _cancel| {
            async move {
              let instance = lithic.instance(&id).map_err(|e| e.to_string())?;
              let opts = ExportOptions {
                include_config: config,
                bundle_all,
                description: None,
              };
              lithic
                .export_pack(&instance, &path, &opts)
                .await
                .map(|_| Outcome::Exported(path))
                .map_err(|e| e.to_string())
            }
          },
        );
      },

      Message::FormName(v) => self.edit(|f| f.name = v),
      Message::FormGroup(v) => self.edit(|f| f.group = v),
      Message::FormNotes(action) => {
        let edits = action.is_edit();
        self.form.notes.perform(action);
        if edits {
          self.edit(|_| {});
        }
      },
      Message::FormGame(g) => self.edit(|f| f.game = Some(g)),
      Message::FormAccount(a) => self.edit(|f| f.account = Some(a)),
      Message::FormArgs(v) => self.edit(|f| f.args = v),
      Message::FormWrapper(v) => self.edit(|f| f.wrapper = v),
      Message::FormPreLaunch(v) => self.edit(|f| f.pre_launch = v),
      Message::FormPostExit(v) => self.edit(|f| f.post_exit = v),
      Message::FormEnv(action) => {
        let edits = action.is_edit();
        self.form.env.perform(action);
        if edits {
          self.edit(|_| {});
        }
      },
      Message::FormPickMods => {
        return Task::future(pick_folder(t("instance-pick-mods"))).and_then(
          |d| Task::done(AppMessage::Instance(Message::FormModsDir(Some(d)))),
        );
      },
      Message::FormModsDir(dir) => self.edit(|f| f.mods_dir = dir),
      Message::Revert => {
        if let Some(i) = shared.instance(&self.id) {
          self.form = Form::from(i, shared);
        }
      },
      Message::Save => return self.save_form(shared),
      Message::Saved(instance, identity, revision, result) => {
        return self.form_saved(shared, &instance, identity, revision, result);
      },

      Message::SelectLog(path) => {
        self.logs.selected = Some(path);
        return self.refresh_logs(shared);
      },
      Message::RefreshLog => return self.refresh_logs(shared),
      Message::LogLoaded(Ok((files, selected, text))) => {
        self.logs.files = files;
        self.logs.selected = selected;
        if self.logs.content.text() != text {
          self.logs.content = text_editor::Content::with_text(&text);
          if self.logs.follow {
            self.logs.content.perform(text_editor::Action::Move(
              text_editor::Motion::DocumentEnd,
            ));
          }
        }
      },
      Message::LogLoaded(Err(e)) => {
        return shared.toasts.error(t("instance-log-failed"), Some(e));
      },
      Message::LogAction(action) => {
        if !action.is_edit() {
          self.logs.content.perform(action);
        }
      },
      Message::Follow(on) => self.logs.follow = on,
      Message::LogFont(size) => {
        return Task::done(AppMessage::Settings(
          super::settings::Message::Change(
            super::settings::Change::ConsoleFont(size),
          ),
        ));
      },

      Message::WorldsLoaded(result) => self.worlds = Some(result),
      Message::RefreshWorlds => return self.load_worlds(shared),
      Message::EditWorld(file_name) => {
        self.world_form = self.world(&file_name).and_then(worlds::Form::from);
      },
      Message::WorldName(value) => {
        if let Some(form) = &mut self.world_form {
          form.name = value;
          form.dirty = true;
          form.error = None;
        }
      },
      Message::WorldSeed(value) => {
        if let Some(form) = &mut self.world_form {
          form.seed = value;
          form.dirty = true;
          form.error = None;
        }
      },
      Message::SaveWorld => {
        let Some(form) = self.world_form.as_ref() else {
          return Task::none();
        };
        let (name, seed) = match form.parse() {
          Ok(parsed) => parsed,
          Err(error) => {
            if let Some(form) = &mut self.world_form {
              form.error = Some(error);
            }
            return Task::none();
          },
        };
        if form.saving {
          return Task::none();
        }
        if shared.is_running(&self.id) {
          self.confirm = Some(Confirm::ForceWorldEdit { name });
          return Task::none();
        }
        if let Some(form) = &mut self.world_form {
          form.saving = true;
        }
        return self.save_world(shared, false, name, seed);
      },
      Message::CancelWorldEdit => self.world_form = None,
      Message::ModSettings(message) => {
        return self.settings.update(message, shared, &self.id);
      },
      Message::ImportWorld => {
        return Task::future(pick_save(t("worlds-import-title"))).and_then(
          |p| Task::done(AppMessage::Instance(Message::ImportWorldFrom(p))),
        );
      },
      Message::ImportWorldFrom(path) => {
        return self.world_change(shared, move |l, i| {
          l.import_world(i, &path)?;
          Ok(t("worlds-imported"))
        });
      },
      Message::DuplicateWorld(file_name) => {
        return self.world_change(shared, move |l, i| {
          let copy = l.duplicate_world(i, &file_name)?;
          Ok(t1("worlds-duplicated", "file", file_name_string(&copy)))
        });
      },
      Message::AskDeleteWorld(file_name) => {
        let name = self
          .world(&file_name)
          .map_or_else(|| file_name.clone(), |w| w.display_name().to_string());
        self.confirm = Some(Confirm::DeleteWorld { file_name, name });
      },
      Message::WorldChanged(result) => {
        let ok = result.is_ok();
        let toast = match result {
          Ok(done) => shared.toasts.success(done),
          Err(e) => shared.toasts.error(t("worlds-change-failed"), Some(e)),
        };
        if ok {
          self.world_form = None;
        }
        return Task::batch([toast, self.load_worlds(shared)]);
      },
      Message::CopySeed(seed) => {
        return Task::batch([
          clipboard::write(seed.to_string()),
          shared.toasts.info(t("worlds-seed-copied")),
        ]);
      },
    }
    Task::none()
  }

  fn save_form(&mut self, shared: &Shared) -> Task<AppMessage> {
    if self.form.saving {
      return Task::none();
    }
    let parsed = match self.form.parse() {
      Ok(parsed) => parsed,
      Err(error) => {
        self.form.error = Some(error);
        return Task::none();
      },
    };
    self.form.saving = true;
    let identity = self.form.identity;
    let revision = self.form.revision;
    let lithic = shared.lithic.clone();
    let message_id = self.id.clone();
    let work_id = message_id.clone();
    Task::perform(
      blocking(move || {
        lithic.update_instance(&work_id, |i| {
          i.name = parsed.name;
          i.group = parsed.group;
          i.notes = parsed.notes;
          i.game_version = parsed.game;
          i.account = parsed.account;
          i.launch.args = parsed.args;
          i.launch.env = parsed.env;
          i.launch.wrapper = parsed.wrapper;
          i.launch.pre_launch = parsed.pre_launch;
          i.launch.post_exit = parsed.post_exit;
          i.mods_dir = parsed.mods_dir;
          Ok(())
        })
      }),
      move |result| {
        AppMessage::Instance(Message::Saved(
          message_id, identity, revision, result,
        ))
      },
    )
  }

  fn form_saved(
    &mut self,
    shared: &mut Shared,
    instance: &str,
    identity: u64,
    revision: u64,
    result: Result<(), String>,
  ) -> Task<AppMessage> {
    if instance != self.id || identity != self.form.identity {
      return Task::none();
    }
    self.form.saving = false;
    match result {
      Ok(()) if self.form.revision == revision => {
        self.form.dirty = false;
        self.form.error = None;
        Task::batch([
          shared.toasts.success(t("instance-saved")),
          Task::done(AppMessage::Reload),
          load_mods(shared, &self.id),
        ])
      },
      Ok(()) => Task::none(),
      Err(error) => {
        self.form.error = Some(error);
        Task::none()
      },
    }
  }

  fn world(&self, file_name: &str) -> Option<&World> {
    match &self.worlds {
      Some(Ok(worlds)) => worlds.iter().find(|w| w.file_name == file_name),
      _ => None,
    }
  }

  fn edit(&mut self, f: impl FnOnce(&mut Form)) {
    f(&mut self.form);
    self.form.revision = self.form.revision.wrapping_add(1);
    self.form.dirty = true;
    self.form.error = None;
  }

  fn confirmed(&mut self, shared: &mut Shared) -> Task<AppMessage> {
    let Some(confirm) = self.confirm.take() else {
      return Task::none();
    };
    let lithic = shared.lithic.clone();
    let id = self.id.clone();
    match confirm {
      Confirm::RemoveMod { mod_id, .. } => {
        Task::perform(
          blocking(move || {
            let instance = lithic.instance(&id)?;
            let removed = lithic.remove_mods(&instance, &[mod_id], true)?;
            Ok(
              removed
                .iter()
                .map(|m| m.display_name().to_string())
                .collect(),
            )
          }),
          |r| AppMessage::Instance(Message::Removed(r)),
        )
      },
      Confirm::Delete => {
        if shared.is_running(&id) || shared.busy.contains_key(&id) {
          return shared.toasts.warning(t("instance-delete-busy"));
        }
        Task::perform(blocking(move || lithic.delete_instance(&id)), |r| {
          AppMessage::Instance(Message::Deleted(r))
        })
      },
      Confirm::Clone { name, options } => {
        if name.trim().is_empty() {
          self.confirm = Some(Confirm::Clone { name, options });
          return Task::none();
        }
        Task::perform(
          blocking(move || {
            lithic.clone_instance(&id, &name, &options).map(Box::new)
          }),
          |r| AppMessage::Instance(Message::Cloned(r)),
        )
      },
      Confirm::Export { config, bundle_all } => {
        self.confirm = Some(Confirm::Export { config, bundle_all });
        let file = shared
          .instance(&self.id)
          .map(|i| slugify(&i.name))
          .filter(|s| !s.is_empty())
          .unwrap_or_else(|| self.id.clone());
        Task::future(save_pack(
          t("instance-export-title"),
          format!("{file}.lithicpack.zip"),
        ))
        .and_then(|p| Task::done(AppMessage::Instance(Message::ExportTo(p))))
      },
      Confirm::ForceWorldEdit { name } => {
        let Some(form) = self.world_form.as_ref() else {
          return Task::none();
        };
        let Ok(seed) = form.seed.trim().parse::<i32>() else {
          if let Some(form) = &mut self.world_form {
            form.error = Some(t("worlds-seed-invalid"));
          }
          return Task::none();
        };
        if let Some(form) = &mut self.world_form {
          form.saving = true;
        }
        self.save_world(shared, true, name, seed)
      },
      Confirm::DeleteWorld { file_name, name } => {
        self.world_change(shared, move |l, i| {
          l.delete_world(i, &file_name)?;
          Ok(t1("worlds-deleted", "name", name))
        })
      },
    }
  }

  pub fn view<'a>(&'a self, shared: &'a Shared) -> Element<'a, Message> {
    let Some(instance) = shared.instance(&self.id) else {
      return widget::loading(t("loading"));
    };

    let body: Element<Message> = match self.tab {
      Tab::Mods => self.mods_tab(instance, shared),
      Tab::Browse => self.browse.content(shared).map(Message::Browse),
      Tab::Worlds => self.worlds_tab(shared),
      Tab::Logs => self.logs_tab(shared),
      Tab::Settings => self.settings_tab(instance, shared),
    };

    let content = column![self.header(instance, shared), self.tabs(), body]
      .spacing(16)
      .padding(24)
      .height(Fill);

    let dialog = self.confirm.as_ref().map_or_else(
      || {
        self.settings.view().map_or_else(
          || {
            self.world_form.as_ref().map_or_else(
              || {
                self
                  .browse
                  .details(shared)
                  .filter(|_| self.tab == Tab::Browse)
                  .map(|details| {
                    (
                      details.map(Message::Browse),
                      Message::Browse(browse::Message::CloseDetails),
                    )
                  })
              },
              |form| Some((worlds::view(form), Message::CancelWorldEdit)),
            )
          },
          |editor| {
            Some((
              editor.map(Message::ModSettings),
              Message::ModSettings(settings::Message::Close),
            ))
          },
        )
      },
      |confirm| {
        Some((Self::confirm_view(confirm, instance), Message::CloseConfirm))
      },
    );
    widget::layered(content, dialog)
  }

  fn header<'a>(
    &'a self,
    instance: &'a Instance,
    shared: &'a Shared,
  ) -> Element<'a, Message> {
    let running = shared.running.contains_key(&self.id);
    let launching = shared.launching.contains(&self.id);
    let selected =
      shared.settings.active_instance.as_deref() == Some(self.id.as_str());
    let game_ok = instance.game_version.as_deref().is_some_and(|v| {
      shared
        .installs
        .iter()
        .any(|i| i.version == v && i.is_available())
    });

    let mut title = row![text(&instance.name).size(26).font(widget::bold())]
      .spacing(10)
      .align_y(Center);
    if selected {
      title = title.push(widget::badge(t("instances-selected"), Tone::Accent));
    }
    if running {
      title = title.push(widget::badge(t("instances-running"), Tone::Good));
    }

    let game = match &instance.game_version {
      Some(v) if game_ok => t1("instances-game", "version", v.clone()),
      Some(v) if needs_download(&shared.installs, v) => {
        t1("instance-game-not-installed", "version", v.clone())
      },
      Some(v) => t1("instance-game-files-missing", "version", v.clone()),
      None => t("instances-no-game"),
    };
    let played = instance.stats.last_played_at.map_or_else(
      || t("instances-never-played"),
      |ms| {
        t2(
          "instances-played",
          "when",
          format_time(ms),
          "total",
          format_duration(instance.stats.play_time_ms),
        )
      },
    );

    let fetching = shared
      .busy
      .get(&self.id)
      .is_some_and(|b| b.kind == OpKind::GameForLaunch);
    let play = if running {
      widget::btn(
        Some(Icon::Stop),
        t("instances-stop"),
        Kind::Danger,
        Some(Message::Stop),
      )
    } else if launching || fetching {
      widget::btn(
        Some(Icon::Play),
        t(if fetching {
          "instances-fetching-game"
        } else {
          "instances-starting"
        }),
        Kind::Primary,
        None,
      )
    } else {
      widget::primary_icon(
        Icon::Play,
        t("instances-play"),
        instance
          .game_version
          .as_deref()
          .is_some_and(|v| launchable(&shared.installs, v))
          .then_some(Message::Launch),
      )
    };

    let mut tools = row![
      widget::icon_button(
        Icon::Folder,
        t("instance-open-folder"),
        Some(Message::Open(Folder::Instance))
      ),
      widget::icon_button(
        Icon::Copy,
        t("instance-clone"),
        Some(Message::AskClone)
      ),
      widget::icon_button(
        Icon::Export,
        t("instance-export"),
        Some(Message::AskExport)
      ),
    ]
    .spacing(2)
    .align_y(Center);
    if !selected {
      tools = tools.push(widget::icon_button(
        Icon::Select,
        t("instance-select"),
        Some(Message::Select),
      ));
    }
    tools = tools.push(widget::icon_button(
      Icon::Trash,
      t("instance-delete"),
      Some(Message::AskDelete),
    ));

    row![
      widget::icon_button(Icon::Back, t("instance-back"), Some(Message::Back)),
      column![
        title,
        text(format!("{game}  |  {played}"))
          .size(13)
          .style(style::muted)
      ]
      .spacing(4)
      .width(Fill),
      tools,
      container(rule::vertical(1).style(style::divider)).height(24),
      play,
    ]
    .spacing(12)
    .align_y(Center)
    .into()
  }

  fn tabs(&self) -> Element<'_, Message> {
    let tab = |label: String, tab: Tab| {
      button(text(label))
        .padding([6, 14])
        .style(style::tab(self.tab == tab))
        .on_press(Message::Tab(tab))
    };
    let mods_label = match &self.mods {
      Some(Ok(m)) => t1("instance-tab-mods-count", "count", m.len()),
      _ => t("instance-tab-mods"),
    };
    let worlds_label = match &self.worlds {
      Some(Ok(w)) => t1("instance-tab-worlds-count", "count", w.len()),
      _ => t("instance-tab-worlds"),
    };
    row![
      tab(mods_label, Tab::Mods),
      tab(t("instance-tab-browse"), Tab::Browse),
      tab(worlds_label, Tab::Worlds),
      tab(t("instance-tab-logs"), Tab::Logs),
      tab(t("instance-tab-settings"), Tab::Settings),
    ]
    .spacing(6)
    .into()
  }

  fn mods_tab<'a>(
    &'a self,
    instance: &'a Instance,
    shared: &'a Shared,
  ) -> Element<'a, Message> {
    let busy = shared.busy.get(&self.id);
    let updates = self.updates.as_deref().unwrap_or_default();

    let mut toolbar = row![
      widget::input(&t("instance-filter"), &self.filter)
        .on_input(Message::Filter)
        .padding(8)
        .width(260),
      space::horizontal(),
      widget::secondary_icon(
        Icon::Folder,
        t("instance-open-mods"),
        Some(Message::Open(Folder::Mods))
      ),
    ]
    .spacing(8)
    .align_y(Center);
    toolbar = if updates.is_empty() {
      toolbar.push(widget::secondary_icon(
        Icon::Refresh,
        t(if self.checking {
          "instance-checking"
        } else {
          "instance-check-updates"
        }),
        (busy.is_none() && !self.checking).then_some(Message::CheckUpdates),
      ))
    } else {
      toolbar.push(widget::secondary_icon(
        Icon::Update,
        t1("instance-update-all", "count", updates.len()),
        busy.is_none().then_some(Message::UpdateAll),
      ))
    };
    toolbar = toolbar.push(widget::secondary_icon(
      Icon::Plus,
      t("instance-add-mods"),
      Some(Message::AddMods),
    ));

    let mut col = column![toolbar].spacing(12);

    if let Some(b) = busy {
      let bar: Element<Message> = b.fraction().map_or_else(
        || space().into(),
        |f| progress_bar(0.0..=1.0, f).girth(6).into(),
      );
      col = col.push(widget::notice(
        column![
          row![
            text(b.label()).width(Fill),
            widget::icon_button(
              Icon::Close,
              t("common-cancel"),
              Some(Message::Cancel)
            ),
          ]
          .align_y(Center),
          bar,
        ]
        .spacing(6),
        Tone::Neutral,
      ));
    }

    if instance.game_version.is_none() {
      col = col.push(widget::notice(
        text(t("instance-no-game-warning")),
        Tone::Warn,
      ));
    }

    if !self.problems.is_empty() {
      let lines = column(self.problems.iter().map(|p| {
        let fix = installable_fix(p).map(|dep| {
          widget::secondary_icon(
            Icon::Download,
            t("instance-fix-install"),
            busy.is_none().then(|| Message::Install(dep.to_string())),
          )
        });
        row![text(describe_problem(p)).size(13).width(Fill)]
          .extend(fix)
          .align_y(Center)
          .into()
      }))
      .spacing(4);
      col = col.push(widget::notice(
        column![text(t("instance-problems")).font(widget::bold()), lines]
          .spacing(6),
        Tone::Warn,
      ));
    }

    let list: Element<Message> = match &self.mods {
      None => widget::loading(t("loading")),
      Some(Err(e)) => widget::notice(text(e.clone()), Tone::Bad),
      Some(Ok(installed)) if installed.is_empty() => {
        widget::empty(
          t("instance-no-mods-title"),
          t("instance-no-mods-body"),
          Some(widget::secondary(
            t("instance-add-mods"),
            Some(Message::AddMods),
          )),
        )
      },
      Some(Ok(installed)) => {
        let needle = self.filter.trim().to_lowercase();
        let rows = installed
          .iter()
          .filter(|m| {
            needle.is_empty()
              || m.display_name().to_lowercase().contains(&needle)
              || m.mod_id().contains(&needle)
          })
          .map(|m| {
            mod_row(
              m,
              updates.iter().find(|u| u.mod_id == m.mod_id()),
              busy.is_some(),
            )
          });
        scrollable(widget::card(widget::divided(rows)).padding(0))
          .height(Fill)
          .into()
      },
    };
    col.push(list).height(Fill).into()
  }

  fn logs_tab(&self, shared: &Shared) -> Element<'_, Message> {
    let names: Vec<LogFile> =
      self.logs.files.iter().cloned().map(LogFile).collect();
    let selected = self.logs.selected.clone().map(LogFile);
    let bar = row![
      widget::select(names, selected, |f: LogFile| Message::SelectLog(f.0))
        .placeholder(t("instance-no-logs"))
        .width(320),
      widget::icon_button(
        Icon::Refresh,
        t("common-refresh"),
        Some(Message::RefreshLog)
      ),
      text(t("instance-log-font")).size(12),
      widget::select(
        super::settings::CONSOLE_FONT_SIZES,
        Some(shared.settings.gui.console_font_size.clamp(8, 48)),
        Message::LogFont
      )
      .width(76),
      space::horizontal(),
      toggler(self.logs.follow)
        .label(t("instance-follow-log"))
        .on_toggle(Message::Follow),
      widget::icon_button(
        Icon::Folder,
        t("common-open-folder"),
        Some(Message::Open(Folder::Logs))
      ),
    ]
    .spacing(8)
    .align_y(Center);

    let view: Element<Message> = if self.logs.files.is_empty() {
      widget::empty(t("instance-no-logs"), t("instance-no-logs-body"), None)
    } else {
      text_editor(&self.logs.content)
        .style(style::editor)
        .on_action(Message::LogAction)
        .font(Font::MONOSPACE)
        .size(f32::from(
          shared.settings.gui.console_font_size.clamp(8, 48),
        ))
        .height(Fill)
        .into()
    };
    column![bar, view].spacing(10).height(Fill).into()
  }

  fn worlds_tab(&self, shared: &Shared) -> Element<'_, Message> {
    let running = shared.is_running(&self.id);
    let import = (!running).then_some(Message::ImportWorld);
    let toolbar = row![
      space::horizontal(),
      widget::icon_button(
        Icon::Refresh,
        t("common-refresh"),
        Some(Message::RefreshWorlds)
      ),
      widget::secondary_icon(
        Icon::Folder,
        t("worlds-open-folder"),
        Some(Message::Open(Folder::Saves))
      ),
      widget::secondary_icon(Icon::Import, t("worlds-import"), import.clone()),
    ]
    .spacing(8)
    .align_y(Center);

    let mut col = column![toolbar].spacing(12);
    if running {
      col = col.push(widget::notice(text(t("worlds-busy")), Tone::Neutral));
    }
    let list: Element<Message> = match &self.worlds {
      None => widget::loading(t("loading")),
      Some(Err(e)) => widget::notice(text(e.clone()), Tone::Bad),
      Some(Ok(worlds)) if worlds.is_empty() => {
        widget::empty(
          t("worlds-none-title"),
          t("worlds-none-body"),
          Some(widget::secondary(t("worlds-import"), import)),
        )
      },
      Some(Ok(worlds)) => {
        scrollable(
          column(worlds.iter().map(|world| {
            widget::card(world_row(world, running)).padding(0).into()
          }))
          .spacing(12),
        )
        .height(Fill)
        .into()
      },
    };
    col.push(list).height(Fill).into()
  }

  fn settings_tab<'a>(
    &'a self,
    instance: &'a Instance,
    shared: &'a Shared,
  ) -> Element<'a, Message> {
    let f = &self.form;
    let mut accounts = vec![AccountChoice::Active(
      shared
        .accounts
        .active
        .as_deref()
        .and_then(|u| shared.accounts.get(u))
        .map(|a| a.playername.clone()),
    )];
    accounts.extend(shared.accounts.accounts.iter().map(|a| {
      AccountChoice::Account {
        uid:  a.uid.clone(),
        name: a.playername.clone(),
      }
    }));

    let mods_label = f.mods_dir.as_ref().map_or_else(
      || t("instance-mods-dir-default"),
      |p| p.display().to_string(),
    );
    let mut mods_row = row![
      text(mods_label).size(13).width(Fill),
      widget::secondary_icon(
        Icon::Folder,
        t("common-choose-folder"),
        Some(Message::FormPickMods),
      ),
    ]
    .spacing(8)
    .align_y(Center);
    if f.mods_dir.is_some() {
      mods_row = mods_row.push(widget::icon_button(
        Icon::Close,
        t("common-reset"),
        Some(Message::FormModsDir(None)),
      ));
    }

    let data_hint = if instance.has_external_data() {
      t("instance-data-external")
    } else {
      t("instance-data-internal")
    };

    let general = column![
      widget::field(
        t("instances-name"),
        widget::input("", &f.name)
          .on_input(Message::FormName)
          .padding(8),
        None
      ),
      widget::field(
        t("instance-group"),
        widget::input("", &f.group)
          .on_input(Message::FormGroup)
          .padding(8),
        None
      ),
      widget::field(
        t("instance-notes"),
        text_editor(&f.notes)
          .on_action(Message::FormNotes)
          .style(style::editor)
          .height(120)
          .size(14),
        None
      ),
      widget::field(
        t("instances-game-version"),
        widget::select(game_choices(shared), f.game.clone(), Message::FormGame)
          .placeholder(t("instances-pick-game"))
          .width(Fill),
        None
      ),
      widget::field(
        t("instance-account"),
        widget::select(accounts, f.account.clone(), Message::FormAccount)
          .width(Fill),
        Some(t("instance-account-hint"))
      ),
      widget::field(
        t("instance-wrapper"),
        widget::input("gamemoderun", &f.wrapper)
          .on_input(Message::FormWrapper)
          .padding(8),
        Some(t("instance-wrapper-hint"))
      ),
      widget::field(
        t("instance-args"),
        widget::input("--connect server.example:42420", &f.args)
          .on_input(Message::FormArgs)
          .padding(8),
        Some(t("instance-args-hint"))
      ),
    ]
    .spacing(16)
    .width(Fill);
    let environment = column![
      widget::field(
        t("instance-env"),
        text_editor(&f.env)
          .style(style::editor)
          .on_action(Message::FormEnv)
          .height(110)
          .placeholder("KEY=value"),
        Some(t("instance-env-hint"))
      ),
      widget::field(
        t("instance-pre-launch"),
        widget::input("", &f.pre_launch)
          .on_input(Message::FormPreLaunch)
          .padding(8),
        Some(t("instance-hook-hint"))
      ),
      widget::field(
        t("instance-post-exit"),
        widget::input("", &f.post_exit)
          .on_input(Message::FormPostExit)
          .padding(8),
        Some(t("instance-hook-hint"))
      ),
      widget::field(
        t("instance-mods-dir"),
        mods_row,
        Some(t("instance-mods-dir-hint"))
      ),
      widget::field(
        t("instance-data-dir"),
        row![
          text(instance.data_dir().display().to_string())
            .size(13)
            .width(Fill),
          widget::icon_button(
            Icon::Folder,
            t("common-open-folder"),
            Some(Message::Open(Folder::Data))
          ),
        ]
        .align_y(Center),
        Some(data_hint)
      ),
    ]
    .spacing(16)
    .width(Fill);
    let mut form = column![row![general, environment].spacing(32)].spacing(16);
    if let Some(error) = &f.error {
      form = form.push(widget::notice(text(error.clone()), Tone::Bad));
    }
    form = form.push(
      row![
        space::horizontal(),
        widget::secondary(
          t("common-revert"),
          f.dirty.then_some(Message::Revert)
        ),
        widget::action(
          t("common-save"),
          t("common-saving"),
          f.saving,
          f.dirty.then_some(Message::Save)
        ),
      ]
      .spacing(8),
    );

    scrollable(column![widget::card(form)]).height(Fill).into()
  }

  fn confirm_view<'a>(
    confirm: &'a Confirm,
    instance: &'a Instance,
  ) -> Element<'a, Message> {
    match confirm {
      Confirm::RemoveMod {
        name, dependents, ..
      } => {
        let body = if dependents.is_empty() {
          t1("instance-remove-body", "name", name.clone())
        } else {
          t2(
            "instance-remove-body-deps",
            "name",
            name.clone(),
            "dependents",
            dependents.join(", "),
          )
        };
        widget::confirm(
          t("instance-remove-title"),
          body,
          t("common-remove"),
          true,
          Message::Confirmed,
          Message::CloseConfirm,
        )
      },
      Confirm::Delete => {
        let body = if instance.has_external_data() {
          t1(
            "instance-delete-body-external",
            "path",
            instance.data_dir().display().to_string(),
          )
        } else {
          t1(
            "instance-delete-body",
            "path",
            instance.dir.display().to_string(),
          )
        };
        widget::confirm(
          t1("instance-delete-title", "name", instance.name.clone()),
          body,
          t("instance-delete"),
          true,
          Message::Confirmed,
          Message::CloseConfirm,
        )
      },
      Confirm::Clone { name, options } => {
        widget::dialog(
          t("instance-clone-title"),
          column![
            widget::field(
              t("instances-name"),
              widget::input("", name)
                .on_input(Message::CloneName)
                .on_submit(Message::Confirmed)
                .padding(8),
              None
            ),
            checkbox(options.mods)
              .label(t("instance-clone-mods"))
              .on_toggle(Message::CloneMods),
            checkbox(options.game_settings)
              .label(t("instance-clone-game-settings"))
              .on_toggle(Message::CloneGameSettings),
            checkbox(options.mod_config)
              .label(t("instance-clone-mod-config"))
              .on_toggle(Message::CloneModConfig),
            checkbox(options.other_data)
              .label(t("instance-clone-other-data"))
              .on_toggle(Message::CloneOtherData),
            checkbox(options.saves)
              .label(t("instance-clone-saves"))
              .on_toggle(Message::CloneSaves),
          ]
          .spacing(12),
          row![
            widget::ghost(t("common-cancel"), Some(Message::CloseConfirm)),
            widget::action(
              t("instance-clone"),
              String::new(),
              false,
              (!name.trim().is_empty()).then_some(Message::Confirmed)
            ),
          ]
          .spacing(8),
          460.0,
        )
      },
      Confirm::Export { config, bundle_all } => {
        widget::dialog(
          t("instance-export-title"),
          column![
            text(t("instance-export-body")).size(13).style(style::muted),
            checkbox(*config)
              .label(t("instance-export-config"))
              .on_toggle(Message::ExportConfig),
            checkbox(*bundle_all)
              .label(t("instance-export-bundle"))
              .on_toggle(Message::ExportBundle),
          ]
          .spacing(12),
          row![
            widget::ghost(t("common-cancel"), Some(Message::CloseConfirm)),
            widget::action(
              t("instance-export-save"),
              String::new(),
              false,
              Some(Message::Confirmed)
            ),
          ]
          .spacing(8),
          500.0,
        )
      },
      Confirm::ForceWorldEdit { name } => {
        widget::confirm(
          t("worlds-force-title"),
          t1("worlds-force-body", "name", name.clone()),
          t("worlds-force-edit"),
          true,
          Message::Confirmed,
          Message::CloseConfirm,
        )
      },
      Confirm::DeleteWorld { file_name, name } => {
        widget::confirm(
          t1("worlds-delete-title", "name", name.clone()),
          t1("worlds-delete-body", "file", file_name.clone()),
          t("worlds-delete"),
          true,
          Message::Confirmed,
          Message::CloseConfirm,
        )
      },
    }
  }
}

fn mod_row<'a>(
  m: &'a InstalledMod,
  update: Option<&'a Update>,
  busy: bool,
) -> Element<'a, Message> {
  let id = m.mod_id().to_string();
  let mut badges = row![].spacing(6);
  if let Some(pin) = &m.lock.pin {
    badges = badges.push(widget::badge(
      t1("instance-pinned", "version", pin.clone()),
      Tone::Accent,
    ));
  }
  if m.lock.dependency {
    badges =
      badges.push(widget::badge(t("instance-dependency"), Tone::Neutral));
  }
  if !m.info.has_metadata {
    badges = badges.push(widget::badge(t("instance-no-metadata"), Tone::Warn));
  }
  if m.error.is_some() {
    badges = badges.push(widget::badge(t("instance-unreadable"), Tone::Bad));
  }
  if let Some(u) = update {
    badges = badges.push(widget::badge(
      t1(
        "instance-update-to",
        "version",
        u.release.version.clone().unwrap_or_default(),
      ),
      Tone::Good,
    ));
  }

  let version = if m.info.version.is_empty() {
    "?".to_string()
  } else {
    m.info.version.clone()
  };
  let pin = match &m.lock.pin {
    Some(_) => Some(Message::Pin(id.clone(), None)),
    None => {
      (!m.info.version.is_empty())
        .then(|| Message::Pin(id.clone(), Some(m.info.version.clone())))
    },
  };
  let (pin_icon, pin_label) = if m.lock.pin.is_some() {
    (Icon::Unpin, t("instance-unpin"))
  } else {
    (Icon::Pin, t("instance-pin"))
  };

  let mut actions = row![].spacing(2).align_y(Center);
  if update.is_some() {
    actions = actions.push(widget::icon_button(
      Icon::Update,
      t("instance-update"),
      (!busy).then(|| Message::UpdateOne(id.clone())),
    ));
  }
  actions = actions
    .push(widget::icon_button(
      Icon::Settings,
      t("mod-settings-edit"),
      Some(Message::ModSettings(settings::Message::Open(id.clone()))),
    ))
    .push(widget::icon_button(pin_icon, pin_label, pin))
    .push(widget::icon_button(
      Icon::Trash,
      t("common-remove"),
      (!busy).then(|| Message::AskRemove(id.clone())),
    ));

  container(
    row![
      checkbox(m.enabled).on_toggle_maybe((!busy).then(|| {
        let id = id.clone();
        move |on| Message::Toggle(id.clone(), on)
      })),
      column![
        row![text(m.display_name()).font(widget::bold()), badges]
          .spacing(8)
          .align_y(Center),
        text(format!("{} {}  |  {}", m.mod_id(), version, m.file_name))
          .size(12)
          .style(style::muted),
      ]
      .spacing(4)
      .width(Fill),
      actions,
    ]
    .spacing(12)
    .align_y(Center),
  )
  .padding([8, 14])
  .into()
}

fn world_row(w: &World, running: bool) -> Element<'_, Message> {
  let title = text(w.display_name()).font(widget::bold());
  let mut name = row![].spacing(8).align_y(Center);
  let mut details = vec![w.file_name.clone(), format_size(w.size)];
  if let Some(ms) = w.modified_ms {
    details.push(t1("worlds-saved", "when", format_time(ms)));
  }
  let seed = if let Some(info) = &w.info {
    name = match (&info.created_by, &info.created_version) {
      (Some(who), Some(version)) => {
        name.push(widget::tip(
          title,
          t2(
            "worlds-created",
            "who",
            who.clone(),
            "version",
            version.clone(),
          ),
        ))
      },
      _ => name.push(title),
    };
    if let Some(code) = &info.playstyle {
      name = name.push(widget::badge(playstyle_label(code), Tone::Accent));
    }
    if let Some(secs) = info.played_seconds {
      let ms = i64::try_from(secs.saturating_mul(1000)).unwrap_or(i64::MAX);
      details.push(t1("worlds-played", "time", format_duration(ms)));
    }
    if let Some(version) = &info.saved_version {
      details.push(version.clone());
    }
    info.seed
  } else {
    name = name.push(title).push(widget::tip(
      widget::badge(t("worlds-unreadable"), Tone::Warn),
      t("worlds-unreadable-hint"),
    ));
    None
  };

  let mut meta = row![text(details.join("  |  ")).size(12).style(style::muted)]
    .spacing(8)
    .align_y(Center);
  if let Some(seed) = seed {
    meta = meta.push(widget::tip(
      widget::link(
        t1("worlds-seed", "seed", seed.to_string()),
        Message::CopySeed(seed),
      ),
      t("worlds-copy-seed"),
    ));
  }

  let actions = row![
    widget::icon_button(
      Icon::Settings,
      t("worlds-edit"),
      w.info
        .as_ref()
        .map(|_| Message::EditWorld(w.file_name.clone())),
    ),
    widget::icon_button(
      Icon::Copy,
      t("worlds-duplicate"),
      (!running).then(|| Message::DuplicateWorld(w.file_name.clone())),
    ),
    widget::icon_button(
      Icon::Trash,
      t("worlds-delete"),
      (!running).then(|| Message::AskDeleteWorld(w.file_name.clone())),
    ),
  ]
  .spacing(2)
  .align_y(Center);

  container(
    row![column![name, meta].spacing(4).width(Fill), actions]
      .spacing(12)
      .align_y(Center),
  )
  .padding([8, 14])
  .into()
}

/// The game's English name for a playstyle code.
fn playstyle_label(code: &str) -> String {
  match code {
    "surviveandbuild" => t("playstyle-surviveandbuild"),
    "exploration" => t("playstyle-exploration"),
    "wildernesssurvival" => t("playstyle-wildernesssurvival"),
    "homosapiens" => t("playstyle-homosapiens"),
    "creativebuilding" => t("playstyle-creativebuilding"),
    other => other.to_string(),
  }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LogFile(PathBuf);

impl fmt::Display for LogFile {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let name = self
      .0
      .file_name()
      .map(|n| n.to_string_lossy().into_owned())
      .unwrap_or_default();
    match name
      .strip_prefix("launch-")
      .and_then(|n| n.strip_suffix(".log"))
    {
      Some(stamp) => {
        match stamp.parse::<i64>() {
          Ok(ms) => {
            f.write_str(&t1("instance-launch-log", "when", format_time(ms)))
          },
          Err(_) => f.write_str(&name),
        }
      },
      None => f.write_str(&name),
    }
  }
}

#[cfg(test)]
#[expect(
  clippy::unwrap_used,
  clippy::panic,
  reason = "test setup and assertions intentionally fail on error"
)]
mod tests {
  use lithic_core::{
    Paths,
    instance::NewInstance,
    modinfo::{Format, ModInfo},
    mods::LockEntry,
  };

  use super::*;

  fn setup() -> (tempfile::TempDir, Shared, String) {
    let dir = tempfile::tempdir().unwrap();
    let lithic = Lithic::new(Paths::rooted(dir.path())).unwrap();
    let instance = lithic
      .create_instance(NewInstance {
        name: "Test".into(),
        game_version: Some("1.21.5".into()),
        ..Default::default()
      })
      .unwrap();
    let mut shared = Shared::new(lithic);
    shared.instances.push(instance.clone());
    (dir, shared, instance.id)
  }

  #[test]
  fn form_round_trip_and_validation() {
    let (_d, shared, id) = setup();
    let mut state = State::new(&id, &shared);
    let mut shared = shared;
    assert!(!state.form.dirty);
    let _ = state.update(
      Message::FormArgs("--connect 'my host:1'".into()),
      &mut shared,
    );
    assert!(state.form.dirty);
    let parsed = state.form.parse().ok().unwrap();
    assert_eq!(parsed.args, ["--connect", "my host:1"]);

    let _ = state.update(Message::FormArgs("'open".into()), &mut shared);
    let _ = state.update(Message::Save, &mut shared);
    assert!(
      state.form.error.is_some(),
      "bad quoting is reported, not saved"
    );
    assert!(!state.form.saving);

    state.form.env = text_editor::Content::with_text("A=1\nnot a pair");
    state.form.args.clear();
    assert!(state.form.parse().is_err());
    state.form.env = text_editor::Content::with_text("A=1\n\nB = two=2");
    let parsed = state.form.parse().ok().unwrap();
    assert_eq!(parsed.env.get("B").map(String::as_str), Some(" two=2"));
  }

  #[test]
  fn form_save_completion_keeps_newer_edits() {
    let (_d, shared, id) = setup();
    let mut state = State::new(&id, &shared);
    let mut shared = shared;
    let _ = state.update(Message::FormName("before".into()), &mut shared);
    let identity = state.form.identity;
    let revision = state.form.revision;
    state.form.saving = true;
    let _ = state.update(Message::FormName("after".into()), &mut shared);
    let _ =
      state.update(Message::Saved(id, identity, revision, Ok(())), &mut shared);
    assert!(state.form.dirty);
    assert!(!state.form.saving);
    assert_eq!(state.form.name, "after");
  }

  #[test]
  fn remove_confirmation_lists_dependents() {
    let (_d, mut shared, id) = setup();
    let mut state = State::new(&id, &shared);
    let lib = InstalledMod {
      info:      ModInfo {
        mod_id: "lib".into(),
        name: "Lib".into(),
        ..Default::default()
      },
      path:      "/x/lib.zip".into(),
      file_name: "lib.zip".into(),
      format:    Format::Zip,
      enabled:   true,
      error:     None,
      lock:      LockEntry::default(),
    };
    let mut app = lib.clone();
    app.info.mod_id = "app".into();
    app.info.name = "App".into();
    app.info.dependencies.insert("lib".into(), "*".into());
    let _ = state.update(Message::ModsLoaded(Ok(vec![app, lib])), &mut shared);
    let _ = state.update(Message::AskRemove("lib".into()), &mut shared);
    match &state.confirm {
      Some(Confirm::RemoveMod { dependents, .. }) => {
        assert_eq!(dependents, &["App".to_string()]);
      },
      other => panic!("unexpected {other:?}"),
    }
    let _ = state.update(Message::CloseConfirm, &mut shared);
    assert!(state.confirm.is_none());
  }

  #[test]
  fn log_names_are_readable() {
    assert_eq!(
      LogFile("/x/client-main.log".into()).to_string(),
      "client-main.log"
    );
    assert!(
      LogFile("/x/launch-1700000000000.log".into())
        .to_string()
        .contains("2023")
    );
  }
}
