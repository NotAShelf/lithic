use std::{
  collections::BTreeMap,
  fmt,
  path::{Path, PathBuf},
  sync::atomic::{AtomicU64, Ordering},
};

use iced::{
  Element,
  Fill,
  Font,
  Task,
  widget::{checkbox, column, scrollable, text, text_editor},
};
use lithic_core::modconfig::{Format, ModConfig};
use serde_json::Value;

use crate::{
  app::{Message as AppMessage, Shared},
  i18n::{t, t1},
  style::{self, Tone},
  task::blocking,
  widget,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice(pub PathBuf);

impl fmt::Display for Choice {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(&self.0.display().to_string())
  }
}

static NEXT_EDITOR_IDENTITY: AtomicU64 = AtomicU64::new(1);

fn next_editor_identity() -> u64 {
  NEXT_EDITOR_IDENTITY.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug)]
struct Editor {
  mod_id:   String,
  files:    Vec<ModConfig>,
  identity: u64,
  selected: Option<PathBuf>,
  json:     Option<Value>,
  inputs:   BTreeMap<Vec<String>, String>,
  raw:      text_editor::Content,
  loaded:   bool,
  revision: u64,
  dirty:    bool,
  saving:   bool,
  error:    Option<String>,
}

impl Editor {
  fn new(mod_id: String, files: Vec<ModConfig>, identity: u64) -> Self {
    let selected = files
      .iter()
      .find(|file| {
        file
          .path
          .display()
          .to_string()
          .to_lowercase()
          .contains(&mod_id.to_lowercase())
      })
      .map(|file| file.path.clone());
    Self {
      mod_id,
      files,
      identity,
      selected,
      json: None,
      inputs: BTreeMap::new(),
      raw: text_editor::Content::new(),
      loaded: false,
      revision: 0,
      dirty: false,
      saving: false,
      error: None,
    }
  }

  fn choice(&self) -> Option<Choice> {
    self.selected.clone().map(Choice)
  }

  fn select(&mut self, path: PathBuf, identity: u64) {
    self.identity = identity;
    self.selected = Some(path);
    self.json = None;
    self.inputs.clear();
    self.raw = text_editor::Content::new();
    self.loaded = false;
    self.revision = 0;
    self.dirty = false;
    self.saving = false;
    self.error = None;
  }

  fn selected_file(&self) -> Option<&ModConfig> {
    self
      .files
      .iter()
      .find(|file| Some(&file.path) == self.selected.as_ref())
  }
}

#[derive(Debug, Default)]
pub struct State {
  files:  Option<Result<Vec<ModConfig>, String>>,
  editor: Option<Editor>,
}

#[derive(Debug, Clone)]
pub struct SaveResult {
  instance: String,
  identity: u64,
  revision: u64,
  path:     PathBuf,
  result:   Result<String, String>,
}

#[derive(Debug, Clone)]
pub enum Message {
  Loaded(String, Result<Vec<ModConfig>, String>),
  Open(String),
  Close,
  Discard,
  Select(Choice),
  FileLoaded(String, u64, PathBuf, Result<String, String>),
  Field(Vec<String>, String),
  Raw(text_editor::Action),
  Save,
  Saved(SaveResult),
}

