//! Noise built from the low bits of a sine depends on the graphics driver, and can be
//! completely different with a CPU sine, even at full resolution.
//! Send only Ink's bounded arithmetic to the driver. A slow or unavailable device
//! leaves the existing software renderer in charge.

use super::{Program, port::Dialect};
use crate::image::Image;
use std::{
    collections::HashMap,
    sync::{
        Arc, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    time::{Duration, Instant},
};
use tiny_skia::Transform;
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0,
                D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Fxc::D3DCompile, ID3DBlob,
            },
            Direct3D11::*,
            Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC},
        },
    },
    core::{PCSTR, s},
};

const MAX_PIXELS: u32 = 2_097_152;
const MAX_PROGRAMS: usize = 64;
const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;
static STALLED: AtomicBool = AtomicBool::new(false);
static WORKER: OnceLock<Option<SyncSender<Draw>>> = OnceLock::new();
type Constants = [[f32; 4]; 8];
type Pictures = [Option<Arc<Image>>; 4];

#[derive(Clone, Debug)]
pub(super) struct PixelShader {
    source: Arc<str>,
    use_gpu: OnceLock<bool>,
}

struct Draw {
    source: Arc<str>,
    constants: Constants,
    images: Pictures,
    size: [u32; 2],
    deadline: Instant,
    reply: SyncSender<Option<Vec<u8>>>,
}

