//! The map drawn headless: pins where their positions are, clusters
//! gathering them, and a click's hit.

use greycard_map::style::{Palette, offline};
use greycard_map::{Camera, Gps, Hit, Pin, Still};

/// A still map of the offline style, or `None` on a machine with no
/// GPU wgpu can draw with (a bare CI runner), where the test passes
/// without drawing.
fn still(width: u32, height: u32) -> Option<Still> {
    match Still::new(width, height, 1.0, &offline(&Palette::DARK), false) {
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
        at: Gps::new(lat, lon, None).unwrap(),
        selected,
    }
}

#[test]
fn a_pin_is_drawn_where_its_frame_was_taken_and_answers_a_click() {
    let Some(map) = still(256, 256) else { return };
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
    let Some(map) = still(256, 256) else { return };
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
