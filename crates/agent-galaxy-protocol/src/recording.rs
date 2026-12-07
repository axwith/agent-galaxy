//! Android screen recording to owner-only `0600` MP4 files.
//!
//! Uses `adb shell screenrecord` with clean on-device `pkill -INT -x screenrecord` ->
//! `child.wait()` shutdown order so the MP4 `moov` atom always finalizes cleanly.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::adb::AdbClient;
use crate::error::{ProtocolError, ProtocolResult};

const MOCK_MP4_BYTES: &[u8] =
    b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom\x00\x00\x00\x08free";

struct ActiveRecording {
    method: String,
    serial: String,
    output_path: PathBuf,
    started_at: Instant,
    max_seconds: f64,
    remote_tmp: Option<String>,
    child: Option<Child>,
    adb: Option<AdbClient>,
}

/// Manages active MP4 screen recording sessions.
#[derive(Clone)]
pub struct ScreenRecorder {
    runtime_dir: PathBuf,
    mock: bool,
    active: Arc<Mutex<Option<ActiveRecording>>>,
}

impl ScreenRecorder {
    pub fn new(runtime_dir: PathBuf, mock: bool) -> Self {
        Self {
            runtime_dir,
            mock,
            active: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn start(
        &self,
        adb: Option<&AdbClient>,
        serial: &str,
        output_path: Option<PathBuf>,
        max_seconds: f64,
    ) -> ProtocolResult<serde_json::Value> {
        let mut guard = self.active.lock().await;
        if guard.is_some() {
            return Err(ProtocolError::coded(
                "RECORDING_ALREADY_ACTIVE",
                "A screen recording is already active; stop it first.",
            ));
        }

        let capped_secs = max_seconds.clamp(1.0, 180.0);
        let rec_dir = self.runtime_dir.join("recordings");
        std::fs::create_dir_all(&rec_dir)?;
        let short = Uuid::new_v4().simple().to_string();
        let target =
            output_path.unwrap_or_else(|| rec_dir.join(format!("rec_{}.mp4", &short[..8])));
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }

        if self.mock {
            *guard = Some(ActiveRecording {
                method: "mock".into(),
                serial: serial.to_string(),
                output_path: target,
                started_at: Instant::now(),
                max_seconds: capped_secs,
                remote_tmp: None,
                child: None,
                adb: None,
            });
            drop(guard);
            return Ok(self.status().await);
        }

        let adb_client = adb.ok_or_else(|| {
            ProtocolError::coded(
                "ADB_NOT_FOUND",
                "ADB client required for live screen recording.",
            )
        })?;
        let adb_bin = adb_client.resolve_adb_path()?;
        let remote_tmp = format!("/data/local/tmp/agent-galaxy-rec-{}.mp4", &short[..8]);
        let limit_arg = format!("{}", capped_secs.round() as u32);

        let child = Command::new(&adb_bin)
            .args([
                "-s",
                serial,
                "shell",
                "screenrecord",
                "--time-limit",
                &limit_arg,
                &remote_tmp,
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()?;

        *guard = Some(ActiveRecording {
            method: "adb_screenrecord".into(),
            serial: serial.to_string(),
            output_path: target,
            started_at: Instant::now(),
            max_seconds: capped_secs,
            remote_tmp: Some(remote_tmp),
            child: Some(child),
            adb: Some(adb_client.clone()),
        });
        drop(guard);
        Ok(self.status().await)
    }

    pub async fn stop(&self, ignore_missing: bool) -> ProtocolResult<serde_json::Value> {
        let Some(mut rec) = self.active.lock().await.take() else {
            return Ok(serde_json::json!({
                "ok": true,
                "outcome": "done",
                "recording": false,
                "stopped": false,
                "message": "No active screen recording.",
            }));
        };
        let duration_s = (rec.started_at.elapsed().as_secs_f64() * 100.0).round() / 100.0;

        if rec.method == "mock" {
            std::fs::write(&rec.output_path, MOCK_MP4_BYTES)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(
                    &rec.output_path,
                    std::fs::Permissions::from_mode(0o600),
                );
            }
            return Ok(serde_json::json!({
                "ok": true,
                "outcome": "done",
                "recording": false,
                "stopped": true,
                "method": "mock",
                "output_path": rec.output_path.display().to_string(),
                "size_bytes": MOCK_MP4_BYTES.len(),
                "mode": "0600",
                "duration_s": duration_s,
            }));
        }

        if let (Some(adb), Some(remote_tmp)) = (rec.adb.as_ref(), rec.remote_tmp.as_deref()) {
            // Deliver SIGINT directly to on-device `screenrecord` and wait for `adb shell`
            // to exit naturally so the MP4 `moov` atom finalizes cleanly!
            if adb
                .shell(
                    &rec.serial,
                    &["pkill", "-INT", "-x", "screenrecord"],
                    Duration::from_secs(4),
                )
                .await
                .is_err()
            {
                let _ = adb
                    .shell(
                        &rec.serial,
                        &["pkill", "-INT", "screenrecord"],
                        Duration::from_secs(4),
                    )
                    .await;
            }
            if let Some(ref mut child) = rec.child {
                if tokio::time::timeout(Duration::from_secs(5), child.wait())
                    .await
                    .is_err()
                {
                    let _ = child.kill().await;
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;

            let pull_res = adb
                .pull_file(
                    &rec.serial,
                    remote_tmp,
                    &rec.output_path,
                    true,
                    Duration::from_secs(30),
                )
                .await;
            let _ = adb
                .shell(
                    &rec.serial,
                    &["rm", "-f", remote_tmp],
                    Duration::from_secs(5),
                )
                .await;

            match pull_res {
                Ok(size_bytes) => {
                    return Ok(serde_json::json!({
                        "ok": true,
                        "outcome": "done",
                        "recording": false,
                        "stopped": true,
                        "method": rec.method,
                        "output_path": rec.output_path.display().to_string(),
                        "size_bytes": size_bytes,
                        "mode": "0600",
                        "duration_s": duration_s,
                    }));
                }
                Err(err) if ignore_missing => {
                    return Ok(serde_json::json!({
                        "ok": true,
                        "outcome": "done",
                        "recording": false,
                        "stopped": true,
                        "pulled": false,
                        "method": rec.method,
                        "duration_s": duration_s,
                        "warning": err.to_string(),
                    }));
                }
                Err(err) => {
                    return Err(ProtocolError::coded("RECORD_PULL_FAILED", err.to_string()));
                }
            }
        }

        Ok(serde_json::json!({
            "ok": true,
            "outcome": "done",
            "recording": false,
            "stopped": true,
            "duration_s": duration_s,
        }))
    }

    pub async fn status(&self) -> serde_json::Value {
        let guard = self.active.lock().await;
        match guard.as_ref() {
            Some(rec) => serde_json::json!({
                "ok": true,
                "outcome": "done",
                "recording": true,
                "method": rec.method,
                "output_path": rec.output_path.display().to_string(),
                "elapsed_s": (rec.started_at.elapsed().as_secs_f64() * 100.0).round() / 100.0,
                "max_seconds": rec.max_seconds,
            }),
            None => serde_json::json!({
                "ok": true,
                "outcome": "done",
                "recording": false,
                "method": null,
                "output_path": null,
                "elapsed_s": 0.0,
                "max_seconds": null,
            }),
        }
    }
}
