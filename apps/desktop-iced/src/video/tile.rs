//! `VideoTile`: draws a stream's latest picture with Iced's `shader` widget, straight from the decoder's I420 planes.
//!
//! Each stream has three persistent textures (Y as R8 at full size, U and V as R8 at half size) in the shader
//! pipeline's storage, keyed by stream. A new picture is written into them in place during `prepare`; they are
//! reallocated only when the picture's size changes. The pipeline holds each stream's slot weakly and `trim` (run by
//! Iced after every frame) evicts the textures of streams whose slot is gone, i.e. no longer shown. No RGBA copy and
//! no image handle is made per frame; YUV to RGB happens in the fragment shader (`yuv.wgsl`). A picture drawn smaller
//! than it is, as a shared screen usually is, is averaged over each screen pixel's footprint in the shader, so small
//! text stays whole instead of breaking up between bilinear samples.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, Weak};

use dissent_video::Frame;
use iced::widget::shader::{self, Viewport};
use iced::{mouse, wgpu, Element, Length, Rectangle};

use super::slot::{lock, Slot};
use super::StreamKey;

/// How the picture fills its tile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// The whole picture, letterboxed. For shared screens.
    #[default]
    Contain,
    /// The tile filled, the picture cropped. For cameras in a grid.
    Cover,
}

/// The `shader` program of one tile. Cheap to clone; get one from `VideoHub::tile`.
#[derive(Clone)]
pub struct VideoTile {
    slot: Arc<Slot>,
    fit: Fit,
}

impl fmt::Debug for VideoTile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VideoTile").field("key", self.slot.key()).field("fit", &self.fit).finish()
    }
}

impl VideoTile {
    pub(crate) fn new(slot: Arc<Slot>) -> Self {
        Self { slot, fit: Fit::Contain }
    }

    pub fn fit(mut self, fit: Fit) -> Self {
        self.fit = fit;
        self
    }

    pub fn key(&self) -> &StreamKey {
        self.slot.key()
    }

    /// The tile as a widget filling its space. Where no picture has arrived yet, and in the letterbox bars, it draws
    /// nothing: put it on a background.
    pub fn view<'a, Message: 'a>(self) -> Element<'a, Message> {
        iced::widget::shader(self).width(Length::Fill).height(Length::Fill).into()
    }
}

impl<Message> shader::Program<Message> for VideoTile {
    type State = ();
    type Primitive = YuvPrimitive;

    fn draw(&self, _state: &(), _cursor: mouse::Cursor, _bounds: Rectangle) -> YuvPrimitive {
        YuvPrimitive { slot: self.slot.clone(), fit: self.fit, viewport: Mutex::new(None) }
    }
}

/// One tile in one frame.
pub struct YuvPrimitive {
    slot: Arc<Slot>,
    fit: Fit,
    /// Where `prepare` placed the picture, in physical pixels, for `draw`.
    viewport: Mutex<Option<[f32; 4]>>,
}

impl fmt::Debug for YuvPrimitive {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("YuvPrimitive").field("key", self.slot.key()).field("fit", &self.fit).finish()
    }
}

impl shader::Primitive for YuvPrimitive {
    type Pipeline = YuvPipeline;

    fn prepare(&self, pipeline: &mut YuvPipeline, device: &wgpu::Device, queue: &wgpu::Queue, bounds: &Rectangle, viewport: &Viewport) {
        if let Some(frame) = self.slot.take() {
            pipeline.upload(device, queue, &self.slot, &frame);
        }
        let placed = pipeline.entry(&self.slot).and_then(|entry| {
            let physical = *bounds * viewport.scale_factor();
            fitted(physical, entry.size, self.fit, pipeline.max_dimension)
        });
        *lock(&self.viewport) = placed;
    }

    fn draw(&self, pipeline: &YuvPipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let placed = *lock(&self.viewport);
        if let (Some([x, y, w, h]), Some(entry)) = (placed, pipeline.entry(&self.slot)) {
            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, &entry.bind_group, &[]);
            // Iced sets the viewport to the next primitive's bounds before drawing it, so this does not leak.
            pass.set_viewport(x, y, w, h, 0.0, 1.0);
            pass.draw(0..4, 0..1);
        }
        true
    }
}

/// Places a `video`-sized picture in `bounds` (physical pixels) as `x, y, width, height`. A cover rectangle larger
/// than the GPU's viewport limit is shrunk to it, keeping the aspect ratio (it then crops less).
pub(crate) fn fitted(bounds: Rectangle, video: (u32, u32), fit: Fit, max: f32) -> Option<[f32; 4]> {
    let (vw, vh) = (video.0 as f32, video.1 as f32);
    if bounds.width < 1.0 || bounds.height < 1.0 || vw < 1.0 || vh < 1.0 {
        return None;
    }
    let (video_aspect, tile_aspect) = (vw / vh, bounds.width / bounds.height);
    let wider = video_aspect > tile_aspect;
    let (mut w, mut h) = match (fit, wider) {
        (Fit::Contain, true) | (Fit::Cover, false) => (bounds.width, bounds.width / video_aspect),
        (Fit::Contain, false) | (Fit::Cover, true) => (bounds.height * video_aspect, bounds.height),
    };
    let shrink = (max / w).min(max / h).min(1.0);
    w *= shrink;
    h *= shrink;
    Some([bounds.x + (bounds.width - w) / 2.0, bounds.y + (bounds.height - h) / 2.0, w, h])
}

/// The WGSL of the pipeline: `yuv.wgsl` after the surface's `SRGB_TARGET`.
fn shader_source(srgb_target: bool) -> String {
    format!("const SRGB_TARGET: bool = {srgb_target};\n{}", include_str!("yuv.wgsl"))
}

