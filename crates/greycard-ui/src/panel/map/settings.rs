//! Settings › Map (§799): online maps on or off, the provider, and the
//! user's own key for one that takes a key. [`apply`] makes the map's
//! network, keys and style what the settings say, after any of them
//! moves. A key goes from the field to the credential store once, on
//! Save; the field is cleared then, and nothing hands the key back.

use greycard_map::{Checked, Kept as KeptIn, Provider, Secret};
use slint::ComponentHandle;

use super::LIVE;
use crate::settings::Settings;
use crate::{App, MapSettings, tr};

pub(super) fn install(app: &App) {
    let g = app.global::<MapSettings>();
    let weak = app.as_weak();
    g.on_cache_mb_changed(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let g = app.global::<MapSettings>();
        let typed = g.get_cache_mb();
        // A whole number of megabytes, 16 at the least.
        let Some(mb) = typed.trim().parse::<u32>().ok().map(|mb| mb.max(16)) else {
            g.set_cache_mb(LIVE.with(|l| l.borrow().kept.cache_mb).to_string().into());
            return;
        };
        LIVE.with(|l| l.borrow_mut().kept.cache_mb = mb);
        Settings::change(|s| s.map.cache_mb = mb);
        LIVE.with(|l| {
            if let Some(view) = &l.borrow().view
                && let Err(e) = view.set_cache_limit(bytes(mb))
            {
                tracing::warn!("map cache: {e}");
            }
        });
        apply(&app);
    });
    let weak = app.as_weak();
    g.on_cache_cleared(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let open = LIVE.with(|l| l.borrow().view.as_ref().map(|v| v.clear_cache()));
        match open {
            Some(Err(e)) => tracing::warn!("map cache: {e}"),
            Some(Ok(())) => {}
            // No map this run holds the file: it goes.
            None => {
                if let Some(path) = cache_path() {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        show_cache(&app);
    });
    let weak = app.as_weak();
    g.on_online_changed(move |on| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        LIVE.with(|l| l.borrow_mut().kept.free = on);
        Settings::change(|s| s.map.free = on);
        apply(&app);
    });
    let weak = app.as_weak();
    g.on_provider_chosen(move |id| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if Provider::by_id(&id).is_none() {
            return;
        }
        LIVE.with(|l| l.borrow_mut().kept.provider = id.to_string());
        Settings::change(|s| s.map.provider = id.to_string());
        app.global::<MapSettings>().set_key_note("".into());
        apply(&app);
    });
    let weak = app.as_weak();
    g.on_key_saved(move |typed| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let g = app.global::<MapSettings>();
        // The field let go of the key first, whatever comes of it.
        g.set_key_typed("".into());
        let Some(key) = Secret::new(&typed) else {
            return;
        };
        drop(typed);
        let id = LIVE.with(|l| l.borrow().provider.id);
        let kept = LIVE.with(|l| l.borrow().keys.set(id, &key));
        g.set_key_note(
            match kept {
                // Settings › Map: a key saved
                Ok(_) => tr!("Saved."),
                Err(e) => {
                    let e = greycard_map::redact(&e.to_string());
                    tracing::warn!("map keys: {e}");
                    // Settings › Map: the key could not be kept
                    tr!("The key could not be saved: {why}", why = e)
                }
            }
            .into(),
        );
        apply(&app);
    });
    let weak = app.as_weak();
    g.on_key_forgotten(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let id = LIVE.with(|l| l.borrow().provider.id);
        let note = match LIVE.with(|l| l.borrow().keys.forget(id)) {
            // Settings › Map: the key taken out of the keychain
            Ok(()) => tr!("Forgotten."),
            Err(e) => {
                let e = greycard_map::redact(&e.to_string());
                tracing::warn!("map keys: {e}");
                // Settings › Map: the key could not be taken out
                tr!("The key could not be forgotten: {why}", why = e)
            }
        };
        app.global::<MapSettings>().set_key_note(note.into());
        apply(&app);
    });
    let weak = app.as_weak();
    g.on_key_checked(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let (provider, key) = LIVE.with(|l| {
            let l = l.borrow();
            (l.provider.clone(), l.keys.get_for_check(l.provider.id))
        });
        let Some(key) = key else {
            return;
        };
        let g = app.global::<MapSettings>();
        g.set_checking(true);
        g.set_key_note("".into());
        let weak = app.as_weak();
        std::thread::spawn(move || {
            let checked = greycard_map::check_key(&provider, &key);
            drop(key);
            let _ = weak.upgrade_in_event_loop(move |app| {
                let g = app.global::<MapSettings>();
                g.set_checking(false);
                g.set_key_note(checked_words(&checked, &provider.name).into());
            });
        });
    });
}

/// Where the live map keeps its tiles: the cache folder's `greycard`,
/// beside the thumbnails; none in a test.
fn cache_path() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(dirs::cache_dir)
        .map(|c| c.join("greycard").join("map-tiles.db"))
}

fn bytes(mb: u32) -> u64 {
    u64::from(mb) * 1024 * 1024
}

/// The cache's limit and how much it holds, in Settings.
fn show_cache(app: &App) {
    let g = app.global::<MapSettings>();
    let mb = LIVE.with(|l| l.borrow().kept.cache_mb);
    if !g
        .get_cache_mb()
        .trim()
        .parse::<u32>()
        .is_ok_and(|v| v == mb)
    {
        g.set_cache_mb(mb.to_string().into());
    }
    let used = cache_path()
        .and_then(|p| std::fs::metadata(p).ok())
        .map_or(0, |m| m.len());
    g.set_cache_used(
        // Settings › Map: how much of the disk the map's tiles take now
        tr!(
            "{mb} MB in use",
            mb = format!("{:.0}", used as f64 / 1_048_576.0)
        )
        .into(),
    );
}

