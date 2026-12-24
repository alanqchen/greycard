//! The live map on a device of the test's own, as on the window's: its
//! frames come from its thread through the wakes, into the ring's
//! textures, and follow a drag and a zoom. Its pins are photos, drawn as
//! the map asks for them.

use std::sync::mpsc;
use std::time::Duration;

use greycard_map::style::Palette;
use greycard_map::{Camera, Gps, Gpu, Hit, MapView, Net, Photo, Pin, PinImage};

/// A device as the window's, or `None` on a machine with none.
fn gpu() -> Option<Gpu> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .ok()?;
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
    Some(Gpu {
        instance,
        device,
        queue,
    })
}

/// A map, what its wakes send, and the pin images it asks for.
struct Live {
    map: MapView,
    wakes: mpsc::Receiver<()>,
    asked: mpsc::Receiver<Vec<PinImage>>,
}

fn view(gpu: &Gpu, width: u32, height: u32) -> Live {
    let (tx, wakes) = mpsc::channel();
    let wake = std::sync::Arc::new(move || {
        let _ = tx.send(());
    });
    let mut map = MapView::new(
        gpu.clone(),
        width,
        height,
        1.0,
        &Palette::DARK,
        &Net::new(),
        wake,
    )
    .expect("a live map");
    let (tx, asked) = mpsc::channel();
    map.watch(
        Box::new(|_| {}),
        Box::new(move |wanted| {
            let _ = tx.send(wanted);
        }),
    );
    Live { map, wakes, asked }
}

/// A photo all of one blue.
const BLUE: [u8; 3] = [40, 120, 240];

/// Pumps as the window would on each wake until a frame comes, drawing
/// the pin images the map asks for meanwhile, as the window does.
fn frame(live: &mut Live) -> wgpu::Texture {
    let rgb: Vec<u8> = BLUE.repeat(16 * 16);
    for _ in 0..200 {
        while let Ok(wanted) = live.asked.try_recv() {
            for which in wanted {
                let photo = Photo {
                    width: 16,
                    height: 16,
                    rgb: &rgb,
                };
                live.map
                    .set_pin_image(which, Some(photo), Some(photo), &Palette::DARK)
                    .unwrap();
            }
        }
        if let Some(t) = live.map.pump() {
            return t;
        }
        let _ = live.wakes.recv_timeout(Duration::from_millis(50));
    }
    panic!("no frame came");
}

/// Pumps until the map answers the pointer's hit test, or for a while
/// when none comes.
fn hover(live: &mut Live) -> Option<Hit> {
    for _ in 0..10 {
        live.map.pump();
        if let Some(hit) = live.map.hover_answer() {
            return Some(hit);
        }
        let _ = live.wakes.recv_timeout(Duration::from_millis(50));
    }
    None
}

/// The pixel at `x`, `y` of `texture`.
fn pixel(gpu: &Gpu, texture: &wgpu::Texture, x: u32, y: u32) -> [u8; 4] {
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 256,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    gpu.device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .unwrap();
    let data = buffer.slice(..).get_mapped_range().unwrap();
    [data[0], data[1], data[2], data[3]]
}

fn blue([r, g, b, _]: [u8; 4]) -> bool {
    b > 200 && r < 140 && g > 100
}

