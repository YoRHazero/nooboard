use super::*;
#[tokio::test]
async fn shutdown_waits_for_application_and_history_without_blocking_unrelated_queries() {
    let a = Clipboard::new();
    let b = Clipboard::new();
    let (mut sa, app_a) = start(&a).await;
    let (mut sb, app_b) = start(&b).await;
    pair(&app_a, &app_b).await;
    b.block.store(true, Ordering::SeqCst);
    a.copy(Payload::Text("complete during shutdown".into()));
    app_a.send_current().await.unwrap();
    bounded(b.entered.notified()).await;
    assert!(
        bounded(app_b.history(String::new(), 20, 0))
            .await
            .unwrap()
            .is_empty()
    );
    let close = tokio::spawn(async move { sb.shutdown().await });
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!close.is_finished());
    b.release.notify_one();
    bounded(close).await.unwrap().unwrap();
    assert_eq!(b.text().as_deref(), Some("complete during shutdown"));
    assert_eq!(app_b.snapshot().history_revision, 1);
    assert_eq!(app_b.status().state, AppState::Stopped);
    bounded(sa.shutdown()).await.unwrap();
}
