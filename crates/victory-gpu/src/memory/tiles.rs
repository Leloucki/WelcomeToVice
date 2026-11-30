//! The card's memory of the arenas, page by page (`VICTORY_MEMORY_TILES=1`;
//! off by default).
//!
//! An arena was a buffer of 64 MiB on the card for as long as the run lasts,
//! however many of its pages held something: 15 of them, 960 MB, from the
//! first ten seconds of a world on (13,000 pages then, 5,400 to 9,700 after
//! it), on a card that had no room for textures. Here an arena is a reserved
//! buffer: it has its addresses, and a page of it gets a tile of a heap of ours
//! when it first holds something. Pages given back keep their tiles for a while
//! ([`COLD`]); past some ([`WARM`]) the tiles go, those of the highest heaps
//! first, and an empty heap goes back to the card.
//!
//! A tile is mapped (`UpdateTileMappings`, on the queue at once) before
//! anything is noted to be sent to the page (`Memory::bring`, `take`), so it is
//! there when the copies and the lists that use it run. Earlier lists do not
//! reach the page: the directory has no entry of it. A tile is taken from a
//! page no list named for [`COLD`] frames, and is another's [`LEFT`] frames
//! after that.

use std::collections::{HashMap, VecDeque};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use crate::host::host;

const TILE: u64 = 64 << 10;

/// Tiles in a heap: 16 (1 MiB) unless `VICTORY_MEMORY_TILE_HEAP` says another
/// (8 to 64).
fn heap_tiles() -> u32 {
    static N: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *N.get_or_init(|| {
        std::env::var("VICTORY_MEMORY_TILE_HEAP").ok().and_then(|v| v.trim().parse::<u32>().ok()).map_or(16, |n| n.clamp(8, 64))
    })
}

/// All of a heap's tiles.
fn all_tiles() -> u64 {
    u64::MAX >> (64 - heap_tiles())
}
/// Free pages that keep their tiles.
pub(super) const WARM: usize = 512;
/// For so many frames a page given back keeps its tile at least.
pub(super) const COLD: u64 = 120;
/// For so many frames a tile taken from a page is nobody's.
const LEFT: u64 = 8;
/// Pages that lose their tiles at a time, at most.
pub(super) const AT_A_TIME: usize = 512;

/// Whether the arenas' memory is given so, and the card can: it reads zeros
/// from, and drops stores to, pages without a tile (tiled resources tier 2).
pub(super) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        if !std::env::var_os("VICTORY_MEMORY_TILES").is_some_and(|v| v == "1") {
            return false;
        }
        let Some(host) = host() else { return false };
        let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
        // SAFETY: a plain query into a struct of its own size.
        let asked = unsafe {
            host.device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS, (&raw mut options).cast(), size_of_val(&options) as u32)
        };
        let tier = options.TiledResourcesTier.0;
        let on = asked.is_ok() && tier >= 2;
        tracing::info!(tier, on, "title memory by address: the arenas' pages take the card's memory one by one (VICTORY_MEMORY_TILES=1)");
        on
    })
}

struct Heap {
    heap: ID3D12Heap,
    /// A bit a tile.
    free: u64,
    /// For pages that stay.
    long: bool,
}

#[derive(Default)]
pub(super) struct Tiles {
    /// By place (a place is empty after its heap went back to the card).
    heaps: Vec<Option<Heap>>,
    /// By the place of the arena's copy: its buffer and, by page, the tile
    /// (0: none, else the heap's place times [`heap_tiles`], the tile in it and 1).
    arenas: HashMap<usize, (ID3D12Resource, Vec<u32>)>,
    /// Pages with a tile not mapped yet: the copy, the page, the tile.
    wanted: Vec<(usize, u32, u32)>,
    /// Tiles taken from pages, and the frame they were.
    leaving: VecDeque<(u64, u32)>,
    /// Tiles pages have.
    pub(super) used: usize,
    /// Since the last report: calls, their microseconds, pages that got a tile
    /// and that lost one, pages turned down for want of the card's memory.
    pub(super) stats: [u64; 5],
}

impl Tiles {
    /// A buffer of `bytes` without memory.
    pub(super) fn reserved(bytes: u64) -> Option<ID3D12Resource> {
        let host = host()?;
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain creation; the out pointer is ours.
        unsafe { host.device.CreateReservedResource(&desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made) }
            .inspect_err(|e| tracing::warn!(error = %e, bytes, "title memory by address: no reserved buffer"))
            .ok()?;
        made
    }

    /// `buffer` is the arena that is `copy`, of `pages` pages.
    pub(super) fn arena(&mut self, copy: usize, buffer: ID3D12Resource, pages: usize) {
        self.arenas.insert(copy, (buffer, vec![0; pages]));
    }

