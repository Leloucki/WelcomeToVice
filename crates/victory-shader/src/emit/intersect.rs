//! The console's ray-tracing node test, `image_bvh_intersect_ray` and
//! `image_bvh64_intersect_ray`, as inline DXIL: the host has no instruction
//! that tests one ray against one node of the title's own structures.
//!
//! [`crate::bvh`] says what the instruction computes and is the reference:
//! the code made here does the same float operations in the same order
//! (DXIL float operations carry no fast-math flags, so the host may not
//! reorder or fuse them), and the tests in `intersect_tests.rs` run it on
//! the card against the reference.
//!
//! The title's nodes are in title memory, named by address: they are read
//! through the host's copies of title memory ([`Lower::memory`]), one look
//! in its directory per node (two for a 128-byte box node).
//!
//! Shape of the code, under the instruction's lane guard:
//!
//! ```text
//! kind = pointer & 7
//! box (4, 5):  4 child pointers; 24 box floats (kind 5) or 24 halves widened (kind 4);
//!              four slab tests; the sorting network
//! triangle (0-3): the id dword, three vertices at the bytes it names; the watertight test
//! other (6, 7): a triangle miss
//! ```
//!
//! Each lane reads only the dwords its node's kind needs: 28 for a 32-bit
//! box node, 16 for a 16-bit one, 10 for a triangle.
//!
//! # With the host's own ray tracing (`VICTORY_RT_CORES=1`)
//!
//! The title's programs stay as they are; the test of a box node answers
//! with the way the host's ray query found ([`Lower::bvh_cores`]). A walk as
//! the title's loops make it (the host's scene is the title's top-level
//! structure made again for the card, `victory-gpu`'s `rt.rs`):
//!
//! ```text
//! the top level's root (the address its header's dword 12 names):
//!     the query begins with this ray and goes on to its first candidate.
//!     children: the candidate's instance (kind 6), and CONTINUE: go on from here
//!     (none: nothing is hit)
//! CONTINUE (pointer 5: the header itself, which is no node):
//!     the ray got shorter since: the loop took the candidate, which is committed;
//!     the query goes on. children: as above
//! any other box node (the bottom level's root): one child, the candidate's leaf
//! a triangle: the candidate's distance and barycentrics, a miss for the other triangle of the leaf
//! ```
//!
//! What a candidate is worth (the instance's mask, the side, transparency)
//! the title's loop decides itself, as ever: every triangle is a candidate.

use super::super::bitcode::Tag;
use super::super::shader::{MEMORY_PAGES, MEMORY_READ_ONLY, SLOT_MEMORY, USER_MEMORY_BASE, USER_VIEW_ADDRESS, USER_VIEW_SCENE};
use super::{Attr, Bin, Cast, Fields, Inst, Lower, Operand, Reg, Term, V, Why, flags, pred};
use crate::bvh;
use crate::native::RootType;
use crate::resource::BvhNodes;

#[cfg(test)]
thread_local! {
    /// The tests' stand-in for title memory ([`Lower::bvh_memory`]): a
    /// heap slot holding a raw buffer, and the title address of its first
    /// byte. (The card tests have no host to keep copies of title memory
    /// and their directory.)
    pub(in crate::emit) static TEST_MEMORY: std::cell::Cell<Option<(u32, u64)>> =
        const { std::cell::Cell::new(None) };
}

/// Where the instruction's node is.
#[derive(Clone, Copy)]
enum NodeAt {
    /// At this byte of a raw buffer of the host.
    Buffer { handle: V, byte: V },
    /// In title memory: the raw view of the host copy holding the node's
    /// first 64 bytes and the node's byte in it ([`Lower::bvh_memory`]),
    /// the node's address, for the second half of a 128-byte node, and
    /// whether there is a copy.
    Memory { handle: V, byte: V, low: V, high: V, mapped: V },
}

/// What a program asks of the host's own ray tracing: its one ray query,
/// and the scenes it may walk.
#[derive(Default)]
pub(super) struct Rays {
    query: Option<V>,
    scenes: Vec<Scene>,
}

/// A structure of the title's that a program is given by a view (at `dword`
/// of the table of root parameter `slot`), and the host's scene of it.
#[derive(Clone, Copy)]
struct Scene {
    slot: u8,
    dword: u32,
    /// The structure's title address and its root node's (low, high).
    base: (V, V),
    root: (V, V),
    /// The scene's view heap slot, and whether there is one.
    view: V,
    there: V,
}

/// More scenes than this: the program's tests are emulated.
const SCENES: usize = 6;

/// The pointer that stands for the rest of a walk: kind 5 (a box node) at
/// the start of the top-level structure, where its header is.
const CONTINUE: u32 = 5;

/// The ray operands, as floats.
struct Ray {
    extent: V,
    origin: [V; 3],
    direction: [V; 3],
    inverse: [V; 3],
}

