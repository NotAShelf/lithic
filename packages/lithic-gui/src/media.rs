use std::{path::PathBuf, time::Duration};

use iced::{Task, widget::image::Handle};
use lithic_core::{Lithic, fsutil, http::hex};
use md5::{Digest, Md5};

use crate::{app::Message as AppMessage, screen::browse::Message};

const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

pub fn task(
  lithic: Lithic,
  url: String,
  wrap: fn(Message) -> AppMessage,
) -> Task<AppMessage> {
  let key = url.clone();
  Task::perform(async move { load(&lithic, &url).await }, move |handle| {
    wrap(Message::Logo(key, handle))
  })
}

async fn decode(bytes: Vec<u8>, cache: Option<PathBuf>) -> Option<Handle> {
  tokio::task::spawn_blocking(move || {
    let decoded = image::load_from_memory(&bytes).ok()?;
    if let Some(path) = cache
      && let Err(error) = fsutil::write_atomic(&path, &bytes)
    {
      tracing::warn!("could not cache image: {error}");
    }
    let rgba = decoded.into_rgba8();
    Some(Handle::from_rgba(
      rgba.width(),
      rgba.height(),
      rgba.into_raw(),
    ))
  })
  .await
  .ok()
  .flatten()
}

async fn load(lithic: &Lithic, url: &str) -> Option<Handle> {
  let url = crate::rich::web_url(url)?;
  let path = lithic
    .paths
    .cache
    .join("images")
    .join(hex(&Md5::digest(url.as_bytes())));
  let recent = tokio::fs::metadata(&path)
    .await
    .ok()
    .and_then(|m| m.modified().ok())
    .and_then(|time| time.elapsed().ok())
    .is_some_and(|age| age < MAX_AGE);
  let cached = match tokio::fs::read(&path).await {
    Ok(bytes) => decode(bytes, None).await,
    Err(_) => None,
  };
  if recent && cached.is_some() {
    return cached;
  }
  let bytes = match lithic.http.get_bytes(&url).await {
    Ok(bytes) => bytes,
    Err(_) => return cached,
  };
  decode(bytes, Some(path)).await.or(cached)
}

#[cfg(test)]
#[expect(
  clippy::unwrap_used,
  reason = "isolated image cache fixture and assertions"
)]
mod tests {
  use std::{
    io::Cursor,
    sync::{
      Arc,
      atomic::{AtomicUsize, Ordering},
    },
  };

  use lithic_core::Paths;
  use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::watch,
  };

  use super::*;

  fn assert_pixels(handle: Option<Handle>) {
    assert!(
      matches!(handle, Some(Handle::Rgba { width: 2, height: 1, pixels, .. }) if pixels.as_ref() == [10, 20, 30, 255, 10, 20, 30, 255])
    );
  }

  #[tokio::test]
  async fn invalid_images_can_retry_and_persisted_pixels_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::rooted(dir.path());
    let lithic = Lithic::new(paths.clone()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/logo.png", listener.local_addr().unwrap());
    let (body, response) = watch::channel(b"invalid image".to_vec());
    let requests = Arc::new(AtomicUsize::new(0));
    let server_requests = Arc::clone(&requests);
    let server = tokio::spawn(async move {
      loop {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buffer = [0; 8192];
        socket.read(&mut buffer).await.unwrap();
        server_requests.fetch_add(1, Ordering::SeqCst);
        let bytes = response.borrow().clone();
        let header = format!(
          "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
          bytes.len()
        );
        socket.write_all(header.as_bytes()).await.unwrap();
        socket.write_all(&bytes).await.unwrap();
      }
    });
    assert!(load(&lithic, &url).await.is_none());
    let mut png = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
      2,
      1,
      image::Rgba([10, 20, 30, 255]),
    ))
    .write_to(&mut png, image::ImageFormat::Png)
    .unwrap();
    body.send_replace(png.into_inner());
    assert_pixels(load(&lithic, &url).await);
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    let path = paths
      .cache
      .join("images")
      .join(hex(&Md5::digest(url.as_bytes())));
    tokio::fs::write(path, b"corrupt cached image")
      .await
      .unwrap();
    assert_pixels(load(&lithic, &url).await);
    assert_eq!(requests.load(Ordering::SeqCst), 3);
    server.abort();
    let restarted = Lithic::new(paths).unwrap();
    assert_pixels(load(&restarted, &url).await);
    assert_eq!(requests.load(Ordering::SeqCst), 3);
  }
}
