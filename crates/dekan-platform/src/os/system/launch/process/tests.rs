use super::*;

#[test]
fn background_mode_is_entered_once_and_left_on_drop() {
    let guard = BackgroundThread::enter().expect("background mode");
    assert!(
        BackgroundThread::enter().is_none(),
        "Windows refuses a nested background mode"
    );
    drop(guard);
    let again = BackgroundThread::enter();
    assert!(again.is_some(), "leaving restores normal mode");
}

#[test]
fn test_find_current_process() {
    let current_pid = std::process::id();
    let found = ProcessFinder::find_first_thread_id(current_pid).unwrap();
    assert!(found.is_some(), "should find thread for current process");
}

#[test]
fn test_non_existent_process() {
    let found =
        ProcessFinder::find_process_by_name("non_existent_dekan_process_xyz123.exe").unwrap();
    assert!(found.is_none());
}

#[test]
fn test_get_current_process_path() {
    let current_pid = std::process::id();
    let path = ProcessFinder::get_process_path(current_pid).unwrap();
    assert!(path.is_some(), "should resolve current process binary path");
    let path = path.unwrap();
    assert!(path.exists(), "process path must exist on disk");
}

#[test]
fn test_the_current_process_has_a_short_age() {
    let age = ProcessFinder::process_age(std::process::id()).expect("own process age");
    assert!(age < std::time::Duration::from_secs(600));
}

#[test]
fn test_filetime_age_counts_from_1601() {
    let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(10);
    let created = FILETIME_UNIX_OFFSET_SECS * FILETIME_TICKS_PER_SEC + 4 * FILETIME_TICKS_PER_SEC;
    assert_eq!(
        filetime_age(created, now),
        Some(std::time::Duration::from_secs(6))
    );
    assert_eq!(
        filetime_age(u64::MAX, now),
        None,
        "a creation time in the future has no age"
    );
}

#[test]
fn test_a_missing_process_has_no_age() {
    assert_eq!(ProcessFinder::process_age(u32::MAX), None);
    assert_eq!(ProcessFinder::process_creation_ticks(u32::MAX), None);
}

#[test]
fn test_running_processes_contains_current_pid() {
    let own = std::process::id();
    let list = ProcessFinder::running_processes().expect("process snapshot");
    assert!(list.iter().any(|p| p.pid == own && !p.name.is_empty()));
    assert!(ProcessFinder::process_creation_ticks(own).is_some());
}