impl<'a> Lower<'a> {
    /// `image_bvh_intersect_ray` and `image_bvh64_intersect_ray`.
    pub(super) fn bvh(&mut self, inst: &Inst, b: usize, i: usize) -> Result<(), Why> {
        let Fields::Image {
            data,
            addr,
            rsrc,
            dmask,
            a16,
            d16,
            tfe,
            lwe,
            ..
        } = &inst.fields
        else {
            unreachable!()
        };
        if *a16 || *d16 || *tfe || *lwe || *dmask != 0xf {
            return Err("a ray-tracing node test with 16-bit operands or a partial result");
        }
        let wide = inst.name() == "image_bvh64_intersect_ray";
        // Operand VGPRs in order: the node pointer (two dwords in the
        // 64-bit form), the ray's extent, origin, direction and inverse
        // direction.
        let mut regs = Vec::new();
        for a in addr {
            if let Operand::Vector { reg, dwords } = *a {
                regs.extend((0..dwords).map(|k| reg + k));
            }
        }
        if regs.len() != if wide { 12 } else { 11 } {
            return Err("a ray-tracing node test's operands");
        }
        let Operand::Vector { reg: dst, .. } = *data else {
            return Err("a ray-tracing node test's result");
        };
        let site = (b, i);
        let nodes = self
            .x
            .res
            .bvh
            .iter()
            .find(|n| n.0 == site)
            .map(|n| n.1)
            .ok_or("an untracked ray-tracing structure")?;
        let (sort, barycentrics) = match nodes {
            BvhNodes::Resource => (true, true),
            BvhNodes::Memory { word1, word3 } => (
                word1 & bvh::BOX_SORT != 0,
                word3 & bvh::RETURN_BARYCENTRICS != 0,
            ),
        };
        if !barycentrics {
            // Mode 0 returns a triangle id and a hit status in the last two
            // dwords; no program of the title asks for it.
            return Err("a ray-tracing structure that returns triangle ids");
        }
        let guard = self.guard(b, i)?;
        let mut x = Vec::with_capacity(regs.len());
        for &r in &regs {
            let v = inst.read(Reg::V(r)).ok_or("an unread operand")?;
            x.push(self.i32_of(v)?);
        }
        let pointer = x[0];
        let pointer_high = wide.then(|| x[1]);
        let f: Vec<V> = x[1 + usize::from(wide)..]
            .iter()
            .map(|&v| self.as_float(v))
            .collect();
        let ray = Ray {
            extent: f[0],
            origin: [f[1], f[2], f[3]],
            direction: [f[4], f[5], f[6]],
            inverse: [f[7], f[8], f[9]],
        };
        let c = self.cur;
        let at = match nodes {
            BvhNodes::Resource => {
                let src = self
                    .descriptors
                    .get(&(site, false))
                    .copied()
                    .ok_or("an untracked ray-tracing structure")?;
                let handle = self.handle(site, src, false, (11, 0))?;
                // (pointer >> 3) << 6 from the buffer's start.
                let (kind_bits, k3) = (self.s.m.i32(!7), self.s.m.i32(3));
                let byte = self.s.m.bin(c, Bin::And, pointer, kind_bits);
                let byte = self.s.m.bin(c, Bin::Shl, byte, k3);
                NodeAt::Buffer { handle, byte }
            }
            BvhNodes::Memory { .. } => {
                let Operand::Scalar { code, .. } = *rsrc else {
                    return Err("a ray-tracing structure descriptor not in SGPRs");
                };
                let mut words = [pointer; 2];
                for (k, w) in words.iter_mut().enumerate() {
                    let v = inst
                        .read(Reg::S(code + k as u8))
                        .ok_or("an unread operand")?;
                    *w = self.i32_of(v)?;
                }
                let (low, high) = self.bvh_address(words[0], words[1], pointer, pointer_high);
                if crate::emit::rt_cores() && self.scenes() {
                    let mask = self.instance_mask(inst.machine.offset);
                    let results = self.bvh_cores(pointer, (low, high), &ray, mask, guard);
                    for (k, &r) in results.iter().enumerate() {
                        self.write(inst, Reg::V(dst + k as u8), r, guard);
                    }
                    return Ok(());
                }
                // One look for the node's copy, before the branches: a
                // node is 64 bytes on 64, so its first half lies in one
                // 64 KiB page whatever its kind.
                let (handle, byte, mapped) = self.bvh_memory(low, high, guard);
                NodeAt::Memory {
                    handle,
                    byte,
                    low,
                    high,
                    mapped,
                }
            }
        };
        let zero = self.s.m.i32(0);
        let gate = self.begin_guarded(guard);
        let head = self.cur;
        let (k4, k6, k7) = (self.s.m.i32(4), self.s.m.i32(6), self.s.m.i32(7));
        let kind = self.s.m.bin(head, Bin::And, pointer, k7);
        let pair = self.s.m.bin(head, Bin::And, pointer, k6);
        let is_box = self.s.m.cmp(head, pred::EQ, pair, k4);
        let is_triangle = self.s.m.cmp(head, pred::IULT, kind, k4);
        let (box_block, leaf_block) = (self.s.m.new_block(), self.s.m.new_block());
        let (triangle_block, join) = (self.s.m.new_block(), self.s.m.new_block());
        self.s
            .m
            .terminate(head, Term::CondBr(is_box, box_block, leaf_block));
        self.s
            .m
            .terminate(leaf_block, Term::CondBr(is_triangle, triangle_block, join));
        self.cur = box_block;
        let boxes = self.bvh_boxes(at, kind, &ray, sort);
        let box_end = self.cur;
        self.s.m.terminate(box_end, Term::Br(join));
        self.cur = triangle_block;
        let triangle = self.bvh_triangle(at, kind, &ray);
        let triangle_end = self.cur;
        self.s.m.terminate(triangle_end, Term::Br(join));
        self.cur = join;
        // Kinds 6 and 7 (an instance, a procedural primitive): not known
        // what the console returns; the title's programs do not read it.
        let other = bvh::MISS.map(|f| self.s.m.i32(f.to_bits()));
        let i32t = self.s.t.i32;
        let mut results = Vec::with_capacity(4);
        for k in 0..4 {
            let phi = self.s.m.phi(join, i32t);
            self.s.m.set_phi(
                phi,
                vec![
                    (boxes[k], box_end),
                    (triangle[k], triangle_end),
                    (other[k], leaf_block),
                ],
            );
            results.push((phi, zero));
        }
        let results = self.end_guarded(gate, &results);
        for (k, &r) in results.iter().enumerate() {
            self.write(inst, Reg::V(dst + k as u8), r, guard);
        }
        Ok(())
    }

