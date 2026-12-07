//! Whose tiles the map draws, and the user's agreement to them (§835).
//!
//! The choice is Settings' list: Offline, or a provider. Choosing a
//! provider not yet agreed to puts up a prompt naming each host it
//! would ask, what it serves and where its terms are; nothing goes out
//! until the user agrees, and the agreement is kept against the terms'
//! revision ([`Provider::terms_revised`]), so a change to them asks
//! again. The map's first-run card is the free maps' prompt, with
//! Settings a click away. Whatever keeps the chosen maps from showing
//! is said top left on the map (the chip), with the way to fix it.

use greycard_map::{Probe, Provider, TileNews, provider::Host};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::LIVE;
use super::settings::apply;
use crate::settings::Settings;
use crate::{App, MapChoice, MapHost, MapSettings, tr};

/// What the chip's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Act {
    None,
    /// Settings, at Map.
    Settings,
    /// The prompt for the chosen provider's changed terms.
    Review,
}

/// Why the chosen provider's maps aren't showing, once the map has
/// found out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Trouble {
    /// No answer from its hosts: the network, or the host.
    Unreachable,
    /// It turned the key down.
    Refused,
    /// The key's allowance is spent.
    Limited,
}

/// What the provider's answer says of its tiles.
pub(super) fn trouble_of(probe: Probe) -> Option<Trouble> {
    match probe {
        Probe::Fine => None,
        Probe::Refused => Some(Trouble::Refused),
        Probe::Limited => Some(Trouble::Limited),
        Probe::Unreachable => Some(Trouble::Unreachable),
    }
}

/// The map's tiles failing, or loading again: the first failure asks
/// the provider why, once at a time; a load clears what was said.
pub(crate) fn tiles_news(app: &App, news: TileNews) {
    if news == TileNews::Loaded {
        trouble(app, None);
        return;
    }
    let asked = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        let p = &l.provider;
        // Offline there is nothing to ask, and a provider with no key
        // kept is said to want one already.
        let skip = !l.net.online() || l.probing || (p.needs_key() && !l.keys.has(p.id));
        if skip {
            return None;
        }
        l.probing = true;
        let key = l.keys.get_for_check(l.provider.id);
        Some((l.provider.clone(), key))
    });
    let Some((provider, key)) = asked else {
        return;
    };
    let weak = app.as_weak();
    std::thread::spawn(move || {
        let said = greycard_map::probe(&provider, key.as_ref());
        drop(key);
        let _ = weak.upgrade_in_event_loop(move |app| {
            let current = LIVE.with(|l| {
                let mut l = l.borrow_mut();
                l.probing = false;
                l.provider.id == provider.id && l.net.online()
            });
            if current {
                trouble(&app, trouble_of(said));
            }
        });
    });
}

/// Where the choice stands.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Tiles {
    /// Not chosen yet: the card asks.
    Unchosen,
    Offline,
    /// A provider agreed to as its terms are now.
    Online(Provider),
    /// A provider agreed to before its terms changed: offline until the
    /// user agrees again.
    Renew(Provider),
}

pub(super) fn tiles(kept: &super::Kept) -> Tiles {
    match kept.tiles.as_str() {
        "" => Tiles::Unchosen,
        "offline" => Tiles::Offline,
        id => match Provider::by_id(id) {
            None => Tiles::Offline,
            Some(p) => match kept.agreed.get(id) {
                Some(r) if r == p.terms_revised() => Tiles::Online(p),
                Some(_) => Tiles::Renew(p),
                None => Tiles::Unchosen,
            },
        },
    }
}

