//! Tests of the whole video path: hub routing and policy, decoder threads, signals, the GPU tile, and a real call.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dissent_core::EncodedVideo;
use dissent_video::encode::{self, EncoderConfig};
use dissent_video::pattern::PatternSource;
use dissent_video::{CaptureFormat, Codec, VideoSource};

use iced::widget::shader;

use super::*;

/// A hub with no engine, and the number of keyframe requests it sent.
fn hub() -> (VideoHub, Arc<AtomicUsize>) {
    let asks = Arc::new(AtomicUsize::new(0));
    let counter = asks.clone();
    let hub = VideoHub::detached(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    (hub, asks)
}

fn frame(key: &StreamKey, keyframe: bool, frame_id: u32, payload: Vec<u8>) -> EncodedVideo {
    EncodedVideo { root_id: key.root_id.clone(), screen: key.screen, av1: false, keyframe, frame_id, payload }
}

/// `count` H.264 chunks of the moving test pattern, from dissent-video's own encoder, as a sender makes them.
fn h264_chunks(width: u32, height: u32, count: usize, kbps: u32) -> Vec<(bool, Vec<u8>)> {
    let mut source = PatternSource::new(CaptureFormat { width, height, fps: 30 }, 0x5eed);
    let mut encoder = encode::open(
        Codec::H264,
        EncoderConfig { width, height, fps: 30, bitrate_kbps: kbps, keyframe_interval: 300, screen: false },
    )
    .expect("encoder");
    let mut out = Vec::new();
    while out.len() < count {
        let picture = source.next_frame().expect("pattern");
        for chunk in encoder.encode(&picture).expect("encode") {
            out.push((chunk.keyframe, chunk.data));
        }
    }
    out.truncate(count);
    out
}

/// Waits for `done`, polling; the bound only keeps a broken build from hanging.
fn wait_for(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_hidden_stream_is_taken_from_the_engine_and_never_decoded() {
    let (hub, asks) = hub();
    let key = StreamKey::camera("alice");
    for id in 0..50 {
        assert!(hub.push(frame(&key, id == 0, id, vec![0; 100])), "taken, so the engine makes no JPEG either");
    }
    assert_eq!(hub.live_workers(), 0, "no decoder for a hidden stream");
    assert!(hub.stats(&key).is_none());
    assert_eq!(asks.load(Ordering::SeqCst), 0);
}

#[test]
fn real_h264_chunks_decode_through_the_hub_to_the_latest_picture() {
    let (mut hub, _) = hub();
    let key = StreamKey::camera("alice");
    hub.show(key.clone(), 640);
    let tile = hub.tile(&key).expect("a shown stream has a tile");
    assert_eq!(tile.key(), &key);
    let chunks = h264_chunks(640, 360, 20, 800);
    assert!(chunks[0].0, "the encoder starts with a keyframe");
    for (i, (keyframe, data)) in chunks.into_iter().enumerate() {
        hub.push(frame(&key, keyframe, i as u32, data));
        // One at a time, as a 30 fps stream would arrive to a decoder that keeps up.
        wait_for("the frame to decode", || hub.stats(&key).is_some_and(|s| s.decoded + s.dropped > i as u64));
    }
    let stats = hub.stats(&key).unwrap();
    assert_eq!((stats.received, stats.decoded, stats.dropped, stats.decode_errors), (20, 20, 0, 0), "{stats:?}");
    assert_eq!((stats.width, stats.height), (640, 360));
    assert!(stats.avg_decode > Duration::ZERO);
    let picture = hub.take_frame(&key).expect("the latest picture is waiting");
    assert_eq!((picture.width(), picture.height()), (640, 360));
    assert_eq!(picture.pts_us(), 19, "only the newest picture is kept");
    assert!(hub.take_frame(&key).is_none(), "and taken once");
    hub.hide_all();
    hub.join_ended();
    assert_eq!(hub.live_workers(), 0);
}

#[test]
fn deltas_before_the_first_keyframe_are_dropped_and_a_keyframe_is_asked_once() {
    let (mut hub, asks) = hub();
    let key = StreamKey::screen("bob");
    hub.show(key.clone(), 1280);
    assert_eq!(asks.load(Ordering::SeqCst), 1, "showing a stream asks for a keyframe at once");
    for id in 0..10 {
        hub.push(frame(&key, false, id, vec![1, 2, 3]));
    }
    let stats = hub.stats(&key).unwrap();
    assert_eq!((stats.received, stats.dropped, stats.decoded), (10, 10, 0));
    assert_eq!(asks.load(Ordering::SeqCst), 1, "no second ask within a second");
    assert_eq!(stats.keyframe_requests, 1);
}

#[test]
fn a_full_queue_drops_until_the_next_keyframe_and_asks_for_one() {
    let (hub, asks) = hub();
    let key = StreamKey::screen("bob");
    // A stream whose "decoder" is this test: nothing drains the queue until the test reads it.
    let rx = hub.attach(&key);
    let t0 = Instant::now();
    let route = |kf: bool, id: u32, at: u64| hub.route_at(frame(&key, kf, id, vec![id as u8]), t0 + Duration::from_millis(at));
    route(true, 0, 0);
    route(false, 1, 33);
    route(false, 2, 66);
    assert_eq!(hub.stats(&key).unwrap().dropped, 0, "three fit");
    route(false, 3, 2000);
    assert_eq!(hub.stats(&key).unwrap().dropped, 1, "the fourth does not");
    assert_eq!(asks.load(Ordering::SeqCst), 1, "and a keyframe is asked for");
    // The decoder catches up, but deltas after the gap cannot decode: they are dropped without queueing.
    let queued: Vec<u32> = rx.try_iter().map(|p| p.frame_id).collect();
    assert_eq!(queued, [0, 1, 2]);
    route(false, 4, 2033);
    route(false, 5, 2066);
    assert!(rx.try_recv().is_err(), "deltas wait for the keyframe");
    assert_eq!(hub.stats(&key).unwrap().dropped, 3);
    route(true, 6, 2100);
    route(false, 7, 2133);
    let queued: Vec<u32> = rx.try_iter().map(|p| p.frame_id).collect();
    assert_eq!(queued, [6, 7], "the keyframe and what follows it pass");
    assert_eq!(asks.load(Ordering::SeqCst), 1);
}

#[test]
fn a_frame_that_fails_to_decode_drops_the_stream_until_a_keyframe_then_it_recovers() {
    let (mut hub, _) = hub();
    let key = StreamKey::camera("carol");
    hub.show(key.clone(), 320);
    // An AV1 "keyframe" that is not AV1: the decoder fails on it.
    let mut junk = frame(&key, true, 0, vec![0xff; 64]);
    junk.av1 = true;
    hub.push(junk);
    wait_for("the decode error", || hub.stats(&key).unwrap().decode_errors >= 1);
    hub.push(frame(&key, false, 1, vec![0; 16]));
    wait_for("the delta to be dropped", || hub.stats(&key).unwrap().dropped >= 1);
    let chunks = h264_chunks(320, 180, 3, 300);
    for (i, (keyframe, data)) in chunks.into_iter().enumerate() {
        hub.push(frame(&key, keyframe, 10 + i as u32, data));
        wait_for("the frame", || hub.stats(&key).unwrap().decoded > i as u64);
    }
    assert_eq!(hub.take_frame(&key).map(|f| (f.width(), f.height())), Some((320, 180)), "a new keyframe recovers the stream");
}

#[test]
fn your_own_tiles_start_no_decoder_and_clear_with_the_call() {
    let (mut hub, _) = hub();
    let mine = StreamKey::screen("me");
    hub.set_own([(mine.clone(), 1600)]);
    assert_eq!(hub.own().get(&mine), Some(&1600));
    assert_eq!(hub.live_workers(), 0, "your own share is drawn from the engine's previews, not decoded");
    assert!(hub.tile(&mine).is_none());
    hub.hide_all();
    assert!(hub.own().is_empty(), "the call's end forgets your own tiles");
}

#[test]
fn decoder_threads_end_with_their_streams_and_with_the_hub() {
    let (mut hub, _) = hub();
    let keys: Vec<StreamKey> = ["a", "b", "c"].into_iter().map(StreamKey::camera).collect();
    hub.set_shown(keys.iter().map(|k| (k.clone(), 320)));
    assert_eq!(hub.live_workers(), 3);
    hub.set_shown(keys.iter().map(|k| (k.clone(), 640)));
    assert_eq!(hub.live_workers(), 3, "a width change keeps the decoder");

    hub.set_shown([(keys[0].clone(), 320), (keys[1].clone(), 320)]);
    hub.join_ended();
    assert_eq!(hub.live_workers(), 2, "hiding a stream ends its thread");
    assert!(hub.tile(&keys[2]).is_none());

    let live = hub.live_counter();
    drop(hub);
    assert_eq!(live.load(Ordering::SeqCst), 0, "dropping the hub ends every thread before it returns");
}

#[test]
fn a_thread_that_cannot_keep_up_still_ends_when_its_stream_is_hidden() {
    let (mut hub, _) = hub();
    let key = StreamKey::screen("dave");
    hub.show(key.clone(), 1920);
    for (i, (keyframe, data)) in h264_chunks(640, 360, 30, 800).into_iter().enumerate() {
        hub.push(frame(&key, keyframe, i as u32, data));
    }
    hub.hide(&key);
    hub.join_ended();
    assert_eq!(hub.live_workers(), 0);
}

#[tokio::test]
async fn the_subscription_carries_one_signal_per_stream_until_the_picture_is_taken() {
    use iced::futures::StreamExt;

    let (mut hub, _) = hub();
    let a = StreamKey::camera("alice");
    let b = StreamKey::screen("bob");
    hub.set_shown([(a.clone(), 320), (b.clone(), 320)]);
    let mut signals = hub.signal_stream().boxed();
    let chunks = h264_chunks(320, 180, 6, 300);
    for (i, (keyframe, data)) in chunks.iter().cloned().enumerate() {
        for key in [&a, &b] {
            hub.push(frame(key, keyframe, i as u32, data.clone()));
        }
        wait_for("both streams to decode", || [&a, &b].iter().all(|k| hub.stats(k).unwrap().decoded > i as u64));
    }
    macro_rules! next {
        () => {
            tokio::time::timeout(Duration::from_millis(200), signals.next()).await
        };
    }
    let mut got = vec![next!().ok().flatten(), next!().ok().flatten()];
    got.sort_by_key(|g| format!("{g:?}"));
    assert_eq!(got, [Some(FrameReady(a.clone())), Some(FrameReady(b.clone()))], "one per stream for six pictures each");
    assert!(next!().is_err(), "nothing more while the pictures wait");

    // The tile draws stream a: its next picture signals again; b, still not drawn, stays quiet.
    hub.take_frame(&a);
    let (keyframe, data) = h264_chunks(320, 180, 7, 300).pop().unwrap();
    for key in [&a, &b] {
        hub.push(frame(key, keyframe, 6, data.clone()));
    }
    wait_for("both to decode", || [&a, &b].iter().all(|k| hub.stats(k).unwrap().decoded > 6));
    assert_eq!(next!().ok().flatten(), Some(FrameReady(a.clone())));
    assert!(next!().is_err());
}

/// Renders a decoded picture through the real shader pipeline on whatever GPU (or software adapter) the machine has,
/// and reads the pixels back. Skips where there is no adapter (CI's Linux runner).
#[tokio::test]
async fn the_tile_shader_draws_the_picture_letterboxed_in_its_colours_and_frees_it_when_hidden() {
    use iced::widget::shader::{Pipeline as _, Primitive as _, Viewport};
    use iced::{wgpu, Rectangle, Size};

    let instance = wgpu::Instance::default();
    let Ok(adapter) = instance.request_adapter(&wgpu::RequestAdapterOptions::default()).await else {
        eprintln!("skipped: no GPU adapter");
        return;
    };
    let (device, queue) = adapter.request_device(&wgpu::DeviceDescriptor::default()).await.expect("device");
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut pipeline = tile::YuvPipeline::new(&device, &queue, format);

    // 64x32: left half red, right half blue.
    let (w, h) = (64u32, 32u32);
    let mut rgb = Vec::new();
    for _ in 0..h {
        for x in 0..w {
            rgb.extend(if x < w / 2 { [220u8, 30, 30] } else { [30, 30, 220] });
        }
    }
    let picture = dissent_video::frame::from_packed_rgb(w, h, 3, 0, &rgb).unwrap();
    let (mut hub, _) = hub();
    let key = StreamKey::screen("erin");
    let rx = hub.attach(&key);
    drop(rx);
    let videotile = hub.tile(&key).unwrap();
    hub.publish(&key, picture);

    let primitive = shader::Program::<()>::draw(&videotile, &(), iced::mouse::Cursor::Unavailable, Rectangle::default());
    let bounds = Rectangle { x: 0.0, y: 0.0, width: 64.0, height: 64.0 };
    primitive.prepare(&mut pipeline, &device, &queue, &bounds, &Viewport::with_physical_size(Size::new(64, 64), 1.0));

    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 256 * 64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        assert!(primitive.draw(&pipeline, &mut pass));
    }
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(64) },
        },
        wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    readback.map_async(wgpu::MapMode::Read, .., |r| r.expect("map"));
    device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    let pixels = readback.get_mapped_range(..).to_vec();
    let at = |x: usize, y: usize| -> [u8; 3] {
        let i = y * 256 + x * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };
    let near = |got: [u8; 3], want: [u8; 3]| got.iter().zip(want).all(|(g, w)| (i32::from(*g) - i32::from(w)).abs() <= 6);
    assert_eq!(at(32, 4), [0, 0, 0], "letterbox above the 2:1 picture");
    assert_eq!(at(32, 60), [0, 0, 0], "and below it");
    assert!(near(at(8, 32), [220, 30, 30]), "red left half: {:?}", at(8, 32));
    assert!(near(at(56, 32), [30, 30, 220]), "blue right half: {:?}", at(56, 32));

    assert_eq!(pipeline.held(), 1);
    shader::Pipeline::trim(&mut pipeline);
    assert_eq!(pipeline.held(), 1, "kept while the stream is shown");
    hub.hide(&key);
    drop((videotile, primitive));
    shader::Pipeline::trim(&mut pipeline);
    assert_eq!(pipeline.held(), 0, "the textures go with the stream");
}

