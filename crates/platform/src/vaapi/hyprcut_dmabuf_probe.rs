//! Hyprcut fork: the VA-API → Vulkan path on real hardware, and how fast it is against the readback.
//! Runs only when `HYPRCUT_TEST_VAAPI_GPU` names an H.264 or HEVC `.mp4`/`.mov` (Intel or AMD GPU
//! with VA-API); `HYPRCUT_BENCH_FRAMES` caps the samples decoded (default 200).

use std::time::Instant;

use filmcraft_codecs::{VideoDecoder, hw::NalStreamInfo};
use filmcraft_frame::{PixelData, with_resident_nv12};
use wgpu::{Backends, DeviceDescriptor, Instance, InstanceDescriptor};

use super::VaDecoder;
use super::hyprcut_dmabuf as bridge;

/// The video track's sample entry and samples (decode order, with pts).
fn read_stream(path: &std::path::Path) -> (filmcraft_isobmff::SampleEntry, Vec<(Vec<u8>, i64)>) {
    let bytes = std::fs::read(path).expect("read the clip");
    let file = filmcraft_isobmff::open(bytes.clone()).expect("an MP4 / MOV");
    let t = file.track_of_kind(filmcraft_isobmff::TrackKind::Video).expect("a video track");
    let track = &file.tracks[t];
    let samples = (0..track.samples.len()).map(|i| (file.read_sample(&bytes, t, i).expect("a sample"), track.samples[i].pts)).collect();
    (track.entries[0].clone(), samples)
}

/// Decode `samples` (then flush), handing each picture to `seen`; the seconds it took.
fn run(d: &mut VaDecoder, samples: &[(Vec<u8>, i64)], resident: bool, mut seen: impl FnMut(filmcraft_codecs::DecodedFrame)) -> f64 {
    d.reset();
    let start = Instant::now();
    with_resident_nv12(resident, || {
        for (s, p) in samples {
            for f in d.decode(s, *p).unwrap_or_else(|e| panic!("{}: {e}", d.name())) {
                seen(f);
            }
        }
        for f in d.flush() {
            seen(f);
        }
    });
    start.elapsed().as_secs_f64()
}

#[test]
fn vaapi_pictures_reach_vulkan_and_match_the_readback() {
    let Some(path) = std::env::var_os("HYPRCUT_TEST_VAAPI_GPU") else {
        eprintln!("Set HYPRCUT_TEST_VAAPI_GPU=clip.mp4 on an Intel or AMD GPU with VA-API to run it");
        return;
    };
    let _ = env_logger_line();
    let instance = Instance::new(InstanceDescriptor { backends: Backends::VULKAN, ..InstanceDescriptor::new_without_display_handle() });
    let adapters = pollster::block_on(instance.enumerate_adapters(Backends::VULKAN));
    let (device, queue) = adapters
        .iter()
        .filter(|a| matches!(a.get_info().vendor, 0x8086 | 0x1002))
        .find_map(|adapter| {
            let desc = DeviceDescriptor { required_features: filmcraft_gpu::optional_features(adapter), ..Default::default() };
            bridge::open_device(adapter, &desc).expect("open the import device")
        })
        .expect("an Intel or AMD Vulkan device with the DMABUF import extensions");
    assert!(bridge::install(&device, &queue).is_some(), "the import device must be taken");

    let (entry, all) = read_stream(std::path::Path::new(&path));
    let cap = std::env::var("HYPRCUT_BENCH_FRAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(200usize);
    let samples = &all[..all.len().min(cap)];
    let info = NalStreamInfo::from_entry(&entry).expect("an H.264 or HEVC entry").expect("an H.264 or HEVC entry");
    let mut d = VaDecoder::new(info).expect("VA-API decoder for the clip");
    eprintln!("{}: {} samples of {}", d.name(), samples.len(), std::path::Path::new(&path).display());

    // the same pictures both ways: the first GOP's worth, compared sample for sample
    let check = &samples[..samples.len().min(12)];
    let mut readback = Vec::new();
    run(&mut d, check, false, |f| readback.push(f));
    let mut resident = Vec::new();
    run(&mut d, check, true, |f| resident.push(f));
    assert_eq!(resident.len(), readback.len());
    for f in &mut resident {
        assert!(matches!(f.frame.data, PixelData::Nv12(_)), "a picture fell back to the readback");
        f.frame = f.frame.cpu_pixels().expect("read the Vulkan planes back for comparison");
    }
    for (a, b) in resident.iter().zip(&readback) {
        assert_eq!(a.pts, b.pts, "picture order");
        let (fa, fb) = (&a.frame, &b.frame);
        assert_eq!((fa.width, fa.height, fa.color, fa.par), (fb.width, fb.height, fb.color, fb.par), "pts {}: geometry and colour", a.pts);
        let same = match (&fa.data, &fb.data) {
            (PixelData::Yuv8 { planes: p, .. }, PixelData::Yuv8 { planes: q, .. }) => p == q,
            (PixelData::Yuv16 { planes: p, bits: x, .. }, PixelData::Yuv16 { planes: q, bits: y, .. }) => x == y && p == q,
            _ => false,
        };
        assert!(same, "pts {}: the picture through Vulkan differs from the read-back one", a.pts);
    }
    drop((readback, resident));

    // speed: every picture dropped as it comes (the frame cache's job is not measured here)
    let mut n = 0;
    let cpu = run(&mut d, samples, false, |_| n += 1);
    let mut m = 0;
    let gpu = run(&mut d, samples, true, |f| {
        assert!(matches!(f.frame.data, PixelData::Nv12(_)), "a picture fell back to the readback");
        m += 1;
    });
    // and the picture in the compositor: a resident one is drawn from its textures; a read-back one
    // would be uploaded again (not measured here)
    eprintln!("readback: {n} pictures in {cpu:.2} s = {:.1} fps", n as f64 / cpu);
    eprintln!("on the GPU: {m} pictures in {gpu:.2} s = {:.1} fps", m as f64 / gpu);
}

/// Log lines to stderr when `RUST_LOG` is set (which path, why not).
fn env_logger_line() -> Option<()> {
    struct Stderr;
    impl log::Log for Stderr {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, r: &log::Record<'_>) {
            eprintln!("[{}] {}", r.level(), r.args());
        }
        fn flush(&self) {}
    }
    static LOGGER: Stderr = Stderr;
    std::env::var_os("RUST_LOG")?;
    log::set_logger(&LOGGER).ok()?;
    log::set_max_level(log::LevelFilter::Info);
    Some(())
}