pub(super) fn install(app: &App) {
    let g = app.global::<MapSettings>();
    g.set_free_hosts(hosts_model(&Provider::free()));
    g.on_link_opened(|url| {
        if let Err(e) = crate::web::open_url(&url) {
            tracing::warn!("map: {url} not opened: {e}");
        }
    });
    let weak = app.as_weak();
    g.on_tiles_chosen(move |id| {
        if let Some(app) = weak.upgrade() {
            choose(&app, &id);
        }
    });
    let weak = app.as_weak();
    g.on_consent_agreed(move || {
        if let Some(app) = weak.upgrade() {
            agreed(&app);
        }
    });
    let weak = app.as_weak();
    g.on_consent_cancelled(move || {
        if let Some(app) = weak.upgrade() {
            cancelled(&app);
        }
    });
    // The first-run card: the free maps (its words are their prompt),
    // offline kept, Settings for another provider, or put away.
    let weak = app.as_weak();
    app.on_map_consent_free(move || {
        if let Some(app) = weak.upgrade() {
            agree_to(&app, &Provider::free());
        }
    });
    let weak = app.as_weak();
    app.on_map_consent_offline(move || {
        if let Some(app) = weak.upgrade() {
            set_tiles(&app, "offline");
        }
    });
    let weak = app.as_weak();
    app.on_map_consent_own(move || {
        if let Some(app) = weak.upgrade() {
            put_card_away(&app);
            open_settings(&app);
        }
    });
    let weak = app.as_weak();
    app.on_map_consent_dismissed(move || {
        if let Some(app) = weak.upgrade() {
            put_card_away(&app);
        }
    });
    let weak = app.as_weak();
    app.on_map_chip_clicked(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        match LIVE.with(|l| l.borrow().chip) {
            Act::None => {}
            Act::Settings => open_settings(&app),
            Act::Review => {
                if let Tiles::Renew(p) = LIVE.with(|l| tiles(&l.borrow().kept)) {
                    ask(&app, &p, true);
                }
            }
        }
    });
}

/// The card, when the map opens with nothing chosen and the user hasn't
/// put it away in this run.
pub(super) fn ask_card(app: &App) {
    let ask = LIVE.with(|l| {
        let l = l.borrow();
        tiles(&l.kept) == Tiles::Unchosen && !l.declined
    });
    app.set_map_consent_asked(ask);
    show_chip(app);
}

fn put_card_away(app: &App) {
    LIVE.with(|l| l.borrow_mut().declined = true);
    app.set_map_consent_asked(false);
    show_chip(app);
}

fn open_settings(app: &App) {
    app.set_settings_category("Map".into());
    app.invoke_settings_asked();
}

/// A choice in Settings' list: offline at once, a provider agreed to
/// as its terms are now at once, any other asked about first.
pub(super) fn choose(app: &App, id: &str) {
    if id == "offline" {
        set_tiles(app, "offline");
        return;
    }
    let Some(p) = Provider::by_id(id) else {
        return;
    };
    let agreed = LIVE
        .with(|l| l.borrow().kept.agreed.get(p.id).map(String::as_str) == Some(p.terms_revised()));
    if agreed {
        set_tiles(app, p.id);
    } else {
        ask(app, &p, false);
    }
}

fn set_tiles(app: &App, id: &str) {
    let kept = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        l.kept.tiles = id.to_string();
        l.trouble = None;
        l.kept.clone()
    });
    Settings::change(|s| {
        s.map.tiles = kept.tiles.clone();
        s.map.agreed = kept.agreed.clone();
    });
    app.set_map_consent_asked(false);
    apply(app);
}

fn agree_to(app: &App, p: &Provider) {
    LIVE.with(|l| {
        l.borrow_mut()
            .kept
            .agreed
            .insert(p.id.to_string(), p.terms_revised().to_string());
    });
    set_tiles(app, p.id);
}

fn agreed(app: &App) {
    let Some((id, _)) = LIVE.with(|l| l.borrow_mut().asking.take()) else {
        return;
    };
    app.global::<MapSettings>().set_asking("".into());
    if let Some(p) = Provider::by_id(id) {
        agree_to(app, &p);
    }
}

/// The prompt put away: the choice as it was; for changed terms, offline
/// kept, as its button says.
fn cancelled(app: &App) {
    let Some((_, renew)) = LIVE.with(|l| l.borrow_mut().asking.take()) else {
        return;
    };
    app.global::<MapSettings>().set_asking("".into());
    if renew {
        set_tiles(app, "offline");
    }
}