struct Entry {
    /// The slot the textures were last written from. Dead once the stream is no longer shown.
    slot: Weak<Slot>,
    size: (u32, u32),
    planes: [wgpu::Texture; 3],
    bind_group: wgpu::BindGroup,
}

/// The shared GPU state of every video tile: one render pipeline and the textures of each shown stream.
pub struct YuvPipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    max_dimension: f32,
    entries: HashMap<StreamKey, Entry>,
}

impl YuvPipeline {
    /// The textures of `slot`'s stream, when they hold a picture from this very slot (not from an earlier showing).
    fn entry(&self, slot: &Arc<Slot>) -> Option<&Entry> {
        self.entries.get(slot.key()).filter(|e| std::ptr::eq(e.slot.as_ptr(), Arc::as_ptr(slot)))
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, slot: &Arc<Slot>, frame: &Frame) {
        let (w, h) = (frame.width(), frame.height());
        let reuse = self.entries.get(slot.key()).is_some_and(|e| e.size == (w, h));
        if !reuse {
            let entry = self.allocate(device, w, h);
            // The old textures (if any) drop here; wgpu frees them once no submitted work uses them.
            self.entries.insert(slot.key().clone(), entry);
        }
        let Some(entry) = self.entries.get_mut(slot.key()) else { return };
        entry.slot = Arc::downgrade(slot);
        let data = frame.data();
        let luma = (w * h) as usize;
        let chroma = luma / 4;
        let planes: [(&[u8], u32, u32); 3] =
            [(&data[..luma], w, h), (&data[luma..luma + chroma], w / 2, h / 2), (&data[luma + chroma..], w / 2, h / 2)];
        for (texture, (bytes, pw, ph)) in entry.planes.iter().zip(planes) {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                bytes,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pw), rows_per_image: Some(ph) },
                wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
            );
        }
    }

    fn allocate(&self, device: &wgpu::Device, w: u32, h: u32) -> Entry {
        let plane = |label: &str, pw: u32, ph: u32| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let planes = [plane("video y", w, h), plane("video u", w / 2, h / 2), plane("video v", w / 2, h / 2)];
        let views: Vec<wgpu::TextureView> = planes.iter().map(|t| t.create_view(&wgpu::TextureViewDescriptor::default())).collect();
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("video planes"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&views[0]) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&views[1]) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&views[2]) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        Entry { slot: Weak::new(), size: (w, h), planes, bind_group }
    }

    /// Streams whose textures are held now.
    #[cfg(test)]
    pub(crate) fn held(&self) -> usize {
        self.entries.len()
    }
}

impl shader::Pipeline for YuvPipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let source = shader_source(format.is_srgb());
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("video yuv"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("video planes"),
            entries: &[
                texture(0),
                texture(1),
                texture(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("video yuv"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("video yuv"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("video"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { pipeline, layout, sampler, max_dimension: device.limits().max_texture_dimension_2d as f32, entries: HashMap::new() }
    }

    /// Run by Iced after every frame: frees the textures of streams that are no longer shown.
    fn trim(&mut self) {
        self.entries.retain(|_, e| e.slot.strong_count() > 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX: f32 = 8192.0;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
        Rectangle { x, y, width: w, height: h }
    }

    #[test]
    fn contain_letterboxes_a_wide_picture_in_a_square_tile() {
        let placed = fitted(rect(10.0, 20.0, 400.0, 400.0), (1280, 720), Fit::Contain, MAX).unwrap();
        assert_eq!(placed, [10.0, 20.0 + (400.0 - 225.0) / 2.0, 400.0, 225.0]);
    }

    #[test]
    fn contain_pillarboxes_a_tall_picture() {
        let placed = fitted(rect(0.0, 0.0, 1600.0, 900.0), (720, 1280), Fit::Contain, MAX).unwrap();
        let w = 900.0 * 720.0 / 1280.0;
        assert_eq!(placed, [(1600.0 - w) / 2.0, 0.0, w, 900.0]);
    }

    #[test]
    fn cover_fills_the_tile_and_centres_the_crop() {
        let [x, y, w, h] = fitted(rect(0.0, 0.0, 400.0, 400.0), (1280, 720), Fit::Cover, MAX).unwrap();
        assert_eq!(h, 400.0);
        assert!((w - 400.0 * 16.0 / 9.0).abs() < 0.01);
        assert!((x + w / 2.0 - 200.0).abs() < 0.01 && y == 0.0, "centred");
    }

    #[test]
    fn a_huge_cover_rectangle_stays_within_the_gpu_limit() {
        let [_, _, w, h] = fitted(rect(0.0, 0.0, 4000.0, 100.0), (720, 1280), Fit::Cover, MAX).unwrap();
        assert!(w <= MAX && h <= MAX);
        assert!((w / h - 720.0 / 1280.0).abs() < 0.001, "aspect kept");
    }

    /// The shader is compiled only on a GPU, which tests do not have, so a broken one would show first as a blank
    /// tile in the app. naga is the compiler wgpu runs on it.
    #[test]
    fn the_shader_parses_and_validates_for_both_surfaces() {
        use iced::wgpu::naga;
        for srgb in [false, true] {
            let module = naga::front::wgsl::parse_str(&shader_source(srgb)).unwrap_or_else(|e| panic!("yuv.wgsl does not parse: {e}"));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
                .validate(&module)
                .unwrap_or_else(|e| panic!("yuv.wgsl does not validate: {e:?}"));
        }
    }

    #[test]
    fn nothing_is_placed_without_a_size() {
        assert!(fitted(rect(0.0, 0.0, 0.0, 100.0), (640, 360), Fit::Contain, MAX).is_none());
        assert!(fitted(rect(0.0, 0.0, 100.0, 100.0), (0, 0), Fit::Contain, MAX).is_none());
    }
}