pub fn load(shared: &Shared, id: &str) -> Task<AppMessage> {
  let lithic = shared.lithic.clone();
  let id = id.to_string();
  let message_id = id.clone();
  Task::perform(
    blocking(move || lithic.mod_configs(&lithic.instance(&id)?)),
    move |result| {
      AppMessage::Instance(super::Message::ModSettings(Message::Loaded(
        message_id, result,
      )))
    },
  )
}
impl State {
  pub fn update(
    &mut self,
    message: Message,
    shared: &mut Shared,
    id: &str,
  ) -> Task<AppMessage> {
    match message {
      Message::Loaded(instance, result) => {
        if instance == id {
          self.files = Some(result);
        }
      },
      Message::Open(mod_id) => {
        let files = match &self.files {
          Some(Ok(files)) if !files.is_empty() => files.clone(),
          Some(Ok(_)) => return shared.toasts.info(t("mod-settings-none")),
          _ => return shared.toasts.info(t("mod-settings-loading")),
        };
        let identity = next_editor_identity();
        let editor = Editor::new(mod_id, files, identity);
        let path = editor.selected.clone();
        self.editor = Some(editor);
        if let Some(path) = path {
          return Self::load_file(shared, id, identity, path);
        }
      },
      Message::Close => {
        if self.editor.as_ref().is_some_and(|editor| editor.dirty) {
          return shared.toasts.warning(t("mod-settings-unsaved"));
        }
        self.editor = None;
      },
      Message::Discard => self.editor = None,
      Message::Select(choice) => {
        let identity = next_editor_identity();
        let Some(editor) = &mut self.editor else {
          return Task::none();
        };
        if editor.saving {
          return Task::none();
        }
        if editor.dirty {
          return shared.toasts.warning(t("mod-settings-unsaved"));
        }
        let path = choice.0;
        editor.select(path.clone(), identity);
        return Self::load_file(shared, id, identity, path);
      },
      Message::FileLoaded(instance, identity, path, result) => {
        return self.file_loaded(id, &instance, identity, &path, result);
      },
      Message::Field(path, value) => {
        if let Some(editor) = &mut self.editor
          && let Some(json) = &mut editor.json
        {
          editor.inputs.insert(path.clone(), value.clone());
          editor.revision = editor.revision.wrapping_add(1);
          editor.dirty = true;
          editor.error = None;
          if let Err(error) = set_json_value(json, &path, &value) {
            editor.error = Some(error);
          }
        }
      },
      Message::Raw(action) => {
        if let Some(editor) = &mut self.editor {
          if !editor.loaded {
            return Task::none();
          }
          if action.is_edit() {
            editor.revision = editor.revision.wrapping_add(1);
            editor.dirty = true;
            editor.error = None;
          }
          editor.raw.perform(action);
        }
      },
      Message::Save => return self.save(shared, id),
      Message::Saved(saved) => return self.saved(shared, id, saved),
    }
    Task::none()
  }

  fn file_loaded(
    &mut self,
    id: &str,
    instance: &str,
    identity: u64,
    path: &Path,
    result: Result<String, String>,
  ) -> Task<AppMessage> {
    if instance != id {
      return Task::none();
    }
    let Some(editor) = &mut self.editor else {
      return Task::none();
    };
    if editor.identity != identity || editor.selected.as_deref() != Some(path) {
      return Task::none();
    }
    match result {
      Ok(contents) => {
        editor.loaded = true;
        editor.revision = 0;
        editor.dirty = false;
        editor.saving = false;
        editor.error = None;
        if editor
          .selected_file()
          .is_some_and(|file| file.format == Format::Json)
        {
          match serde_json::from_str(&contents) {
            Ok(value) => {
              editor.inputs = json_inputs(&value, Vec::new());
              editor.json = Some(value);
            },
            Err(error) => {
              editor.json = None;
              editor.raw = text_editor::Content::with_text(&contents);
              editor.error = Some(t1(
                "mod-settings-invalid-json",
                "error",
                error.to_string(),
              ));
            },
          }
        } else {
          editor.json = None;
          editor.raw = text_editor::Content::with_text(&contents);
        }
      },
      Err(error) => editor.error = Some(error),
    }
    Task::none()
  }

  fn save(&mut self, shared: &Shared, id: &str) -> Task<AppMessage> {
    let Some(editor) = &mut self.editor else {
      return Task::none();
    };
    let Some(path) = editor.selected.clone() else {
      return Task::none();
    };
    if editor.saving || !editor.loaded {
      return Task::none();
    }
    let contents = if let Some(json) = &editor.json {
      let mut committed = json.clone();
      for (path, value) in &editor.inputs {
        if let Err(error) = set_json_value(&mut committed, path, value) {
          editor.error = Some(error);
          return Task::none();
        }
      }
      match serde_json::to_string_pretty(&committed) {
        Ok(text) => format!("{text}\n"),
        Err(error) => {
          editor.error = Some(error.to_string());
          return Task::none();
        },
      }
    } else {
      editor.raw.text()
    };
    editor.saving = true;
    let identity = editor.identity;
    let revision = editor.revision;
    let message_path = path.clone();
    let message_id = id.to_string();
    let lithic = shared.lithic.clone();
    let work_id = id.to_string();
    Task::perform(
      blocking(move || {
        let instance = lithic.instance(&work_id)?;
        lithic
          .write_mod_config(&instance, &path, &contents)
          .map(|()| contents)
      }),
      move |result| {
        AppMessage::Instance(super::Message::ModSettings(Message::Saved(
          SaveResult {
            instance: message_id,
            identity,
            revision,
            path: message_path,
            result,
          },
        )))
      },
    )
  }

