//! Draws the simulation. Only ever reads it.

use crate::mesh::{Mesh, Neighborhood, Vertex};
use crate::textures;
use glam::{Mat4, Vec3, Vec4};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use taiga_sim::chunk::{HEIGHT, SIZE};
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::{Block, ChunkPos, Player, Sim, World};
use wgpu::util::DeviceExt;

const FIELD_OF_VIEW: f32 = 70.0;
const SAMPLES: u32 = 4;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const MESH_THREADS: usize = 3;
const MAX_MESHING: usize = 24;

pub fn open_gpu(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface>,
) -> (wgpu::Adapter, wgpu::Device, wgpu::Queue) {
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: surface,
        ..Default::default()
    }))
    .expect("no usable GPU");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("couldn't use the GPU");
    (adapter, device, queue)
}

pub struct Camera {
    pub eye: Vec3,
    pub direction: Vec3,
    pub underwater: bool,
    /// In blocks.
    pub view_distance: f32,
}

impl Camera {
    /// What the player sees, `t` (0 to 1) of the way from the last tick to this one.
    pub fn of_player(sim: &Sim, t: f32) -> Self {
        let eye = sim.player.eye(t);
        let p = eye.floor().as_ivec3();
        let in_water = sim.world.block(p.x, p.y, p.z) == Some(Block::Water);
        Self {
            eye,
            direction: sim.player.look_direction(),
            underwater: in_water && eye.y < WATER_LEVEL as f32 + 0.875,
            // The outermost chunks aren't drawn, because their neighbors aren't loaded.
            view_distance: ((sim.world.load_radius() - 2) * SIZE) as f32,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: Mat4,
    unproject: Mat4,
    eye: Vec3,
    view_distance: f32,
    underwater: u32,
    padding: [u32; 3],
}

#[derive(Default)]
struct ChunkBuffers {
    solid: Option<Faces>,
    water: Option<Faces>,
}

struct Faces {
    vertices: wgpu::Buffer,
    count: u32,
}

type MeshRequest = (ChunkPos, Neighborhood);

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    solid_pipeline: wgpu::RenderPipeline,
    water_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    /// The same for every chunk: two triangles per four vertices.
    indices: wgpu::Buffer,
    /// How many faces `indices` is enough for.
    index_faces: u32,
    chunks: HashMap<ChunkPos, ChunkBuffers>,
    meshing: HashSet<ChunkPos>,
    mesh_requests: Sender<MeshRequest>,
    meshes: Receiver<(ChunkPos, Mesh)>,
}

impl Renderer {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat, width: u32, height: u32) -> Self {
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = bind_group_layout(&device);
        let bind_group = bind_group(&device, &queue, &layout, &globals);
        let pipelines = Pipelines::new(&device, &layout, format);
        let (mesh_requests, meshes) = start_meshing();
        let (color, depth) = targets(&device, format, width, height);
        let index_faces = 4096;
        Self {
            format,
            size: (width, height),
            color,
            depth,
            globals,
            bind_group,
            solid_pipeline: pipelines.make(Kind::Solid),
            water_pipeline: pipelines.make(Kind::Water),
            sky_pipeline: pipelines.make(Kind::Sky),
            indices: face_indices(&device, index_faces),
            index_faces,
            chunks: HashMap::new(),
            meshing: HashSet::new(),
            mesh_requests,
            meshes,
            device,
            queue,
        }
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.size = (width, height);
        (self.color, self.depth) = targets(&self.device, self.format, width, height);
    }

    /// Catch up with the world: which chunks there are to draw. Doesn't block.
    pub fn update(&mut self, world: &World, player: &Player) {
        self.chunks.retain(|&pos, _| world.chunk(pos).is_some());
        while let Ok((pos, mesh)) = self.meshes.try_recv() {
            self.meshing.remove(&pos);
            if world.chunk(pos).is_some() {
                let buffers = ChunkBuffers { solid: self.upload(&mesh.solid), water: self.upload(&mesh.water) };
                self.chunks.insert(pos, buffers);
            }
        }
        for pos in ChunkPos::containing(player.pos).within(world.load_radius()) {
            if self.meshing.len() >= MAX_MESHING {
                break;
            }
            if self.chunks.contains_key(&pos) || self.meshing.contains(&pos) {
                continue;
            }
            if let Some(neighborhood) = Neighborhood::of(world, pos) {
                self.meshing.insert(pos);
                self.mesh_requests.send((pos, neighborhood)).expect("the mesh threads outlive the renderer");
            }
        }
    }

    /// Whether every chunk that can be drawn, will be.
    pub fn is_settled(&self) -> bool {
        self.meshing.is_empty()
    }

    fn upload(&mut self, vertices: &[Vertex]) -> Option<Faces> {
        if vertices.is_empty() {
            return None;
        }
        let faces = vertices.len() as u32 / 4;
        if faces > self.index_faces {
            self.index_faces = faces.next_power_of_two();
            self.indices = face_indices(&self.device, self.index_faces);
        }
        let vertices = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        Some(Faces { vertices, count: faces })
    }

