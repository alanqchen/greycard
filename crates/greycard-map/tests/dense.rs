//! The live map over a dense city, driven as the window drives it: run
//! by hand (`--ignored`, in release) to read its frame times off the
//! log's lines, or to profile it. It goes online, to OpenFreeMap.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use greycard_map::provider::Style;
use greycard_map::style::Palette;
use greycard_map::{Camera, Gpu, Keys, MapView, Net, Provider, Theme, View};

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

/// What the window saw of a drive: the frames it took, and the gaps
/// between them, which are the stutter a user sees while the map moves.
struct Seen {
    frames: usize,
    gaps: Vec<Duration>,
}

impl std::fmt::Display for Seen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut gaps = self.gaps.clone();
        gaps.sort_unstable();
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let at = |q: f64| gaps[((gaps.len() - 1) as f64 * q).round() as usize];
        let over = |limit: u64| {
            gaps.iter()
                .filter(|g| **g > Duration::from_millis(limit))
                .count()
        };
        write!(
            f,
            "{} frames taken; gaps between them: median {:.1} ms, p99 {:.1} ms, max {:.1} ms, \
             {} over 16 ms, {} over 33 ms, {} over 50 ms",
            self.frames,
            ms(at(0.5)),
            ms(at(0.99)),
            ms(at(1.0)),
            over(16),
            over(33),
            over(50)
        )
    }
}

/// Pumps on each wake for `time`, calling `step` every 8 ms with how
/// far through it is.
fn drive(
    map: &mut MapView,
    wakes: &mpsc::Receiver<()>,
    time: Duration,
    mut step: impl FnMut(&mut MapView, f64),
) -> Seen {
    let start = Instant::now();
    let mut next = start;
    let mut last = start;
    let mut seen = Seen {
        frames: 0,
        gaps: vec![Duration::ZERO],
    };
    while start.elapsed() < time {
        if Instant::now() >= next {
            step(map, start.elapsed().as_secs_f64() / time.as_secs_f64());
            next += Duration::from_millis(8);
        }
        let _ = wakes.recv_timeout(next.saturating_duration_since(Instant::now()));
        if map.pump().is_some() {
            seen.frames += 1;
            seen.gaps.push(last.elapsed());
            last = Instant::now();
        }
    }
    seen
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
    // OpenFreeMap's style with 3D buildings, or with
    // `GREYCARD_MAP_BENCH=maptiler` MapTiler's streets, the heavier of
    // the two, with the key the app keeps in the credential store.
    let net = Net::new();
    net.set_online(true);
    let (style, mix) = if std::env::var("GREYCARD_MAP_BENCH").as_deref() == Ok("maptiler") {
        let provider = Provider::maptiler();
        let keys = Keys::system();
        if !keys.has(provider.id) {
            eprintln!("skipped: no MapTiler key kept on this machine");
            return;
        }
        let hosts: Vec<&str> = provider.hosts.iter().map(|h| h.host.as_str()).collect();
        net.set_hosts(&hosts);
        net.use_key(&keys, &provider);
        eprintln!("drawing MapTiler's streets");
        (
            provider.style(View::Street, Theme::Dark).unwrap(),
            provider.mix,
        )
    } else {
        net.set_hosts(&["tiles.openfreemap.org"]);
        eprintln!("drawing OpenFreeMap's liberty");
        (
            Style::Url("https://tiles.openfreemap.org/styles/liberty".into()),
            Provider::free().mix,
        )
    };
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
    let (done_tx, done) = mpsc::channel();
    map.prepare_style(style, Palette::DARK, mix, move |prepared| {
        let _ = done_tx.send(prepared);
    });
    // A failure's words can carry the key: said without it.
    let style = match done.recv().unwrap() {
        Ok(style) => style,
        Err(e) => panic!("the style: {}", greycard_map::redact(&e.to_string())),
    };
    eprintln!("the style's layers: {:?}", style.layer_kinds());
    // `GREYCARD_MAP_DROP=symbol,fill-extrusion` leaves those layers out,
    // to see what each kind costs.
    let style = match std::env::var("GREYCARD_MAP_DROP") {
        Ok(kinds) => {
            eprintln!("drawn without: {kinds}");
            style.without(&kinds.split(',').collect::<Vec<_>>())
        }
        Err(_) => style,
    };
    map.set_style(&style).unwrap();
    let seen = drive(&mut map, &wakes, Duration::from_secs(6), |_, _| {});
    eprintln!("settling: {} frames taken", seen.frames);

    // Zoomed out and back in, a quarter level every 8 ms, three times.
    let mut at = 14.0;
    let seen = drive(&mut map, &wakes, Duration::from_secs(18), |map, t| {
        let want = 14.0 - 3.0 * (t * 3.0 * std::f64::consts::TAU).sin();
        map.zoom_at(1280.0, 650.0, want - at).unwrap();
        at = want;
    });
    eprintln!("zooming: {seen}");

    // Panned up and down Manhattan at zoom 15.5.
    map.jump(Camera {
        lat: 40.7527,
        lon: -73.9772,
        zoom: 15.5,
    })
    .unwrap();
    let seen = drive(&mut map, &wakes, Duration::from_secs(18), |map, t| {
        let way = if ((t * 6.0) as u32).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        map.pan(12.0 * way, 24.0 * way).unwrap();
    });
    eprintln!("panning: {seen}");
    assert!(net.refused().is_empty(), "{:?}", net.refused());
}
