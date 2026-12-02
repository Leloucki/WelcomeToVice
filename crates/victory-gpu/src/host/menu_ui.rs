//! What the in-game menu is drawn with: pictures painted on the CPU (text
//! through the system's fonts, GDI's coverage), kept in a texture and laid
//! over the swap chain's buffer by a small alpha-blending pass.

use std::collections::HashMap;

use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{PCSTR, PCWSTR, s};

use super::{Host, transition};

/// The faces a picture is written with.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Face {
    /// Condensed capitals: titles and prompts.
    Head,
    /// The list's letters.
    Body,
    /// The system's icons.
    Icon,
}

impl Face {
    fn name(self) -> &'static str {
        match self {
            Face::Head => "Bahnschrift SemiBold Condensed",
            Face::Body => "Segoe UI Variable Display",
            Face::Icon => "Segoe Fluent Icons",
        }
    }
    fn weight(self) -> i32 {
        match self {
            Face::Head => 600,
            Face::Body => 400,
            Face::Icon => 400,
        }
    }
}

/// A picture: rows of RGBA, the colour already multiplied by the alpha.
pub(super) struct Canvas {
    pub(super) w: usize,
    pub(super) h: usize,
    pub(super) px: Vec<u8>,
}

impl Canvas {
    pub(super) fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, px: vec![0; w * h * 4] }
    }

    /// `colour` at `alpha` (0 to 1) over a pixel.
    pub(super) fn over(&mut self, x: i32, y: i32, colour: [u8; 3], alpha: f32) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h || alpha <= 0.0 {
            return;
        }
        let at = (y as usize * self.w + x as usize) * 4;
        let a = alpha.min(1.0);
        for i in 0..3 {
            let was = f32::from(self.px[at + i]);
            self.px[at + i] = (f32::from(colour[i]) * a + was * (1.0 - a) + 0.5) as u8;
        }
        let was = f32::from(self.px[at + 3]);
        self.px[at + 3] = (255.0 * a + was * (1.0 - a) + 0.5) as u8;
    }

    pub(super) fn rect(&mut self, (x0, y0): (i32, i32), (x1, y1): (i32, i32), colour: [u8; 3], alpha: f32) {
        for y in y0.max(0)..y1.min(self.h as i32) {
            for x in x0.max(0)..x1.min(self.w as i32) {
                self.over(x, y, colour, alpha);
            }
        }
    }

    /// A panel from `x0` to `x1` whose top and bottom edges run from the left
    /// values to the right ones, smoothed.
    pub(super) fn slanted(&mut self, (x0, x1): (i32, i32), top: (f32, f32), bottom: (f32, f32), colour: [u8; 3], alpha: f32) {
        let width = (x1 - x0).max(1) as f32;
        for x in x0.max(0)..x1.min(self.w as i32) {
            let t = (x - x0) as f32 / width;
            let (a, b) = (top.0 + (top.1 - top.0) * t, bottom.0 + (bottom.1 - bottom.0) * t);
            for y in (a.floor() as i32).max(0)..(b.ceil() as i32).min(self.h as i32) {
                let covered = ((y as f32 + 1.0).min(b) - (y as f32).max(a)).clamp(0.0, 1.0);
                self.over(x, y, colour, alpha * covered);
            }
        }
    }

    /// A box whose right side leans: it ends at the right edge above and
    /// `cut` before it below, smoothed.
    pub(super) fn slab(&mut self, (x0, y0): (i32, i32), (x1, y1): (i32, i32), cut: i32, colour: [u8; 3], alpha: f32) {
        let h = (y1 - y0).max(1) as f32;
        for y in y0.max(0)..y1.min(self.h as i32) {
            let end = x1 as f32 - cut as f32 * ((y - y0) as f32 + 0.5) / h;
            for x in x0.max(0)..(end.ceil() as i32).min(self.w as i32) {
                self.over(x, y, colour, alpha * (end - x as f32).clamp(0.0, 1.0));
            }
        }
    }

    /// The chosen row: white at the left, fading to a grey at the right along
    /// a diagonal, as the title draws its own lists'.
    pub(super) fn chosen(&mut self, (x0, y0): (i32, i32), (x1, y1): (i32, i32)) {
        let (w, h) = ((x1 - x0).max(1) as f32, (y1 - y0).max(1) as f32);
        for y in y0.max(0)..y1.min(self.h as i32) {
            for x in x0.max(0)..x1.min(self.w as i32) {
                let (u, v) = ((x - x0) as f32 / w, (y - y0) as f32 / h);
                let t = ((u - 0.44 + (0.5 - v) * 0.16) / 0.56).clamp(0.0, 1.0);
                let shade = |a: f32, b: f32| (a + (b - a) * t) as u8;
                self.over(x, y, [shade(252.0, 92.0), shade(252.0, 92.0), shade(255.0, 104.0)], 0.98 - 0.34 * t);
            }
        }
    }
}