    /// The scenes of the structures the program has been given so far
    /// (every structure a walk begins in is one of those whose address was
    /// read before it); false when there are none, or too many.
    fn scenes(&mut self) -> bool {
        let views: Vec<(u8, u32)> = self
            .user_reads
            .values()
            .filter(|u| u.root == RootType::Other(USER_VIEW_ADDRESS))
            .map(|u| (u.slot, u.dword))
            .collect();
        if views.is_empty() || views.len() > SCENES {
            return false;
        }
        for (slot, dword) in views {
            if !self.rays.scenes.iter().any(|s| (s.slot, s.dword) == (slot, dword)) {
                let scene = self.scene(slot, dword);
                self.rays.scenes.push(scene);
            }
        }
        true
    }

    /// The scene of the structure the view at `dword` of root parameter
    /// `slot` names; its root's address is read in the entry block.
    fn scene(&mut self, slot: u8, dword: u32) -> Scene {
        let low = self.host_word(RootType::Other(USER_VIEW_ADDRESS), slot, dword);
        let high = self.host_word(RootType::Other(USER_VIEW_ADDRESS + 1), slot, dword);
        let view = self.host_word(RootType::Other(USER_VIEW_SCENE), slot, dword);
        let heap = self.host_word(RootType::Other(USER_MEMORY_BASE), 0, 0);
        let at = std::mem::replace(&mut self.cur, self.s.entry);
        let c = self.cur;
        let (i32t, res) = (self.s.t.i32, self.s.t.res_ret);
        // As the title's code takes it: 40 bits, on 256 bytes.
        let (k_low, k_high) = (self.s.m.i32(0xffff_ff00), self.s.m.i32(0xff));
        let low = self.s.m.bin(c, Bin::And, low, k_low);
        let high = self.s.m.bin(c, Bin::And, high, k_high);
        let none = self.s.m.i32(u32::MAX);
        let there = self.s.m.cmp(c, pred::NE, view, none);
        // The header's dword 12 ([`Lower::memory`] without the fault note:
        // the program reads that dword itself, too).
        let k16 = self.s.m.i32(16);
        let page = self.s.m.bin(c, Bin::LShr, low, k16);
        let top = self.s.m.bin(c, Bin::Shl, high, k16);
        let page = self.s.m.bin(c, Bin::Or, page, top);
        let last = self.s.m.i32(MEMORY_PAGES - 1);
        let page = self.s.op(c, "binary.i32", Attr::ReadNone, i32t, 40, &[page, last]);
        self.s.m.tag(page, Tag::Clamp);
        let k3 = self.s.m.i32(3);
        let byte = self.s.m.bin(c, Bin::Shl, page, k3);
        let directory = self.s.root_srv_handle(SLOT_MEMORY);
        let (iu, two, one, align) =
            (self.s.m.undef(i32t), self.s.m.i8(3), self.s.m.i8(1), self.s.m.i32(4));
        let entry = self.s.op(
            c,
            "rawBufferLoad.f32",
            Attr::ReadOnly,
            res,
            139,
            &[directory, byte, iu, two, align],
        );
        let (copy, start) = (self.s.m.extract(c, entry, 0), self.s.m.extract(c, entry, 1));
        let (copy, start) = (self.as_int(copy), self.as_int(start));
        let numbers = self.s.m.i32(!MEMORY_READ_ONLY);
        let copy = self.s.m.bin(c, Bin::And, copy, numbers);
        let from = self.s.m.bin(c, Bin::Add, heap, copy);
        let handle = self.s.heap_handle(c, from, false, false, (11 | 0x1000, 0));
        let k64k = self.s.m.i32(0xffff);
        let within = self.s.m.bin(c, Bin::And, low, k64k);
        let byte = self.s.m.bin(c, Bin::Add, start, within);
        let k48 = self.s.m.i32(48);
        let byte = self.s.m.bin(c, Bin::Add, byte, k48);
        let word = self.s.op(
            c,
            "rawBufferLoad.f32",
            Attr::ReadOnly,
            res,
            139,
            &[handle, byte, iu, one, align],
        );
        let word = self.s.m.extract(c, word, 0);
        let word = self.as_int(word);
        // (pointer >> 3) << 6 past the base.
        let bits = self.s.m.i32(0x1fff_fff8);
        let offset = self.s.m.bin(c, Bin::And, word, bits);
        let offset = self.s.m.bin(c, Bin::Shl, offset, k3);
        let root = self.s.m.bin(c, Bin::Add, low, offset);
        let wrapped = self.s.m.cmp(c, pred::IULT, root, low);
        let carry = self.s.m.cast(c, Cast::ZExt, wrapped, i32t);
        let root_high = self.s.m.bin(c, Bin::Add, high, carry);
        self.cur = at;
        Scene {
            slot,
            dword,
            base: (low, high),
            root: (root, root_high),
            view,
            there,
        }
    }

    /// The program's ray query, made in the entry block.
    fn ray_query(&mut self) -> V {
        if let Some(q) = self.rays.query {
            return q;
        }
        let (entry, i32t) = (self.s.entry, self.s.t.i32);
        let no_flags = self.s.m.i32(0);
        let q = self.s.op(entry, "allocateRayQuery", Attr::NoUnwind, i32t, 178, &[no_flags]);
        self.s.flags |= flags::RAYTRACING_1_1;
        self.rays.query = Some(q);
        q
    }

