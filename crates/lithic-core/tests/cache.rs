#![expect(
  clippy::unwrap_used,
  reason = "isolated cache fixture and assertions"
)]

use std::sync::{
  Arc,
  atomic::{AtomicUsize, Ordering},
};

use lithic_core::{Freshness, Lithic, Paths, moddb::ModDb};
use serde_json::json;
use tokio::{
  io::{AsyncReadExt, AsyncWriteExt},
  net::TcpListener,
  sync::watch,
};

#[tokio::test]
async fn browsing_cache_expires_refreshes_and_invalidates_deleted_mods() {
  let dir = tempfile::tempdir().unwrap();
  let (body, server_body) = watch::channel(
    json!({"statuscode":"200","mod":{"modid":42,"name":"First","text":"<p>First description</p>"}}),
  );
  let requests = Arc::new(AtomicUsize::new(0));
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  let server_requests = Arc::clone(&requests);
  let server = tokio::spawn(async move {
    loop {
      let (mut socket, _) = listener.accept().await.unwrap();
      let mut request = Vec::new();
      let mut buffer = [0; 1024];
      while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
        let count = socket.read(&mut buffer).await.unwrap();
        if count == 0 {
          break;
        }
        request.extend_from_slice(&buffer[..count]);
      }
      if !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
        continue;
      }
      server_requests.fetch_add(1, Ordering::SeqCst);
      let response = server_body.borrow().to_string();
      let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: \
         {}\r\nConnection: close\r\n\r\n",
        response.len()
      );
      socket.write_all(header.as_bytes()).await.unwrap();
      socket.write_all(response.as_bytes()).await.unwrap();
    }
  });
  let mut lithic = Lithic::new(Paths::rooted(dir.path())).unwrap();
  lithic.moddb = ModDb::with_base(lithic.http.clone(), &base);
  assert_eq!(
    lithic
      .mod_details("42", Freshness::Cached)
      .await
      .unwrap()
      .details
      .name,
    "First"
  );
  body.send_replace(json!({"statuscode":"200","mod":{"modid":42,"name":"Updated","text":"<p>Updated description</p>"}}));
  assert_eq!(
    lithic
      .mod_details("42", Freshness::Cached)
      .await
      .unwrap()
      .details
      .name,
    "First"
  );
  assert_eq!(requests.load(Ordering::SeqCst), 1);
  assert_eq!(
    lithic
      .mod_details("42", Freshness::Refresh)
      .await
      .unwrap()
      .details
      .name,
    "Updated"
  );
  assert_eq!(requests.load(Ordering::SeqCst), 2);

  lithic
    .update_settings(|s| s.mods.index_max_age_hours = 0)
    .unwrap();
  body.send_replace(json!({"statuscode":"503"}));
  let offline = lithic.mod_details("42", Freshness::Cached).await.unwrap();
  assert_eq!(offline.details.text, "<p>Updated description</p>");
  assert!(
    offline
      .refresh_error
      .as_ref()
      .is_some_and(|error| error.contains("503"))
  );
  assert_eq!(requests.load(Ordering::SeqCst), 3);

  body.send_replace(json!({"statuscode":"404"}));
  assert!(matches!(
    lithic.mod_details("42", Freshness::Refresh).await,
    Err(lithic_core::Error::NotFound { .. })
  ));
  body.send_replace(json!({"statuscode":"503"}));
  assert!(lithic.mod_details("42", Freshness::Cached).await.is_err());
  assert!(
    lithic
      .mod_details("missing", Freshness::Cached)
      .await
      .is_err()
  );
  server.abort();
}

#[tokio::test]
async fn unknown_game_minor_does_not_fall_back_to_all_mods() {
  let dir = tempfile::tempdir().unwrap();
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  let server = tokio::spawn(async move {
    loop {
      let (mut socket, _) = listener.accept().await.unwrap();
      let mut request = Vec::new();
      let mut buffer = [0; 1024];
      while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
        let count = socket.read(&mut buffer).await.unwrap();
        if count == 0 {
          return;
        }
        request.extend_from_slice(&buffer[..count]);
      }
      let body = json!({
        "statuscode": "200",
        "gameversions": [{"tagid": 1, "name": "1.21.5"}],
        "mods": [{"modid": 42, "name": "Incompatible"}]
      })
      .to_string();
      let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: \
         close\r\n\r\n{body}",
        body.len()
      );
      socket.write_all(response.as_bytes()).await.unwrap();
    }
  });
  let mut lithic = Lithic::new(Paths::rooted(dir.path())).unwrap();
  lithic.moddb = ModDb::with_base(lithic.http.clone(), base);

  let index = lithic
    .mod_index_for(Some((1, 99)), Freshness::Refresh)
    .await
    .unwrap();

  server.abort();
  assert!(index.mods.is_empty());
  assert!(index.refresh_error.is_none());
}
