//! Settings › Map (§1036): the tile cache, and the user's own key for a
//! provider that takes one; the choice of tiles itself is
//! [`super::consent`]'s. [`apply`] makes the map's network, keys and
//! style what the settings say, after any of them moves. A key goes from the field to the credential store once, on
//! Save; the field is cleared then, and nothing hands the key back.

use greycard_map::{Checked, Kept as KeptIn, Provider, Secret};
use slint::ComponentHandle;

use super::LIVE;
use super::consent::{Tiles, show_chip, show_choices, tiles};
use crate::settings::Settings;
use crate::{App, MapSettings, tr};

pub(super) fn install(app: &App) {
    super::usage::install(app);
    // mln-rs's own cache file, which an earlier version filled: ours
    // is another (§1049).
    if let Some(old) = cache_path().and_then(|p| Some(p.parent()?.join("map-tiles.db"))) {
        let _ = std::fs::remove_file(old);
    }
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
        apply(&app);
    });
    let weak = app.as_weak();
    g.on_cache_cleared(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let cleared = LIVE.with(|l| l.borrow().net.clear_cache());
        if let Err(e) = cleared {
            tracing::warn!("map cache: {e}");
        }
        show_cache(&app);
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
        LIVE.with(|l| l.borrow_mut().refused.remove(id));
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
        LIVE.with(|l| l.borrow_mut().refused.remove(id));
        let forgot = LIVE.with(|l| l.borrow().keys.forget(id));
        // MapTiler's service token goes with its key (§1062): with the
        // key gone the usage section is too, and nothing would be left
        // to remove the token with.
        let token = if id == "maptiler" && forgot.is_ok() {
            super::usage::forget_token()
        } else {
            Ok(false)
        };
        let note = match forgot.and(token) {
            // Settings › Map: the API key and MapTiler's service token taken off this computer
            Ok(true) => tr!("API key and service token removed."),
            // Settings › Map: the key taken off this computer
            Ok(false) => tr!("Removed."),
            Err(e) => {
                let e = greycard_map::redact(&e.to_string());
                tracing::warn!("map keys: {e}");
                // Settings › Map: the key could not be taken off this computer
                tr!("The key could not be removed: {why}", why = e)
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
                LIVE.with(|l| {
                    let mut l = l.borrow_mut();
                    match checked {
                        Checked::Accepted => {
                            l.refused.remove(provider.id);
                        }
                        Checked::Refused => {
                            l.refused.insert(provider.id);
                        }
                        Checked::Failed(_) => {}
                    }
                });
                apply(&app);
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
        .map(|c| c.join("greycard").join("map-cache.db"))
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
    let used = LIVE.with(|l| l.borrow().net.cache_used());
    g.set_cache_used(
        // Settings › Map: how much of the disk the map's cached tiles take now
        tr!(
            "{mb} MB cached",
            mb = format!("{:.0}", used as f64 / 1_048_576.0)
        )
        .into(),
    );
    g.set_cache_empty(used == 0);
}

/// What Settings says of a check.
fn checked_words(checked: &Checked, name: &str) -> String {
    match checked {
        // Settings › Map: the provider took the key
        Checked::Accepted => tr!("{name} accepted the API key.", name = name),
        // Settings › Map: the provider refused the key
        Checked::Refused => tr!("{name} didn't accept the API key.", name = name),
        // Settings › Map: the check got no answer worth reading
        Checked::Failed(why) => tr!("The key could not be checked: {why}", why = why),
    }
}

/// The map's network, keys and style as the settings say, and the
/// Settings sheet's Map category with them.
pub(crate) fn apply(app: &App) {
    apply_net(app);
    super::places::show_ready(app);
    super::show_views(app);
}

/// [`apply`]'s network, keys and style.
fn apply_net(app: &App) {
    let (tiles, provider) = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        let tiles = tiles(&l.kept);
        let (provider, online) = match &tiles {
            Tiles::Online(p) => (p.clone(), true),
            Tiles::Renew(p) => (p.clone(), false),
            Tiles::Unchosen | Tiles::Offline => (Provider::free(), false),
        };
        let ready = !provider.needs_key() || l.keys.has(provider.id);
        let hosts: Vec<String> = provider.hosts.iter().map(|h| h.host.clone()).collect();
        l.net.set_hosts(if online { &hosts[..] } else { &[] });
        l.net.set_online(online);
        l.net.use_key(&l.keys, &provider);
        l.net
            .use_cache(cache_path().map(|p| (p, bytes(l.kept.cache_mb))));
        if l.provider != provider || l.key_ready != ready {
            // Another provider's style, or the same one's with or
            // without its key: loaded afresh.
            l.styled = None;
        }
        if !online {
            l.trouble = None;
        }
        l.provider = provider.clone();
        l.key_ready = ready;
        (tiles, provider)
    });
    let g = app.global::<MapSettings>();
    let chosen = match &tiles {
        Tiles::Online(p) | Tiles::Renew(p) => Some(p),
        Tiles::Unchosen | Tiles::Offline => None,
    };
    g.set_tiles(chosen.map_or("offline", |p| p.id).into());
    g.set_needs_key(chosen.is_some_and(|p| p.needs_key()));
    g.set_key_provider(provider.name.clone().into());
    g.set_signup(provider.signup.unwrap_or("").into());
    let kept = match LIVE.with(|l| l.borrow().keys.kept_in(provider.id)) {
        Some(KeptIn::Store) => "store",
        Some(KeptIn::Session) => "session",
        None => "",
    };
    g.set_key_kept(kept.into());
    let refused = !kept.is_empty() && LIVE.with(|l| l.borrow().refused.contains(provider.id));
    g.set_key_refused(refused);
    let usage = super::usage::shown_for(chosen, !kept.is_empty(), refused);
    g.set_usage_shown(usage);
    if !usage {
        // The section gone: its detail card too, pinned or not.
        g.set_usage_card(false);
        g.set_usage_card_pinned(false);
        g.set_usage_card_held(false);
    }
    super::usage::show(app);
    show_cache(app);
    show_choices(app);
    show_chip(app);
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

    /// A provider chosen and agreed to, its prompt answered, with no
    /// thought for the prompt here: what the key's tests start from.
    fn online_with(g: &MapSettings<'_>, id: &str) {
        g.invoke_tiles_chosen(id.into());
        if g.get_asking() != "" {
            g.invoke_consent_agreed();
        }
        assert_eq!(g.get_tiles(), id);
    }

    #[test]
    fn a_key_is_saved_from_the_field_and_the_field_let_go_of() {
        let app = window(1);
        let (_state, _worker) = state_for(&app, folder(1));
        let g = app.global::<MapSettings>();
        online_with(&g, "maptiler");
        assert!(g.get_needs_key());
        assert_eq!(g.get_key_kept(), "");
        assert!(!LIVE.with(|l| l.borrow().key_ready));
        assert!(app.get_map_chip_text().contains("needs an API key"));
        g.set_key_typed("  my-key  ".into());
        g.invoke_key_saved(g.get_key_typed());
        assert_eq!(g.get_key_typed(), "", "the field cleared");
        assert_eq!(g.get_key_kept(), "store");
        assert!(LIVE.with(|l| l.borrow().key_ready));
        assert_eq!(app.get_map_chip_text(), "");
        // MapTiler's usage, once its key is kept and not turned down
        // (§1062).
        assert!(g.get_usage_shown());
        LIVE.with(|l| l.borrow_mut().refused.insert("maptiler"));
        apply(&app);
        assert!(!g.get_usage_shown());
        LIVE.with(|l| l.borrow_mut().refused.remove("maptiler"));
        // Another provider has none of its own.
        online_with(&g, "free");
        assert_eq!(g.get_key_kept(), "");
        assert!(!g.get_usage_shown());
        online_with(&g, "maptiler");
        assert_eq!(g.get_key_kept(), "store");
        g.invoke_key_forgotten();
        assert_eq!(g.get_key_kept(), "");
        assert!(!g.get_usage_shown());
        assert!(!LIVE.with(|l| l.borrow().key_ready));
        // The free maps want none.
        online_with(&g, "free");
        assert!(!g.get_needs_key());
        assert!(LIVE.with(|l| l.borrow().key_ready));
        // Nothing this build doesn't know is taken.
        g.invoke_tiles_chosen("google".into());
        assert_eq!(g.get_tiles(), "free");
        assert_eq!(g.get_asking(), "");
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