/// What Settings says of a check.
fn checked_words(checked: &Checked, name: &str) -> String {
    match checked {
        // Settings › Map: the provider took the key
        Checked::Accepted => tr!("{name} accepted the key.", name = name),
        // Settings › Map: the provider refused the key
        Checked::Refused => tr!("{name} didn't accept the key.", name = name),
        // Settings › Map: the check got no answer worth reading
        Checked::Failed(why) => tr!("The key could not be checked: {why}", why = why),
    }
}

/// The map's network, keys and style as the settings say, and the
/// Settings sheet's Map category with them.
pub(crate) fn apply(app: &App) {
    let (free, ready, provider) = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        let provider = Provider::by_id(&l.kept.provider).unwrap_or_else(Provider::free);
        let ready = !provider.needs_key() || l.keys.has(provider.id);
        let hosts: Vec<String> = provider.hosts.iter().map(|h| h.host.clone()).collect();
        let free = l.kept.free;
        l.net.set_hosts(if free { &hosts[..] } else { &[] });
        l.net.set_online(free);
        l.net.use_key(&l.keys, &provider);
        l.net
            .use_cache(cache_path().map(|p| (p, bytes(l.kept.cache_mb))));
        if l.provider != provider || l.key_ready != ready {
            // Another provider's style, or the same one's with or
            // without its key: loaded afresh.
            l.styled = None;
        }
        l.provider = provider.clone();
        l.key_ready = ready;
        (free, ready, provider)
    });
    let g = app.global::<MapSettings>();
    g.set_online(free);
    g.set_provider(provider.id.into());
    g.set_needs_key(provider.needs_key());
    let kept = match LIVE.with(|l| l.borrow().keys.kept_in(provider.id)) {
        Some(KeptIn::Store) => "store",
        Some(KeptIn::Session) => "session",
        None => "",
    };
    g.set_key_kept(kept.into());
    let _ = ready;
    app.set_map_free_hosts(provider.name.clone().into());
    show_cache(app);
    super::restyle(app);
    if let Some(state) = LIVE.with(|l| l.borrow().state.upgrade()) {
        super::show_pins(&state.borrow(), app);
        super::show_mini(&state.borrow(), app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{folder, state_for, window};

    #[test]
    fn a_key_is_saved_from_the_field_and_the_field_let_go_of() {
        let app = window(1);
        let (_state, _worker) = state_for(&app, folder(1));
        let g = app.global::<MapSettings>();
        g.invoke_provider_chosen("maptiler".into());
        assert!(g.get_needs_key());
        assert_eq!(g.get_key_kept(), "");
        assert!(!LIVE.with(|l| l.borrow().key_ready));
        g.set_key_typed("  my-key  ".into());
        g.invoke_key_saved(g.get_key_typed());
        assert_eq!(g.get_key_typed(), "", "the field cleared");
        assert_eq!(g.get_key_kept(), "store");
        assert!(LIVE.with(|l| l.borrow().key_ready));
        // Another provider has none of its own.
        g.invoke_provider_chosen("stadia".into());
        assert_eq!(g.get_key_kept(), "");
        g.invoke_provider_chosen("maptiler".into());
        assert_eq!(g.get_key_kept(), "store");
        g.invoke_key_forgotten();
        assert_eq!(g.get_key_kept(), "");
        assert!(!LIVE.with(|l| l.borrow().key_ready));
        // The free maps want none.
        g.invoke_provider_chosen("free".into());
        assert!(!g.get_needs_key());
        assert!(LIVE.with(|l| l.borrow().key_ready));
        // Nothing this build doesn't know is taken.
        g.invoke_provider_chosen("google".into());
        assert_eq!(g.get_provider(), "free");
    }

    #[test]
    fn online_maps_switch_with_their_setting() {
        let app = window(1);
        let (_state, _worker) = state_for(&app, folder(1));
        let g = app.global::<MapSettings>();
        g.invoke_online_changed(true);
        assert!(LIVE.with(|l| l.borrow().net.online()));
        g.invoke_online_changed(false);
        assert!(!LIVE.with(|l| l.borrow().net.online()));
    }

    #[test]
    fn the_tile_cache_s_limit_is_a_whole_number_of_megabytes() {
        let app = window(1);
        let (_state, _worker) = state_for(&app, folder(1));
        let g = app.global::<MapSettings>();
        let kept = || LIVE.with(|l| l.borrow().kept.cache_mb);
        assert_eq!(
            g.get_cache_mb(),
            crate::panel::map::DEFAULT_CACHE_MB.to_string()
        );
        g.set_cache_mb(" 300 ".into());
        g.invoke_cache_mb_changed();
        assert_eq!(kept(), 300);
        g.set_cache_mb("4".into());
        g.invoke_cache_mb_changed();
        assert_eq!(
            (kept(), g.get_cache_mb().to_string()),
            (16, "16".to_string())
        );
        g.set_cache_mb("lots".into());
        g.invoke_cache_mb_changed();
        assert_eq!(
            (kept(), g.get_cache_mb().to_string()),
            (16, "16".to_string())
        );
    }

    #[test]
    fn a_check_says_what_the_provider_said() {
        assert!(checked_words(&Checked::Accepted, "MapTiler").contains("accepted"));
        assert!(checked_words(&Checked::Refused, "MapTiler").contains("didn't accept"));
        assert!(checked_words(&Checked::Failed("timed out".into()), "X").contains("timed out"));
    }
}