    /// The instances the loop around the node test at `offset` takes, as a
    /// mask: what the code after it looks for in the first of the four
    /// dwords it loads from byte 48 of an instance (its id and mask), where
    /// that is a number in the code; else all of them (the loop refuses the
    /// rest itself).
    fn instance_mask(&self, offset: usize) -> u32 {
        let mut after: Vec<&Inst> = self
            .x
            .p
            .blocks
            .iter()
            .flat_map(|b| &b.insts)
            .filter(|i| (offset + 1..offset + 0x400).contains(&i.machine.offset))
            .collect();
        after.sort_by_key(|i| i.machine.offset);
        let mut word = None;
        for i in after {
            let Some(reg) = word else {
                if i.name() == "global_load_dwordx4"
                    && let Fields::Flat {
                        dst: Some(Operand::Vector { reg, .. }),
                        ..
                    } = &i.fields
                {
                    word = Some(*reg);
                }
                continue;
            };
            let Fields::Valu(v) = &i.fields else { continue };
            if !v
                .src
                .iter()
                .any(|s| matches!(s, Operand::Vector { reg: r, .. } if *r == reg))
            {
                continue;
            }
            let number = v.src.iter().find_map(|s| match *s {
                Operand::Literal(n) => Some(n),
                Operand::Const(code @ 128..=192) => Some(u32::from(code) - 128),
                _ => None,
            });
            return match (i.name(), number) {
                ("v_and_b32", Some(n)) if n != 0 && n & 0x00ff_ffff == 0 => n >> 24,
                ("v_lshrrev_b32", Some(n @ 24..=31)) => 1 << (n - 24),
                _ => 0xff,
            };
        }
        0xff
    }

    /// The node test asked of the host's own ray tracing (the module's
    /// comment): the four result dwords.
    fn bvh_cores(
        &mut self,
        pointer: V,
        (low, high): (V, V),
        ray: &Ray,
        mask: u32,
        guard: Option<V>,
    ) -> Vec<V> {
        let query = self.ray_query();
        let scenes = self.rays.scenes.clone();
        let (i32t, f32t, i1t, void) = (self.s.t.i32, self.s.t.f32, self.s.t.i1, self.s.t.void);
        let zero = self.s.m.i32(0);
        let gate = self.begin_guarded(guard);
        let head = self.cur;
        let k = |l: &mut Self, v: u32| l.s.m.i32(v);
        let (k1, k3, k4, k6, k7) = (k(self, 1), k(self, 3), k(self, 4), k(self, 6), k(self, 7));
        let none = k(self, bvh::NONE);
        let kind = self.s.m.bin(head, Bin::And, pointer, k7);
        let pair = self.s.m.bin(head, Bin::And, pointer, k6);
        let is_box = self.s.m.cmp(head, pred::EQ, pair, k4);
        let is_triangle = self.s.m.cmp(head, pred::IULT, kind, k4);
        let [boxes, leaf, triangle, root, begin, later, resume, commit, advance, found, inside, join]: [usize; 12] =
            std::array::from_fn(|_| self.s.m.new_block());
        self.s.m.terminate(head, Term::CondBr(is_box, boxes, leaf));
        self.s.m.terminate(leaf, Term::CondBr(is_triangle, triangle, join));

        // Which box: the root of a scene, the rest of a walk, or a box
        // inside an instance.
        let off = self.s.m.bool(false);
        let (mut at_root, mut at_base, mut there, mut view) = (off, off, off, none);
        for s in &scenes {
            let same = |l: &mut Self, (a, b): (V, V)| {
                let x = l.s.m.cmp(boxes, pred::EQ, low, a);
                let y = l.s.m.cmp(boxes, pred::EQ, high, b);
                l.s.m.bin(boxes, Bin::And, x, y)
            };
            let here = same(self, s.root);
            let base = same(self, s.base);
            view = self.s.m.select(boxes, here, s.view, view);
            there = self.s.m.select(boxes, here, s.there, there);
            at_root = self.s.m.bin(boxes, Bin::Or, at_root, here);
            at_base = self.s.m.bin(boxes, Bin::Or, at_base, base);
        }
        self.s.m.terminate(boxes, Term::CondBr(at_root, root, later));
        self.s.m.terminate(root, Term::CondBr(there, begin, join));
        self.s.m.terminate(later, Term::CondBr(at_base, resume, inside));

        // A walk begins. All triangles are candidates; no procedural
        // primitives.
        self.cur = begin;
        let scene = self.s.heap_handle(begin, view, false, true, (16, 0));
        let (ray_flags, taken) = (k(self, 0x202), k(self, mask));
        let fzero = self.s.m.f32(0);
        let most = self.binary(35, ray.extent, fzero);
        let [ox, oy, oz] = ray.origin;
        let [dx, dy, dz] = ray.direction;
        self.s.op(
            begin,
            "rayQuery_TraceRayInline",
            Attr::NoUnwind,
            void,
            179,
            &[query, scene, ray_flags, taken, ox, oy, oz, fzero, dx, dy, dz, most],
        );
        self.s.m.terminate(begin, Term::Br(advance));

        // It goes on: the ray is as short as the candidate was far when the
        // loop took it.
        let t = self.s.op(resume, "rayQuery_StateScalar.f32", Attr::NoUnwind, f32t, 199, &[query]);
        let took = self.s.m.cmp(resume, pred::OLE, ray.extent, t);
        self.s.m.terminate(resume, Term::CondBr(took, commit, advance));
        self.s.op(
            commit,
            "rayQuery_CommitNonOpaqueTriangleHit",
            Attr::NoUnwind,
            void,
            182,
            &[query],
        );
        self.s.m.terminate(commit, Term::Br(advance));

        let more = self.s.op(advance, "rayQuery_Proceed.i1", Attr::NoUnwind, i1t, 180, &[query]);
        self.s.m.terminate(advance, Term::CondBr(more, found, join));
        // The instance's own id is its node's place in the title's structure.
        let id = self.s.op(found, "rayQuery_StateScalar.i32", Attr::NoUnwind, i32t, 202, &[query]);
        let instance = self.s.m.bin(found, Bin::Shl, id, k3);
        let instance = self.s.m.bin(found, Bin::Or, instance, k6);
        let rest = k(self, CONTINUE);
        self.s.m.terminate(found, Term::Br(join));

        // The leaf: two triangles each, from the leaves' place on, which the
        // host keeps in the instance.
        let place = |l: &mut Self, c: usize| {
            let triangle = l.s.op(c, "rayQuery_StateScalar.i32", Attr::NoUnwind, i32t, 204, &[query]);
            let which = l.s.m.bin(c, Bin::And, triangle, k1);
            (triangle, which)
        };
        let (number, which) = place(self, inside);
        let first = self.s.op(inside, "rayQuery_StateScalar.i32", Attr::NoUnwind, i32t, 214, &[query]);
        let half = self.s.m.bin(inside, Bin::LShr, number, k1);
        let node = self.s.m.bin(inside, Bin::Add, first, half);
        let node = self.s.m.bin(inside, Bin::Shl, node, k3);
        let way = self.s.m.bin(inside, Bin::Or, node, which);
        self.s.m.terminate(inside, Term::Br(join));

        // The triangle: what the query says of the candidate. (The loop
        // looks at the leaf's other triangle too.)
        let c = triangle;
        self.cur = c;
        let (_, which) = place(self, c);
        let same = self.s.m.cmp(c, pred::EQ, which, kind);
        let t = self.s.op(c, "rayQuery_StateScalar.f32", Attr::NoUnwind, f32t, 199, &[query]);
        let (i8_0, i8_1) = (self.s.m.i8(0), self.s.m.i8(1));
        let u = self.s.op(c, "rayQuery_StateVector.f32", Attr::NoUnwind, f32t, 193, &[query, i8_0]);
        let v = self.s.op(c, "rayQuery_StateVector.f32", Attr::NoUnwind, f32t, 193, &[query, i8_1]);
        let front = self.s.op(c, "rayQuery_StateScalar.i1", Attr::NoUnwind, i1t, 191, &[query]);
        let (plus, minus) = (self.s.m.f32(1f32.to_bits()), self.s.m.f32((-1f32).to_bits()));
        let det = self.s.m.select(c, front, plus, minus);
        let numerators = [t, u, v].map(|x| self.s.m.bin(c, Bin::Mul, x, det));
        let out = [numerators[0], det, numerators[1], numerators[2]];
        let hit: Vec<V> = (0..4)
            .map(|n| {
                let miss = self.s.m.f32(bvh::MISS[n].to_bits());
                let f = self.s.m.select(c, same, out[n], miss);
                self.as_int(f)
            })
            .collect();
        self.s.m.terminate(c, Term::Br(join));

        self.cur = join;
        let other = bvh::MISS.map(|f| self.s.m.i32(f.to_bits()));
        let mut results = Vec::with_capacity(4);
        for n in 0..4 {
            let phi = self.s.m.phi(join, i32t);
            let child = match n {
                0 => instance,
                1 => rest,
                _ => none,
            };
            let only = if n == 0 { way } else { none };
            self.s.m.set_phi(
                phi,
                vec![
                    (none, root),
                    (none, advance),
                    (child, found),
                    (only, inside),
                    (hit[n], triangle),
                    (other[n], leaf),
                ],
            );
            results.push((phi, zero));
        }
        self.end_guarded(gate, &results)
    }