/// The prompt for `p`: its hosts and terms, and for `renew` its terms'
/// change.
pub(super) fn ask(app: &App, p: &Provider, renew: bool) {
    let (has_store, has_key) = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        l.asking = Some((p.id, renew));
        (l.keys.has_store(), l.keys.has(p.id))
    });
    let name = p.name.as_str();
    let free = p.id == "free";
    let g = app.global::<MapSettings>();
    g.set_asking_title(
        if renew {
            // The map's provider prompt, its terms changed: its title
            tr!("{name} updated its terms", name = name)
        } else if free {
            // The map's provider prompt for the keyless default: its title
            tr!("Use free online maps?")
        } else {
            // The map's provider prompt for one that takes a key: its title
            tr!("Use {name} for maps?", name = name)
        }
        .into(),
    );
    g.set_asking_body(
        if renew {
            // The map's provider prompt, its terms changed: what is paused meanwhile
            tr!("Online maps are paused until you review the new terms. Until then the built-in map is shown.")
        } else {
            // The map's provider prompt: what goes out, and what never does
            tr!(
                "greycard will ask the services below for map tiles of the areas you view. This can reveal roughly where your photos were taken. Your photo files and exact positions stay on your computer."
            )
        }
        .into(),
    );
    g.set_asking_hint(
        if renew {
            String::new()
        } else if p.needs_key() && !has_key && has_store {
            // The map's provider prompt: a key comes next, and where it is kept
            tr!(
                "Next, paste your API key. It's saved securely on this computer and sent only to {name}.",
                name = name
            )
        } else if p.needs_key() && !has_key {
            // The map's provider prompt: a key comes next, and this computer can't keep it
            tr!(
                "Next, paste your API key. It's sent only to {name}, and kept only until greycard closes: this computer has no secure place to save it.",
                name = name
            )
        } else {
            // The map's provider prompt: the way back
            tr!("You can switch back to the built-in map at any time.")
        }
        .into(),
    );
    g.set_asking_cancel(
        if renew {
            // The map's provider prompt, its terms changed: keep the built-in map
            tr!("Keep the built-in map")
        } else {
            // The map's provider prompt: leave the choice as it was
            tr!("Cancel")
        }
        .into(),
    );
    g.set_asking_hosts(hosts_model(p));
    g.set_asking(p.id.into());
}

/// What `host` serves, as the prompt says it.
fn serves(host: &Host) -> String {
    match host.host.as_str() {
        // The map's provider prompt: what a host serves
        "tiles.openfreemap.org" => tr!("Streets"),
        // The map's provider prompt: what a host serves (EOX's 2016 Sentinel-2 mosaic)
        "tiles.maps.eox.at" => tr!("Satellite imagery (2016)"),
        // The map's provider prompt: what a host serves
        "api.maptiler.com" => tr!("Streets, satellite and hybrid"),
        // The map's provider prompt: what a host serves
        "tiles.stadiamaps.com" => tr!("Streets, and satellite with labels"),
        _ => String::new(),
    }
}

/// The name a host goes by: its provider's, or for the free maps, the
/// one of the two it is.
fn host_name(p: &Provider, host: &Host) -> String {
    match host.host.as_str() {
        "tiles.openfreemap.org" => "OpenFreeMap".into(),
        "tiles.maps.eox.at" => "EOX".into(),
        _ => p.name.clone(),
    }
}

fn hosts_of(p: &Provider) -> Vec<MapHost> {
    p.hosts
        .iter()
        .map(|h| {
            let name = host_name(p, h);
            MapHost {
                // A link to one host's terms of use
                terms_label: tr!("{name} terms", name = name).into(),
                name: name.into(),
                domain: h.host.clone().into(),
                serves: serves(h).into(),
                terms: h.policy.terms.into(),
            }
        })
        .collect()
}

fn hosts_model(p: &Provider) -> ModelRc<MapHost> {
    ModelRc::new(VecModel::from(hosts_of(p)))
}