    /// A tile for a page that stays (`long`) or passes: the lowest free one of
    /// that kind, of an empty heap of the other, or of another heap if the card
    /// has room.
    fn take(&mut self, long: bool) -> Option<u32> {
        let all = all_tiles();
        let found = self.heaps.iter().position(|h| h.as_ref().is_some_and(|h| h.long == long && h.free != 0));
        let found = found.or_else(|| self.heaps.iter().position(|h| h.as_ref().is_some_and(|h| h.free == all)));
        if let Some(i) = found
            && let Some(h) = self.heaps[i].as_mut()
        {
            h.long = long;
            let n = h.free.trailing_zeros();
            h.free &= !(1 << n);
            return Some(i as u32 * heap_tiles() + n + 1);
        }
        let host = host()?;
        let bytes = u64::from(heap_tiles()) * TILE;
        if host.video_memory().is_some_and(|[budget, used, ..]| used + bytes > budget / 100 * 97) {
            return None;
        }
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: bytes,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Alignment: 0,
            // (What a page gets first is all of its bytes.)
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS | D3D12_HEAP_FLAG_CREATE_NOT_ZEROED,
        };
        let mut made: Option<ID3D12Heap> = None;
        // SAFETY: plain creation; the out pointer is ours.
        unsafe { host.device.CreateHeap::<ID3D12Heap>(&raw const desc, &raw mut made) }
            .inspect_err(|e| tracing::warn!(error = %e, "title memory by address: no heap for pages"))
            .ok()?;
        let heap = made?;
        #[cfg(feature = "diagnostics")]
        if let Ok(object) = heap.cast::<ID3D12Object>() {
            crate::vram::note(&object, || "heap of pages of title memory by address".into(), bytes);
        }
        let heap = Heap { heap, free: all & !1, long };
        let i = match self.heaps.iter().position(Option::is_none) {
            Some(i) => {
                self.heaps[i] = Some(heap);
                i
            }
            None => {
                self.heaps.push(Some(heap));
                self.heaps.len() - 1
            }
        };
        Some(i as u32 * heap_tiles() + 1)
    }

    /// A tile is nobody's: free, and its heap back to the card if that is empty
    /// and another one is.
    fn give(&mut self, tile: u32) {
        let (i, n) = (((tile - 1) / heap_tiles()) as usize, (tile - 1) % heap_tiles());
        let Some(Some(h)) = self.heaps.get_mut(i) else { return };
        h.free |= 1 << n;
        if h.free != all_tiles() {
            return;
        }
        // (Some empty ones are kept: 8 MiB.)
        let kept = self.heaps.iter().enumerate().filter(|&(k, h)| k != i && h.as_ref().is_some_and(|h| h.free == all_tiles())).count();
        let another = kept as u64 * u64::from(heap_tiles()) * TILE >= 8 << 20;
        if another && let Some(gone) = self.heaps[i].take() {
            crate::host::retire(gone.heap);
        }
    }

    /// Page `page` of the arena that is `copy` gets a tile (to be mapped by
    /// [`Tiles::map`]): whether it has one.
    pub(super) fn lay(&mut self, copy: usize, page: u32, long: bool) -> bool {
        let Some(tile) = self.take(long) else {
            self.stats[4] += 1;
            return false;
        };
        let Some((_, tiles)) = self.arenas.get_mut(&copy) else {
            self.give(tile);
            return false;
        };
        tiles[page as usize] = tile;
        self.wanted.push((copy, page, tile));
        self.used += 1;
        self.stats[2] += 1;
        true
    }

    /// The tile of a page (0: none): the higher, the sooner it is to go.
    pub(super) fn tile(&self, copy: usize, page: u32) -> u32 {
        self.arenas.get(&copy).map_or(0, |a| a.1[page as usize])
    }

    /// Whether a page's tile is one of pages that stay.
    pub(super) fn long(&self, copy: usize, page: u32) -> bool {
        let tile = self.tile(copy, page);
        tile != 0 && self.heaps.get(((tile - 1) / heap_tiles()) as usize).is_some_and(|h| h.as_ref().is_some_and(|h| h.long))
    }

    /// Maps what [`Tiles::lay`] gave.
    pub(super) fn map(&mut self) {
        if self.wanted.is_empty() {
            return;
        }
        let Some(host) = host() else { return };
        let began = std::time::Instant::now();
        let mut wanted = std::mem::take(&mut self.wanted);
        let heap_of = |tile: u32| (tile - 1) / heap_tiles();
        wanted.sort_unstable_by_key(|&(copy, page, tile)| (copy, heap_of(tile), page));
        for group in wanted.chunk_by(|a, b| a.0 == b.0 && heap_of(a.2) == heap_of(b.2)) {
            let Some((buffer, _)) = self.arenas.get(&group[0].0) else { continue };
            let Some(Some(heap)) = self.heaps.get(heap_of(group[0].2) as usize) else { continue };
            let (mut at, mut sizes, mut starts, mut counts) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let mut last = (u32::MAX, u32::MAX);
            for &(_, page, tile) in group {
                let n = (tile - 1) % heap_tiles();
                if let (Some(size), Some(count)) = (sizes.last_mut(), counts.last_mut())
                    && last.0.wrapping_add(1) == page
                    && last.1.wrapping_add(1) == n
                {
                    let size: &mut D3D12_TILE_REGION_SIZE = size;
                    size.NumTiles += 1;
                    *count += 1;
                } else {
                    at.push(D3D12_TILED_RESOURCE_COORDINATE { X: page, Y: 0, Z: 0, Subresource: 0 });
                    sizes.push(D3D12_TILE_REGION_SIZE { NumTiles: 1, ..Default::default() });
                    starts.push(n);
                    counts.push(1u32);
                }
                last = (page, n);
            }
            let flags = vec![D3D12_TILE_RANGE_FLAG_NONE; starts.len()];
            // SAFETY: a live reserved buffer and a live heap of ours; as many
            // regions as ranges, each of as many tiles, in arrays that live
            // through the call.
            unsafe {
                host.queue().UpdateTileMappings(
                    buffer,
                    at.len() as u32,
                    Some(at.as_ptr()),
                    Some(sizes.as_ptr()),
                    &heap.heap,
                    starts.len() as u32,
                    Some(flags.as_ptr()),
                    Some(starts.as_ptr()),
                    Some(counts.as_ptr()),
                    D3D12_TILE_MAPPING_FLAG_NONE,
                );
            }
            self.stats[0] += 1;
        }
        self.stats[1] += began.elapsed().as_micros() as u64;
    }

    /// The pages `gone` (copy, page) lose their tiles.
    pub(super) fn lift(&mut self, gone: &mut [(usize, u32)], frame: u64) {
        let Some(host) = host() else { return };
        let began = std::time::Instant::now();
        gone.sort_unstable();
        for group in gone.chunk_by(|a, b| a.0 == b.0) {
            let Some((buffer, tiles)) = self.arenas.get_mut(&group[0].0) else { continue };
            let (mut at, mut sizes): (Vec<D3D12_TILED_RESOURCE_COORDINATE>, Vec<D3D12_TILE_REGION_SIZE>) = (Vec::new(), Vec::new());
            let (mut all, mut last) = (0u32, u32::MAX);
            for &(_, page) in group {
                let tile = std::mem::take(&mut tiles[page as usize]);
                if tile == 0 {
                    continue;
                }
                self.leaving.push_back((frame, tile));
                self.used -= 1;
                self.stats[3] += 1;
                all += 1;
                match sizes.last_mut() {
                    Some(size) if last.wrapping_add(1) == page => size.NumTiles += 1,
                    _ => {
                        at.push(D3D12_TILED_RESOURCE_COORDINATE { X: page, Y: 0, Z: 0, Subresource: 0 });
                        sizes.push(D3D12_TILE_REGION_SIZE { NumTiles: 1, ..Default::default() });
                    }
                }
                last = page;
            }
            if all == 0 {
                continue;
            }
            let (flag, start) = (D3D12_TILE_RANGE_FLAG_NULL, 0u32);
            // SAFETY: a live reserved buffer of ours; one range of no tiles for
            // the regions, in variables that live through the call.
            unsafe {
                host.queue().UpdateTileMappings(
                    &*buffer,
                    at.len() as u32,
                    Some(at.as_ptr()),
                    Some(sizes.as_ptr()),
                    None::<&ID3D12Heap>,
                    1,
                    Some(&raw const flag),
                    Some(&raw const start),
                    Some(&raw const all),
                    D3D12_TILE_MAPPING_FLAG_NONE,
                );
            }
            self.stats[0] += 1;
        }
        self.stats[1] += began.elapsed().as_micros() as u64;
    }

    /// Tiles taken some frames ago are free.
    pub(super) fn settle(&mut self, frame: u64) {
        while let Some(&(then, tile)) = self.leaving.front()
            && then + LEFT <= frame
        {
            self.leaving.pop_front();
            self.give(tile);
        }
    }

    /// Heaps of pages that pass and of pages that stay, and their tiles in use;
    /// the bytes of all.
    pub(super) fn heaps(&self) -> ([usize; 2], [u32; 2], u64) {
        let (mut heaps, mut tiles) = ([0; 2], [0; 2]);
        for h in self.heaps.iter().flatten() {
            heaps[usize::from(h.long)] += 1;
            tiles[usize::from(h.long)] += (all_tiles() & !h.free).count_ones();
        }
        (heaps, tiles, (heaps[0] + heaps[1]) as u64 * u64::from(heap_tiles()) * TILE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tiles come from the lowest heap with one, and go back there.
    #[test]
    fn tiles_come_and_go_lowest_first() {
        let mut t = Tiles::default();
        // (Without a device no heap is made: two of which none is named.)
        assert!(t.heaps.is_empty() && t.leaving.is_empty());
        t.leaving.push_back((10, 1));
        t.settle(17);
        assert_eq!(t.leaving.len(), 1, "not before LEFT frames");
        t.settle(18);
        assert!(t.leaving.is_empty());
        assert_eq!(t.tile(3, 5), 0);
        assert!(!t.long(3, 5));
        assert_eq!(t.heaps(), ([0, 0], [0, 0], 0));
        assert_eq!(all_tiles(), 0xFFFF);
    }
}