  fn saved(
    &mut self,
    shared: &mut Shared,
    id: &str,
    saved: SaveResult,
  ) -> Task<AppMessage> {
    let SaveResult {
      instance,
      identity,
      revision,
      path,
      result,
    } = saved;
    if instance != id {
      return Task::none();
    }
    let Some(editor) = &mut self.editor else {
      return Task::none();
    };
    if editor.identity != identity
      || editor.selected.as_deref() != Some(path.as_path())
      || !editor.saving
    {
      return Task::none();
    }
    match result {
      Ok(contents) => {
        editor.saving = false;
        if editor.revision == revision {
          editor.dirty = false;
          editor.error = None;
          if editor.json.is_none() {
            editor.raw = text_editor::Content::with_text(&contents);
          }
        }
        shared.toasts.success(t("mod-settings-saved"))
      },
      Err(error) => {
        editor.saving = false;
        editor.error = Some(error);
        Task::none()
      },
    }
  }

  fn load_file(
    shared: &Shared,
    id: &str,
    identity: u64,
    path: PathBuf,
  ) -> Task<AppMessage> {
    let lithic = shared.lithic.clone();
    let message_id = id.to_string();
    let work_id = message_id.clone();
    let message_path = path.clone();
    Task::perform(
      blocking(move || {
        let instance = lithic.instance(&work_id)?;
        lithic.read_mod_config(&instance, &path)
      }),
      move |result| {
        AppMessage::Instance(super::Message::ModSettings(Message::FileLoaded(
          message_id,
          identity,
          message_path,
          result,
        )))
      },
    )
  }
  pub fn view(&self) -> Option<Element<'_, Message>> {
    let editor = self.editor.as_ref()?;
    let choices: Vec<Choice> = editor
      .files
      .iter()
      .map(|file| Choice(file.path.clone()))
      .collect();
    let mut body = column![
      text(t1("mod-settings-body", "mod", editor.mod_id.clone()))
        .size(13)
        .style(style::muted),
      widget::field(
        t("mod-settings-file"),
        widget::select(choices, editor.choice(), Message::Select).width(Fill),
        None,
      ),
    ]
    .spacing(12);
    let content: Element<Message> = if editor.selected.is_none() {
      widget::empty(
        t("mod-settings-choose-title"),
        t("mod-settings-choose-body"),
        None,
      )
    } else if !editor.loaded {
      widget::loading(t("loading"))
    } else if let Some(json) = &editor.json {
      scrollable(
        widget::card(json_fields(json, &editor.inputs, Vec::new())).padding(12),
      )
      .height(460)
      .into()
    } else {
      text_editor(&editor.raw)
        .style(style::editor)
        .on_action(Message::Raw)
        .height(460)
        .font(Font::MONOSPACE)
        .into()
    };
    body = body.push(content);
    if let Some(error) = &editor.error {
      body = body.push(widget::notice(text(error.clone()), Tone::Bad));
    }
    Some(widget::dialog(
      t("mod-settings-title"),
      body,
      iced::widget::row![
        widget::ghost(t("common-close"), Some(Message::Close)),
        widget::ghost(t("mod-settings-discard"), Some(Message::Discard)),
        widget::action(
          t("common-save"),
          t("common-saving"),
          editor.saving,
          (editor.dirty && editor.loaded).then_some(Message::Save),
        ),
      ]
      .spacing(8),
      760.0,
    ))
  }
}

fn json_inputs(
  value: &Value,
  path: Vec<String>,
) -> BTreeMap<Vec<String>, String> {
  let mut inputs = BTreeMap::new();
  match value {
    Value::Object(object) => {
      for (key, child) in object {
        let mut child_path = path.clone();
        child_path.push(key.clone());
        inputs.extend(json_inputs(child, child_path));
      }
    },
    Value::Array(array) => {
      for (index, child) in array.iter().enumerate() {
        let mut child_path = path.clone();
        child_path.push(index.to_string());
        inputs.extend(json_inputs(child, child_path));
      }
    },
    Value::String(text) => {
      inputs.insert(path, text.clone());
    },
    Value::Number(number) => {
      inputs.insert(path, number.to_string());
    },
    Value::Bool(_) | Value::Null => {},
  }
  inputs
}

