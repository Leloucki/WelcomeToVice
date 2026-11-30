//! Halves through a table (`HostShader::half_views`, `lower::halves`): which
//! places a program names, and on the host GPU that a buffer of 16-bit
//! unsigned channels keeps every 16-bit pattern a d16 store and load move.

use super::host::{Dispatch, Host, Root, View};
use super::{HostShader, lower, validator};
use crate::native::{
    ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource,
};
use crate::{io, ir, resource, structure};

const S_ENDPGM: u32 = 0xBF81_0000;

/// SOP1 `s_mov_b32 sdst, src0`.
const fn s_mov_b32(sdst: u8, src0: u8) -> u32 {
    0xBE80_0000 | (sdst as u32) << 16 | 0x03 << 8 | src0 as u32
}

/// SMEM `s_load_dwordx4 s[dst:dst+3], s[base:base+1], byte_off` (soffset null).
const fn s_load_dwordx4(dst: u8, base: u8, byte_off: u32) -> [u32; 2] {
    [
        0x3D << 26 | 0x02 << 18 | (dst as u32) << 6 | (base as u32 >> 1),
        125 << 25 | (byte_off & 0x1F_FFFF),
    ]
}

/// VOP1 `op vdst, src0` (`src0`: 0..105 = SGPR, 256..511 = VGPR).
const fn vop1(op: u16, vdst: u8, src0: u16) -> u32 {
    0x7E00_0000 | (vdst as u32) << 17 | (op as u32) << 9 | (src0 as u32 & 0x1FF)
}

/// MUBUF `op vdata, vaddr, s[srsrc:srsrc+3], 0` with `idxen` (an opcode
/// of eight bits: its top bit is bit 25).
const fn mubuf_idx(op: u8, vdata: u8, vaddr: u8, srsrc: u8) -> [u32; 2] {
    [
        0x38 << 26 | ((op as u32 >> 7) & 1) << 25 | (op as u32 & 0x7F) << 18 | 1 << 13,
        0x80 << 24 | ((srsrc as u32 >> 2) & 0x1F) << 16 | (vdata as u32) << 8 | vaddr as u32,
    ]
}

/// MUBUF `buffer_store_dword vdata, off, s[srsrc:srsrc+3], 0`.
const fn buffer_store_dword(vdata: u8, srsrc: u8) -> [u32; 2] {
    [0x38 << 26 | 0x1C << 18, 0x80 << 24 | ((srsrc as u32 >> 2) & 0x1F) << 16 | (vdata as u32) << 8]
}

const LOAD_FORMAT_X: u8 = 0x00;
const LOAD_D16_X: u8 = 0x80;
const LOAD_D16_XYZW: u8 = 0x83;
const STORE_D16_XYZW: u8 = 0x87;
const V_MOV_B32: u16 = 0x001;
const V_CVT_F32_F16: u16 = 0x00B;

const fn vgpr(n: u8) -> u16 {
    256 + n as u16
}

/// A 1-thread compute program: root constants in `s0..s3` (copied to
/// `v1..v4`), a table in `s4` whose descriptor 0 is a raw buffer (the
/// result: `v0` at dword 0) and descriptor 1 a typed buffer (loaded into
/// `s[12:15]`). `body` runs between.
fn lowered(body: &[u32]) -> (lower::Lowered, HostShader) {
    let mut words = vec![s_mov_b32(5, 0x80)];
    words.extend(s_load_dwordx4(8, 4, 0));
    words.extend(s_load_dwordx4(12, 4, 0x20));
    for i in 0..4u8 {
        words.push(vop1(V_MOV_B32, i + 1, u16::from(i)));
    }
    words.extend_from_slice(body);
    words.extend(buffer_store_dword(0, 8));
    words.push(S_ENDPGM);
    let code: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let uav = |table_offset_dwords, lower_bound| UsedResource {
        kind: ResourceType::Uav,
        root: RootType::Table,
        table_offset_dwords,
        lower_bound,
        stride: 0,
        dwords: 4,
        user_data: 4,
        slot: 1,
    };
    let native = NativeProgram {
        stage: HwStage::Cs,
        wave64: false,
        vgprs: 8,
        layout: vec![
            RootParam {
                root: RootType::Constants,
                table_offset_dwords: 0,
                sgprs: 4,
                base_register: 0,
                user_data: 0,
                slot: 0,
            },
            RootParam {
                root: RootType::Table,
                table_offset_dwords: 0,
                sgprs: 1,
                base_register: 0,
                user_data: 4,
                slot: 1,
            },
        ],
        used: vec![uav(0, 0), uav(8, 1)],
        io: StageIo::Cs(ComputeIo {
            rsrc2: 5 << 1, // 5 user SGPRs: s0..s4
            threads: [1, 1, 1],
        }),
        code,
    };
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
    let io = io::raise(&p, &native).expect("io::raise");
    let l = lower::lower(&lower::Parts {
        native: &native,
        p: &p,
        st: &st,
        io: &io,
        res: &res,
        inputs: Vec::new(),
        outputs: Vec::new(),
        prims: Vec::new(),
        mesh_stride: 0,
    })
    .expect("lower");
    let shader = HostShader {
        stage: HwStage::Cs,
        dxil: l.dxil.clone(),
        user_data: l.user_data.clone(),
        samplers: l.samplers.clone(),
        static_samplers: Vec::new(),
        root_cbvs: l.root_cbvs.clone(),
        root_srvs: l.root_srvs.clone(),
        root_uavs: l.root_uavs.clone(),
        root_indexed_views: res.root_indexed_views.clone(),
        half_views: l.half_views.clone(),
    };
    if let Ok(mut v) = validator::Validator::load(validator::Validator::default_path().as_deref()) {
        v.validate(&mut shader.dxil.clone()).expect("DXIL validation failed");
    }
    (l, shader)
}