/// GDI's memory picture text is written into, one run at a time.
pub(super) struct Writer {
    dc: HDC,
    bits: *mut u8,
    fonts: HashMap<(Face, i32), HFONT>,
}

const SCRATCH: (i32, i32) = (1400, 180);

impl Writer {
    pub(super) fn new() -> Option<Writer> {
        // SAFETY: plain creations; the bits' pointer is ours while the bitmap
        // is selected (kept for the run).
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: SCRATCH.0,
                    biHeight: -SCRATCH.1,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            SelectObject(dc, bitmap.into());
            SetBkMode(dc, OPAQUE);
            SetBkColor(dc, COLORREF(0));
            SetTextColor(dc, COLORREF(0x00FF_FFFF));
            Some(Writer { dc, bits: bits.cast(), fonts: HashMap::new() })
        }
    }

    fn choose(&mut self, face: Face, px: i32) {
        let dc = self.dc;
        let font = *self.fonts.entry((face, px)).or_insert_with(|| {
            let name: Vec<u16> = face.name().encode_utf16().chain([0]).collect();
            // SAFETY: a NUL-terminated name.
            unsafe {
                CreateFontW(
                    -px,
                    0,
                    0,
                    0,
                    face.weight(),
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    ANTIALIASED_QUALITY,
                    u32::from(DEFAULT_PITCH.0) | u32::from(FF_DONTCARE.0),
                    PCWSTR(name.as_ptr()),
                )
            }
        });
        // SAFETY: a live font.
        unsafe { SelectObject(dc, font.into()) };
    }

    pub(super) fn width(&mut self, face: Face, px: i32, text: &str) -> i32 {
        self.choose(face, px);
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE::default();
        // SAFETY: the characters and room for the answer.
        unsafe {
            let _ = GetTextExtentPoint32W(self.dc, &text, &mut size);
        }
        size.cx
    }

    /// `text` at (`x`, `y`) (its box's left top) in `colour`.
    pub(super) fn text(&mut self, canvas: &mut Canvas, (x, y): (i32, i32), face: Face, px: i32, colour: [u8; 3], alpha: f32, text: &str) -> i32 {
        self.choose(face, px);
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE::default();
        // SAFETY: the characters live through the calls; the scratch is ours,
        // read after GDI is done.
        unsafe {
            let _ = GetTextExtentPoint32W(self.dc, &units, &mut size);
            let (w, h) = (size.cx.min(SCRATCH.0), size.cy.min(SCRATCH.1));
            // (The run's own box, blacked: GDI draws it opaque.)
            let _ = TextOutW(self.dc, 0, 0, &units);
            let _ = GdiFlush();
            for row in 0..h {
                let at = self.bits.add((row * SCRATCH.0 * 4) as usize);
                for col in 0..w {
                    let cov = f32::from(*at.add(col as usize * 4 + 1)) / 255.0;
                    if cov > 0.0 {
                        canvas.over(x + col, y + row, colour, alpha * cov);
                    }
                }
            }
            std::ptr::write_bytes(self.bits, 0, (SCRATCH.0 * h.max(1) * 4) as usize);
        }
        size.cx
    }

    /// `text` with its right end at `x`.
    pub(super) fn right(&mut self, canvas: &mut Canvas, (x, y): (i32, i32), face: Face, px: i32, colour: [u8; 3], alpha: f32, text: &str) {
        let w = self.width(face, px, text);
        self.text(canvas, (x - w, y), face, px, colour, alpha, text);
    }

    /// `text` broken into lines of at most `width`, drawn down from `y`;
    /// the height used.
    pub(super) fn paragraph(
        &mut self,
        canvas: &mut Canvas,
        (x, y): (i32, i32),
        width: i32,
        face: Face,
        px: i32,
        line: i32,
        colour: [u8; 3],
        text: &str,
    ) -> i32 {
        let mut at = y;
        let mut row = String::new();
        let mut rows = Vec::new();
        for word in text.split_whitespace() {
            let tried = if row.is_empty() { word.to_string() } else { format!("{row} {word}") };
            if self.width(face, px, &tried) > width && !row.is_empty() {
                rows.push(std::mem::replace(&mut row, word.to_string()));
            } else {
                row = tried;
            }
        }
        if !row.is_empty() {
            rows.push(row);
        }
        for r in &rows {
            self.text(canvas, (x, at), face, px, colour, 1.0, r);
            at += line;
        }
        at - y
    }
}
// SAFETY: used under the presenter's lock only.
unsafe impl Send for Writer {}

