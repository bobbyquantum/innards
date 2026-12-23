//! A quicker complex FFT for the streaming spectral kernels: Stockham
//! radix-4, no bit reversal, inner loops that vectorise. About four times
//! as fast as [`crate::fft::Fft`], at the price of a scratch buffer.

pub(crate) struct Fast {
    n: usize,
    /// (w¹, w², w³) as re/im pairs for every butterfly column, per stage.
    twiddles: Vec<[f32; 6]>,
    scratch: [Vec<f32>; 2],
}

impl Fast {
    /// `n` must be a power of two ≥ 4.
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && n >= 4);
        let mut twiddles = vec![];
        let mut len = n;
        while len >= 4 {
            for p in 0..len / 4 {
                let w = |k: usize| {
                    let a = -std::f64::consts::TAU * (p * k) as f64 / len as f64;
                    (a.cos() as f32, a.sin() as f32)
                };
                let (w1, w2, w3) = (w(1), w(2), w(3));
                twiddles.push([w1.0, w1.1, w2.0, w2.1, w3.0, w3.1]);
            }
            len /= 4;
        }
        Self {
            n,
            twiddles,
            scratch: [vec![0.0; n], vec![0.0; n]],
        }
    }

    /// Forward transform, unnormalised.
    pub fn forward(&mut self, re: &mut [f32], im: &mut [f32]) {
        let n = self.n;
        let [sr, si] = &mut self.scratch;
        let (mut len, mut stride, mut at) = (n, 1, 0);
        let mut in_scratch = false;
        while len > 1 {
            let (xr, xi, yr, yi): (&[f32], &[f32], &mut [f32], &mut [f32]) = if in_scratch {
                (&*sr, &*si, &mut *re, &mut *im)
            } else {
                (&*re, &*im, &mut *sr, &mut *si)
            };
            if len == 2 {
                last_radix2(xr, xi, yr, yi);
                len = 1;
            } else {
                let columns = len / 4;
                radix4(xr, xi, yr, yi, stride, &self.twiddles[at..at + columns]);
                at += columns;
                len = columns;
                stride *= 4;
            }
            in_scratch = !in_scratch;
        }
        if in_scratch {
            re.copy_from_slice(sr);
            im.copy_from_slice(si);
        }
    }

    /// Inverse transform including the 1/n factor.
    pub fn inverse(&mut self, re: &mut [f32], im: &mut [f32]) {
        self.forward(im, re);
        let k = 1.0 / self.n as f32;
        re.iter_mut().for_each(|x| *x *= k);
        im.iter_mut().for_each(|x| *x *= k);
    }
}

fn quarters(x: &[f32]) -> [&[f32]; 4] {
    let (ab, cd) = x.split_at(x.len() / 2);
    let (a, b) = ab.split_at(ab.len() / 2);
    let (c, d) = cd.split_at(cd.len() / 2);
    [a, b, c, d]
}

fn radix4(xr: &[f32], xi: &[f32], yr: &mut [f32], yi: &mut [f32], s: usize, tw: &[[f32; 6]]) {
    let [ar, br, cr, dr] = quarters(xr);
    let [ai, bi, ci, di] = quarters(xi);
    for (p, (w, (yr, yi))) in tw
        .iter()
        .zip(yr.chunks_exact_mut(4 * s).zip(yi.chunks_exact_mut(4 * s)))
        .enumerate()
    {
        let r = p * s..(p + 1) * s;
        let (ar, br, cr, dr) = (
            &ar[r.clone()],
            &br[r.clone()],
            &cr[r.clone()],
            &dr[r.clone()],
        );
        let (ai, bi, ci, di) = (&ai[r.clone()], &bi[r.clone()], &ci[r.clone()], &di[r]);
        let (y0r, y1r, y2r, y3r) = quarters_mut(yr, s);
        let (y0i, y1i, y2i, y3i) = quarters_mut(yi, s);
        for q in 0..s {
            let (pr, pi) = (ar[q] + cr[q], ai[q] + ci[q]);
            let (mr, mi) = (ar[q] - cr[q], ai[q] - ci[q]);
            let (qr, qi) = (br[q] + dr[q], bi[q] + di[q]);
            // −j·(b − d)
            let (jr, ji) = (bi[q] - di[q], dr[q] - br[q]);
            y0r[q] = pr + qr;
            y0i[q] = pi + qi;
            let (tr, ti) = (mr + jr, mi + ji);
            y1r[q] = tr * w[0] - ti * w[1];
            y1i[q] = tr * w[1] + ti * w[0];
            let (tr, ti) = (pr - qr, pi - qi);
            y2r[q] = tr * w[2] - ti * w[3];
            y2i[q] = tr * w[3] + ti * w[2];
            let (tr, ti) = (mr - jr, mi - ji);
            y3r[q] = tr * w[4] - ti * w[5];
            y3i[q] = tr * w[5] + ti * w[4];
        }
    }
}

type Four<'a> = (&'a mut [f32], &'a mut [f32], &'a mut [f32], &'a mut [f32]);

fn quarters_mut(y: &mut [f32], s: usize) -> Four<'_> {
    let (a, rest) = y.split_at_mut(s);
    let (b, rest) = rest.split_at_mut(s);
    let (c, d) = rest.split_at_mut(s);
    (a, b, c, &mut d[..s])
}

fn last_radix2(xr: &[f32], xi: &[f32], yr: &mut [f32], yi: &mut [f32]) {
    let h = xr.len() / 2;
    for (x, y) in [(xr, yr), (xi, yi)] {
        let (a, b) = x.split_at(h);
        let (u, v) = y.split_at_mut(h);
        for i in 0..h {
            u[i] = a[i] + b[i];
            v[i] = a[i] - b[i];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fft::Fft;
    use crate::kernel::Rng;

    #[test]
    fn agrees_with_the_plain_fft() {
        for bits in 2..13 {
            let n = 1 << bits;
            let mut rng = Rng::new(3);
            let x: Vec<f32> = (0..n).map(|_| rng.bipolar()).collect();
            let y: Vec<f32> = (0..n).map(|_| rng.bipolar()).collect();
            let (mut ar, mut ai) = (x.clone(), y.clone());
            Fft::new(n).forward(&mut ar, &mut ai);
            let (mut br, mut bi) = (x.clone(), y.clone());
            let mut fast = Fast::new(n);
            fast.forward(&mut br, &mut bi);
            for i in 0..n {
                assert!(
                    (ar[i] - br[i]).abs() < 2e-3 && (ai[i] - bi[i]).abs() < 2e-3,
                    "{n} at {i}"
                );
            }
            fast.inverse(&mut br, &mut bi);
            assert!(br.iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-5), "{n}");
        }
    }

    #[test]
    #[ignore = "timing"]
    fn speed() {
        for n in [1024, 2048, 4096] {
            let mut f = Fast::new(n);
            let (mut a, mut b) = (vec![0.3; n], vec![0.1; n]);
            let mut best = f64::MAX;
            for _ in 0..500 {
                let t = std::time::Instant::now();
                f.forward(&mut a, &mut b);
                best = best.min(t.elapsed().as_secs_f64());
                a.fill(0.3);
            }
            println!("{n}: {:.1} us", best * 1e6);
        }
    }
}
