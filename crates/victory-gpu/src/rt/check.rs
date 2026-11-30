//! Whether what the card is told of its structures holds, in the order the
//! lists run there (diagnostics, `VICTORY_RT_CORES_CHECK=<folder>`).
//!
//! A card that makes a top level with an instance whose structure is not one
//! (the middle of another, say) stops for good. Here each list says what it
//! makes, copies and names as it is submitted, and what would not be there by
//! then is told. The instances each top level was made of are copied where
//! the CPU sees them, looked at some frames later, and written to the folder
//! when the device goes.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

use super::*;

/// Top levels whose instances are kept.
const KEPT: usize = 48;

/// A table's structures: key and address, those that have one.
pub(super) type Table = Arc<Vec<(u32, u64)>>;

#[derive(Clone)]
pub(super) enum Op {
    Build { va: u64, len: u64, key: u32, leaves: u32, compacts: bool },
    Copy { to: u64, len: u64, from: u64, key: u32, compact: bool },
    Top { at: u64, table: Table },
}

struct Region {
    len: u64,
    key: u32,
    compacts: bool,
    frame: u64,
    /// The list that made it, by number.
    list: u64,
}

struct Kept {
    buffer: ID3D12Resource,
    data: *const u8,
    /// Which it is, of which list, of which frame; none: unused or looked at.
    what: Option<(u64, u64, u64, u32, Table)>,
    looked: bool,
}

pub(super) struct Check {
    folder: std::path::PathBuf,
    /// By address, what the lists submitted so far made.
    regions: BTreeMap<u64, Region>,
    /// What each top level was made of last.
    tops: HashMap<u64, (u64, Table)>,
    kept: Vec<Kept>,
    next: usize,
    /// Numbers of lists, in the order they were recorded.
    pub(super) recorded: u64,
    /// The last lists submitted: number, frames recorded and submitted in,
    /// what they did.
    sent: VecDeque<(u64, u64, u64, Vec<Op>)>,
    said: u32,
    newest: u64,
}

// SAFETY: free-threaded D3D12 objects and mappings the struct owns.
unsafe impl Send for Check {}

