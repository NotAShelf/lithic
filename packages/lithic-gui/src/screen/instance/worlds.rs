use iced::{
  Element,
  widget::{column, text},
};
use lithic_core::world::World;

use crate::{i18n::t, style::Tone, widget};

#[derive(Debug)]
pub struct Form {
  pub file_name: String,
  pub name:      String,
  pub seed:      String,
  pub dirty:     bool,
  pub saving:    bool,
  pub error:     Option<String>,
}

impl Form {
  pub fn from(world: &World) -> Option<Self> {
    let info = world.info.as_ref()?;
    Some(Self {
      file_name: world.file_name.clone(),
      name:      info.name.clone(),
      seed:      info.seed.map_or_else(String::new, |seed| seed.to_string()),
      dirty:     false,
      saving:    false,
      error:     None,
    })
  }

  pub fn parse(&self) -> Result<(String, i32), String> {
    let name = self.name.trim();
    if name.is_empty() {
      return Err(t("worlds-name-required"));
    }
    let seed = self
      .seed
      .trim()
      .parse::<i32>()
      .map_err(|_| t("worlds-seed-invalid"))?;
    Ok((name.to_string(), seed))
  }
}

pub fn view<'a>(form: &'a Form) -> Element<'a, super::Message> {
  let mut body = column![
    text(t("worlds-edit-body"))
      .size(13)
      .style(crate::style::muted),
    widget::field(
      t("worlds-name"),
      widget::input("Adventure", &form.name)
        .on_input(super::Message::WorldName)
        .padding(8),
      None,
    ),
    widget::field(
      t("worlds-seed-value"),
      widget::input("0", &form.seed)
        .on_input(super::Message::WorldSeed)
        .padding(8),
      Some(t("worlds-seed-hint")),
    ),
  ]
  .spacing(12);
  if let Some(error) = &form.error {
    body = body.push(widget::notice(text(error.clone()), Tone::Bad));
  }
  widget::dialog(
    t("worlds-edit-title"),
    body,
    iced::widget::row![
      widget::ghost(t("common-cancel"), Some(super::Message::CancelWorldEdit)),
      widget::action(
        t("common-save"),
        t("common-saving"),
        form.saving,
        form.dirty.then_some(super::Message::SaveWorld),
      ),
    ]
    .spacing(8),
    520.0,
  )
}