#[test]
fn the_live_map_draws_its_pins_and_follows_a_drag_and_a_zoom() {
    let Some(gpu) = gpu() else {
        eprintln!("skipped: no device to draw on");
        return;
    };
    let mut live = view(&gpu, 256, 256);
    live.map
        .jump(Camera {
            lat: 0.0,
            lon: 0.0,
            zoom: 4.0,
        })
        .unwrap();
    live.map
        .set_pins(&[Pin {
            id: 42,
            key: 42,
            at: Gps::new(0.0, 0.0, None).unwrap(),
            selected: true,
            current: false,
            faded: false,
        }])
        .unwrap();
    let mut texture = frame(&mut live);
    // The first frame may come before the pins, or their image: take
    // frames until it shows. The pin stands on its spot, its photo's
    // middle some 22 px above it at this zoom.
    for _ in 0..20 {
        if blue(pixel(&gpu, &texture, 128, 106)) {
            break;
        }
        texture = frame(&mut live);
    }
    assert_eq!((texture.width(), texture.height()), (256, 256));
    assert!(
        blue(pixel(&gpu, &texture, 128, 106)),
        "the pin at the centre"
    );
    assert_eq!(live.map.hit(128.0, 106.0).unwrap(), Hit::Pin(42));
    // The pointer's hit test is not waited for: its answer comes with
    // a pump. Of points asked while one is out, the newest is answered.
    assert_eq!(hover(&mut live), None, "nothing asked");
    live.map.hover(4.0, 4.0);
    live.map.hover(60.0, 200.0);
    live.map.hover(128.0, 106.0);
    assert_eq!(hover(&mut live), Some(Hit::Nothing), "the first point");
    assert_eq!(hover(&mut live), Some(Hit::Pin(42)), "then the newest");
    assert_eq!(hover(&mut live), None, "the one between was dropped");
    // Once the pointer has left, an answer still to come is not told.
    live.map.hover(128.0, 106.0);
    live.map.hover_end();
    assert_eq!(hover(&mut live), None);
    live.map.hover(128.0, 106.0);
    assert_eq!(hover(&mut live), Some(Hit::Pin(42)), "and asked again");

    // Dragged 60 px right, the pin follows: on a frame after the drag,
    // which may not be the first one taken.
    live.map.pan(60.0, 0.0).unwrap();
    let mut texture = frame(&mut live);
    for _ in 0..20 {
        if blue(pixel(&gpu, &texture, 188, 106)) {
            break;
        }
        texture = frame(&mut live);
    }
    assert!(
        blue(pixel(&gpu, &texture, 188, 106)),
        "the pin dragged right"
    );
    assert!(!blue(pixel(&gpu, &texture, 128, 106)));
    let (x, y) = live
        .map
        .point_of(Gps::new(0.0, 0.0, None).unwrap())
        .unwrap();
    assert!(
        (x - 188.0).abs() < 1.0 && (y - 128.0).abs() < 1.0,
        "{x},{y}"
    );
    let under = live.map.position_at(128.0, 128.0).unwrap().unwrap();
    assert!(under.lon < 0.0 && under.lat.abs() < 1e-6, "{under:?}");

    // A zoom in about the pin keeps it there. The camera is the shown
    // frame's, so it comes with a frame drawn after the zoom.
    live.map.zoom_at(188.0, 128.0, 1.0).unwrap();
    let mut texture = frame(&mut live);
    for _ in 0..20 {
        if (live.map.camera().unwrap().zoom - 5.0).abs() < 1e-9 {
            break;
        }
        texture = frame(&mut live);
    }
    let camera = live.map.camera().unwrap();
    assert!((camera.zoom - 5.0).abs() < 1e-9, "{camera:?}");
    assert!(
        blue(pixel(&gpu, &texture, 188, 106)),
        "the pin zoomed about"
    );

    // At another size the frames come at it.
    live.map.resize(128, 96, 2.0).unwrap();
    let texture = frame(&mut live);
    assert_eq!((texture.width(), texture.height()), (256, 192));
}