impl Check {
    pub(super) fn new() -> Option<Check> {
        let folder = std::path::PathBuf::from(std::env::var_os("VICTORY_RT_CORES_CHECK").filter(|f| !f.is_empty())?);
        std::fs::create_dir_all(&folder).ok()?;
        let host = host()?;
        let mut kept = Vec::new();
        for _ in 0..KEPT {
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: u64::from(INSTANCES) * 64,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let mut buffer: Option<ID3D12Resource> = None;
            // SAFETY: plain creation and mapping of a readback buffer.
            let data = unsafe {
                host.device
                    .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut buffer)
                    .ok()?;
                let mut p = std::ptr::null_mut();
                buffer.as_ref()?.Map(0, None, Some(&mut p)).ok()?;
                p.cast_const().cast::<u8>()
            };
            kept.push(Kept { buffer: buffer?, data, what: None, looked: false });
        }
        tracing::info!(folder = %folder.display(), "ray tracing: what the card is told is checked (VICTORY_RT_CORES_CHECK)");
        Some(Check {
            folder,
            regions: BTreeMap::new(),
            tops: HashMap::new(),
            kept,
            next: 0,
            recorded: 0,
            sent: VecDeque::new(),
            said: 0,
            newest: 0,
        })
    }

    fn say(&mut self, what: std::fmt::Arguments) {
        self.said += 1;
        if self.said <= 60 {
            tracing::error!("ray tracing check: {what}");
        }
    }

    /// Records in `l` a copy of the instances (`count`, in `from`, which is in
    /// state `state`) of the top level at `at`.
    pub(super) fn keep(&mut self, l: &ID3D12GraphicsCommandList, from: &ID3D12Resource, at: u64, list: u64, frame: u64, count: u32, table: &Table) {
        let n = self.next % KEPT;
        self.next += 1;
        let k = &mut self.kept[n];
        k.what = Some((at, list, frame, count, table.clone()));
        k.looked = false;
        // SAFETY: an open list, live buffers.
        unsafe {
            turn(l, from, UAV, D3D12_RESOURCE_STATE_COPY_SOURCE);
            l.CopyBufferRegion(&k.buffer, 0, from, 0, u64::from(count) * 64);
            turn(l, from, D3D12_RESOURCE_STATE_COPY_SOURCE, READ);
        }
    }

    /// Looks at instances copied some frames ago.
    pub(super) fn look(&mut self, frame: u64) {
        let mut bad: Vec<String> = Vec::new();
        for k in &mut self.kept {
            let Some((at, list, when, count, table)) = &k.what else { continue };
            if k.looked || when + 8 > frame {
                continue;
            }
            k.looked = true;
            let mut known: Vec<u64> = table.iter().map(|t| t.1).collect();
            known.sort_unstable();
            for i in 0..*count as usize {
                // SAFETY: inside the mapping.
                let w: [u32; 16] = std::array::from_fn(|n| unsafe { k.data.cast::<u32>().add(i * 16 + n).read_volatile() });
                let va = u64::from(w[14]) | u64::from(w[15]) << 32;
                if va == 0 {
                    continue;
                }
                if known.binary_search(&va).is_err() {
                    bad.push(format!("instance {i} of {at:#x} (list {list}, frame {when}) has the address {va:#x}, which its table has not"));
                }
                if w[..12].iter().any(|&b| !f32::from_bits(b).is_finite()) {
                    bad.push(format!("instance {i} of {at:#x} (list {list}, frame {when}) has numbers that are none: {:x?}", &w[..12]));
                }
            }
        }
        for b in bad {
            self.say(format_args!("{b}"));
        }
    }

    /// A list's doings, as it is submitted.
    pub(super) fn submitted(&mut self, list: u64, recorded: u64, frame: u64, ops: &[Op]) {
        if list < self.newest {
            let newest = self.newest;
            self.say(format_args!(
                "list {list} (recorded in frame {recorded}) is submitted in frame {frame}, after list {newest}"
            ));
        }
        self.newest = self.newest.max(list);
        if recorded + 3 < frame {
            self.say(format_args!("list {list} recorded in frame {recorded} is submitted in frame {frame}"));
        }
        for op in ops {
            match op {
                Op::Build { va, len, key, leaves: _, compacts } => {
                    self.over(*va, *len, list, "made");
                    self.regions.insert(*va, Region { len: *len, key: *key, compacts: *compacts, frame, list });
                }
                Op::Copy { to, len, from, key, compact } => {
                    match self.regions.get(from) {
                        Some(r) if r.key == *key && (r.compacts || !compact) => {}
                        Some(r) => {
                            let text = format!("of {:#x} (list {}, frame {}, compacts {})", r.key, r.list, r.frame, r.compacts);
                            self.say(format_args!("list {list} compacts {key:#x} from {from:#x}, where there is one {text}"));
                        }
                        None => self.say(format_args!("list {list} compacts {key:#x} from {from:#x}, where there is none")),
                    }
                    self.over(*to, *len, list, "compacted");
                    self.regions.insert(*to, Region { len: *len, key: *key, compacts: false, frame, list });
                }
                Op::Top { at, table } => {
                    let mut wrong = Vec::new();
                    for &(key, va) in table.iter() {
                        match self.regions.get(&va) {
                            Some(r) if r.key == key => {}
                            Some(r) => wrong.push(format!("{key:#x} at {va:#x}, where there is {:#x} (list {}, frame {})", r.key, r.list, r.frame)),
                            None => {
                                let before = self.regions.range(..va).next_back();
                                wrong.push(match before {
                                    Some((&start, r)) if start + r.len > va => {
                                        format!("{key:#x} at {va:#x}, the middle of {:#x} at {start:#x} (list {}, frame {})", r.key, r.list, r.frame)
                                    }
                                    _ => format!("{key:#x} at {va:#x}, where there is none"),
                                });
                            }
                        }
                    }
                    let n = wrong.len();
                    for w in wrong.into_iter().take(4) {
                        self.say(format_args!("list {list} (recorded in frame {recorded}, submitted in {frame}) makes {at:#x} with a table that names {w} ({n} such)"));
                    }
                    self.tops.insert(*at, (frame, table.clone()));
                }
            }
        }
        if self.sent.len() >= 128 {
            self.sent.pop_front();
        }
        self.sent.push_back((list, recorded, frame, ops.to_vec()));
    }

    /// `[va, va + len)` is written: what lay there is gone.
    fn over(&mut self, va: u64, len: u64, list: u64, how: &str) {
        let mut gone: Vec<u64> = self.regions.range(va..va + len).map(|r| *r.0).collect();
        if let Some((&start, r)) = self.regions.range(..va).next_back()
            && start + r.len > va
        {
            gone.push(start);
        }
        for start in gone {
            let Some(r) = self.regions.remove(&start) else { continue };
            if start == va {
                continue;
            }
            // Named by a top level as it is now?
            let named: Vec<(u64, u64)> = self
                .tops
                .iter()
                .filter(|(_, (_, table))| table.iter().any(|&(key, at)| at == start && key == r.key))
                .map(|(&at, (frame, _))| (at, *frame))
                .collect();
            if !named.is_empty() {
                self.say(format_args!(
                    "list {list}: one {how} at {va:#x} ({len} bytes) over {:#x} at {start:#x} ({} bytes), which top levels name: {named:x?}",
                    r.key, r.len
                ));
            }
        }
    }

    /// The device is gone: all of it, to the folder.
    pub(super) fn dump(&self, bottoms: &[String]) {
        use std::io::Write;
        let mut text = String::new();
        text.push_str(&format!("said {} things; {} regions\n", self.said, self.regions.len()));
        for (at, r) in &self.regions {
            text.push_str(&format!("region {at:#x} {} {:#x} compacts={} frame={} list={}\n", r.len, r.key, r.compacts, r.frame, r.list));
        }
        for (list, recorded, frame, ops) in &self.sent {
            text.push_str(&format!("list {list} recorded={recorded} submitted={frame}\n"));
            for op in ops {
                match op {
                    Op::Build { va, len, key, leaves, compacts } => {
                        text.push_str(&format!("  build {va:#x} {len} {key:#x} leaves={leaves} compacts={compacts}\n"));
                    }
                    Op::Copy { to, len, from, key, compact } => {
                        text.push_str(&format!("  copy {to:#x} {len} from {from:#x} {key:#x} compact={compact}\n"));
                    }
                    Op::Top { at, table } => text.push_str(&format!("  top {at:#x} of {}\n", table.len())),
                }
            }
        }
        for b in bottoms {
            text.push_str(b);
            text.push('\n');
        }
        let mut order: Vec<usize> = (0..self.kept.len()).filter(|&n| self.kept[n].what.is_some()).collect();
        order.sort_by_key(|&n| self.kept[n].what.as_ref().map(|w| (w.1, w.0)));
        let mut data: Vec<u8> = Vec::new();
        for n in order {
            let k = &self.kept[n];
            let Some((at, list, frame, count, table)) = &k.what else { continue };
            text.push_str(&format!("kept at={at:#x} list={list} frame={frame} count={count} offset={} table={}\n", data.len(), table.len()));
            // SAFETY: inside the mapping.
            data.extend_from_slice(unsafe { std::slice::from_raw_parts(k.data, *count as usize * 64) });
            for (key, va) in table.iter() {
                text.push_str(&format!("  names {key:#x} {va:#x}\n"));
            }
        }
        for (name, bytes) in [("caixa.txt", text.as_bytes()), ("caixa.bin", &data[..])] {
            if let Ok(mut f) = std::fs::File::create(self.folder.join(name)) {
                let _ = f.write_all(bytes);
            }
        }
        tracing::error!(folder = %self.folder.display(), "ray tracing check: what the card was told was written");
    }
}
