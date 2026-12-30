use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use cloudalld::{Paths, RunningDaemon};
use serde_json::{json, Value};

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_root(name: &str) -> PathBuf {
    let seq = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!(
        "cloudalld-rest-{name}-{}-{stamp}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn post(url: &str, body: Value) -> Value {
    ureq::post(url)
        .send_json(body)
        .unwrap_or_else(|error| panic!("POST {url} failed: {error}"))
        .into_json()
        .unwrap()
}

#[test]
fn rest_api_registers_pairs_and_syncs_over_http() {
    let root = temp_root("sync");
    let paths = Paths::from_root(&root);
    let local = root.join("local");
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("hello.txt"), b"hello").unwrap();

    let daemon = RunningDaemon::spawn(paths.clone(), Some("127.0.0.1:0".to_owned())).unwrap();
    let base = daemon.base_url.clone();

    let health: Value = ureq::get(&format!("{base}/health"))
        .call()
        .unwrap()
        .into_json()
        .unwrap();
    assert_eq!(health["status"], "ok");
    assert_eq!(health["api_version"], "v1");

    let remote = post(
        &format!("{base}/api/v1/remotes"),
        json!({"kind": "s3", "display_name": "Mock S3", "account": "user@example.com"}),
    );
    let remote_id = remote["remote_id"].as_str().unwrap().to_owned();
    assert_eq!(remote["kind"], "s3");

    let pair = post(
        &format!("{base}/api/v1/pairs"),
        json!({
            "remote": remote_id,
            "remote_root": "/CloudAll/Docs",
            "local_root": local.to_string_lossy(),
        }),
    );
    let pair_id = pair["pair_id"].as_str().unwrap().to_owned();

    let sync = post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    assert_eq!(sync["errors"], 0);
    assert!(sync["items_synced"].as_u64().unwrap() >= 1);

    let remote_root = paths
        .remotes_dir
        .join(&remote_id)
        .join("CloudAll")
        .join("Docs");
    assert_eq!(
        fs::read_to_string(remote_root.join("hello.txt")).unwrap(),
        "hello"
    );

    // Local edit uploads.
    fs::write(local.join("hello.txt"), b"hello v2").unwrap();
    post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    assert_eq!(
        fs::read_to_string(remote_root.join("hello.txt")).unwrap(),
        "hello v2"
    );

    // Remote create downloads.
    fs::write(remote_root.join("from-cloud.txt"), b"cloud").unwrap();
    post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    assert_eq!(
        fs::read_to_string(local.join("from-cloud.txt")).unwrap(),
        "cloud"
    );

    // Status and listings.
    let status: Value = ureq::get(&format!("{base}/api/v1/status"))
        .call()
        .unwrap()
        .into_json()
        .unwrap();
    assert_eq!(status["pairs_count"], 1);
    assert_eq!(status["remotes_count"], 1);
    assert_eq!(status["pairs"][0]["state"], "idle");
    assert!(status["pairs"][0]["last_sync_at"].as_i64().is_some());

    let remotes: Value = ureq::get(&format!("{base}/api/v1/remotes"))
        .call()
        .unwrap()
        .into_json()
        .unwrap();
    assert_eq!(remotes["items"].as_array().unwrap().len(), 1);

    let pairs: Value = ureq::get(&format!("{base}/api/v1/pairs"))
        .call()
        .unwrap()
        .into_json()
        .unwrap();
    assert_eq!(pairs["items"].as_array().unwrap().len(), 1);

    // Local delete propagates to remote.
    fs::remove_file(local.join("hello.txt")).unwrap();
    post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    assert!(!remote_root.join("hello.txt").exists());

    // Remote delete moves local file into trash.
    fs::remove_file(remote_root.join("from-cloud.txt")).unwrap();
    post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    assert!(!local.join("from-cloud.txt").exists());
    assert!(paths
        .trash_dir
        .join(&pair_id)
        .join("from-cloud.txt")
        .exists());

    // Concurrent edits with keep_both produce a conflict copy.
    fs::write(local.join("both.txt"), b"base").unwrap();
    post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    fs::write(local.join("both.txt"), b"local-change").unwrap();
    fs::write(remote_root.join("both.txt"), b"remote-change").unwrap();
    let conflict_sync = post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    assert!(conflict_sync["conflicts"].as_u64().unwrap() >= 1);
    assert_eq!(
        fs::read_to_string(local.join("both.txt")).unwrap(),
        "remote-change"
    );
    let conflict_copy = fs::read_dir(&local)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .find(|name| name.contains(".conflict-") && name.contains("both"))
        .expect("conflict copy should exist");
    assert_eq!(
        fs::read_to_string(local.join(conflict_copy)).unwrap(),
        "local-change"
    );

    // Events endpoint exposes recent activity.
    let events: Value = ureq::get(&format!("{base}/api/v1/events?since=0"))
        .call()
        .unwrap()
        .into_json()
        .unwrap();
    assert!(!events["items"].as_array().unwrap().is_empty());

    // Pause skips sync, resume re-enables it.
    post(
        &format!("{base}/api/v1/sync/pause"),
        json!({"scope": "pair", "id": pair_id}),
    );
    fs::write(remote_root.join("paused.txt"), b"paused").unwrap();
    let paused_sync = post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    assert_eq!(paused_sync["items_synced"], 0);
    assert!(!local.join("paused.txt").exists());
    post(
        &format!("{base}/api/v1/sync/resume"),
        json!({"scope": "pair", "id": pair_id}),
    );
    post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    assert!(local.join("paused.txt").exists());

    // Cleanup through the API.
    ureq::delete(&format!("{base}/api/v1/pairs/{pair_id}"))
        .call()
        .unwrap();
    ureq::delete(&format!("{base}/api/v1/remotes/{remote_id}"))
        .call()
        .unwrap();

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn gdrive_remote_reports_auth_required_and_starts_oauth() {
    let root = temp_root("gdrive-auth");
    let paths = Paths::from_root(&root);
    let local = root.join("local");
    fs::create_dir_all(&local).unwrap();

    let daemon = RunningDaemon::spawn(paths.clone(), Some("127.0.0.1:0".to_owned())).unwrap();
    let base = daemon.base_url.clone();

    let remote = post(
        &format!("{base}/api/v1/remotes"),
        json!({
            "kind": "gdrive",
            "display_name": "Google Drive",
            "options": {"client_id": "test-client", "client_secret": "test-secret"}
        }),
    );
    let remote_id = remote["remote_id"].as_str().unwrap().to_owned();

    let remotes: Value = ureq::get(&format!("{base}/api/v1/remotes"))
        .call()
        .unwrap()
        .into_json()
        .unwrap();
    assert_eq!(remotes["items"][0]["connected"], false);
    assert_eq!(remotes["items"][0]["mock"], false);

    let pair = post(
        &format!("{base}/api/v1/pairs"),
        json!({
            "remote": remote_id,
            "remote_root": "/CloudAll",
            "local_root": local.to_string_lossy(),
        }),
    );
    let pair_id = pair["pair_id"].as_str().unwrap().to_owned();

    let sync = post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    assert_eq!(sync["pairs"][0]["state"], "auth_required");
    assert!(sync["errors"].as_u64().unwrap() >= 1);

    let started = post(
        &format!("{base}/api/v1/remotes/{remote_id}/auth/start"),
        json!({}),
    );
    let flow_id = started["flow_id"].as_str().unwrap().to_owned();
    let auth_url = started["auth_url"].as_str().unwrap();
    assert!(auth_url.contains("client_id=test-client"));
    assert!(auth_url.contains("code_challenge_method=S256"));
    assert!(auth_url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A"));

    let flow: Value = ureq::get(&format!("{base}/api/v1/auth/{flow_id}"))
        .call()
        .unwrap()
        .into_json()
        .unwrap();
    assert_eq!(flow["status"], "pending");
    assert_eq!(flow["remote_id"], remote_id);

    ureq::delete(&format!("{base}/api/v1/pairs/{pair_id}"))
        .call()
        .unwrap();
    ureq::delete(&format!("{base}/api/v1/remotes/{remote_id}"))
        .call()
        .unwrap();

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
}
