//! The map drawn headless: pins where their positions are, clusters
//! gathering them, and a click's hit.

use greycard_map::style::{Palette, offline};
use greycard_map::{Camera, Gps, Hit, Net, Pin, Still};

/// A still map of the offline style, or `None` on a machine with no
/// GPU wgpu can draw with (a bare CI runner), where the test passes
/// without drawing.
fn still(width: u32, height: u32) -> Option<Still> {
    still_on(width, height, &Net::new())
}

fn still_on(width: u32, height: u32, net: &Net) -> Option<Still> {
    match Still::new(width, height, 1.0, &offline(&Palette::DARK), net) {
        Ok(s) => Some(s),
        Err(e) if e.0.contains("adapter") || e.0.contains("device") => {
            eprintln!("skipped: no device to draw on: {e}");
            None
        }
        Err(e) => panic!("a still map: {e}"),
    }
}

fn pin(id: i64, lat: f64, lon: f64, selected: bool) -> Pin {
    Pin {
        id,
        key: id,
        at: Gps::new(lat, lon, None).unwrap(),
        selected,
        current: false,
        faded: false,
    }
}

#[test]
fn a_pin_is_drawn_where_its_frame_was_taken_and_answers_a_click() {
    let Some(mut map) = still(256, 256) else {
        return;
    };
    map.jump(Camera {
        lat: 0.0,
        lon: 0.0,
        zoom: 4.0,
    })
    .unwrap();
    // One pin at the centre, chosen; none anywhere else.
    map.set_pins(&[pin(42, 0.0, 0.0, true)]).unwrap();
    let picture = map.render().unwrap();
    assert_eq!((picture.width, picture.height), (256, 256));
    let [r, g, b, _] = picture.pixel(128, 128);
    // The chosen pin's blue, #5b8def.
    assert!(b > 200 && r < 140 && g > 100, "the centre is {r},{g},{b}");
    let [r, g, b, _] = picture.pixel(20, 20);
    assert!(
        r < 60 && g < 60 && b < 60,
        "a corner is ground: {r},{g},{b}"
    );
    assert_eq!(map.hit(128.0, 128.0).unwrap(), Hit::Pin(42));
    assert_eq!(map.hit(20.0, 20.0).unwrap(), Hit::Nothing);
}

#[test]
fn pins_close_together_gather_into_a_cluster_of_them_all() {
    let Some(mut map) = still(256, 256) else {
        return;
    };
    map.jump(Camera {
        lat: 47.6553,
        lon: -122.3035,
        zoom: 3.0,
    })
    .unwrap();
    // Three frames a few metres apart: one cluster at zoom 3.
    map.set_pins(&[
        pin(1, 47.6553, -122.3035, false),
        pin(2, 47.6554, -122.3036, false),
        pin(3, 47.6552, -122.3034, false),
    ])
    .unwrap();
    map.render().unwrap();
    assert_eq!(map.hit(128.0, 128.0).unwrap(), Hit::Cluster(vec![1, 2, 3]));
}

/// A style that names hosts: tiles, glyphs and a sprite.
fn style_naming_hosts() -> String {
    let mut style: serde_json::Value = serde_json::from_str(&offline(&Palette::DARK)).unwrap();
    style["sources"]["far"] = serde_json::json!({
        "type": "raster",
        "tiles": ["https://tiles.example.invalid/{z}/{x}/{y}.png"],
        "tileSize": 256,
    });
    style["layers"].as_array_mut().unwrap().insert(
        1,
        serde_json::json!({ "id": "far", "type": "raster", "source": "far" }),
    );
    style.to_string()
}

#[test]
fn offline_the_map_asks_the_network_for_nothing() {
    let net = Net::new();
    let Some(mut map) = still_on(128, 128, &net) else {
        return;
    };
    map.set_style(
        &greycard_map::provider::Style::Json(serde_json::from_str(&style_naming_hosts()).unwrap()),
        &Palette::DARK,
        true,
    )
    .unwrap();
    // Even agreed to, a host is not asked while the map is offline: a
    // still map that needs its tiles fails to draw rather than ask.
    net.set_hosts(&["tiles.example.invalid"]);
    let failed = map.render().unwrap_err();
    assert!(
        failed.0.contains("Online connectivity is disabled"),
        "{failed}"
    );
    // No request reached the guard, which every one passes to go out.
    assert!(net.refused().is_empty(), "{:?}", net.refused());
    assert!(!net.online());
}

#[test]
fn online_a_host_not_agreed_to_is_refused() {
    let net = Net::new();
    net.set_online(true);
    net.set_hosts(&["tiles.openfreemap.org"]);
    let Some(mut map) = still_on(128, 128, &net) else {
        return;
    };
    map.set_style(
        &greycard_map::provider::Style::Json(serde_json::from_str(&style_naming_hosts()).unwrap()),
        &Palette::DARK,
        true,
    )
    .unwrap();
    // The tiles fail; the picture still comes, without them.
    let _ = map.render();
    assert_eq!(net.refused(), ["tiles.example.invalid"]);
}

/// The free provider's three views, drawn from its real hosts: run by
/// hand (`--ignored`), since it goes online.
#[test]
#[ignore = "asks OpenFreeMap and EOX for tiles"]
fn the_free_views_draw_online() {
    use greycard_map::{Provider, Theme, View};
    let free = Provider::free();
    for view in View::ALL {
        // Terrain isn't one of its views.
        let Some(style) = free.style(view, Theme::Dark) else {
            continue;
        };
        let net = Net::new();
        net.set_online(true);
        net.set_hosts(&free.hosts_for(view));
        let Some(mut map) = still_on(256, 256, &net) else {
            return;
        };
        map.set_style(&style, &Palette::DARK, free.mix).unwrap();
        map.jump(Camera {
            lat: 47.6553,
            lon: -122.3035,
            zoom: 12.0,
        })
        .unwrap();
        let picture = map.render().unwrap();
        if let Some(dir) = std::env::var_os("GREYCARD_MAP_DUMP") {
            let path = std::path::Path::new(&dir).join(format!("{view:?}.rgba"));
            std::fs::write(path, &picture.rgba).unwrap();
        }
        // Tiles drew something other than a flat ground.
        let mut seen = std::collections::HashSet::new();
        for y in (0..256).step_by(8) {
            for x in (0..256).step_by(8) {
                seen.insert(picture.pixel(x, y));
            }
        }
        eprintln!(
            "{view:?}: {} colours, refused {:?}",
            seen.len(),
            net.refused()
        );
        assert!(seen.len() > 20, "{view:?} drew {} colours", seen.len());
        assert!(net.refused().is_empty(), "{view:?}: {:?}", net.refused());
    }
}