fn json_fields<'a>(
  value: &'a Value,
  inputs: &'a BTreeMap<Vec<String>, String>,
  path: Vec<String>,
) -> Element<'a, Message> {
  match value {
    Value::Object(object) => {
      let mut fields = column![].spacing(14).width(Fill);
      for (key, child) in object {
        let mut child_path = path.clone();
        child_path.push(key.clone());
        let label = key.as_str();
        if child.is_object() || child.is_array() {
          fields = fields.push(
            column![
              text(label).size(14).shaping(text::Shaping::Advanced),
              json_fields(child, inputs, child_path)
            ]
            .spacing(6),
          );
        } else {
          fields = fields.push(
            column![
              text(label).size(14).shaping(text::Shaping::Advanced),
              json_leaf(child, inputs, child_path),
            ]
            .spacing(6),
          );
        }
      }
      fields.into()
    },
    Value::Array(array) => {
      let mut fields = column![].spacing(14).width(Fill);
      for (index, child) in array.iter().enumerate() {
        let mut child_path = path.clone();
        child_path.push(index.to_string());
        let label = format!("{} {}", t("mod-settings-item"), index + 1);
        if child.is_object() || child.is_array() {
          fields = fields.push(
            column![
              text(label).size(14).shaping(text::Shaping::Advanced),
              json_fields(child, inputs, child_path)
            ]
            .spacing(6),
          );
        } else {
          fields = fields.push(
            column![
              text(label).size(14).shaping(text::Shaping::Advanced),
              json_leaf(child, inputs, child_path),
            ]
            .spacing(6),
          );
        }
      }
      fields.into()
    },
    _ => json_leaf(value, inputs, path),
  }
}

fn json_leaf<'a>(
  value: &'a Value,
  inputs: &'a BTreeMap<Vec<String>, String>,
  path: Vec<String>,
) -> Element<'a, Message> {
  match value {
    Value::Bool(on) => {
      checkbox(*on)
        .label(t("mod-settings-enabled"))
        .on_toggle(move |on| Message::Field(path.clone(), on.to_string()))
        .into()
    },
    Value::String(_) | Value::Number(_) => {
      let current = inputs.get(&path).map_or("", String::as_str);
      let control = widget::input("", current)
        .size(14)
        .on_input(move |value| Message::Field(path.clone(), value))
        .padding(8);
      if value.is_string()
        && (current.chars().count() > 60 || current.contains('\n'))
      {
        column![
          text(current)
            .size(14)
            .shaping(text::Shaping::Advanced)
            .width(Fill),
          control,
        ]
        .spacing(6)
        .width(Fill)
        .into()
      } else {
        control.into()
      }
    },
    Value::Null => text(t("mod-settings-null")).style(style::muted).into(),
    Value::Object(_) | Value::Array(_) => json_fields(value, inputs, path),
  }
}

fn set_json_value(
  root: &mut Value,
  path: &[String],
  input: &str,
) -> Result<(), String> {
  if path.is_empty() {
    *root = parse_json_input(root, input)?;
    return Ok(());
  }
  let mut current = root;
  for component in &path[..path.len() - 1] {
    current = match current {
      Value::Object(object) => {
        object
          .get_mut(component)
          .ok_or_else(|| t("mod-settings-field-missing"))?
      },
      Value::Array(array) => {
        let index = component
          .parse::<usize>()
          .map_err(|_| t("mod-settings-field-invalid"))?;
        array
          .get_mut(index)
          .ok_or_else(|| t("mod-settings-field-missing"))?
      },
      _ => return Err(t("mod-settings-field-invalid")),
    };
  }
  let Some(last) = path.last() else {
    return Err(t("mod-settings-field-invalid"));
  };
  let target = match current {
    Value::Object(object) => {
      object
        .get_mut(last)
        .ok_or_else(|| t("mod-settings-field-missing"))?
    },
    Value::Array(array) => {
      let index = last
        .parse::<usize>()
        .map_err(|_| t("mod-settings-field-invalid"))?;
      array
        .get_mut(index)
        .ok_or_else(|| t("mod-settings-field-missing"))?
    },
    _ => return Err(t("mod-settings-field-invalid")),
  };
  *target = parse_json_input(target, input)?;
  Ok(())
}