    /// Title memory at `low`/`high` for a node's bytes: the raw view of the
    /// host copy holding the address and the byte in that view
    /// ([`Lower::memory`]: a page the host has no copy of reads zeros and
    /// is left for the host to fetch, for lanes that run).
    fn bvh_memory(&mut self, low: V, high: V, guard: Option<V>) -> (V, V, V) {
        #[cfg(test)]
        if let Some((slot, base)) = TEST_MEMORY.get() {
            // The buffer at heap slot `slot` holds the bytes from title
            // address `base` on; any other address reads past its end,
            // which is zeros.
            let c = self.cur;
            let slot = self.s.m.i32(slot);
            let handle = self.s.heap_handle(c, slot, false, false, (11, 0));
            let (base_low, base_high) =
                (self.s.m.i32(base as u32), self.s.m.i32((base >> 32) as u32));
            let at = self.s.m.bin(c, Bin::Sub, low, base_low);
            let in_low = self.s.m.cmp(c, pred::IUGE, low, base_low);
            let in_high = self.s.m.cmp(c, pred::EQ, high, base_high);
            let inside = self.s.m.bin(c, Bin::And, in_low, in_high);
            let outside = self.s.m.i32(0xffff_ff00);
            let at = self.s.m.select(c, inside, at, outside);
            return (handle, at, inside);
        }
        let (handle, byte) = self.memory(low, high, guard, false);
        let mapped = self.page_there.expect("memory says");
        (handle, byte, mapped)
    }

