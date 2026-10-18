use iced::{
  Element,
  Fill,
  Task,
  widget::{button, image, markdown, rich_text},
};

use crate::{
  app::{Message as AppMessage, Shared},
  screen::browse::{Logo, Message},
};

pub fn parse(html: &str) -> markdown::Content {
  let source = htmd::convert(html)
    .unwrap_or_else(|_| lithic_core::moddb::html_to_text(html, 100));
  markdown::Content::parse(&source)
}

/// Only web URLs from untrusted mod content may be opened or fetched.
pub fn web_url(url: &str) -> Option<String> {
  if url.starts_with("https://") || url.starts_with("http://") {
    Some(url.to_string())
  } else if url.starts_with("//") {
    Some(format!("https:{url}"))
  } else if url.starts_with('/') {
    Some(format!("{}{url}", lithic_core::moddb::SITE_BASE))
  } else {
    None
  }
}

pub fn load_images(
  content: &markdown::Content,
  shared: &mut Shared,
  wrap: fn(Message) -> AppMessage,
) -> Task<AppMessage> {
  let mut tasks = Vec::new();
  for key in content.images() {
    if shared.logos.contains_key(key) {
      continue;
    }
    let Some(url) = web_url(key) else {
      continue;
    };
    shared.logos.insert(key.clone(), Logo::Loading);
    let http = shared.lithic.http.clone();
    let key = key.clone();
    tasks.push(Task::perform(
      async move { http.get_bytes(&url).await.ok() },
      move |bytes| wrap(Message::Logo(key, bytes)),
    ));
  }
  Task::batch(tasks)
}

pub fn view<'a>(
  content: &'a markdown::Content,
  shared: &'a Shared,
  open: fn(String) -> Message,
) -> Element<'a, Message> {
  struct Viewer<'a>(&'a Shared);
  impl<'a> markdown::Viewer<'a, Option<String>> for Viewer<'a> {
    fn on_link_click(url: String) -> Option<String> {
      web_url(&url)
    }
    fn image(
      &self,
      settings: markdown::Settings,
      url: &'a String,
      _title: &'a str,
      alt: &markdown::Text,
    ) -> Element<'a, Option<String>> {
      let body: Element<Option<String>> = match self.0.logos.get(url) {
        Some(Logo::Ready(handle)) => image(handle.clone()).width(Fill).into(),
        _ => rich_text(alt.spans(settings.style)).into(),
      };
      button(body)
        .on_press_maybe(web_url(url).map(Some))
        .style(button::text)
        .into()
    }
  }
  let settings =
    super::screen::settings::resolve_theme(&shared.settings.gui, None);
  markdown::view_with(content.items(), settings, &Viewer(shared))
    .map(move |url| url.map_or(Message::Ignore, open))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn untrusted_links_cannot_open_local_resources() {
    for url in [
      "file:///etc/passwd",
      "javascript:alert(1)",
      "data:text/html,x",
      "../secret",
    ] {
      assert!(web_url(url).is_none());
    }
    assert_eq!(
      web_url("/carryon").as_deref(),
      Some("https://mods.vintagestory.at/carryon")
    );
    assert_eq!(
      web_url("//example.com/image.png").as_deref(),
      Some("https://example.com/image.png")
    );
  }
}