    pub fn draw(&self, target: &wgpu::TextureView, camera: &Camera) {
        let aspect = self.size.0 as f32 / self.size.1 as f32;
        let projection = glam::camera::rh::proj::directx::perspective(FIELD_OF_VIEW.to_radians(), aspect, 0.05, 2000.0);
        let turn = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, camera.direction, Vec3::Y);
        let view_proj = projection * turn * Mat4::from_translation(-camera.eye);
        let globals = Globals {
            view_proj,
            unproject: (projection * turn).inverse(),
            eye: camera.eye,
            view_distance: camera.view_distance,
            underwater: camera.underwater.into(),
            padding: [0; 3],
        };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));

        let mut visible: Vec<_> = self.chunks.iter().filter(|(pos, _)| is_visible(**pos, &view_proj)).collect();
        // Nearest first, so that the GPU can skip what they hide.
        let here = ChunkPos::containing(camera.eye);
        visible.sort_by_key(|(pos, _)| pos.distance_squared(here));

        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color,
                    depth_slice: None,
                    resolve_target: Some(target),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            let draw = |pass: &mut wgpu::RenderPass, faces: &Option<Faces>| {
                if let Some(faces) = faces {
                    pass.set_vertex_buffer(0, faces.vertices.slice(..));
                    pass.draw_indexed(0..faces.count * 6, 0, 0..1);
                }
            };
            pass.set_pipeline(&self.solid_pipeline);
            for (_, chunk) in &visible {
                draw(&mut pass, &chunk.solid);
            }
            pass.set_pipeline(&self.sky_pipeline);
            pass.draw(0..3, 0..1);
            // Farthest first, so that nearer water goes on top.
            pass.set_pipeline(&self.water_pipeline);
            for (_, chunk) in visible.iter().rev() {
                draw(&mut pass, &chunk.water);
            }
        }
        self.queue.submit([encoder.finish()]);
    }
}

/// Start the threads that turn chunks into meshes.
fn start_meshing() -> (Sender<MeshRequest>, Receiver<(ChunkPos, Mesh)>) {
    let (requests, request_rx) = channel::<MeshRequest>();
    let (mesh_tx, meshes) = channel();
    let request_rx = Arc::new(Mutex::new(request_rx));
    for _ in 0..MESH_THREADS {
        let (rx, tx) = (request_rx.clone(), mesh_tx.clone());
        std::thread::spawn(move || {
            loop {
                let Ok((pos, neighborhood)) = rx.lock().unwrap().recv() else { break };
                if tx.send((pos, neighborhood.mesh())).is_err() {
                    break;
                }
            }
        });
    }
    (requests, meshes)
}

/// Whether any of a chunk could be on the screen.
fn is_visible(pos: ChunkPos, view_proj: &Mat4) -> bool {
    let corners: [Vec4; 8] = std::array::from_fn(|i| {
        let x = (pos.x + (i & 1) as i32) * SIZE;
        let y = (i >> 1 & 1) as i32 * HEIGHT;
        let z = (pos.z + (i >> 2) as i32) * SIZE;
        *view_proj * Vec4::new(x as f32, y as f32, z as f32, 1.0)
    });
    // It's off screen if it's entirely past one of the screen's edges.
    let past: [fn(&Vec4) -> bool; 5] = [|c| c.x < -c.w, |c| c.x > c.w, |c| c.y < -c.w, |c| c.y > c.w, |c| c.z < 0.0];
    !past.iter().any(|past| corners.iter().all(past))
}

fn face_indices(device: &wgpu::Device, faces: u32) -> wgpu::Buffer {
    let indices: Vec<u32> = (0..faces).flat_map(|f| [0, 1, 2, 0, 2, 3].map(|i| f * 4 + i)).collect();
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&indices),
        usage: wgpu::BufferUsages::INDEX,
    })
}

/// What's drawn into: the multisampled color, and the depth.
fn targets(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> (wgpu::TextureView, wgpu::TextureView) {
    let make = |format| {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        texture.create_view(&Default::default())
    };
    (make(format), make(DEPTH_FORMAT))
}

fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty,
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            entry(
                0,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
            entry(
                1,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
            ),
            entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
        ],
    })
}

fn bind_group(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    globals: &wgpu::Buffer,
) -> wgpu::BindGroup {
    let layers = textures::paint();
    let mip_count = layers[0].len() as u32;
    let data: Vec<u8> = layers.into_iter().flatten().flatten().flatten().collect();
    let texture = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: textures::SIZE as u32,
                height: textures::SIZE as u32,
                depth_or_array_layers: textures::LAYER_COUNT,
            },
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &data,
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        // Crisp up close, smooth far away.
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
        ],
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Solid,
    Water,
    Sky,
}

struct Pipelines<'a> {
    device: &'a wgpu::Device,
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
}

impl<'a> Pipelines<'a> {
    fn new(device: &'a wgpu::Device, layout: &wgpu::BindGroupLayout, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            bind_group_layouts: &[Some(layout)],
            ..Default::default()
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        Self { device, shader, layout, format }
    }

    fn make(&self, kind: Kind) -> wgpu::RenderPipeline {
        let (vertex, fragment) = match kind {
            Kind::Solid => ("block_vertex", "solid_fragment"),
            Kind::Water => ("block_vertex", "water_fragment"),
            Kind::Sky => ("sky_vertex", "sky_fragment"),
        };
        let vertices = Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint8x4],
        });
        self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some(vertex),
                compilation_options: Default::default(),
                buffers: if kind == Kind::Sky { &[] } else { std::slice::from_ref(&vertices) },
            },
            primitive: wgpu::PrimitiveState {
                // The water's surface is seen from below too.
                cull_mode: (kind == Kind::Solid).then_some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(kind == Kind::Solid),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.format,
                    blend: (kind == Kind::Water).then_some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}