    /// The second 64 bytes of a 128-byte node: in a page, and in a copy, of
    /// their own maybe. Goes on in another block.
    fn bvh_second_half(&mut self, at: NodeAt) -> NodeAt {
        match at {
            NodeAt::Buffer { handle, byte } => {
                let size = self.s.m.i32(64);
                let byte = self.s.m.bin(self.cur, Bin::Add, byte, size);
                NodeAt::Buffer { handle, byte }
            }
            NodeAt::Memory { low, high, .. } => {
                let (low, high) = self.address_plus(low, high, 64);
                // Every lane in this block runs the instruction.
                let (handle, byte, mapped) = self.bvh_memory(low, high, None);
                NodeAt::Memory {
                    handle,
                    byte,
                    low,
                    high,
                    mapped,
                }
            }
        }
    }

    /// `count` dwords of 64 bytes of a node from their byte `base` + `offset`
    /// (`base` computed, `offset` fixed), read four at a time.
    fn bvh_node_words(&mut self, at: NodeAt, base: Option<V>, offset: u32, count: u32) -> Vec<V> {
        let (undef, align) = (self.s.m.undef(self.s.t.i32), self.s.m.i32(4));
        let (handle, start_byte) = match at {
            NodeAt::Buffer { handle, byte } | NodeAt::Memory { handle, byte, .. } => (handle, byte),
        };
        let mut out = Vec::with_capacity(count as usize);
        for start in (0..count).step_by(4) {
            let n = (count - start).min(4);
            let node_byte = offset + 4 * start;
            let mut byte = start_byte;
            let c = self.cur;
            if let Some(b) = base {
                byte = self.s.m.bin(c, Bin::Add, byte, b);
            }
            let k = self.s.m.i32(node_byte);
            let byte = self.s.m.bin(c, Bin::Add, byte, k);
            let mask = self.s.m.i8((1u8 << n) - 1);
            let r = self.s.op(
                c,
                "rawBufferLoad.f32",
                Attr::ReadOnly,
                self.s.t.res_ret,
                139,
                &[handle, byte, undef, mask, align],
            );
            for k in 0..n {
                let f = self.s.m.extract(c, r, k);
                out.push(self.as_int(f));
            }
        }
        out
    }

    /// The node's title address, [`bvh::node_address`]: the descriptor's
    /// base (dword 0 and the low byte of dword 1, in 256-byte units) plus
    /// `(pointer >> 3) << 6`.
    fn bvh_address(&mut self, word0: V, word1: V, pointer: V, pointer_high: Option<V>) -> (V, V) {
        let c = self.cur;
        let i64t = self.s.m.int(64);
        let (zero, byte) = (self.s.m.i32(0), self.s.m.i32(0xff));
        let base_high = self.s.m.bin(c, Bin::And, word1, byte);
        let base = self.join64(word0, base_high);
        let k8 = self.s.m.int_const(i64t, 8);
        let base = self.s.m.bin(c, Bin::Shl, base, k8);
        let p = self.join64(pointer, pointer_high.unwrap_or(zero));
        let (k3, k6) = (self.s.m.int_const(i64t, 3), self.s.m.int_const(i64t, 6));
        let p = self.s.m.bin(c, Bin::LShr, p, k3);
        let p = self.s.m.bin(c, Bin::Shl, p, k6);
        let a = self.s.m.bin(c, Bin::Add, base, p);
        self.s.flags |= flags::INT64;
        self.split64(a)
    }