fn parse_json_input(existing: &Value, input: &str) -> Result<Value, String> {
  match existing {
    Value::Bool(_) => {
      input
        .parse::<bool>()
        .map(Value::Bool)
        .map_err(|_| t("mod-settings-bool-invalid"))
    },
    Value::Number(number) if number.is_i64() => {
      input
        .parse::<i64>()
        .map(|value| Value::Number(value.into()))
        .map_err(|_| t("mod-settings-number-invalid"))
    },
    Value::Number(number) if number.is_u64() => {
      input
        .parse::<u64>()
        .map(|value| Value::Number(value.into()))
        .map_err(|_| t("mod-settings-number-invalid"))
    },
    Value::Number(_) => {
      input
        .parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64)
        .map(Value::Number)
        .ok_or_else(|| t("mod-settings-number-invalid"))
    },
    Value::String(_) => Ok(Value::String(input.to_string())),
    Value::Null => Ok(Value::Null),
    Value::Object(_) | Value::Array(_) => Err(t("mod-settings-field-invalid")),
  }
}

#[cfg(test)]
#[expect(
  clippy::unwrap_used,
  reason = "test setup and assertions intentionally fail on error"
)]
mod tests {
  use serde_json::json;

  use super::*;

  #[test]
  fn preserves_unsigned_json_numbers() {
    let mut value = json!({"count": 18_446_744_073_709_551_615u64});
    set_json_value(&mut value, &["count".into()], "18446744073709551614")
      .unwrap();
    assert_eq!(value["count"].as_u64(), Some(18_446_744_073_709_551_614));
  }

  #[test]
  fn rejects_invalid_numeric_drafts_without_mutating_json() {
    let mut value = json!({"count": 12});
    assert!(set_json_value(&mut value, &["count".into()], "-").is_err());
    assert_eq!(value["count"].as_i64(), Some(12));
  }
  #[test]
  fn save_completion_keeps_edits_made_while_writing() {
    let dir = tempfile::tempdir().unwrap();
    let lithic =
      lithic_core::Lithic::new(lithic_core::Paths::rooted(dir.path())).unwrap();
    let mut shared = Shared::new(lithic);
    let path = PathBuf::from("example.json");
    let identity = 7;
    let mut state = State {
      files:  None,
      editor: Some(Editor::new(
        "example".into(),
        vec![ModConfig {
          path:        path.clone(),
          format:      Format::Json,
          size:        0,
          modified_ms: None,
        }],
        identity,
      )),
    };
    let _ = state.update(
      Message::FileLoaded(
        "instance".into(),
        identity,
        path.clone(),
        Ok(r#"{"enabled":false}"#.into()),
      ),
      &mut shared,
      "instance",
    );
    let _ = state.update(
      Message::Field(vec!["enabled".into()], "true".into()),
      &mut shared,
      "instance",
    );
    let saved_revision = state.editor.as_ref().unwrap().revision;
    state.editor.as_mut().unwrap().saving = true;
    let _ = state.update(
      Message::Field(vec!["enabled".into()], "false".into()),
      &mut shared,
      "instance",
    );
    let _ = state.update(
      Message::Saved(SaveResult {
        instance: "instance".into(),
        identity,
        revision: saved_revision,
        path,
        result: Ok(r#"{"enabled":true}"#.into()),
      }),
      &mut shared,
      "instance",
    );
    let editor = state.editor.as_ref().unwrap();
    assert!(editor.dirty);
    assert!(!editor.saving);
    assert_eq!(editor.json.as_ref().unwrap()["enabled"], false);
  }

  #[test]
  fn stale_file_completion_cannot_replace_new_editor() {
    let dir = tempfile::tempdir().unwrap();
    let lithic =
      lithic_core::Lithic::new(lithic_core::Paths::rooted(dir.path())).unwrap();
    let mut shared = Shared::new(lithic);
    let path = PathBuf::from("example.json");
    let mut state = State {
      files:  None,
      editor: Some(Editor::new(
        "example".into(),
        vec![ModConfig {
          path:        path.clone(),
          format:      Format::Json,
          size:        0,
          modified_ms: None,
        }],
        2,
      )),
    };
    let _ = state.update(
      Message::FileLoaded(
        "instance".into(),
        1,
        path,
        Ok(r#"{"value":"old"}"#.into()),
      ),
      &mut shared,
      "instance",
    );
    assert!(!state.editor.as_ref().unwrap().loaded);
  }
}
