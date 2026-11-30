//! Buffers whose 16-bit channels hold halves (`HostShader::half_views`):
//! which table places a program reaches only to move halves, so that its
//! typed accesses there can move the 16 bits as unsigned integers.
//!
//! On the console a `buffer_load_format_d16_*` or `buffer_store_format_d16_*`
//! moves each channel's 16 bits as they are, whatever kind of 16-bit format
//! the view has, and the title keeps half floats in buffers it views as
//! `R16G16B16A16_UINT` and `R16_UINT` (the network that drives the faces,
//! 65 compute programs, every one reaching its buffers through tables). The
//! float path of DXIL (a float load, `legacyF32ToF16`) reads 0 through such
//! a view. Its head program reads the network's output with a plain
//! `buffer_load_format_x` and uses one half of each result as a half float:
//! through a 16-bit unsigned view the console gives the zero-extended
//! integer there too.
//!
//! The idea, and the conditions below, follow naixue2233/Victory-naixue2233
//! (commits 0e363b0 to 357d30b, GPL-3.0-or-later), written again over this
//! translator.

use std::collections::{BTreeSet, HashSet};

use super::{Fields, Inst, Lower, Operand, Reg, Role, RootType, Source, Value};

/// Whether table places that move halves are lowered as integers
/// (`VICTORY_HALF_VIEWS`, on unless `0`; part of the cache key).
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_HALF_VIEWS").is_none_or(|v| v != "0"))
}

impl<'a> Lower<'a> {
    /// The place in a table `src` is loaded from, as (root parameter, dword
    /// in the table): the load's own place (a used-resource entry gives the
    /// start of a range of several descriptors). `None` for a descriptor
    /// the program picks at run time, builds itself or chooses by control
    /// flow.
    pub(super) fn table_place(&self, src: &Source) -> Option<(u8, u32)> {
        let Source::Loaded { load, first } = src else {
            return None;
        };
        let a = self.scalar.get(load)?;
        let rp = self.x.native.layout.get(a.param)?;
        (rp.root == RootType::Table && a.dynamic.is_none()).then(|| (rp.slot, a.offset / 4 + u32::from(*first)))
    }

    /// Whether every read of `value` (a load's result) as an operand takes
    /// one 16-bit half of it as a half float: `v_cvt_f32_f16`, or a
    /// `v_fma_mix*` source marked as a half (`op_sel_hi`). Phis carry it on,
    /// their reads counting. False when nothing reads it.
    fn read_only_as_halves(&self, value: Value) -> bool {
        let p = self.x.p;
        let mut read = false;
        let mut seen = HashSet::from([value]);
        let mut todo = vec![value];
        while let Some(value) = todo.pop() {
            for block in &p.blocks {
                for phi in &block.phis {
                    if phi.args.contains(&value) && seen.insert(phi.value) {
                        todo.push(phi.value);
                    }
                }
                for inst in &block.insts {
                    if !inst.reads.iter().any(|r| r.1 == value) {
                        continue;
                    }
                    // (A write of the register under EXEC reads the old value
                    // only to keep it in the lanes it leaves alone.)
                    let operands = crate::ir::operand_reads(p, inst);
                    let regs: Vec<Reg> = inst
                        .reads
                        .iter()
                        .filter(|r| r.1 == value && operands.contains(&r.0))
                        .map(|r| r.0)
                        .collect();
                    if regs.is_empty() {
                        continue;
                    }
                    read = true;
                    let Fields::Valu(v) = &inst.fields else {
                        return false;
                    };
                    match inst.name() {
                        "v_cvt_f32_f16" => {}
                        "v_fma_mix_f32" | "v_fma_mixlo_f16" | "v_fma_mixhi_f16" => {
                            let as_float = v.src.iter().enumerate().any(|(k, op)| {
                                matches!(*op, Operand::Vector { reg, .. } if regs.contains(&Reg::V(reg)))
                                    && v.opsel_hi >> k & 1 == 0
                            });
                            if as_float {
                                return false;
                            }
                        }
                        _ => return false,
                    }
                }
            }
        }
        read
    }

    /// Whether `inst` is a typed load of whole dwords (not d16) every
    /// channel of which is read only as halves.
    fn format_load_of_halves(&self, inst: &Inst) -> bool {
        let Fields::Buffer {
            data: Some(Operand::Vector { reg, .. }),
            ..
        } = inst.fields
        else {
            return false;
        };
        let name = inst.name();
        let count = match name.strip_prefix("buffer_load_format_") {
            Some("x") => 1,
            Some("xy") => 2,
            Some("xyz") => 3,
            Some("xyzw") => 4,
            _ => return false,
        };
        (0..count).all(|k| inst.write(Reg::V(reg + k)).is_some_and(|v| self.read_only_as_halves(v)))
    }

    /// Whether `inst` moves halves through its buffer: a d16 typed access,
    /// or a typed load of whole dwords read only as halves.
    pub(super) fn moves_halves(&self, inst: &Inst) -> bool {
        let name = inst.name();
        (name.starts_with("buffer_") && name.contains("_format_d16_")) || self.format_load_of_halves(inst)
    }

    /// The table places through which every access moves halves
    /// ([`Self::moves_halves`]). Left out: a place also reached otherwise (a
    /// load of numbers, a raw or scalar access, a descriptor chosen by
    /// control flow beside others), and every place of a table the program
    /// also picks from at run time (what it makes of those views is not
    /// halves alone). Empty with `VICTORY_HALF_VIEWS=0`.
    pub(super) fn places_of_halves(&self) -> BTreeSet<(u8, u32)> {
        let mut halves = BTreeSet::new();
        if !on() {
            return halves;
        }
        let mut other = BTreeSet::new();
        let mut picked = HashSet::new();
        for d in &self.x.res.descriptors {
            if d.role == Role::Sampler {
                continue;
            }
            // (Looked into only for a descriptor at a fixed place: the uses of
            // a load's result are searched through the whole program.)
            let half = std::cell::OnceCell::new();
            let half = || {
                *half.get_or_init(|| {
                    matches!(d.source, Source::Loaded { .. })
                        && self
                            .x
                            .p
                            .blocks
                            .get(d.site.0)
                            .and_then(|b| b.insts.get(d.site.1))
                            .is_some_and(|i| self.moves_halves(i))
                })
            };
            for leaf in d.source.leaves() {
                let Source::Loaded { load, .. } = leaf else {
                    continue;
                };
                let Some(a) = self.scalar.get(load) else {
                    continue;
                };
                if a.dynamic.is_some() {
                    if let Some(rp) = self.x.native.layout.get(a.param)
                        && rp.root == RootType::Table
                    {
                        picked.insert(rp.slot);
                    }
                } else if let Some(place) = self.table_place(leaf) {
                    if half() {
                        halves.insert(place);
                    } else {
                        other.insert(place);
                    }
                }
            }
        }
        halves.retain(|p| !other.contains(p) && !picked.contains(&p.0));
        halves
    }
}