const SOURCE: &str = r#"
#define RS "DescriptorTable(SRV(t0), visibility=SHADER_VISIBILITY_PIXEL), StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_POINT, addressU=TEXTURE_ADDRESS_CLAMP, addressV=TEXTURE_ADDRESS_CLAMP, addressW=TEXTURE_ADDRESS_CLAMP)"
Texture2D<float4> picture : register(t0);
SamplerState near_ : register(s0);
struct V { float4 at : SV_Position; float2 uv : TEXCOORD0; };
[RootSignature(RS)]
V vs(uint id : SV_VertexID) {
    V v;
    v.uv = float2((id << 1) & 2, id & 2);
    v.at = float4(v.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return v;
}
[RootSignature(RS)]
float4 ps(V v) : SV_Target { return picture.SampleLevel(near_, v.uv, 0); }
"#;

/// How many upload buffers take turns.
const TURNS: usize = 4;

struct Picture {
    w: usize,
    h: usize,
    texture: ID3D12Resource,
    uploads: Vec<(ID3D12Resource, *mut u8)>,
    turn: usize,
    fresh: bool,
    views: ID3D12DescriptorHeap,
    readable: bool,
}

/// The pass, and the picture it last laid over the screen.
pub(super) struct Overlay {
    format: DXGI_FORMAT,
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    picture: Option<Picture>,
    /// How much of the picture is shown.
    shown: (usize, usize),
}
// SAFETY: free-threaded objects; used under the presenter's lock.
unsafe impl Send for Overlay {}

pub(super) fn compile(source: &str, entry: PCSTR, target: PCSTR) -> windows::core::Result<ID3DBlob> {
    let mut code: Option<ID3DBlob> = None;
    // SAFETY: the source and names live through the call.
    unsafe {
        D3DCompile(source.as_ptr().cast(), source.len(), s!("menu"), None, None, entry, target, 0, 0, &mut code, None)?;
    }
    code.ok_or_else(windows::core::Error::empty)
}

/// A pass that draws one triangle into a target of `format`, over it
/// (`blend`: the colour multiplied by its alpha already) or in its place. The
/// root signature is the shaders' own.
pub(super) fn pipeline(
    device: &ID3D12Device,
    vs: &ID3DBlob,
    ps: &ID3DBlob,
    format: DXGI_FORMAT,
    blend: bool,
) -> windows::core::Result<(ID3D12RootSignature, ID3D12PipelineState)> {
    // SAFETY: the blobs' own bytes, alive through the calls.
    unsafe {
        let bytes = |b: &ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize());
        let code = |b: &ID3DBlob| D3D12_SHADER_BYTECODE { pShaderBytecode: b.GetBufferPointer(), BytecodeLength: b.GetBufferSize() };
        let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes(vs))?;
        let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            VS: code(vs),
            PS: code(ps),
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC {
                FillMode: D3D12_FILL_MODE_SOLID,
                CullMode: D3D12_CULL_MODE_NONE,
                ..Default::default()
            },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        desc.RTVFormats[0] = format;
        desc.BlendState.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
            BlendEnable: blend.into(),
            SrcBlend: D3D12_BLEND_ONE,
            DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D12_BLEND_OP_ADD,
            SrcBlendAlpha: D3D12_BLEND_ONE,
            DestBlendAlpha: D3D12_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D12_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
            ..Default::default()
        };
        let pso = device.CreateGraphicsPipelineState(&desc)?;
        Ok((root, pso))
    }
}