/// Decode cost per frame of each codec at 720p and 1080p on this machine.
/// Run in release: `cargo test --release -p dissent-desktop-iced --lib video::tests::decode_cost -- --ignored --nocapture`.
/// AV1 needs streams made outside (no AV1 encoder in default builds): set `DISSENT_BENCH_AV1` to IVF files, e.g.
/// `ffmpeg -f lavfi -i testsrc2=s=1280x720:r=30 -t 4 -c:v libsvtav1 -b:v 1500k av1-720.ivf`.
#[test]
#[ignore = "timing: run in release with --ignored --nocapture"]
fn decode_cost() {
    fn time(codec: Codec, label: &str, chunks: &[Vec<u8>]) {
        let mut decoder = dissent_video::decode::open(codec).expect("decoder");
        // One warm-up pass for allocations, then the measured one on a fresh decoder.
        for (i, c) in chunks.iter().enumerate() {
            decoder.decode(c, i as u64).expect("decode");
        }
        let mut decoder = dissent_video::decode::open(codec).expect("decoder");
        let start = Instant::now();
        let mut pictures = 0;
        for (i, c) in chunks.iter().enumerate() {
            pictures += decoder.decode(c, i as u64).expect("decode").len();
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / pictures.max(1) as f64;
        let kb = chunks.iter().map(Vec::len).sum::<usize>() / 1024;
        println!("{codec:?} {label}: {ms:.2} ms/frame over {pictures} frames ({kb} KB)");
    }
    for (w, h, kbps, label) in [(1280, 720, 1500, "720p"), (1920, 1080, 3000, "1080p")] {
        let chunks: Vec<Vec<u8>> = h264_chunks(w, h, 90, kbps).into_iter().map(|(_, d)| d).collect();
        time(Codec::H264, label, &chunks);
    }
    if let Ok(files) = std::env::var("DISSENT_BENCH_AV1") {
        for path in files.split(',').filter(|p| !p.is_empty()) {
            let bytes = std::fs::read(path).expect("ivf");
            time(Codec::Av1, path, &ivf_frames(&bytes));
        }
    }
}

/// The frames of an IVF file: a 32-byte header, then per frame a 4-byte size, an 8-byte timestamp and the data.
fn ivf_frames(bytes: &[u8]) -> Vec<Vec<u8>> {
    let header = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
    let mut at = header;
    let mut out = Vec::new();
    while at + 12 <= bytes.len() {
        let size = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        at += 12;
        out.push(bytes[at..at + size].to_vec());
        at += size;
    }
    out
}

/// Two loopback engines in a DM call: Alice's camera (the test pattern, no real device) reaches Bob's hub, decodes on
/// his decoder thread, and arrives as pictures. Run with `scripts/fwtest.sh dissent-desktop-iced lib --ignored video::`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn a_camera_in_a_real_call_decodes_in_the_hub() {
    use dissent_core::{EngineEvent, TestCapture};

    let (alice, _alice_rx, alice_dir) = crate::testing::engine("video-alice").await;
    let (bob, mut bob_rx, bob_dir) = crate::testing::engine("video-bob").await;
    let alice_root = alice.me().root_id;
    let bob_root = bob.me().root_id;
    alice.add_contact(&bob.contact_link()).await.expect("alice adds bob");
    bob.add_contact(&alice.contact_link()).await.expect("bob adds alice");
    let contacts = |e: &dissent_core::Engine, root: &str| e.list_contacts().contacts.iter().any(|c| c.root_id == root);
    let end = Instant::now() + Duration::from_secs(60);
    while !(contacts(&alice, &bob_root) && contacts(&bob, &alice_root)) {
        assert!(Instant::now() < end, "contacts ready");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Bob's app takes every frame encoded from the start.
    let mut hub = VideoHub::new(&bob, 1);
    let key = StreamKey::camera(alice_root.clone());
    hub.show(key.clone(), 640);

    alice.call_dm(bob_root.parse().expect("root id")).await.expect("call starts");
    let call_id = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Ok(EngineEvent::IncomingCall { call_id, .. }) = bob_rx.recv().await {
                return call_id;
            }
        }
    })
    .await
    .expect("the call rings");
    bob.accept_call(call_id).await.expect("accept");

    alice.set_test_capture(TestCapture::Pattern);
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        // The camera can only start once the call is up on Alice's side.
        if alice.set_camera(true).is_ok() {
            break;
        }
        assert!(Instant::now() < end, "camera on");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let end = Instant::now() + Duration::from_secs(30);
    while hub.stats(&key).is_none_or(|s| s.decoded < 10) {
        assert!(Instant::now() < end, "frames decode: {:?}", hub.stats(&key));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let stats = hub.stats(&key).unwrap();
    eprintln!("bob's hub after the first 10 pictures: {stats:?}");
    let picture = hub.take_frame(&key).or_else(|| {
        std::thread::sleep(Duration::from_millis(500));
        hub.take_frame(&key)
    });
    let picture = picture.expect("a picture is waiting");
    assert!(picture.width() > 0 && picture.height() > 0);
    assert_eq!((picture.width(), picture.height()), (stats.width, stats.height));

    // No JPEG previews of Alice's camera while the hub takes the frames.
    let mut previews = 0;
    while let Ok(event) = bob_rx.try_recv() {
        if let EngineEvent::VideoFrame { root_id, screen: false, .. } = event {
            previews += u32::from(root_id == alice_root);
        }
    }
    assert_eq!(previews, 0, "the engine made no JPEG of a stream the hub took");

    alice.set_camera(false).expect("camera off");
    hub.hide_all();
    hub.join_ended();
    assert_eq!(hub.live_workers(), 0);
    drop(hub);
    alice.shutdown().await.expect("shutdown");
    bob.shutdown().await.expect("shutdown");
    let _ = std::fs::remove_dir_all(alice_dir);
    let _ = std::fs::remove_dir_all(bob_dir);
}