#[test]
fn a_cluster_asks_for_its_top_photo_and_the_one_behind_it() {
    let Some(gpu) = gpu() else {
        eprintln!("skipped: no device to draw on");
        return;
    };
    let mut live = view(&gpu, 256, 256);
    live.map
        .jump(Camera {
            lat: 0.0,
            lon: 0.0,
            zoom: 3.0,
        })
        .unwrap();
    let pin = |key: i64, lon: f64, selected: bool| Pin {
        id: key,
        key,
        at: Gps::new(0.0, lon, None).unwrap(),
        selected,
        current: false,
        faded: false,
    };
    // Pumps until the map asks for `want`, or gives up.
    let asks_for = |live: &mut Live, want: PinImage| {
        let mut asked = Vec::new();
        for _ in 0..200 {
            while let Ok(wanted) = live.asked.try_recv() {
                asked.extend(wanted);
            }
            if asked.contains(&want) {
                return Ok(());
            }
            live.map.pump();
            let _ = live.wakes.recv_timeout(Duration::from_millis(50));
        }
        Err(asked)
    };
    // Close enough to gather; the chosen one, the lower key, on top.
    live.map
        .set_pins(&[pin(5, 0.0, true), pin(9, 0.01, false)])
        .unwrap();
    let some = PinImage::Cluster {
        key: 5,
        under: 9,
        chosen: true,
        every: false,
    };
    asks_for(&mut live, some).unwrap();
    // Both chosen: the back card is too.
    live.map
        .set_pins(&[pin(5, 0.0, true), pin(9, 0.01, true)])
        .unwrap();
    let every = PinImage::Cluster {
        key: 9,
        under: 5,
        chosen: true,
        every: true,
    };
    asks_for(&mut live, every).unwrap();
}

/// The map's thread draws a frame only once the window has taken the
/// last: asks taken in meanwhile are drawn as one, and nothing is drawn
/// for a window that is not pumping.
#[test]
fn a_frame_waits_to_be_taken_before_the_next_is_drawn() {
    let Some(gpu) = gpu() else {
        eprintln!("skipped: no device to draw on");
        return;
    };
    let mut live = view(&gpu, 256, 256);
    live.map
        .jump(Camera {
            lat: 0.0,
            lon: 0.0,
            zoom: 4.0,
        })
        .unwrap();
    // Until the map is still: a frame, then no wake for a while.
    loop {
        live.map.pump();
        if live.wakes.recv_timeout(Duration::from_millis(400)).is_err() {
            break;
        }
    }
    // The first pan is drawn and its frame left for the window, which
    // its wake says. The two after it wait for that frame to be taken.
    // The hit waits for the map's thread to have taken them in, and the
    // sleep gives it the time it would need to draw them if it did not
    // wait. Too short a sleep can only let a fault pass.
    live.map.pan(10.0, 0.0).unwrap();
    live.wakes
        .recv_timeout(Duration::from_secs(10))
        .expect("the first pan's wake");
    live.map.pan(10.0, 0.0).unwrap();
    live.map.pan(10.0, 0.0).unwrap();
    live.map.hit(1.0, 1.0).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let east = |live: &Live| live.map.camera().unwrap().lon;
    let before = east(&live);
    assert!(live.map.pump().is_some(), "the first pan's frame");
    let first = east(&live);
    assert!(first < before, "the map moved under the drag: {first}");
    // Taking it let the next be drawn, with both pans that waited.
    let mut texture = None;
    for _ in 0..40 {
        let _ = live.wakes.recv_timeout(Duration::from_millis(50));
        texture = live.map.pump();
        if texture.is_some() {
            break;
        }
    }
    assert!(texture.is_some(), "a frame once the first was taken");
    let second = east(&live);
    assert!(
        ((before - second) / (before - first) - 3.0).abs() < 0.01,
        "the two pans that waited came in one frame: {before} {first} {second}"
    );
}

/// Closed, the view waits for its thread to have let the map go: the
/// window's close then finds nothing still drawing on its device.
#[test]
fn a_closed_map_s_thread_has_let_go_of_it() {
    let Some(gpu) = gpu() else {
        eprintln!("skipped: no device to draw on");
        return;
    };
    let wake: greycard_map::Wake = std::sync::Arc::new(|| {});
    let mut map = MapView::new(
        gpu.clone(),
        256,
        256,
        1.0,
        &Palette::DARK,
        &Net::new(),
        wake.clone(),
    )
    .expect("a live map");
    map.pan(10.0, 0.0).unwrap();
    assert!(
        std::sync::Arc::strong_count(&wake) > 1,
        "held by its thread"
    );
    map.close(Duration::from_secs(30));
    assert_eq!(std::sync::Arc::strong_count(&wake), 1);
}
