use super::*;
use dekan_core::state::new_state_channel;
use std::time::Duration;

#[tokio::test]
async fn test_observer_cancellation_during_discovery() {
    let (tx, _rx) = new_state_channel();
    let observer = LcuObserver::new(tx, Some(PathBuf::from("non_existent_lockfile_123.tmp")));

    let token = CancellationToken::new();
    let child_token = token.clone();

    let handle = tokio::spawn(async move {
        observer.run(child_token).await;
    });

    tokio::time::sleep(Duration::from_millis(50)).await;
    token.cancel();

    let res = tokio::time::timeout(Duration::from_secs(2), handle).await;
    assert!(
        res.is_ok(),
        "observer should terminate cleanly on cancellation"
    );
}
