//! Mono DSP convolution, adapted from PR #1491 (commit 72a83ce7cc).
//! The title supplies 2048-point FFT windows, 1024 complex bins per window;
//! a final block beginning with 0xfffface1 contains a hardware schedule.
use std::sync::OnceLock;

const N: usize = 2048;
const B: usize = 1024;
const TRAILER: u32 = 0xffff_ace1;
// Bound allocations and the amount of title memory examined per stream.
pub(super) const MAX_IR_FLOATS: usize = 16 * 1024 * 1024;

struct Fft {
    cos: Vec<f32>,
    sin: Vec<f32>,
    rev: Vec<usize>,
}

fn fft() -> &'static Fft {
    static FFT: OnceLock<Fft> = OnceLock::new();
    FFT.get_or_init(|| {
        let rev = (0..N)
            .map(|i| i.reverse_bits() >> (usize::BITS - N.trailing_zeros()))
            .collect();
        let (cos, sin) = (0..N / 2)
            .map(|k| {
                let a = -2.0 * std::f64::consts::PI * k as f64 / N as f64;
                (a.cos() as f32, a.sin() as f32)
            })
            .unzip();
        Fft { cos, sin, rev }
    })
}

impl Fft {
    fn run(&self, re: &mut [f32; N], im: &mut [f32; N], inverse: bool) {
        for i in 0..N {
            let j = self.rev[i];
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let sign = if inverse { -1.0 } else { 1.0 };
        let mut len = 2;
        while len <= N {
            let half = len / 2;
            let step = N / len;
            for start in (0..N).step_by(len) {
                for k in 0..half {
                    let (wr, wi) = (self.cos[k * step], sign * self.sin[k * step]);
                    let (a, b) = (start + k, start + k + half);
                    let (br, bi) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                    re[b] = re[a] - br;
                    im[b] = im[a] - bi;
                    re[a] += br;
                    im[a] += bi;
                }
            }
            len *= 2;
        }
    }
}

pub(super) struct Convolver {
    h_re: Vec<f32>,
    h_im: Vec<f32>,
    x_re: Vec<f32>,
    x_im: Vec<f32>,
    parts: usize,
    head: usize,
    quiet: usize,
}
impl Convolver {
    pub(super) fn new(ir: &[f32]) -> Option<Self> {
        if ir.is_empty() || ir.len() > MAX_IR_FLOATS || ir.len() % N != 0 {
            return None;
        }
        let mut blocks = ir.len() / N;
        if ir[(blocks - 1) * N].to_bits() == TRAILER {
            blocks -= 1;
        }
        if ir[..blocks * N].iter().any(|v| !v.is_finite()) {
            return None;
        }
        while blocks > 0 && ir[(blocks - 1) * N..blocks * N].iter().all(|&v| v == 0.0) {
            blocks -= 1;
        }
        let parts = blocks.max(1);
        let size = parts.checked_mul(B)?;
        let zeroed = || {
            let mut v = Vec::new();
            v.try_reserve_exact(size).ok()?;
            v.resize(size, 0.0);
            Some(v)
        };
        let mut h_re = zeroed()?;
        let mut h_im = zeroed()?;
        for k in 0..blocks {
            for bin in 0..B {
                h_re[k * B + bin] = ir[k * N + 2 * bin];
                h_im[k * B + bin] = ir[k * N + 2 * bin + 1];
            }
        }
        Some(Self {
            h_re,
            h_im,
            x_re: zeroed()?,
            x_im: zeroed()?,
            parts,
            head: 0,
            quiet: usize::MAX,
        })
    }
    pub(super) fn process(&mut self, input: &[f32], output: &mut [f32], gain: f32) {
        let silent = input.iter().all(|v| *v == 0.0 || !v.is_finite());
        self.quiet = if silent {
            self.quiet.saturating_add(1)
        } else {
            0
        };
        self.head = (self.head + 1) % self.parts;
        let slot = self.head * B;
        if silent {
            self.x_re[slot..slot + B].fill(0.0);
            self.x_im[slot..slot + B].fill(0.0);
            if self.quiet >= self.parts {
                output.fill(0.0);
                return;
            }
        } else {
            let mut re = [0.0; N];
            let mut im = [0.0; N];
            for (r, &v) in re.iter_mut().zip(input) {
                *r = if v.is_finite() { v } else { 0.0 };
            }
            fft().run(&mut re, &mut im, false);
            self.x_re[slot..slot + B].copy_from_slice(&re[..B]);
            self.x_im[slot..slot + B].copy_from_slice(&im[..B]);
        }
        let mut yr = [0.0; N];
        let mut yi = [0.0; N];
        for k in 0..self.parts {
            let x = ((self.head + self.parts - k) % self.parts) * B;
            let h = k * B;
            for bin in 0..B {
                let (xr, xi, hr, hi) = (
                    self.x_re[x + bin],
                    self.x_im[x + bin],
                    self.h_re[h + bin],
                    self.h_im[h + bin],
                );
                yr[bin] += xr * hr - xi * hi;
                yi[bin] += xr * hi + xi * hr;
            }
        }
        for bin in 1..B {
            yr[N - bin] = yr[bin];
            yi[N - bin] = -yi[bin];
        }
        yi[0] = 0.0;
        fft().run(&mut yr, &mut yi, true);
        for (o, &v) in output.iter_mut().zip(&yr[B..]) {
            *o = v * gain / N as f32;
        }
    }
}

#[cfg(test)]
pub(super) fn layout(ir: &[f32]) -> Vec<f32> {
    let blocks = ir.len().div_ceil(B) + 1;
    let mut out = vec![0.0; (blocks + 1) * N];
    for k in 0..blocks {
        let mut re = [0.0; N];
        let mut im = [0.0; N];
        for (i, r) in re.iter_mut().enumerate() {
            let t = (k * B + i) as isize - B as isize;
            if t >= 0 && (t as usize) < ir.len() {
                *r = ir[t as usize];
            }
        }
        fft().run(&mut re, &mut im, false);
        for bin in 0..B {
            out[k * N + 2 * bin] = re[bin];
            out[k * N + 2 * bin + 1] = if bin == 0 { 0.0 } else { im[bin] };
        }
    }
    out[blocks * N] = f32::from_bits(TRAILER);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_direct_convolution_across_blocks() {
        let ir: Vec<f32> = (0..2500)
            .map(|i| ((i * 37 % 101) as f32 - 50.0) / 400.0 * (-(i as f32) / 900.0).exp())
            .collect();
        let mut c = Convolver::new(&layout(&ir)).unwrap();
        let input: Vec<f32> = (0..B * 5)
            .map(|i| ((i * 13 % 29) as f32 - 14.0) / 20.0)
            .collect();
        let mut got = vec![0.0; B * 5];
        for (i, o) in input.chunks(B).zip(got.chunks_mut(B)) {
            c.process(i, o, 1.0);
        }
        for n in 0..B * 5 {
            let want: f32 = (0..=n)
                .filter(|&m| n - m < ir.len())
                .map(|m| input[m] * ir[n - m])
                .sum();
            assert!(
                (got[n] - want).abs() < 2e-3,
                "sample {n}: {} vs {want}",
                got[n]
            );
        }
    }
    #[test]
    fn rejects_invalid_response() {
        assert!(Convolver::new(&[]).is_none());
        assert!(Convolver::new(&[0.0; 5]).is_none());
        let mut ir = vec![0.0; N];
        ir[3] = f32::NAN;
        assert!(Convolver::new(&ir).is_none());
    }
}
