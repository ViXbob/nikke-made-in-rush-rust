//! RUSH0003 plane transforms for complete blocks of 16 pixels.
//! SSE2 is part of the x86-64 baseline. Slice indexing bounds every
//! access, including when the image has a partial final block.
use std::arch::x86_64::*;

type Block = [u8; 16];

#[inline]
fn load(block: &Block) -> __m128i {
    // SAFETY: a Block contains exactly 16 readable bytes. No alignment required.
    unsafe { _mm_loadu_si128(block.as_ptr().cast()) }
}

#[inline]
fn store(block: &mut Block, value: __m128i) {
    // SAFETY: the exclusive borrow covers all 16 bytes of the unaligned store.
    unsafe { _mm_storeu_si128(block.as_mut_ptr().cast(), value) }
}

#[target_feature(enable = "sse2")]
pub(super) fn encode(rgba: &[u8], previous: &[u8], residuals: &mut [u8]) -> usize {
    let (current, _) = rgba.as_chunks::<16>();
    let (prior, _) = previous.as_chunks::<16>();
    let [g, r, b, a] = super::planes(residuals).map(|p| p.as_chunks_mut::<16>().0);
    // All packing inputs are in 0..=255. Byte arithmetic wraps exactly
    // like the scalar transform, including changes to the alpha channel.
    let mask = _mm_set1_epi16(255);
    let even = |x, y| _mm_packus_epi16(_mm_and_si128(x, mask), _mm_and_si128(y, mask));
    let odd = |x, y| _mm_packus_epi16(_mm_srli_epi16::<8>(x), _mm_srli_epi16::<8>(y));
    for i in 0..g.len() {
        let delta = |k: usize| _mm_sub_epi8(load(&current[4 * i + k]), load(&prior[4 * i + k]));
        let [d0, d1, d2, d3] = [0, 1, 2, 3].map(delta);
        // Split RGBA into RB and GA, then into individual planes.
        let (rb0, rb1) = (even(d0, d1), even(d2, d3));
        let (ga0, ga1) = (odd(d0, d1), odd(d2, d3));
        let green = even(ga0, ga1);
        store(&mut g[i], green);
        store(&mut r[i], _mm_sub_epi8(even(rb0, rb1), green));
        store(&mut b[i], _mm_sub_epi8(odd(rb0, rb1), green));
        store(&mut a[i], odd(ga0, ga1));
    }
    g.len() * 16
}

#[target_feature(enable = "sse2")]
pub(super) fn decode(residuals: &mut [u8], rgba: &mut [u8]) -> usize {
    let [g, r, b, a] = super::planes(residuals).map(|p| p.as_chunks::<16>().0);
    let (pixels, _) = rgba.as_chunks_mut::<16>();
    for i in 0..g.len() {
        let green = load(&g[i]);
        let red = _mm_add_epi8(load(&r[i]), green);
        let blue = _mm_add_epi8(load(&b[i]), green);
        let alpha = load(&a[i]);
        let rg0 = _mm_unpacklo_epi8(red, green);
        let rg1 = _mm_unpackhi_epi8(red, green);
        let ba0 = _mm_unpacklo_epi8(blue, alpha);
        let ba1 = _mm_unpackhi_epi8(blue, alpha);
        let changes = [
            _mm_unpacklo_epi16(rg0, ba0),
            _mm_unpackhi_epi16(rg0, ba0),
            _mm_unpacklo_epi16(rg1, ba1),
            _mm_unpackhi_epi16(rg1, ba1),
        ];
        for (block, delta) in pixels[4 * i..4 * i + 4].iter_mut().zip(changes) {
            let restored = _mm_add_epi8(load(block), delta);
            store(block, restored);
        }
    }
    g.len() * 16
}