/// Settings' list, with each keyed provider's key as it stands.
pub(super) fn show_choices(app: &App) {
    let choices: Vec<MapChoice> = std::iter::once(MapChoice {
        id: "offline".into(),
        // Settings › Map: the choice of no online maps
        name: tr!("Built-in map").into(),
        // Settings › Map: what the built-in map draws
        about: tr!("Land, water and your pins, drawn without asking any server.").into(),
        hosts: ModelRc::default(),
        tag: "".into(),
        tag_tone: "".into(),
        places: false,
    })
    .chain(Provider::listed().into_iter().map(|p| {
        let (tag, tone) = if !p.needs_key() {
            (String::new(), "")
        } else if LIVE.with(|l| l.borrow().refused.contains(p.id)) {
            // Settings › Map: a provider's tag, its key turned down
            (tr!("API key not accepted"), "bad")
        } else if LIVE.with(|l| l.borrow().keys.has(p.id)) {
            // Settings › Map: a provider's tag, a key kept for it
            (tr!("API key saved"), "ok")
        } else {
            // Settings › Map: a provider's tag, no key kept for it
            (tr!("Needs an API key"), "")
        };
        let (name, about) = match p.id {
            "free" => (
                // Settings › Map: the keyless default's name
                tr!("Free maps"),
                // Settings › Map: what the free maps are
                tr!("OpenFreeMap streets and EOX satellite imagery. No API key needed."),
            ),
            "maptiler" => (
                p.name.clone(),
                // Settings › Map: what MapTiler draws
                tr!("Streets, satellite and hybrid maps. Needs your own API key."),
            ),
            _ => (
                p.name.clone(),
                // Settings › Map: what Stadia Maps draws; it has no imagery without labels
                tr!("Streets, and satellite with labels. Needs your own API key."),
            ),
        };
        MapChoice {
            id: p.id.into(),
            name: name.into(),
            about: about.into(),
            hosts: hosts_model(&p),
            tag: tag.into(),
            tag_tone: tone.into(),
            places: p.names_places(),
        }
    }))
    .collect();
    app.global::<MapSettings>()
        .set_choices(ModelRc::new(VecModel::from(choices)));
}

/// What keeps the chosen maps from showing, found by the map: said on
/// the chip, `None` once they show.
pub(crate) fn trouble(app: &App, trouble: Option<Trouble>) {
    let changed = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        let changed = l.trouble != trouble;
        l.trouble = trouble;
        let id = l.provider.id;
        match trouble {
            Some(Trouble::Refused) => {
                l.refused.insert(id);
            }
            // Tiles came, or the key's allowance is what ran out: the
            // key, if any, is good.
            None | Some(Trouble::Limited) => {
                l.refused.remove(id);
            }
            // No answer says nothing of the key.
            Some(Trouble::Unreachable) => {}
        }
        changed
    });
    if changed {
        // Settings' key line and tag, and the chip, with it.
        apply(app);
    }
}