    /// The box test ([`bvh::boxes`]): four result dwords. Starts in the
    /// current block and leaves `self.cur` at the block it ends in.
    fn bvh_boxes(&mut self, at: NodeAt, kind: V, ray: &Ray, sort: bool) -> [V; 4] {
        let head = self.cur;
        let children = self.bvh_node_words(at, None, 0, 4);
        let k5 = self.s.m.i32(5);
        let wide = self.s.m.cmp(head, pred::EQ, kind, k5);
        let (wide_block, half_block) = (self.s.m.new_block(), self.s.m.new_block());
        let join = self.s.m.new_block();
        self.s
            .m
            .terminate(head, Term::CondBr(wide, wide_block, half_block));
        // 32-bit floats: 24 dwords from byte 16.
        self.cur = wide_block;
        let k16 = self.s.m.i32(16);
        let mut words = self.bvh_node_words(at, None, 16, 12);
        let second = self.bvh_second_half(at);
        words.extend(self.bvh_node_words(second, None, 0, 12));
        let floats: Vec<V> = words.iter().map(|&w| self.as_float(w)).collect();
        // (The look for the second half goes on in another block.)
        let wide_block = self.cur;
        self.s.m.terminate(wide_block, Term::Br(join));
        // 16-bit floats: 24 halves in 12 dwords from byte 16, the low half
        // of a dword first.
        self.cur = half_block;
        let words = self.bvh_node_words(at, None, 16, 12);
        let f32t = self.s.t.f32;
        let mut halves = Vec::with_capacity(24);
        for n in 0..24 {
            let mut h = words[n / 2];
            if n % 2 == 1 {
                h = self.s.m.bin(half_block, Bin::LShr, h, k16);
            }
            // The conversion reads the low 16 bits.
            halves.push(self.s.op(
                half_block,
                "legacyF16ToF32",
                Attr::ReadNone,
                f32t,
                131,
                &[h],
            ));
        }
        self.s.m.terminate(half_block, Term::Br(join));
        self.cur = join;
        // A page that is not there reads zeros, which are a child and a box:
        // no child of it is hit. (The last two boxes of a 128-byte node are in
        // its second half.)
        let there = match (at, second) {
            (NodeAt::Memory { mapped: first, .. }, NodeAt::Memory { mapped: last, .. }) => {
                let i1t = self.s.m.type_of(first);
                let mapped = self.s.m.phi(join, i1t);
                self.s
                    .m
                    .set_phi(mapped, vec![(last, wide_block), (first, half_block)]);
                let both = self.s.m.bin(join, Bin::And, first, mapped);
                Some([first, first, both, both])
            }
            _ => None,
        };
        let mut coords = Vec::with_capacity(24);
        for n in 0..24 {
            let phi = self.s.m.phi(join, f32t);
            self.s
                .m
                .set_phi(phi, vec![(floats[n], wide_block), (halves[n], half_block)]);
            coords.push(phi);
        }
        // The inverse direction held finite ([`bvh::boxes`]).
        let (most, least) = (
            self.s.m.f32(f32::MAX.to_bits()),
            self.s.m.f32((-f32::MAX).to_bits()),
        );
        let inverse = ray.inverse.map(|x| {
            let x = self.binary(35, x, least);
            self.binary(36, x, most)
        });
        let c = join;
        let (none, infinity, fzero) = (
            self.s.m.i32(bvh::NONE),
            self.s.m.f32(f32::INFINITY.to_bits()),
            self.s.m.f32(0),
        );
        let mut ids = [none; 4];
        let mut distances = [infinity; 4];
        for n in 0..4 {
            let bx = &coords[6 * n..6 * n + 6];
            let (mut near, mut far) = ([fzero; 3], [fzero; 3]);
            for a in 0..3 {
                let low = self.s.m.bin(c, Bin::Sub, bx[a], ray.origin[a]);
                let low = self.s.m.bin(c, Bin::Mul, low, inverse[a]);
                let high = self.s.m.bin(c, Bin::Sub, bx[3 + a], ray.origin[a]);
                let high = self.s.m.bin(c, Bin::Mul, high, inverse[a]);
                near[a] = self.binary(36, low, high);
                far[a] = self.binary(35, low, high);
            }
            let enter = self.binary(35, near[0], near[1]);
            let enter = self.binary(35, enter, near[2]);
            let leave = self.binary(36, far[0], far[1]);
            let leave = self.binary(36, leave, far[2]);
            let from = self.binary(35, enter, fzero);
            // Ordered compares: a NaN anywhere is a miss.
            let through = self.s.m.cmp(c, pred::OGE, leave, from);
            let before = self.s.m.cmp(c, pred::OLT, enter, ray.extent);
            let off = self.is_nan_f32(bx[0]);
            let on = self.s.m.bool(true);
            let on = self.s.m.bin(c, Bin::Xor, off, on);
            let hit = self.s.m.bin(c, Bin::And, through, before);
            let hit = self.s.m.bin(c, Bin::And, hit, on);
            let child = self.s.m.cmp(c, pred::NE, children[n], none);
            let hit = self.s.m.bin(c, Bin::And, hit, child);
            let hit = match there {
                Some(there) => self.s.m.bin(c, Bin::And, hit, there[n]),
                None => hit,
            };
            ids[n] = self.s.m.select(c, hit, children[n], none);
            distances[n] = self.s.m.select(c, hit, enter, infinity);
        }
        if sort {
            for (a, b) in [(0, 1), (2, 3), (0, 2), (1, 3), (1, 2)] {
                let swap = self.s.m.cmp(c, pred::OLT, distances[b], distances[a]);
                let (da, db) = (distances[a], distances[b]);
                distances[a] = self.s.m.select(c, swap, db, da);
                distances[b] = self.s.m.select(c, swap, da, db);
                let (ia, ib) = (ids[a], ids[b]);
                ids[a] = self.s.m.select(c, swap, ib, ia);
                ids[b] = self.s.m.select(c, swap, ia, ib);
            }
        }
        ids
    }

