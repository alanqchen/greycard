//! The live map on a device of the test's own, as on the window's: its
//! frames come through the wakes, into the ring's textures, and follow a
//! drag and a zoom.

use std::sync::mpsc;
use std::time::Duration;

use greycard_map::style::{Palette, offline};
use greycard_map::{Camera, Gps, Gpu, Hit, MapView, Net, Pin};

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

/// A map and what its wakes send.
fn view(gpu: &Gpu, width: u32, height: u32) -> (MapView, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    let wake = std::sync::Arc::new(move || {
        let _ = tx.send(());
    });
    let view = MapView::new(
        gpu.clone(),
        width,
        height,
        1.0,
        &offline(&Palette::DARK),
        &Net::new(),
        wake,
    )
    .expect("a live map");
    (view, rx)
}

/// Pumps as the window would on each wake until a frame comes.
fn frame(view: &mut MapView, wakes: &mpsc::Receiver<()>) -> wgpu::Texture {
    for _ in 0..200 {
        if let Some(t) = view.pump().unwrap() {
            return t;
        }
        let _ = wakes.recv_timeout(Duration::from_millis(50));
    }
    panic!("no frame came");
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
    let (mut map, wakes) = view(&gpu, 256, 256);
    map.jump(Camera {
        lat: 0.0,
        lon: 0.0,
        zoom: 4.0,
    })
    .unwrap();
    map.set_pins(&[Pin {
        id: 42,
        at: Gps::new(0.0, 0.0, None).unwrap(),
        selected: true,
        faded: false,
    }])
    .unwrap();
    let mut texture = frame(&mut map, &wakes);
    // The first frame may come before the pins: take frames until it shows.
    for _ in 0..20 {
        if blue(pixel(&gpu, &texture, 128, 128)) {
            break;
        }
        texture = frame(&mut map, &wakes);
    }
    assert_eq!((texture.width(), texture.height()), (256, 256));
    assert!(
        blue(pixel(&gpu, &texture, 128, 128)),
        "the pin at the centre"
    );
    assert_eq!(map.hit(128.0, 128.0).unwrap(), Hit::Pin(42));

    // Dragged 60 px right, the pin follows: on a frame after the drag,
    // which may not be the first one taken.
    map.pan(60.0, 0.0).unwrap();
    let mut texture = frame(&mut map, &wakes);
    for _ in 0..20 {
        if blue(pixel(&gpu, &texture, 188, 128)) {
            break;
        }
        texture = frame(&mut map, &wakes);
    }
    assert!(
        blue(pixel(&gpu, &texture, 188, 128)),
        "the pin dragged right"
    );
    assert!(!blue(pixel(&gpu, &texture, 128, 128)));
    let (x, y) = map.point_of(Gps::new(0.0, 0.0, None).unwrap()).unwrap();
    assert!(
        (x - 188.0).abs() < 1.0 && (y - 128.0).abs() < 1.0,
        "{x},{y}"
    );
    let under = map.position_at(128.0, 128.0).unwrap().unwrap();
    assert!(under.lon < 0.0 && under.lat.abs() < 1e-6, "{under:?}");

    // A zoom in about the pin keeps it there.
    map.zoom_at(188.0, 128.0, 1.0).unwrap();
    let camera = map.camera().unwrap();
    assert!((camera.zoom - 5.0).abs() < 1e-9, "{camera:?}");
    let mut texture = frame(&mut map, &wakes);
    for _ in 0..20 {
        if blue(pixel(&gpu, &texture, 188, 128)) {
            break;
        }
        texture = frame(&mut map, &wakes);
    }
    assert!(
        blue(pixel(&gpu, &texture, 188, 128)),
        "the pin zoomed about"
    );

    // At another size the frames come at it.
    map.resize(128, 96, 2.0).unwrap();
    let texture = frame(&mut map, &wakes);
    assert_eq!((texture.width(), texture.height()), (256, 192));
}