impl Overlay {
    pub(super) fn new(host: &Host, format: DXGI_FORMAT) -> windows::core::Result<Overlay> {
        let (vs, ps) = (compile(SOURCE, s!("vs"), s!("vs_5_1"))?, compile(SOURCE, s!("ps"), s!("ps_5_1"))?);
        let (root, pso) = pipeline(&host.device, &vs, &ps, format, true)?;
        Ok(Overlay { format, root, pso, picture: None, shown: (0, 0) })
    }

    pub(super) fn format(&self) -> DXGI_FORMAT {
        self.format
    }

    fn make(host: &Host, w: usize, h: usize) -> Option<Picture> {
        let pitch = (w * 4).next_multiple_of(256);
        let uploads = (0..TURNS).map(|_| host.upload_buffer((pitch * h) as u64)).collect::<Option<Vec<_>>>()?;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: w as u64,
            Height: h as u32,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let mut texture: Option<ID3D12Resource> = None;
        // SAFETY: plain creations; views in a heap of our own.
        unsafe {
            host.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut texture)
                .ok()?;
            let texture = texture?;
            let views: ID3D12DescriptorHeap = host
                .device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: 1,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .ok()?;
            host.device.CreateShaderResourceView(Some(&texture), None, views.GetCPUDescriptorHandleForHeapStart());
            Some(Picture { w, h, texture, uploads, turn: 0, fresh: false, views, readable: false })
        }
    }

    /// `canvas` is what it shows from the next [`Self::record`] on.
    pub(super) fn set(&mut self, host: &Host, canvas: &Canvas) {
        if self.picture.as_ref().is_none_or(|p| canvas.w > p.w || canvas.h > p.h) {
            let (w, h) = self.picture.as_ref().map_or((0, 0), |p| (p.w, p.h));
            // (What the card may still read stays: it only grows, a few times a run.)
            std::mem::forget(self.picture.take());
            self.picture = Self::make(host, canvas.w.max(w).next_multiple_of(64), canvas.h.max(h).next_multiple_of(64));
        }
        self.shown = (canvas.w, canvas.h);
        let Some(p) = &mut self.picture else { return };
        p.turn = (p.turn + 1) % TURNS;
        let pitch = (p.w * 4).next_multiple_of(256);
        let to = p.uploads[p.turn].1;
        for y in 0..p.h {
            let row = if y < canvas.h { canvas.w * 4 } else { 0 };
            // SAFETY: a mapped upload buffer of `pitch * h` bytes the card read a while ago; beyond the canvas
            // it is see-through.
            unsafe {
                if row > 0 {
                    std::ptr::copy_nonoverlapping(canvas.px.as_ptr().add(y * row), to.add(y * pitch), row);
                }
                std::ptr::write_bytes(to.add(y * pitch + row), 0, p.w * 4 - row);
            }
        }
        p.fresh = true;
    }

    /// The size of what it shows.
    pub(super) fn size(&self) -> Option<(u32, u32)> {
        self.picture.as_ref().map(|_| (self.shown.0 as u32, self.shown.1 as u32))
    }

    /// Lays the picture at (`x`, `y`) over `back` (a buffer of the swap chain
    /// in the copy-destination state, left in it).
    pub(super) fn record(&mut self, host: &Host, list: &ID3D12GraphicsCommandList, back: &ID3D12Resource, (x, y): (u32, u32)) {
        let Some(p) = &mut self.picture else { return };
        // SAFETY: an open list and live resources; the copy fits both.
        unsafe {
            if std::mem::take(&mut p.fresh) {
                if p.readable {
                    list.ResourceBarrier(&[transition(&p.texture, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST)]);
                }
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&p.uploads[p.turn].0),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                            Offset: 0,
                            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                                Width: p.w as u32,
                                Height: p.h as u32,
                                Depth: 1,
                                RowPitch: (p.w * 4).next_multiple_of(256) as u32,
                            },
                        },
                    },
                };
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&p.texture),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
                list.ResourceBarrier(&[transition(&p.texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE)]);
                p.readable = true;
            }
            if !p.readable {
                return;
            }
            list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
            let rtv = host.rtv(Some(back), None);
            list.OMSetRenderTargets(1, Some(&rtv), false, None);
            list.SetDescriptorHeaps(&[Some(p.views.clone())]);
            list.SetGraphicsRootSignature(&self.root);
            list.SetPipelineState(&self.pso);
            list.SetGraphicsRootDescriptorTable(0, p.views.GetGPUDescriptorHandleForHeapStart());
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.RSSetViewports(&[D3D12_VIEWPORT {
                TopLeftX: x as f32,
                TopLeftY: y as f32,
                Width: p.w as f32,
                Height: p.h as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]);
            list.RSSetScissorRects(&[RECT { left: x as i32, top: y as i32, right: (x as usize + p.w) as i32, bottom: (y as usize + p.h) as i32 }]);
            list.DrawInstanced(3, 1, 0, 0);
            list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text is written where it is asked for, as wide as it says, and colours
    /// and alphas go over what is there.
    #[test]
    fn text_is_written_and_measured() {
        let Some(mut w) = Writer::new() else { return };
        let mut c = Canvas::new(300, 60);
        let wide = w.width(Face::Body, 24, "Configurações");
        assert!(wide > 80 && wide < 280, "{wide}");
        let drawn = w.text(&mut c, (10, 10), Face::Body, 24, [255, 255, 255], 1.0, "Configurações");
        assert_eq!(drawn, wide);
        let lit = (0..c.w * c.h).filter(|i| c.px[i * 4 + 3] > 100).count();
        assert!(lit > 100, "{lit}");
        let other: Vec<u8> = c.px.clone();
        c.rect((0, 0), (4, 4), [10, 20, 30], 1.0);
        assert_eq!(&c.px[0..4], &[10, 20, 30, 255]);
        assert_eq!(other[4 * (59 * c.w + 5)..].len(), c.px[4 * (59 * c.w + 5)..].len());
        assert!(w.paragraph(&mut c, (0, 0), 100, Face::Body, 20, 26, [255; 3], "um texto que precisa de duas linhas") >= 52);
    }

    #[test]
    fn a_slab_leans_at_its_right() {
        let mut c = Canvas::new(40, 20);
        c.slab((0, 0), (40, 20), 10, [255; 3], 1.0);
        let alpha = |x: usize, y: usize| c.px[(y * 40 + x) * 4 + 3];
        assert_eq!((alpha(38, 0), alpha(38, 19), alpha(0, 19), alpha(29, 19)), (255, 0, 255, 255));
    }

    #[test]
    fn a_slanted_panel_is_smooth_at_its_edges() {
        let mut c = Canvas::new(40, 40);
        c.slanted((0, 40), (10.0, 0.0), (40.0, 30.0), [255; 3], 1.0);
        assert_eq!(c.px[(2 * 40 + 39) * 4 + 3], 255);
        assert!((100..255).contains(&c.px[39 * 4 + 3]));
        assert_eq!(c.px[(39 * 40 + 39) * 4 + 3], 0);
        assert!(c.px[(25 * 40 + 20) * 4 + 3] == 255);
    }
}