impl Program {
    fn pixel_source(&self) -> Option<Arc<str>> {
        if self.ops.len() > 4096
            || self.edge
            || self.uses_sampler(0)
            || self.uses_sampler(1)
            || !self.controls.is_empty()
            || !self.sine_noise()
            || self.unportable().is_some()
        {
            return None;
        }
        let port = self.port(Dialect::Hlsl);
        if port.body.len() > 128 * 1024 {
            return None;
        }
        Some(format!(r#"
cbuffer Frame : register(b0) {{
    float2 ink_size;
    float2 ink_pointer;
    float ink_time;
    float2 extent;
    float aligned;
    float4 horizontal;
    float4 vertical;
    float4 image_size[4];
}};
RWStructuredBuffer<uint> pixels : register(u0);
Texture2D<float4> image0 : register(t0);
Texture2D<float4> image1 : register(t1);
Texture2D<float4> image2 : register(t2);
Texture2D<float4> image3 : register(t3);
SamplerState linear_clamp : register(s0);
float4 image_at(Texture2D<float4> image, float2 uv) {{
    float4 pixel = image.SampleLevel(linear_clamp, float2(uv.x, 1.0 - uv.y), 0);
    return pixel.a > 0.0 ? float4(pixel.rgb / pixel.a, pixel.a) : 0.0;
}}
{}
void main(float4 screen : SV_Position, float2 local : TEXCOORD0) {{
    uint2 tid = (uint2)(screen.xy - float2(horizontal.w, vertical.w));
    if (any(tid >= (uint2)extent)) return;
    float3 pos = float3(screen.xy, 1.0);
    float2 ink_point = local;
    if (aligned > 0) {{
        tid.y = (uint)extent.y - 1 - tid.y;
    }} else {{
        ink_point = float2(dot(horizontal.xyz, pos), ink_size.y - dot(vertical.xyz, pos));
    }}
{}
    ink_result.rgb = min(ink_result.rgb, ink_result.a);
    uint4 rgba = (uint4)floor(ink_result * 255.0 + 0.5);
    pixels[tid.y * (uint)extent.x + tid.x] = rgba.x | (rgba.y << 8) | (rgba.z << 16) | (rgba.w << 24);
}}
"#, port.helpers, port.body).into())
    }

    pub(crate) fn prepare_noise(&self) {
        if self.samplers & 3 == 0 && !self.edge && self.sine_noise() {
            WORKER.get_or_init(worker);
        }
    }

    pub(crate) fn hardware_noise(
        &self,
        size: [u32; 2],
        map: Transform,
        layer: [f32; 2],
        pointer: [f32; 2],
        time: f32,
        images: impl FnOnce() -> Pictures,
        capture: bool,
    ) -> Option<Vec<u8>> {
        let [w, h] = size;
        if w.max(h) > 16384 || w.checked_mul(h)? > MAX_PIXELS {
            return None;
        }
        let shader = self
            .pixel_shader
            .get_or_init(|| {
                self.pixel_source().map(|source| PixelShader {
                    source,
                    use_gpu: OnceLock::new(),
                })
            })
            .as_ref()?;
        if shader.use_gpu.get() == Some(&false) {
            return None;
        }
        let images = images();
        let image_bytes = images
            .iter()
            .flatten()
            .map(|image| image.level(1.).0.data().len())
            .sum::<usize>();
        if image_bytes > MAX_IMAGE_BYTES {
            return None;
        }
        let mut constants = [
            [layer[0], layer[1], pointer[0], pointer[1]],
            [time, w as f32, h as f32, 0.],
            [map.sx, map.kx, map.tx, 0.],
            [map.ky, map.sy, map.ty, 0.],
            [0.; 4],
            [0.; 4],
            [0.; 4],
            [0.; 4],
        ];
        for (size, image) in constants[4..].iter_mut().zip(&images) {
            if let Some(image) = image {
                let (w, h) = image.size();
                *size = [w, h, 0., 0.];
            }
        }
        // A cold device can become ready between tiles. Keep the first software
        // fallback for this program, including tiles already waiting for the GPU.
        let pixels = shader.draw(size, constants, images, capture);
        if *shader.use_gpu.get_or_init(|| pixels.is_some()) {
            pixels
        } else {
            None
        }
    }
}

impl PixelShader {
    fn draw(
        &self,
        size: [u32; 2],
        constants: Constants,
        images: Pictures,
        capture: bool,
    ) -> Option<Vec<u8>> {
        if STALLED.load(Ordering::Relaxed) {
            return None;
        }
        let wait = Duration::from_millis(if capture { 1200 } else { 250 });
        let send = WORKER.get_or_init(worker).as_ref()?;
        let (reply, receive) = mpsc::sync_channel(1);
        send.try_send(Draw {
            source: self.source.clone(),
            constants,
            size,
            images,
            deadline: Instant::now() + wait,
            reply,
        })
        .ok()?;
        match receive.recv_timeout(wait) {
            Ok(pixels) => pixels,
            Err(mpsc::RecvTimeoutError::Disconnected) => None,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // A stuck driver must not consume the timeout again on each layer.
                STALLED.store(true, Ordering::Relaxed);
                None
            }
        }
    }
}

fn worker() -> Option<SyncSender<Draw>> {
    let (send, receive) = mpsc::sync_channel::<Draw>(16);
    std::thread::Builder::new()
        .name("Ink shader".into())
        .spawn(move || {
            let Some(mut gpu) = Device::open() else {
                return;
            };
            for draw in receive {
                if Instant::now() < draw.deadline {
                    let pixels = gpu.render(&draw);
                    let _ = draw.reply.send(pixels);
                }
                STALLED.store(false, Ordering::Relaxed);
            }
        })
        .ok()?;
    Some(send)
}

// Interpolate the layer's own coordinates on the GPU. Rounding them to exact
// pixel centres changes the input to sine noise, even on the same adapter.
// One oversized triangle keeps both halves of the picture on the same plane.
const TRIANGLE: &str = r#"
cbuffer Frame : register(b0) { float2 size; };
struct Vertex { float4 position : SV_Position; float2 local : TEXCOORD0; };
Vertex main(uint id : SV_VertexID) {
    float2 p = float2(id % 2, id / 2) * 2;
    Vertex v;
    v.position = float4(p.x * 2 - 1, 1 - p.y * 2, 0, 1);
    v.local = p * size;
    return v;
}
"#;

impl Draw {
    // A tile is a window onto the same triangle. Clip it without moving the vertices
    // relative to the layer. Fractional and rotated crops use the inverse map.
    fn layer_window(&self) -> Option<[f32; 4]> {
        let [w, h, ..] = self.constants[0];
        let [sx, kx, x, _] = self.constants[2];
        let [ky, sy, y, _] = self.constants[3];
        let width = w / sx;
        let height = h / sy;
        let left = x / sx;
        let bottom = (h - y) / sy - self.size[1] as f32;
        if kx != 0.
            || ky != 0.
            || ![width, height, left, bottom]
                .iter()
                .all(|v| v.fract() == 0. && (0.0..=16384.).contains(v))
            || left + self.size[0] as f32 > width
            || bottom + self.size[1] as f32 > height
        {
            return None;
        }
        Some([left, bottom, width, height])
    }
}

struct Device {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    programs: HashMap<Arc<str>, Option<ID3D11PixelShader>>,
    output: Option<Output>,
    images: [Option<(Weak<Image>, ID3D11ShaderResourceView)>; 4],
}

struct Output {
    bytes: u32,
    storage: ID3D11Buffer,
    view: ID3D11UnorderedAccessView,
    readback: ID3D11Buffer,
}

impl Device {
    fn open() -> Option<Self> {
        let (mut device, mut context) = (None, None);
        // Only this worker creates and uses the immediate context.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_FLAG(0),
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .ok()?;
        }
        let (device, context) = (device?, context?);
        let desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxAnisotropy: 1,
            ..Default::default()
        };
        let mut sampler = None;
        let triangle = Self::bytecode(TRIANGLE, s!("vs_5_0"))?;
        let mut vertex = None;
        let raster = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            ScissorEnable: true.into(),
            DepthClipEnable: true.into(),
            ..Default::default()
        };
        let mut state = None;
        // The context keeps references to the triangle, rasterizer and sampler.
        unsafe {
            let code = std::slice::from_raw_parts(
                triangle.GetBufferPointer().cast(),
                triangle.GetBufferSize(),
            );
            device
                .CreateVertexShader(code, None, Some(&mut vertex))
                .ok()?;
            device
                .CreateRasterizerState(&raster, Some(&mut state))
                .ok()?;
            context.RSSetState(state.as_ref()?);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(vertex.as_ref()?, None);
            device.CreateSamplerState(&desc, Some(&mut sampler)).ok()?;
            context.PSSetSamplers(0, Some(&[sampler]));
        }
        Some(Self {
            device,
            context,
            images: Default::default(),
            programs: HashMap::new(),
            output: None,
        })
    }

    fn bytecode(source: &str, profile: PCSTR) -> Option<ID3DBlob> {
        let mut blob = None;
        // Both the UTF-8 input and the returned bytecode are alive through their calls.
        unsafe {
            D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                PCSTR::null(),
                None,
                None,
                s!("main"),
                profile,
                0,
                0,
                &mut blob,
                None,
            )
            .ok()?;
        }
        blob
    }

    fn compile(&self, source: &str) -> Option<ID3D11PixelShader> {
        let blob = Self::bytecode(source, s!("ps_5_0"))?;
        let mut shader = None;
        unsafe {
            let bytes =
                std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize());
            self.device
                .CreatePixelShader(bytes, None, Some(&mut shader))
                .ok()?;
        }
        shader
    }

    fn output(&self, bytes: u32) -> Option<Output> {
        let (mut storage, mut view, mut readback) = (None, None, None);
        let target = D3D11_BUFFER_DESC {
            ByteWidth: bytes,
            BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
            MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
            StructureByteStride: 4,
            ..Default::default()
        };
        let staging = D3D11_BUFFER_DESC {
            ByteWidth: bytes,
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        // One uint per pixel. The staging buffer has exactly the same byte count.
        unsafe {
            self.device
                .CreateBuffer(&target, None, Some(&mut storage))
                .ok()?;
            self.device
                .CreateUnorderedAccessView(storage.as_ref()?, None, Some(&mut view))
                .ok()?;
            self.device
                .CreateBuffer(&staging, None, Some(&mut readback))
                .ok()?;
        }
        Some(Output {
            bytes,
            storage: storage?,
            view: view?,
            readback: readback?,
        })
    }

    fn upload(&self, image: &Image) -> Option<ID3D11ShaderResourceView> {
        let map = image.level(1.).0;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: map.width(),
            Height: map.height(),
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: map.data().as_ptr().cast(),
            SysMemPitch: map.width() * 4,
            ..Default::default()
        };
        let (mut texture, mut view) = (None, None);
        // The pixmap has tightly packed RGBA rows and stays alive through creation.
        unsafe {
            self.device
                .CreateTexture2D(&desc, Some(&data), Some(&mut texture))
                .ok()?;
            self.device
                .CreateShaderResourceView(texture.as_ref()?, None, Some(&mut view))
                .ok()?;
        }
        view
    }

    fn render(&mut self, draw: &Draw) -> Option<Vec<u8>> {
        let [width, height] = draw.size;
        let bytes = width * height * 4;
        if !self.programs.contains_key(&draw.source) {
            if self.programs.len() >= MAX_PROGRAMS {
                self.programs.clear();
            }
            self.programs
                .insert(draw.source.clone(), self.compile(&draw.source));
        }
        let shader = self.programs.get(&draw.source)?.as_ref()?;
        let mut inputs: [Option<ID3D11ShaderResourceView>; 4] = Default::default();
        for (i, image) in draw.images.iter().enumerate() {
            let Some(image) = image else {
                self.images[i] = None;
                continue;
            };
            let key = Arc::downgrade(image);
            if self.images[i]
                .as_ref()
                .is_none_or(|(old, _)| !old.ptr_eq(&key))
            {
                self.images[i] = Some((key, self.upload(image)?));
            }
            inputs[i] = Some(self.images[i].as_ref()?.1.clone());
        }
        if self.output.as_ref().is_none_or(|out| out.bytes < bytes) {
            self.output = Some(self.output(bytes)?);
        }
        let out = self.output.as_ref()?;
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: size_of::<Constants>() as u32,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut frame = draw.constants;
        let window = draw.layer_window();
        let [left, bottom, w, h] = window.unwrap_or([0., 0., width as f32, height as f32]);
        frame[1][3] = if window.is_some() { 1. } else { 0. };
        frame[2][3] = left;
        frame[3][3] = bottom;
        let viewport = D3D11_VIEWPORT {
            Width: w,
            Height: h,
            MaxDepth: 1.,
            ..Default::default()
        };
        let clip = windows::Win32::Foundation::RECT {
            left: left as i32,
            top: bottom as i32,
            right: left as i32 + width as i32,
            bottom: bottom as i32 + height as i32,
        };
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: frame.as_ptr().cast(),
            ..Default::default()
        };
        let mut constants = None;
        let ctx = &self.context;
        // The scissor limits work to this tile. The map is valid until Unmap and covers at
        // least the requested byte count, even when reusing the buffers from a larger draw.
        unsafe {
            self.device
                .CreateBuffer(&desc, Some(&data), Some(&mut constants))
                .ok()?;
            ctx.RSSetViewports(Some(&[viewport]));
            ctx.RSSetScissorRects(Some(&[clip]));
            ctx.VSSetConstantBuffers(0, Some(std::slice::from_ref(&constants)));
            ctx.PSSetConstantBuffers(0, Some(&[constants]));
            ctx.PSSetShader(shader, None);
            ctx.PSSetShaderResources(0, Some(&inputs));
            ctx.OMSetRenderTargetsAndUnorderedAccessViews(
                None,
                None,
                0,
                1,
                Some(&Some(out.view.clone())),
                None,
            );
            ctx.Draw(3, 0);
            ctx.OMSetRenderTargetsAndUnorderedAccessViews(None, None, 0, 1, Some(&None), None);
            ctx.CopyResource(&out.readback, &out.storage);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&out.readback, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .ok()?;
            let result =
                std::slice::from_raw_parts(mapped.pData.cast::<u8>(), bytes as usize).to_vec();
            ctx.Unmap(&out.readback, 0);
            Some(result)
        }
    }
}