/// Descriptor 1 of the table in root parameter 1: dword 8.
const PLACE: (u8, u32) = (1, 8);

#[test]
fn a_d16_load_through_a_table_names_its_place() {
    let mut body = mubuf_idx(LOAD_D16_X, 5, 1, 12).to_vec();
    body.push(vop1(V_CVT_F32_F16, 0, vgpr(5)));
    let (l, _) = lowered(&body);
    assert_eq!(l.half_views, [PLACE]);
}

#[test]
fn a_format_load_read_only_as_a_half_names_its_place() {
    // The head program's read of the network's output.
    let mut body = mubuf_idx(LOAD_FORMAT_X, 5, 1, 12).to_vec();
    body.push(vop1(V_CVT_F32_F16, 0, vgpr(5)));
    let (l, _) = lowered(&body);
    assert_eq!(l.half_views, [PLACE]);
}

#[test]
fn a_format_load_read_as_a_number_names_nothing() {
    let mut body = mubuf_idx(LOAD_FORMAT_X, 0, 1, 12).to_vec();
    body.push(vop1(V_MOV_B32, 6, vgpr(0)));
    let (l, _) = lowered(&body);
    assert!(l.half_views.is_empty(), "{:?}", l.half_views);
}

#[test]
fn a_place_also_read_as_numbers_names_nothing_even_for_d16() {
    // A d16 load beside a whole float load of the same view: the float read
    // would see the unsigned twin, so both keep the float path.
    let mut body = mubuf_idx(LOAD_D16_X, 5, 1, 12).to_vec();
    body.extend(mubuf_idx(LOAD_FORMAT_X, 6, 1, 12));
    body.push(vop1(V_CVT_F32_F16, 0, vgpr(5)));
    body.push(vop1(V_MOV_B32, 7, vgpr(6)));
    let (l, _) = lowered(&body);
    assert!(l.half_views.is_empty(), "{:?}", l.half_views);
}

/// Runs `shader` once with `inputs` in `s0..s3`, the result buffer at heap
/// index 0 and an `R16G16B16A16_UINT` buffer of four elements at index 1;
/// returns `v0` as stored.
fn run(shader: &HostShader, inputs: [u32; 4]) -> Option<u32> {
    let _one = super::valu_tests::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let host = match Host::new(false) {
        Ok(host) => host,
        Err(e) => {
            eprintln!("no SM 6.6 hardware device ({e}); skipped");
            return None;
        }
    };
    let (root, pso) = host.compute_pipeline(shader).expect("compute_pipeline");
    let mut ud = vec![0u32; shader.user_data_dwords().max(1) as usize];
    for u in &shader.user_data {
        ud[u.index as usize] = match (u.root, u.slot) {
            (RootType::Constants, 0) => inputs[u.dword as usize],
            (RootType::Table, 1) => 0,
            other => panic!("unexpected user data {other:?}"),
        };
    }
    let out = host
        .dispatch(
            &root,
            &pso,
            &Dispatch {
                roots: vec![(0, Root::Constants(ud))],
                views: &[View::RawUav(1), View::HalfUintUav(4)],
                samplers: &[],
                groups: [1, 1, 1],
            },
        )
        .expect("dispatch");
    Some(out[0][0])
}

#[test]
fn halves_through_an_unsigned_view_keep_every_bit_pattern() {
    // v[2:3] (s1, s2) stored as four halves at element v1 (s0 = 0), then
    // read back: one half, and the second pair of four.
    let mut one = mubuf_idx(STORE_D16_XYZW, 2, 1, 12).to_vec();
    one.extend(mubuf_idx(LOAD_D16_X, 0, 1, 12));
    let mut pair = mubuf_idx(STORE_D16_XYZW, 2, 1, 12).to_vec();
    pair.extend(mubuf_idx(LOAD_D16_XYZW, 5, 1, 12));
    pair.push(vop1(V_MOV_B32, 0, vgpr(6)));
    let (l, one) = lowered(&one);
    assert_eq!(l.half_views, [PLACE]);
    let (_, pair) = lowered(&pair);
    // A NaN with a payload, a denormal, -0, 1.0 and the largest finite:
    // patterns a trip through 32-bit floats does not keep, or a float view
    // read as integers would give 0 for.
    for (lo, hi) in [(0x7E01u32, 0x0001u32), (0x8000, 0x3C00), (0x7BFF, 0xFC00)] {
        let stored = [0, hi << 16 | lo, lo << 16 | hi, 0];
        if let Some(got) = run(&one, stored) {
            assert_eq!(got, lo, "d16_x of {lo:#06x}: {got:#010x}");
        }
        if let Some(got) = run(&pair, stored) {
            assert_eq!(got, lo << 16 | hi, "second pair of d16_xyzw: {got:#010x}");
        }
    }
}