    /// The triangle test ([`bvh::triangle`] of [`bvh::triangle_vertices`]):
    /// four result dwords, made in the current block.
    fn bvh_triangle(&mut self, at: NodeAt, kind: V, ray: &Ray) -> [V; 4] {
        let c = self.cur;
        let k = |l: &mut Self, v: u32| l.s.m.i32(v);
        // The triangle's byte of the dword at byte 60: which of its
        // vertices barycentric I and J weigh.
        let id = self.bvh_node_words(at, None, 60, 1)[0];
        let (k2, k3, k12, k15) = (k(self, 2), k(self, 3), k(self, 12), k(self, 15));
        let shift = self.s.m.bin(c, Bin::Shl, kind, k3);
        let id = self.s.m.bin(c, Bin::LShr, id, shift);
        let i = self.s.m.bin(c, Bin::And, id, k3);
        let j = self.s.m.bin(c, Bin::LShr, id, k2);
        let j = self.s.m.bin(c, Bin::And, j, k3);
        let first = self.s.m.bin(c, Bin::Sub, k3, i);
        let first = self.s.m.bin(c, Bin::Sub, first, j);
        let first = self.s.m.bin(c, Bin::And, first, k3);
        // The node's vertices the triangle is made of, four bits each.
        let (k0, k1) = (k(self, 0), k(self, 1));
        let maps: [V; 4] = std::array::from_fn(|n| k(self, bvh::vertex_map(n as u32)));
        let (is0, is1, is2) = (
            self.s.m.cmp(c, pred::EQ, kind, k0),
            self.s.m.cmp(c, pred::EQ, kind, k1),
            self.s.m.cmp(c, pred::EQ, kind, k2),
        );
        let map = self.s.m.select(c, is2, maps[2], maps[3]);
        let map = self.s.m.select(c, is1, maps[1], map);
        let map = self.s.m.select(c, is0, maps[0], map);
        let mut p = Vec::with_capacity(3);
        for n in [first, i, j] {
            let nibble = self.s.m.bin(c, Bin::Shl, n, k2);
            let vertex = self.s.m.bin(c, Bin::LShr, map, nibble);
            let vertex = self.s.m.bin(c, Bin::And, vertex, k15);
            let byte = self.s.m.bin(c, Bin::Mul, vertex, k12);
            let words = self.bvh_node_words(at, Some(byte), 0, 3);
            // Relative to the ray's origin.
            let r: Vec<V> = (0..3)
                .map(|a| {
                    let f = self.as_float(words[a]);
                    self.s.m.bin(c, Bin::Sub, f, ray.origin[a])
                })
                .collect();
            p.push([r[0], r[1], r[2]]);
        }
        // The ray's largest axis z, and x and y after it in an order that
        // keeps the winding.
        let fzero = self.s.m.f32(0);
        let size = ray.direction.map(|d| self.unary(6, d));
        let xy = self.s.m.cmp(c, pred::OGE, size[0], size[1]);
        let xz = self.s.m.cmp(c, pred::OGE, size[0], size[2]);
        let yz = self.s.m.cmp(c, pred::OGE, size[1], size[2]);
        let z0 = self.s.m.bin(c, Bin::And, xy, xz);
        let on = self.s.m.bool(true);
        let not_xy = self.s.m.bin(c, Bin::Xor, xy, on);
        let z1 = self.s.m.bin(c, Bin::And, not_xy, yz);
        // Component (kz + n) % 3 of `q`.
        let pick = |l: &mut Self, q: [V; 3], n: usize| {
            let rest = l.s.m.select(c, z1, q[(1 + n) % 3], q[(2 + n) % 3]);
            l.s.m.select(c, z0, q[n % 3], rest)
        };
        let dz = pick(self, ray.direction, 0);
        let backwards = self.s.m.cmp(c, pred::OLT, dz, fzero);
        // (x, y, z) of `q`: the two after the largest axis, swapped for a
        // ray that runs backwards along it.
        let axes = |l: &mut Self, q: [V; 3]| {
            let (x, y) = (pick(l, q, 1), pick(l, q, 2));
            [
                l.s.m.select(c, backwards, y, x),
                l.s.m.select(c, backwards, x, y),
                pick(l, q, 0),
            ]
        };
        let d = axes(self, ray.direction);
        let sz = pick(self, ray.inverse, 0);
        let sx = self.s.m.bin(c, Bin::Mul, d[0], sz);
        let sy = self.s.m.bin(c, Bin::Mul, d[1], sz);
        let mut sheared = Vec::with_capacity(3);
        for r in p {
            let r = axes(self, r);
            let x = self.s.m.bin(c, Bin::Mul, sx, r[2]);
            let x = self.s.m.bin(c, Bin::Sub, r[0], x);
            let y = self.s.m.bin(c, Bin::Mul, sy, r[2]);
            let y = self.s.m.bin(c, Bin::Sub, r[1], y);
            let z = self.s.m.bin(c, Bin::Mul, sz, r[2]);
            sheared.push((x, y, z));
        }
        let [(ax, ay, az), (bx, by, bz), (cx, cy, cz)] = sheared[..] else {
            unreachable!()
        };
        // p * q - r * s.
        let cross = |l: &mut Self, p: V, q: V, r: V, s: V| {
            let a = l.s.m.bin(c, Bin::Mul, p, q);
            let b = l.s.m.bin(c, Bin::Mul, r, s);
            l.s.m.bin(c, Bin::Sub, a, b)
        };
        let u = cross(self, cx, by, cy, bx);
        let v = cross(self, ax, cy, ay, cx);
        let w = cross(self, bx, ay, by, ax);
        let any = |l: &mut Self, p: u8| {
            let a = l.s.m.cmp(c, p, u, fzero);
            let b = l.s.m.cmp(c, p, v, fzero);
            let d = l.s.m.cmp(c, p, w, fzero);
            let a = l.s.m.bin(c, Bin::Or, a, b);
            l.s.m.bin(c, Bin::Or, a, d)
        };
        let behind = any(self, pred::OLT);
        let before = any(self, pred::OGT);
        let outside = self.s.m.bin(c, Bin::And, behind, before);
        let inside = self.s.m.bin(c, Bin::Xor, outside, on);
        let det = self.s.m.bin(c, Bin::Add, v, w);
        let det = self.s.m.bin(c, Bin::Add, u, det);
        let t = self.s.m.bin(c, Bin::Mul, u, az);
        let t2 = self.s.m.bin(c, Bin::Mul, v, bz);
        let t = self.s.m.bin(c, Bin::Add, t, t2);
        let t2 = self.s.m.bin(c, Bin::Mul, w, cz);
        let t = self.s.m.bin(c, Bin::Add, t, t2);
        // The distance is not negative: the numerator has the
        // denominator's sign (or is 0). Ordered compares: a denominator
        // of 0 or a NaN is a miss.
        let front = self.s.m.cmp(c, pred::OGT, det, fzero);
        let front_ahead = self.s.m.cmp(c, pred::OGE, t, fzero);
        let front = self.s.m.bin(c, Bin::And, front, front_ahead);
        let back = self.s.m.cmp(c, pred::OLT, det, fzero);
        let back_ahead = self.s.m.cmp(c, pred::OLE, t, fzero);
        let back = self.s.m.bin(c, Bin::And, back, back_ahead);
        let ahead = self.s.m.bin(c, Bin::Or, front, back);
        let hit = self.s.m.bin(c, Bin::And, inside, ahead);
        let miss = bvh::MISS.map(|f| self.s.m.f32(f.to_bits()));
        let out = [t, det, v, w];
        std::array::from_fn(|n| {
            let f = self.s.m.select(c, hit, out[n], miss[n]);
            self.as_int(f)
        })
    }
}
