//! How sharp a shared page of small text comes out of the H.264 screen encoder, as luma PSNR of the decoded picture
//! against the source. The measurement runs with
//! `cargo test -p dissent-video --test screen_quality -- --ignored --nocapture`.
//! Synthetic pictures only, so no real screen is opened.

use dissent_video::encode::{self, EncoderConfig};
use dissent_video::frame::{from_packed_rgb, Frame};
use dissent_video::{decode, Codec};

/// A page of 1-pixel strokes in 7x16 glyph cells, dark on white, like a code editor's 12 px text: short lines, blank
/// lines, and a right third half empty. `shift` moves the page up by that many lines of text, as a scroll does.
fn small_text(width: u32, height: u32, shift: u32) -> Frame {
    let mut rgba = vec![255u8; (width * height * 4) as usize];
    for y in 0..height {
        let page_y = y + shift * 16;
        let (line, row) = (page_y / 16, page_y % 16);
        if !(2..14).contains(&row) || line % 5 == 3 {
            continue;
        }
        for x in 0..width {
            let (cell, col) = (x / 7, x % 7);
            if col == 6 || (cell * 31 + line * 7) % 11 == 0 || (x > width * 2 / 3 && line % 2 == 0) {
                continue;
            }
            let bits = (u64::from(cell) * 2_654_435_761 + u64::from(line) * 40_503 + u64::from(row) * 97).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            if (bits >> (col * 7 + 3)) % 9 == 0 {
                let at = ((y * width + x) * 4) as usize;
                rgba[at..at + 3].copy_from_slice(&[30, 30, 36]);
            }
        }
    }
    from_packed_rgb(width, height, 4, 0, &rgba).expect("the buffer has the size of the frame")
}

fn psnr(a: &Frame, b: &Frame) -> f64 {
    let mse = a.luma().iter().zip(b.luma()).map(|(x, y)| (f64::from(*x) - f64::from(*y)).powi(2)).sum::<f64>() / a.luma().len() as f64;
    if mse == 0.0 {
        99.0
    } else {
        10.0 * (255.0f64 * 255.0 / mse).log10()
    }
}

struct Sharpness {
    /// The first picture, the keyframe.
    first: f64,
    /// The last picture of two still seconds.
    still: f64,
    /// The last picture of a second after one scroll. Zero when rate control skipped every frame of it.
    scrolled: f64,
    key_bytes: usize,
    kbps: f64,
}

/// Encodes two seconds of a still page at `fps`, then one scroll and another still second.
fn still_then_scroll(width: u32, height: u32, fps: u32, kbps: u32) -> Sharpness {
    let config = EncoderConfig { width, height, fps, bitrate_kbps: kbps, keyframe_interval: fps * 30, screen: true };
    let mut encoder = encode::open(Codec::H264, config).expect("the encoder opens");
    let mut decoder = decode::open(Codec::H264).expect("the decoder opens");
    let (page, scrolled) = (small_text(width, height, 0), small_text(width, height, 1));
    let mut out = Sharpness { first: 0.0, still: 0.0, scrolled: 0.0, key_bytes: 0, kbps: 0.0 };
    let mut bytes = 0usize;
    for i in 0..fps * 3 {
        let source = if i < fps * 2 { &page } else { &scrolled };
        for chunk in encoder.encode(source).expect("the frame encodes") {
            bytes += chunk.data.len();
            if chunk.keyframe {
                out.key_bytes = out.key_bytes.max(chunk.data.len());
            }
            for picture in decoder.decode(&chunk.data, 0).expect("the frame decodes") {
                let quality = psnr(source, &picture);
                if out.first == 0.0 {
                    out.first = quality;
                }
                if i < fps * 2 {
                    out.still = quality;
                } else {
                    out.scrolled = quality;
                }
            }
        }
    }
    out.kbps = bytes as f64 * 8.0 / 3.0 / 1_000.0;
    out
}

/// Before the screen's quantiser ceiling, this keyframe came out at 32.8 dB at any bitrate, and small text could not be
/// read. With it, 37.6 dB.
#[test]
fn a_page_of_small_text_keeps_its_strokes_at_a_low_bitrate() {
    let sharp = still_then_scroll(1920, 1080, 30, 1_000);
    assert!(sharp.first >= 36.0, "the keyframe of a 1080p page at 1000 kbps is {:.1} dB", sharp.first);
    assert!(sharp.still >= sharp.first - 0.5, "a still page does not get worse: {:.1} then {:.1} dB", sharp.first, sharp.still);
}

#[test]
#[ignore = "measurement: run with --ignored --nocapture"]
fn small_text_sharpness_on_h264() {
    for (width, height) in [(1920, 1080), (2560, 1440)] {
        for (fps, kbps) in [(5, 500), (10, 800), (30, 1_000), (30, 3_000), (15, 3_000)] {
            let s = still_then_scroll(width, height, fps, kbps);
            println!(
                "QUALITY {width}x{height} {fps} fps {kbps} kbps: first {:.1} dB, still {:.1} dB, after a scroll {:.1} dB, keyframe {} KB, sent {:.0} kbps",
                s.first,
                s.still,
                s.scrolled,
                s.key_bytes / 1_000,
                s.kbps
            );
        }
    }
}
