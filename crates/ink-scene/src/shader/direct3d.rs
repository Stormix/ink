//! Pencil on Windows runs WebGL through Direct3D. Noise built from the low bits of
//! a sine can be completely different with a CPU sine, even at full resolution.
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
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, Fxc::D3DCompile},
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

struct Draw {
    source: Arc<str>,
    constants: Constants,
    images: Pictures,
    size: [u32; 2],
    deadline: Instant,
    reply: SyncSender<Option<Vec<u8>>>,
}

impl Program {
    fn compute_source(&self) -> Option<Arc<str>> {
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
    float pad;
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
[numthreads(8, 8, 1)]
void main(uint3 tid : SV_DispatchThreadID) {{
    if (any(tid.xy >= (uint2)extent)) return;
    float3 pos = float3(float2(tid.xy) + 0.5, 1.0);
    float2 ink_point = float2(dot(horizontal.xyz, pos), ink_size.y - dot(vertical.xyz, pos));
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
        if STALLED.load(Ordering::Relaxed) || w.max(h) > 16384 || w.checked_mul(h)? > MAX_PIXELS {
            return None;
        }
        let source = self
            .compute
            .get_or_init(|| self.compute_source())
            .as_ref()?
            .clone();
        let images = images();
        let image_bytes = images
            .iter()
            .flatten()
            .map(|image| image.level(1.).0.data().len())
            .sum::<usize>();
        if image_bytes > MAX_IMAGE_BYTES {
            return None;
        }
        let wait = Duration::from_millis(if capture { 1200 } else { 250 });
        let send = WORKER.get_or_init(worker).as_ref()?;
        let (reply, receive) = mpsc::sync_channel(1);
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
        send.try_send(Draw {
            source,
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

struct Device {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    programs: HashMap<Arc<str>, Option<ID3D11ComputeShader>>,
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
        // The context keeps its own reference to the sampler.
        unsafe {
            device.CreateSamplerState(&desc, Some(&mut sampler)).ok()?;
            context.CSSetSamplers(0, Some(&[sampler]));
        }
        Some(Self {
            device,
            context,
            images: Default::default(),
            programs: HashMap::new(),
            output: None,
        })
    }

    fn compile(&self, source: &str) -> Option<ID3D11ComputeShader> {
        let (mut blob, mut shader) = (None, None);
        // Both the UTF-8 input and the returned bytecode are alive through their calls.
        unsafe {
            D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                PCSTR::null(),
                None,
                None,
                s!("main"),
                s!("cs_5_0"),
                0,
                0,
                &mut blob,
                None,
            )
            .ok()?;
            let blob = blob?;
            let bytes =
                std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize());
            self.device
                .CreateComputeShader(bytes, None, Some(&mut shader))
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
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: draw.constants.as_ptr().cast(),
            ..Default::default()
        };
        let mut constants = None;
        let ctx = &self.context;
        // The shader guards partial groups. The map is valid until Unmap and covers at
        // least bytes, even when reusing the buffers from a larger draw.
        unsafe {
            self.device
                .CreateBuffer(&desc, Some(&data), Some(&mut constants))
                .ok()?;
            ctx.CSSetConstantBuffers(0, Some(&[constants]));
            ctx.CSSetShader(shader, None);
            ctx.CSSetShaderResources(0, Some(&inputs));
            ctx.CSSetUnorderedAccessViews(0, 1, Some(&Some(out.view.clone())), None);
            ctx.Dispatch(width.div_ceil(8), height.div_ceil(8), 1);
            ctx.CSSetUnorderedAccessViews(0, 1, Some(&None), None);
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
