//! Hyprcut fork: a resident 10-bit picture (P010 planes, as VA-API decodes Main 10 HEVC) draws the
//! same colours as the same codes uploaded as planar 10-bit Y'CbCr.

use super::blend_tests::device;
use super::*;
use filmcraft_geom::Affine;
use filmcraft_render::Blend;

#[derive(Debug)]
struct Surface(Nv12Textures);

impl filmcraft_frame::Nv12Surface for Surface {
    fn textures(&self) -> &dyn std::any::Any {
        &self.0
    }

    fn download(&self) -> Result<[Arc<Vec<u8>>; 3], String> {
        Err("The compositor must sample the resident planes".into())
    }
}

/// P010 words: the 10-bit code in the top bits of a little-endian 16-bit word.
fn p010(codes: &[u16]) -> Vec<u8> {
    codes.iter().flat_map(|c| (c << 6).to_le_bytes()).collect()
}

#[test]
fn resident_p010_matches_planar_10_bit_colors() {
    let Some((device, queue)) = device() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    if !device.features().contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM) {
        eprintln!("no 16-bit normalized textures; skipping");
        return;
    }
    let mut comp = GpuCompositor::new(&device, &queue);
    let y: [u16; 8] = [64, 300, 620, 940, 940, 620, 300, 64];
    let u: [u16; 2] = [330, 700];
    let v: [u16; 2] = [720, 360];
    let uv = [u[0], v[0], u[1], v[1]];
    let surface = Arc::new(Surface(Nv12Textures {
        device: device.clone(),
        y: comp.plane_texture(4, 2, wgpu::TextureFormat::R16Unorm, &p010(&y), 2),
        uv: comp.plane_texture(2, 1, wgpu::TextureFormat::Rg16Unorm, &p010(&uv), 4),
        bits: 10,
    }));
    for range in [Range::Limited, Range::Full] {
        let draw = |comp: &mut GpuCompositor, data| {
            let frame = VideoFrame {
                width: 4,
                height: 2,
                data,
                color: filmcraft_color::ColorInfo { range, ..filmcraft_color::ColorInfo::REC709 },
                par: (1, 1),
                pts: Default::default(),
            };
            let plan = FramePlan::Layers { width: 4, height: 2, layers: vec![PlanLayer::new(Arc::new(frame), Affine::IDENTITY, 1.0, Blend::Normal)] };
            comp.render_export_rgba8_prepared(&plan, None).expect("GPU color comparison").2
        };
        let resident = draw(&mut comp, PixelData::Nv12(surface.clone()));
        let planes = [Arc::new(y.to_vec()), Arc::new(u.to_vec()), Arc::new(v.to_vec())];
        let planar = draw(&mut comp, PixelData::Yuv16 { planes, chroma: Chroma::C420, bits: 10, alpha: None });
        let off = resident.iter().zip(&planar).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        assert!(off <= 1, "P010 and planar 10-bit Y'CbCr should render the same colors in {range:?} range (off by {off})");
    }
}
