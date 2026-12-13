use super::*;
use dekan_core::party::LobbyParty;
use dekan_core::phase::GamePhase;
use dekan_core::state::{StateReceiver, new_state_channel};
use dekan_party::client::PartyExit;
use tokio_util::sync::CancellationToken;

fn fixture(sharing: bool) -> (PartyManager, StateReceiver, Option<Running>, LobbyFollow) {
    let (tx, rx) = new_state_channel();
    tx.send_modify(|state| {
        state.phase = GamePhase::Lobby;
        state.party_share = sharing;
        state.party_status = PartyStatus::Connected { members: 2 };
        state.lobby_party = Some(LobbyParty {
            party_id: "current".into(),
            members: 2,
        });
    });
    let manager = PartyManager::new(tx, rx.clone(), std::env::temp_dir());
    let stop = CancellationToken::new();
    let cancelled = stop.clone();
    let running = Some(Running {
        stop,
        task: Box::pin(async move {
            cancelled.cancelled().await;
            PartyExit::Left
        }),
        room: Room::Lobby("current".into()),
    });
    (manager, rx, running, LobbyFollow::default())
}

#[tokio::test]
async fn closing_the_invite_after_native_join_keeps_the_room_and_sharing() {
    let (manager, rx, mut running, mut lobby) = fixture(true);
    manager
        .answer_invite(("current".into(), false), &mut running, &mut lobby)
        .await;
    assert!(running.is_some());
    assert!(rx.borrow().party_share);
    assert!(lobby.accepted.contains("current"));
    assert!(!lobby.declined.contains("current"));
}

#[tokio::test]
async fn declining_without_native_acceptance_still_leaves_the_room() {
    let (manager, rx, mut running, mut lobby) = fixture(false);
    manager
        .answer_invite(("current".into(), false), &mut running, &mut lobby)
        .await;
    assert!(running.is_none());
    assert!(!rx.borrow().party_share);
    assert!(lobby.declined.contains("current"));
}

#[tokio::test]
async fn native_acceptance_is_remembered_without_opening_another_invite() {
    let (manager, _, mut running, mut lobby) = fixture(true);
    manager.follow_lobby(&mut running, &mut lobby).await;
    assert!(lobby.accepted.contains("current"));
    assert!(lobby.invite.is_none());
    manager
        .answer_invite(("previous".into(), false), &mut running, &mut lobby)
        .await;
    assert!(running.is_some());
    assert!(!lobby.accepted.contains("previous"));
    assert!(lobby.declined.contains("previous"));
}
