// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[tokio::test]
async fn large_copy_requires_a_verified_set_and_recovers_in_order() {
    let op = Operator::new(opendal::services::Memory::default()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("original");
    let output = dir.path().join("recovered");
    let mut data = vec![1; 8 * 1024 * 1024];
    data.extend_from_slice(b"last part");
    std::fs::write(&source, &data).unwrap();
    let digest = hash(&data);
    let marker = format!("{digest}.parts-v1");
    let last = format!("{digest}.v1.1");
    op.write(&last, "bad bytes").await.unwrap();
    let upload = || put_file(&op, File::open(&source).unwrap(), &digest);
    op.write(&digest, "shadow").await.unwrap();
    assert_eq!(upload().await.unwrap_err(), damaged(&digest));
    assert!(!op.exists(&format!("{digest}.v1.0")).await.unwrap());
    op.delete(&digest).await.unwrap();
    // It says which part to delete, and with it gone the rest is used as it is.
    assert_eq!(upload().await.unwrap_err(), damaged(&last));
    assert!(!op.exists(&marker).await.unwrap());
    assert!(get(&op, &digest, &output).await.is_err());
    assert!(!output.exists());
    op.delete(&last).await.unwrap();
    upload().await.unwrap();
    assert!(op.exists(&marker).await.unwrap());
    op.delete(&last).await.unwrap();
    assert!(get(&op, &digest, &output).await.is_err());
    assert!(!output.exists());
    upload().await.unwrap();
    let stop: crate::process_runner::Progress = std::sync::Arc::new(|_| Err("stopping".into()));
    assert_eq!(
        controlled(get(&op, &digest, &output), Some(&stop))
            .await
            .unwrap_err(),
        "stopping"
    );
    assert!(!output.exists());
    get(&op, &digest, &output).await.unwrap();
    assert_eq!(std::fs::read(&output).unwrap(), data);
    op.write(&last, "bad bytes").await.unwrap();
    let other = dir.path().join("different");
    assert_eq!(get(&op, &digest, &other).await.unwrap_err(), CORRUPT);
    assert!(!other.exists());
    op.write(&marker, "999999999999999").await.unwrap();
    assert!(get(&op, &digest, &other).await.is_err());
    assert!(!other.exists());
    assert_eq!(upload().await.unwrap_err(), damaged(&last));
    op.delete(&last).await.unwrap();
    assert_eq!(upload().await.unwrap_err(), damaged(&marker));
}

#[test]
fn old_daily_approval_keeps_its_limit_until_reenabled() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(
        root.join(PUBLIC),
        br#"{"endpoint":"https://example.org","username":"library","copy_daily_backups":true}"#,
    )
    .unwrap();
    let folder = target(root).unwrap();
    assert_eq!(folder.daily_limit(), Some(PART));
    let binding = folder.binding();
    set_daily(root, &binding, false).unwrap();
    assert_eq!(target(root).unwrap().daily_limit(), None);
    set_daily(root, &binding, true).unwrap();
    assert_eq!(target(root).unwrap().daily_limit(), Some(LIMIT));
}

#[test]
fn stage_enforces_the_approved_limit_and_cancellation_before_copying() {
    let mut output = Vec::new();
    let control: crate::cancellation::Control = std::sync::Arc::new(|| false);
    let source = tempfile::tempfile().unwrap();
    source.set_len(PART + 1).unwrap();
    assert!(parts::stage(source, &mut output, PART, &control).is_err());
    let cancelled: crate::cancellation::Control = std::sync::Arc::new(|| true);
    let source = tempfile::tempfile().unwrap();
    source.set_len(1).unwrap();
    assert!(parts::stage(source, &mut output, LIMIT, &cancelled).is_err());
    assert!(output.is_empty());
}
