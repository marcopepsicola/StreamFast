use crate::aiostreams::AioStreamsClient;
use crate::types::CatalogItem;
use crate::watch_positions::{Claim, WatchStore};

/// Loads "Continua a guardare" and recovers pending local watch points.
/// Runs on a worker thread; every result goes through `deliver`.
pub fn load_resume(
    client: &AioStreamsClient,
    watch: Option<&(WatchStore, String)>,
    profile_id: Option<&str>,
    mut deliver: impl FnMut(Result<Vec<CatalogItem>, String>),
) {
    let matched = match (watch, profile_id) {
        (Some((store, profile)), Some(pid)) if profile.as_str() == pid => {
            Some((store, profile.as_str()))
        }
        _ => None,
    };
    let Some((store, profile)) = matched else {
        deliver(client.fetch_continue_watching(profile_id));
        return;
    };
    let snapshot = store.pending(profile);
    if snapshot.is_empty() || !client.can_report_for(profile) {
        deliver(client.fetch_continue_watching(profile_id));
        return;
    }
    let list = match client.fetch_resume_list(profile_id) {
        Ok(list) => list,
        Err(e) => {
            deliver(Err(e));
            return;
        }
    };
    let kept = store.reconcile(profile, &snapshot, &list.positions);
    deliver(Ok(list.items));

    let mut again = false;
    for (title, point) in &kept {
        match store.begin_send(profile, title, point) {
            Claim::Send(guard) => {
                if client
                    .report_playback_stopped(title, point.position_secs, point.duration_secs)
                    .is_ok()
                {
                    store.confirm_stopped(profile, title, point.position_secs);
                    again = true;
                }
                drop(guard);
            }
            Claim::Changed => again = true,
            Claim::InUse => {}
        }
    }
    if again {
        if let Ok(items) = client.fetch_continue_watching(profile_id) {
            deliver(Ok(items));
        }
    }
}
