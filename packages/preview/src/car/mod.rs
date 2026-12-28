//! The car the launcher shows a setup on: a studio picture of one model whose wings, wheels and ride height follow
//! the setup. The model is made by `tools/setup-car/build.py`; its maker is named in `THIRD_PARTY.md`.

mod view;

use std::sync::{Arc, LazyLock, Mutex};

pub use view::{Pose, Vec3, View};

use crate::Frame;

pub const PARTS: usize = 14;
const FIRST_WHEEL: usize = 3;
const REAR_FLAP: usize = 12;
const FRONT_FLAP: usize = 13;
const MODEL: &[u8] = include_bytes!("../../assets/setup-car.zst");
const SHADER: &str = include_str!("car.wgsl");
const COLOUR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
const VERTEX: usize = 12;
const FACTS: usize = 72;

/// A part of the car that can be lit on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    FrontWing = 1,
    RearWing = 2,
    FrontLeft = 3,
    FrontRight = 4,
    RearLeft = 5,
    RearRight = 6,
    FrontSuspension = 7,
    RearSuspension = 8,
    Brakes = 9,
    Differential = 10,
    Fuel = 11,
    RearFlap = 12,
    FrontFlap = 13,
}

/// One picture: colours are linear, everything else goes from 0 to 1.
#[derive(Debug, Clone, PartialEq)]
pub struct CarScene {
    pub view: View,
    pub pose: Pose,
    pub paint: Vec3,
    pub accent: Vec3,
    /// The band on the tyres; its last value is how much of it shows.
    pub tyre: [f32; 4],
    /// How far the light has drawn the car, nose first.
    pub reveal: f32,
    /// How far the rest of the car steps back behind the lit parts.
    pub focus: f32,
    pub glow: [f32; PARTS],
}

impl CarScene {
    pub fn light(&mut self, part: Part, amount: f32) {
        self.glow[part as usize] = amount;
    }
}

struct Model<'a> {
    vertices: &'a [u8],
    indices: &'a [u8],
    shade: &'a [u8],
    grid: u32,
    scale: f32,
    wheels: [Vec3; 4],
}

impl<'a> Model<'a> {
    fn read(b: &'a [u8]) -> Option<Self> {
        let word = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
        let real = |at: usize| word(at).map(f32::from_bits);
        if b.get(..6)? != b"SWCAR1" {
            return None;
        }
        let (count, indices, grid) = (word(8)? as usize, word(12)? as usize, word(20)?);
        let mut wheels = [[0.; 3]; 4];
        for (i, w) in wheels.iter_mut().enumerate() {
            for (k, v) in w.iter_mut().enumerate() {
                *v = real(24 + i * 12 + k * 4)?;
            }
        }
        let (a, c) = (FACTS + count * VERTEX, FACTS + count * VERTEX + indices * 2);
        Some(Self {
            vertices: b.get(FACTS..a)?,
            indices: b.get(a..c)?,
            shade: b.get(c..c + (grid * grid) as usize)?,
            grid,
            scale: real(16)?,
            wheels,
        })
    }
}

struct Targets {
    width: u32,
    height: u32,
    many: wgpu::TextureView,
    depth: wgpu::TextureView,
    one: wgpu::Texture,
    one_view: wgpu::TextureView,
    readback: wgpu::Buffer,
    row_bytes: u32,
}

/// Draws the car. Create and use it off the UI thread.
pub struct CarStage {
    device: wgpu::Device,
    queue: wgpu::Queue,
    errors: Arc<Mutex<Vec<String>>>,
    mirror: wgpu::RenderPipeline,
    floor: wgpu::RenderPipeline,
    car: wgpu::RenderPipeline,
    xray: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    scale: f32,
    wheels: [Vec3; 4],
    targets: Option<Targets>,
}

const UNIFORM_WORDS: usize = 16 + 6 * 4 + 4 * 4 + PARTS * 16 + PARTS * 4;

fn buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    bytes: &[u8],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    let mut padded = bytes.to_vec();
    padded.resize(bytes.len().div_ceil(4) * 4, 0);
    let b = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("setup car"),
        size: padded.len() as u64,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&b, 0, &padded);
    b
}

