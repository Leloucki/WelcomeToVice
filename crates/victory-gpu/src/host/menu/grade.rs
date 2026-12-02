//! The colours of the finished picture: brightness, contrast, colour and
//! sharpness, as the settings menu has them. A copy of the swap chain's
//! buffer drawn back over it; nothing at all while they are as they come.
//! (Only on the formats whose numbers are what is seen: not on linear ones.)

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::menu_ui;
use super::super::{Host, transition};
use super::items::{self, COLOURS};

/// As they come.
const PLAIN: [f32; 4] = [1.0, 1.0, 1.0, 0.0];

static NOW: [AtomicU32; 4] = [const { AtomicU32::new(u32::MAX) }; 4];

/// Reads them again: at the start and after a change.
pub(super) fn refresh() {
    for i in 0..4 {
        NOW[i].store(items::number_now(COLOURS[i], PLAIN[i]).clamp(0.0, 2.0).to_bits(), Relaxed);
    }
}

/// What to draw with; none while they are as they come.
fn wanted() -> Option<[f32; 4]> {
    if NOW[0].load(Relaxed) == u32::MAX {
        refresh();
    }
    let now = std::array::from_fn(|i| f32::from_bits(NOW[i].load(Relaxed)));
    (now != PLAIN).then_some(now)
}

/// The sharpening follows the contrast around a point, as AMD's CAS does:
/// where there is much of it already it adds little, so edges get no rims.
const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=4, b0, visibility=SHADER_VISIBILITY_PIXEL), DescriptorTable(SRV(t0), visibility=SHADER_VISIBILITY_PIXEL)"
Texture2D<float4> picture : register(t0);
cbuffer C : register(b0) { float bright; float contrast; float colour; float sharp; };
[RootSignature(RS)]
float4 vs(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}
float3 at(int2 p, int2 size) { return picture.Load(int3(clamp(p, int2(0, 0), size - 1), 0)).rgb; }
[RootSignature(RS)]
float4 ps(float4 pos : SV_Position) : SV_Target {
    int2 p = int2(pos.xy);
    uint w, h;
    picture.GetDimensions(w, h);
    int2 size = int2(w, h);
    float4 here = picture.Load(int3(p, 0));
    float3 c = here.rgb;
    if (sharp > 0) {
        float3 n = at(p + int2(0, -1), size), s = at(p + int2(0, 1), size);
        float3 e = at(p + int2(1, 0), size), o = at(p + int2(-1, 0), size);
        float3 least = min(c, min(min(n, s), min(e, o)));
        float3 most = max(c, max(max(n, s), max(e, o)));
        float3 room = sqrt(saturate(min(least, 1 - most) / max(most, 1e-4)));
        float3 f = room * (-1.0 / lerp(8.0, 5.0, saturate(sharp)));
        c = saturate(((n + s + e + o) * f + c) / (1 + 4 * f));
    }
    c = pow(max(c, 0), 1.0 / max(bright, 0.05));
    c = (c - 0.5) * contrast + 0.5;
    float grey = dot(c, float3(0.2126, 0.7152, 0.0722));
    return float4(saturate(lerp(grey.xxx, c, colour)), here.a);
}
"#;

struct Copy {
    texture: ID3D12Resource,
    size: (u32, u32),
    views: ID3D12DescriptorHeap,
    readable: bool,
}

pub(super) struct Grade {
    made: Option<(DXGI_FORMAT, ID3D12RootSignature, ID3D12PipelineState)>,
    copy: Option<Copy>,
    failed: bool,
}

impl Grade {
    pub(super) fn new() -> Grade {
        Grade { made: None, copy: None, failed: false }
    }

    fn pipeline(device: &ID3D12Device, format: DXGI_FORMAT) -> windows::core::Result<(ID3D12RootSignature, ID3D12PipelineState)> {
        use windows::core::s;
        let (vs, ps) = (menu_ui::compile(SOURCE, s!("vs"), s!("vs_5_1"))?, menu_ui::compile(SOURCE, s!("ps"), s!("ps_5_1"))?);
        menu_ui::pipeline(device, &vs, &ps, format, false)
    }

    fn texture(device: &ID3D12Device, format: DXGI_FORMAT, size: (u32, u32)) -> Option<Copy> {
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size.0),
            Height: size.1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let mut texture: Option<ID3D12Resource> = None;
        // SAFETY: plain creations; a view in a heap of our own.
        unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut texture).ok()?;
            let texture = texture?;
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: 1,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .ok()?;
            device.CreateShaderResourceView(Some(&texture), None, views.GetCPUDescriptorHandleForHeapStart());
            Some(Copy { texture, size, views, readable: false })
        }
    }

    /// Draws `back` (a buffer of the swap chain of that size and format, in
    /// the copy-destination state, left in it) over itself in its colours.
    pub(super) fn record(&mut self, host: &Host, list: &ID3D12GraphicsCommandList, back: &ID3D12Resource, size: (u32, u32), format: DXGI_FORMAT) {
        let Some(values) = wanted() else { return };
        let seen = matches!(format, DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R10G10B10A2_UNORM);
        if self.failed || !seen {
            return;
        }
        if self.made.as_ref().is_none_or(|(f, ..)| *f != format) {
            match Self::pipeline(&host.device, format) {
                Ok((root, pso)) => self.made = Some((format, root, pso)),
                Err(e) => {
                    tracing::warn!(error = %e, "the picture's colours cannot be changed");
                    self.failed = true;
                    return;
                }
            }
            // (What the card may still read stays.)
            std::mem::forget(self.copy.take());
        }
        if self.copy.as_ref().is_none_or(|c| c.size != size) {
            std::mem::forget(self.copy.take());
            self.copy = Self::texture(&host.device, format, size);
        }
        let (Some((_, root, pso)), Some(copy)) = (&self.made, &mut self.copy) else {
            self.failed = true;
            return;
        };
        // SAFETY: an open list and live resources of one size and format.
        unsafe {
            let mut before = vec![transition(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)];
            if std::mem::replace(&mut copy.readable, true) {
                before.push(transition(&copy.texture, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST));
            }
            list.ResourceBarrier(&before);
            list.CopyResource(&copy.texture, back);
            list.ResourceBarrier(&[
                transition(&copy.texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE),
                transition(back, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET),
            ]);
            let rtv = host.rtv(Some(back), None);
            list.OMSetRenderTargets(1, Some(&rtv), false, None);
            list.SetDescriptorHeaps(&[Some(copy.views.clone())]);
            list.SetGraphicsRootSignature(root);
            list.SetPipelineState(pso);
            list.SetGraphicsRoot32BitConstants(0, 4, values.as_ptr().cast(), 0);
            list.SetGraphicsRootDescriptorTable(1, copy.views.GetGPUDescriptorHandleForHeapStart());
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.RSSetViewports(&[D3D12_VIEWPORT { Width: size.0 as f32, Height: size.1 as f32, MaxDepth: 1.0, ..Default::default() }]);
            list.RSSetScissorRects(&[RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 }]);
            list.DrawInstanced(3, 1, 0, 0);
            list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The passes' code is taken by the compiler.
    #[test]
    fn the_shaders_compile() {
        use windows::core::s;
        menu_ui::compile(SOURCE, s!("vs"), s!("vs_5_1")).unwrap();
        menu_ui::compile(SOURCE, s!("ps"), s!("ps_5_1")).unwrap();
    }
}