/// The chip, top left on the map: what keeps the chosen maps from
/// showing, and its button.
pub(super) fn show_chip(app: &App) {
    let (tiles, trouble, key, refused) = LIVE.with(|l| {
        let l = l.borrow();
        let t = tiles(&l.kept);
        let id = match &t {
            Tiles::Online(p) | Tiles::Renew(p) => Some(p.id),
            _ => None,
        };
        (
            t,
            l.trouble,
            id.is_some_and(|id| l.keys.has(id)),
            id.is_some_and(|id| l.refused.contains(id)),
        )
    });
    let none = || (String::new(), String::new(), "", String::new(), Act::None);
    let (text, sub, tone, button, act) = match &tiles {
        _ if app.get_map_consent_asked() => none(),
        Tiles::Unchosen | Tiles::Offline => (
            // Over the map: no online maps chosen
            tr!("Built-in map"),
            String::new(),
            "",
            // Over the map: the button to Settings › Map, to choose online maps
            tr!("Go online…"),
            Act::Settings,
        ),
        Tiles::Renew(p) => (
            // Over the map: the provider's terms changed since the user agreed
            tr!("{name} updated its terms", name = p.name),
            // Over the map: what is drawn meanwhile
            tr!("Showing the built-in map"),
            "warn",
            // Over the map: the button to the provider's new terms
            tr!("Review…"),
            Act::Review,
        ),
        Tiles::Online(p) if p.needs_key() && (refused || trouble == Some(Trouble::Refused)) => (
            // Over the map: the provider turned the key down
            tr!("{name} didn't accept your API key", name = p.name),
            String::new(),
            "bad",
            // Over the map: the button to Settings › Map, to put another key in
            tr!("Fix key…"),
            Act::Settings,
        ),
        Tiles::Online(p) if p.needs_key() && !key => (
            // Over the map: the provider chosen has no key kept
            tr!("{name} needs an API key", name = p.name),
            String::new(),
            "warn",
            // Over the map: the button to Settings › Map, to add a key
            tr!("Add key…"),
            Act::Settings,
        ),
        Tiles::Online(p) => match trouble {
            Some(Trouble::Limited) => (
                // Over the map: the key's allowance at the provider is spent
                tr!("{name} limit reached", name = p.name),
                // Over the map: what is drawn meanwhile
                tr!("Showing cached tiles"),
                "warn",
                // Over the map: the button to Settings › Map
                tr!("Settings…"),
                Act::Settings,
            ),
            Some(Trouble::Unreachable) => (
                // Over the map: the provider's hosts don't answer
                tr!("Can't reach {name}", name = p.name),
                // Over the map: what is drawn meanwhile
                tr!("Showing cached tiles"),
                "warn",
                String::new(),
                Act::None,
            ),
            _ => none(),
        },
    };
    LIVE.with(|l| l.borrow_mut().chip = act);
    app.set_map_chip_text(text.into());
    app.set_map_chip_sub(sub.into());
    app.set_map_chip_tone(tone.into());
    app.set_map_chip_button(button.into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{folder, state_for, window};
    use slint::Model;

    fn net_online() -> bool {
        LIVE.with(|l| l.borrow().net.online())
    }

    #[test]
    fn an_older_file_s_online_switch_is_the_provider_agreed_to() {
        let old = super::super::Kept {
            free: true,
            provider: "stadia".into(),
            ..Default::default()
        }
        .settled();
        assert_eq!(old.tiles, "stadia");
        assert_eq!(
            old.agreed.get("stadia").map(String::as_str),
            Some(Provider::stadia().terms_revised())
        );
        assert!(matches!(tiles(&old), Tiles::Online(_)));
        // Off, nothing was chosen: the card asks.
        let off = super::super::Kept {
            provider: "maptiler".into(),
            ..Default::default()
        }
        .settled();
        assert_eq!(tiles(&off), Tiles::Unchosen);
        // Written out, the old fields are gone.
        let json = serde_json::to_string(&old).unwrap();
        assert!(
            !json.contains("\"free\"") && !json.contains("\"provider\""),
            "{json}"
        );
    }

    #[test]
    fn a_provider_is_asked_about_before_any_request_and_cancel_leaves_it() {
        let app = window(1);
        let (_state, _worker) = state_for(&app, folder(1));
        let g = app.global::<MapSettings>();
        assert_eq!(g.get_tiles(), "offline");
        assert!(!net_online());
        g.invoke_tiles_chosen("maptiler".into());
        // Asked, and nothing let out meanwhile.
        assert_eq!(g.get_asking(), "maptiler");
        assert_eq!(g.get_tiles(), "offline");
        assert!(!net_online());
        assert!(g.get_asking_title().contains("MapTiler"));
        let hosts: Vec<MapHost> = g.get_asking_hosts().iter().collect();
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].domain, "api.maptiler.com");
        assert_eq!(hosts[0].terms, "https://www.maptiler.com/terms/");
        assert!(g.get_asking_hint().contains("API key"));
        g.invoke_consent_cancelled();
        assert_eq!(g.get_asking(), "");
        assert_eq!(g.get_tiles(), "offline");
        assert!(!net_online());
        // Agreed: chosen, and asked no more.
        g.invoke_tiles_chosen("free".into());
        assert_eq!(g.get_asking_hosts().row_count(), 2);
        g.invoke_consent_agreed();
        assert_eq!(g.get_tiles(), "free");
        assert!(net_online());
        g.invoke_tiles_chosen("offline".into());
        assert!(!net_online());
        assert_eq!(g.get_asking(), "", "offline is never asked about");
        g.invoke_tiles_chosen("free".into());
        assert_eq!(g.get_asking(), "");
        assert!(net_online());
    }

    #[test]
    fn changed_terms_pause_the_map_until_agreed_to_again() {
        let app = window(1);
        let (_state, _worker) = state_for(&app, folder(1));
        let g = app.global::<MapSettings>();
        LIVE.with(|l| {
            let mut l = l.borrow_mut();
            l.kept.tiles = "free".into();
            l.kept.agreed.insert("free".into(), "2000-01-01".into());
        });
        apply(&app);
        assert!(!net_online());
        assert!(app.get_map_chip_text().contains("updated its terms"));
        app.invoke_map_chip_clicked();
        assert_eq!(g.get_asking(), "free");
        assert!(g.get_asking_title().contains("updated its terms"));
        // Stay offline: kept so.
        g.invoke_consent_cancelled();
        assert_eq!(g.get_tiles(), "offline");
        assert_eq!(app.get_map_chip_text(), "Built-in map");
        // Agreed again from Settings.
        g.invoke_tiles_chosen("free".into());
        g.invoke_consent_agreed();
        assert!(net_online());
        assert_eq!(app.get_map_chip_text(), "");
    }

    #[test]
    fn the_card_keeps_offline_and_escape_puts_it_off_for_the_run() {
        let app = window(1);
        let (_state, _worker) = state_for(&app, folder(1));
        ask_card(&app);
        assert!(app.get_map_consent_asked());
        assert_eq!(app.get_map_chip_text(), "", "no chip under the card");
        // Put away: this run only, nothing kept.
        app.invoke_map_consent_dismissed();
        assert!(!app.get_map_consent_asked());
        assert_eq!(app.get_map_chip_text(), "Built-in map");
        ask_card(&app);
        assert!(!app.get_map_consent_asked());
        assert_eq!(LIVE.with(|l| l.borrow().kept.tiles.clone()), "");
        // Stay offline: kept.
        LIVE.with(|l| l.borrow_mut().declined = false);
        ask_card(&app);
        assert!(app.get_map_consent_asked());
        app.invoke_map_consent_offline();
        assert!(!app.get_map_consent_asked());
        assert_eq!(LIVE.with(|l| l.borrow().kept.tiles.clone()), "offline");
        LIVE.with(|l| l.borrow_mut().declined = false);
        ask_card(&app);
        assert!(!app.get_map_consent_asked(), "not asked again");
        // The card's free maps: agreed to, and online.
        app.invoke_map_consent_free();
        assert!(net_online());
        let free = Provider::free();
        assert_eq!(
            LIVE.with(|l| l.borrow().kept.agreed.get("free").cloned()),
            Some(free.terms_revised().to_string())
        );
    }

    #[test]
    fn the_chip_says_why_the_tiles_fail_and_a_load_clears_it() {
        let app = window(1);
        let (_state, _worker) = state_for(&app, folder(1));
        let g = app.global::<MapSettings>();
        g.invoke_tiles_chosen("maptiler".into());
        g.invoke_consent_agreed();
        g.set_key_typed("k".into());
        g.invoke_key_saved(g.get_key_typed());
        assert_eq!(app.get_map_chip_text(), "");
        let said = |probe| {
            trouble(&app, trouble_of(probe));
            (
                app.get_map_chip_text().to_string(),
                app.get_map_chip_sub().to_string(),
                app.get_map_chip_button().to_string(),
            )
        };
        assert_eq!(
            said(Probe::Refused),
            (
                "MapTiler didn't accept your API key".into(),
                "".into(),
                "Fix key…".into()
            )
        );
        assert!(g.get_key_refused(), "Settings says so too");
        assert_eq!(
            said(Probe::Limited),
            (
                "MapTiler limit reached".into(),
                "Showing cached tiles".into(),
                "Settings…".into()
            )
        );
        assert_eq!(
            said(Probe::Unreachable),
            (
                "Can't reach MapTiler".into(),
                "Showing cached tiles".into(),
                "".into()
            )
        );
        assert_eq!(said(Probe::Fine).0, "");
        // Refused, then tiles came after all: the key is good.
        trouble(&app, Some(Trouble::Refused));
        tiles_news(&app, TileNews::Loaded);
        assert_eq!(app.get_map_chip_text(), "");
        apply(&app);
        assert!(!g.get_key_refused());
        // Offline, a failure asks nobody and says nothing.
        g.invoke_tiles_chosen("offline".into());
        tiles_news(&app, TileNews::Failed);
        assert!(!LIVE.with(|l| l.borrow().probing));
        assert_eq!(app.get_map_chip_text(), "Built-in map");
    }

    #[test]
    fn settings_lists_offline_and_each_provider_with_its_terms() {
        let app = window(1);
        let (_state, _worker) = state_for(&app, folder(1));
        let choices: Vec<MapChoice> = app.global::<MapSettings>().get_choices().iter().collect();
        let ids: Vec<String> = choices.iter().map(|c| c.id.to_string()).collect();
        assert_eq!(ids, ["offline", "free", "maptiler", "stadia"]);
        assert_eq!(choices[0].hosts.row_count(), 0);
        for c in &choices[1..] {
            assert!(c.hosts.iter().all(|h| h.terms.starts_with("https://")));
        }
        assert_eq!(choices[1].tag, "");
        assert_eq!(choices[2].tag, "Needs an API key");
    }
}