fn texture(
    device: &wgpu::Device,
    size: [u32; 2],
    format: wgpu::TextureFormat,
    samples: u32,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("setup car"),
        size: extent(size[0], size[1]),
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

/// A device of one of these kinds of driver.
fn open(kinds: wgpu::Backends) -> Result<(wgpu::Device, wgpu::Queue), String> {
    let mut wanted = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    wanted.backends &= kinds;
    let instance = wgpu::Instance::new(wanted);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        ..Default::default()
    }))
    .map_err(|e| format!("no graphics adapter for the setup car: {e}"))?;
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("swofty setup car"),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .map_err(|e| format!("setup car device: {e}"))
}

impl CarStage {
    /// Opens a device and loads the car. Blocks; call it off the UI thread.
    pub fn new() -> Result<Self, String> {
        let bytes = zstd::decode_all(MODEL).map_err(|e| format!("the setup car: {e}"))?;
        let model = Model::read(&bytes).ok_or("the setup car's file is damaged")?;
        let (device, queue) = open(wgpu::Backends::PRIMARY).or_else(|_| open(wgpu::Backends::all()))?;
        let errors = Arc::new(Mutex::new(Vec::new()));
        let kept = errors.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            if let Ok(mut list) = kept.lock() {
                list.push(e.to_string());
            }
        }));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("setup car"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("setup car"),
            entries: &[
                entry(
                    0,
                    wgpu::ShaderStages::VERTEX_FRAGMENT,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let uniforms = buffer(
            &device,
            &queue,
            &[0; UNIFORM_WORDS * 4],
            wgpu::BufferUsages::UNIFORM,
        );
        let shade = texture(
            &device,
            [model.grid; 2],
            wgpu::TextureFormat::R8Unorm,
            1,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        queue.write_texture(
            shade.as_image_copy(),
            model.shade,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(model.grid),
                rows_per_image: Some(model.grid),
            },
            extent(model.grid, model.grid),
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("setup car"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &shade.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("setup car"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let attributes = [wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Uint32x3,
            offset: 0,
            shader_location: 0,
        }];
        let pipe = |vertex: &str, fragment: &str, over: bool, solid: bool| {
            let points = [Some(wgpu::VertexBufferLayout {
                array_stride: VERTEX as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attributes,
            })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipe_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: if solid { &points } else { &[] },
                },
                primitive: wgpu::PrimitiveState {
                    topology: if solid {
                        wgpu::PrimitiveTopology::TriangleList
                    } else {
                        wgpu::PrimitiveTopology::TriangleStrip
                    },
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(solid),
                    depth_compare: Some(if solid {
                        wgpu::CompareFunction::Less
                    } else {
                        wgpu::CompareFunction::Always
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOUR,
                        blend: over.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let stage = Self {
            mirror: pipe("mirror_vertex", "mirror_fragment", true, true),
            floor: pipe("floor_vertex", "floor_fragment", true, false),
            car: pipe("car_vertex", "car_fragment", false, true),
            xray: pipe("car_vertex", "xray_fragment", true, true),
            vertices: buffer(&device, &queue, model.vertices, wgpu::BufferUsages::VERTEX),
            indices: buffer(&device, &queue, model.indices, wgpu::BufferUsages::INDEX),
            index_count: (model.indices.len() / 2) as u32,
            scale: model.scale,
            wheels: model.wheels,
            group,
            uniforms,
            errors,
            targets: None,
            device,
            queue,
        };
        stage.take_errors()?;
        Ok(stage)
    }

    fn take_errors(&self) -> Result<(), String> {
        let mut list = self.errors.lock().map_err(|e| e.to_string())?;
        if list.is_empty() {
            return Ok(());
        }
        let message = list.join("; ");
        list.clear();
        Err(message)
    }

    fn fit(&mut self, width: u32, height: u32) {
        if self
            .targets
            .as_ref()
            .is_some_and(|t| t.width == width && t.height == height)
        {
            return;
        }
        let draw = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let size = [width, height];
        let one = texture(
            &self.device,
            size,
            COLOUR,
            1,
            draw | wgpu::TextureUsages::COPY_SRC,
        );
        let row_bytes = (width * 4).div_ceil(256) * 256;
        self.targets = Some(Targets {
            width,
            height,
            many: view(&texture(&self.device, size, COLOUR, SAMPLES, draw)),
            depth: view(&texture(&self.device, size, DEPTH, SAMPLES, draw)),
            one_view: view(&one),
            one,
            readback: self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("setup car picture"),
                size: u64::from(row_bytes) * u64::from(height),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            row_bytes,
        });
    }

    fn uniform_bytes(&self, s: &CarScene, aspect: f32) -> Vec<u8> {
        let mut words: Vec<f32> = Vec::with_capacity(UNIFORM_WORDS);
        words.extend(s.view.matrix(aspect).as_flattened());
        for v in [s.view.eye(), s.paint, s.accent] {
            words.extend(v);
            words.push(1.);
        }
        words.extend(s.tyre);
        words.extend([s.reveal, s.focus, 0., 0.]);
        words.extend([self.scale, 0., 0., 0.]);
        for w in &self.wheels {
            words.extend(w);
            words.push(1.);
        }
        for m in view::parts(&s.pose, &self.wheels) {
            words.extend(m.as_flattened());
        }
        for g in s.glow {
            words.extend([g, 0., 0., 0.]);
        }
        debug_assert_eq!(words.len(), UNIFORM_WORDS);
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    /// The picture, its background clear. Its alpha is straight, as gpui draws images.
    pub fn render(&mut self, scene: &CarScene, width: u32, height: u32) -> Result<Frame, String> {
        let most = self.device.limits().max_texture_dimension_2d;
        let (width, height) = (width.clamp(1, most), height.clamp(1, most));
        self.fit(width, height);
        let bytes = self.uniform_bytes(scene, width as f32 / height as f32);
        self.queue.write_buffer(&self.uniforms, 0, &bytes);
        let t = self.targets.as_ref().ok_or("no picture to draw in")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("setup car"),
            });
        let lit = scene.focus > 0.;
        self.pass(&mut encoder, t, &self.mirror, true, false);
        self.pass(&mut encoder, t, &self.car, false, !lit);
        if lit {
            self.pass(&mut encoder, t, &self.xray, false, true);
        }
        encoder.copy_texture_to_buffer(
            t.one.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &t.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(t.row_bytes),
                    rows_per_image: Some(height),
                },
            },
            extent(width, height),
        );
        self.queue.submit([encoder.finish()]);
        let rgba = self.read(t)?;
        self.take_errors()?;
        Ok(Frame {
            index: 0,
            width,
            height,
            rgba,
        })
    }

    /// One layer of the picture over the ones before it, with a depth of its own. The first one lays the floor too.
    fn pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        t: &Targets,
        pipe: &wgpu::RenderPipeline,
        first: bool,
        last: bool,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("setup car"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &t.many,
                depth_slice: None,
                resolve_target: last.then_some(&t.one_view),
                ops: wgpu::Operations {
                    load: if first {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &t.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
        pass.set_pipeline(pipe);
        pass.draw_indexed(0..self.index_count, 0, 0..1);
        if first {
            pass.set_pipeline(&self.floor);
            pass.draw(0..4, 0..1);
        }
    }

    fn read(&self, t: &Targets) -> Result<Vec<u8>, String> {
        let slice = t.readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            tx.send(r).ok();
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("setup car: {e}"))?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("setup car: {e}"))?;
        let row = t.width as usize * 4;
        let mut out = Vec::with_capacity(row * t.height as usize);
        {
            let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
            for line in data.chunks(t.row_bytes as usize) {
                out.extend_from_slice(&line[..row]);
            }
        }
        t.readback.unmap();
        out.chunks_exact_mut(4).for_each(straight);
        Ok(out)
    }
}

/// How much light each stored value is, and the stored value of each of `STEPS` amounts of light.
struct Curve {
    light: [f32; 256],
    stored: Vec<u8>,
}

const STEPS: usize = 4096;

static CURVE: LazyLock<Curve> = LazyLock::new(|| Curve {
    light: std::array::from_fn(|i| {
        let v = i as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }),
    stored: (0..STEPS)
        .map(|i| {
            let v = i as f32 / (STEPS - 1) as f32;
            let v = if v <= 0.003_130_8 {
                v * 12.92
            } else {
                1.055 * v.powf(1. / 2.4) - 0.055
            };
            (v * 255.).round() as u8
        })
        .collect(),
});

/// Takes the alpha back out of a pixel's colour. The two were multiplied as light, before the colour was stored.
/// Light added over nothing has colour and no alpha; it gets the alpha its brightest channel needs.
fn straight(p: &mut [u8]) {
    if p[3] == 255 {
        return;
    }
    let curve = &*CURVE;
    let light = [p[0], p[1], p[2]].map(|c| curve.light[usize::from(c)]);
    let alpha = light.into_iter().fold(f32::from(p[3]) / 255., f32::max);
    if alpha <= 0. {
        return;
    }
    for (c, l) in p.iter_mut().zip(light) {
        *c = curve.stored[(l / alpha * (STEPS - 1) as f32) as usize];
    }
    // The window mixes stored colours, not light, which would hide the faint floor: it gets more cover, edges hardly any.
    let seen = f32::from(curve.stored[(alpha * (STEPS - 1) as f32) as usize]) / 255.;
    p[3] = ((alpha + (seen - alpha) * (1. - alpha).powi(2)) * 255.).round() as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_model_reads_and_every_index_names_a_vertex() {
        let bytes = zstd::decode_all(MODEL).unwrap();
        let m = Model::read(&bytes).unwrap();
        let count = m.vertices.len() / VERTEX;
        assert!(
            m.indices
                .chunks(2)
                .all(|i| usize::from(u16::from_le_bytes([i[0], i[1]])) < count)
        );
        assert!(m.vertices.chunks(VERTEX).all(|v| usize::from(v[6]) < PARTS));
        assert!(m.wheels[0][0] > 0. && m.wheels[1][0] < 0. && m.wheels[0][1] < m.wheels[2][1]);
        assert!(Model::read(&bytes[..bytes.len() - 1]).is_none());
        assert!(Model::read(b"SWCAR1").is_none());
    }

    #[test]
    fn half_covered_pixels_keep_their_colour_and_added_light_gets_alpha() {
        let half = |v: u8| CURVE.stored[(CURVE.light[usize::from(v)] * 0.5 * (STEPS - 1) as f32) as usize];
        let mut edge = [half(200), half(100), half(50), 128];
        straight(&mut edge);
        for (got, want) in edge.into_iter().zip([200_u8, 100, 50]) {
            assert!(got.abs_diff(want) <= 3, "{edge:?}");
        }
        assert!((128..150).contains(&edge[3]), "{edge:?}");
        let mut glow = [0, 120, 200, 0];
        straight(&mut glow);
        assert!(glow[2] == 255 && glow[1] < 200 && glow[3] > 100, "{glow:?}");
        for still in [[10, 20, 40, 255], [0; 4]] {
            let mut p = still;
            straight(&mut p);
            assert_eq!(p, still);
        }
    }

    #[test]
    fn the_shader_is_valid_where_a_device_is_there() {
        let Ok(mut stage) = CarStage::new() else { return };
        let mut scene = CarScene {
            view: View {
                yaw: -38.,
                pitch: 14.,
                distance: 7.9,
                target: [0., -0.6, 0.36],
            },
            pose: Pose::default(),
            paint: [0.3; 3],
            accent: [0.1, 0.8, 0.5],
            tyre: [0.8, 0., 0., 1.],
            reveal: 1.,
            focus: 1.,
            glow: [0.; PARTS],
        };
        scene.light(Part::Brakes, 1.);
        let f = stage.render(&scene, 320, 160).unwrap();
        assert_eq!(f.rgba.len(), 320 * 160 * 4);
        assert!(f.rgba.chunks(4).any(|p| p[3] == 255) && f.rgba.chunks(4).any(|p| p[3] == 0));
    }
}
