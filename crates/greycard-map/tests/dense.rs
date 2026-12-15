//! The live map over a dense city, driven as the window drives it: run
//! by hand (`--ignored`, in release) to read its frame times off the
//! log's lines, or to profile it. It goes online, to OpenFreeMap.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use greycard_map::provider::Style;
use greycard_map::style::Palette;
use greycard_map::{Camera, Gpu, MapView, Net, Provider};

fn gpu() -> Option<Gpu> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .ok()?;
    let info = adapter.get_info();
    eprintln!("drawing on {} ({:?})", info.name, info.backend);
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
    Some(Gpu {
        instance,
        device,
        queue,
    })
}

/// Pumps on each wake for `time`, calling `step` every 8 ms with how
/// far through it is, and says how many frames the window took.
fn drive(
    map: &mut MapView,
    wakes: &mpsc::Receiver<()>,
    time: Duration,
    mut step: impl FnMut(&mut MapView, f64),
) -> usize {
    let start = Instant::now();
    let mut next = start;
    let mut frames = 0;
    while start.elapsed() < time {
        if Instant::now() >= next {
            step(map, start.elapsed().as_secs_f64() / time.as_secs_f64());
            next += Duration::from_millis(8);
        }
        let _ = wakes.recv_timeout(next.saturating_duration_since(Instant::now()));
        if map.pump().is_some() {
            frames += 1;
        }
    }
    frames
}

#[test]
#[ignore = "asks OpenFreeMap for tiles, and takes a minute"]
fn a_dense_city_zoomed_and_panned() {
    tracing_subscriber::fmt()
        .with_env_filter("warn,greycard_map=info")
        .with_writer(std::io::stderr)
        .init();
    let Some(gpu) = gpu() else {
        eprintln!("skipped: no device to draw on");
        return;
    };
    let free = Provider::free();
    let net = Net::new();
    net.set_online(true);
    net.set_hosts(&["tiles.openfreemap.org"]);
    let (tx, wakes) = mpsc::channel();
    let wake = std::sync::Arc::new(move || {
        let _ = tx.send(());
    });
    // The window's size on a 1440p display.
    let mut map = MapView::new(gpu, 2560, 1300, 1.0, &Palette::DARK, &net, wake).unwrap();
    map.jump(Camera {
        lat: 40.7527,
        lon: -73.9772,
        zoom: 14.0,
    })
    .unwrap();
    // A style with 3D buildings, as MapTiler's streets have.
    let (done_tx, done) = mpsc::channel();
    map.prepare_style(
        Style::Url("https://tiles.openfreemap.org/styles/liberty".into()),
        Palette::DARK,
        free.mix,
        move |prepared| {
            let _ = done_tx.send(prepared);
        },
    );
    let style = done.recv().unwrap().unwrap();
    map.set_style(&style).unwrap();
    let frames = drive(&mut map, &wakes, Duration::from_secs(6), |_, _| {});
    eprintln!("settling: {frames} frames taken");

    // Zoomed out and back in, a quarter level every 8 ms, three times.
    let mut at = 14.0;
    let frames = drive(&mut map, &wakes, Duration::from_secs(18), |map, t| {
        let want = 14.0 - 3.0 * (t * 3.0 * std::f64::consts::TAU).sin();
        map.zoom_at(1280.0, 650.0, want - at).unwrap();
        at = want;
    });
    eprintln!("zooming: {frames} frames taken, {} a second", frames / 18);

    // Panned up and down Manhattan at zoom 15.5.
    map.jump(Camera {
        lat: 40.7527,
        lon: -73.9772,
        zoom: 15.5,
    })
    .unwrap();
    let frames = drive(&mut map, &wakes, Duration::from_secs(18), |map, t| {
        let way = if ((t * 6.0) as u32).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        map.pan(12.0 * way, 24.0 * way).unwrap();
    });
    eprintln!("panning: {frames} frames taken, {} a second", frames / 18);
    assert!(net.refused().is_empty(), "{:?}", net.refused());
}
