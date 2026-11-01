#![expect(
  clippy::unwrap_used,
  reason = "test setup and assertions intentionally fail on error"
)]

use tokio::process::Command;

#[tokio::test]
async fn gui_text_as_a_command_value_stays_in_the_cli() {
  let output = Command::new(env!("CARGO_BIN_EXE_lithic"))
    .args(["instance", "edit", "--args", "--gui", "--invalid-flag"])
    .env("DISPLAY", "")
    .env("WAYLAND_DISPLAY", "")
    .output()
    .await
    .unwrap();
  assert_eq!(output.status.code(), Some(2));
  assert!(String::from_utf8_lossy(&output.stderr).contains("--invalid-flag"));
}
