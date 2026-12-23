//! What a voice is made of when it is taken apart: a few signals between the
//! `words`, `cords` and `throat` kernels, named after the parts of a mouth.
//!
//! | signal | range | |
//! |---|---|---|
//! | `note` | MIDI | what the vocal cords sing, with slides and vibrato |
//! | `voice` | 0 … about 1 | how strongly they swing; 0 is silence or whisper |
//! | `press` | 0 … 1 | 0 loose and breathy, 0.5 normal, 1 pressed |
//! | `breath` | 0 … about 1 | air that hisses through them |
//! | `jaw` | 0 … 1 | shut to wide open: the first formant |
//! | `tongue` | 0 … 1 | back to front: the second formant |
//! | `lips` | 0 … 1 | pursed to spread: the third formant |
//! | `nose` | 0 … 1 | how much sound goes through the nose |
//! | `shut` | 0 … 1 | 1: the mouth is closed, only a hum gets out |
//! | `consonants` | audio | hiss of s, sh, f, bursts of t, k, p |
//! | `creak` | 0 … 1 | cords that swing slowly and unevenly |
//!
//! They may go a little beyond their range. The scales are those of the
//! average man; the size of a throat is put on in the throat, so the same
//! movements work for a bass and for a child. Whoever makes these signals
//! (written words, a microphone, an LFO) can drive whoever takes them.

/// log2 Hz of the first three formants at position 0.
const LOW: [f32; 3] = [7.965_784, 9.228_819, 10.643_856];
/// Octaves from 0 to 1: 250–1000 Hz, 600–2400 Hz, 1600–3200 Hz.
const SPAN: [f32; 3] = [2.0, 2.0, 1.0];
/// Octaves all formants move for a size of 1 (a man is −0.5, a woman 0.5).
pub const SIZE_OCTAVES: f32 = 0.225;
/// The size at which the scales above hold.
pub const MAN: f32 = -0.5;

/// log2 Hz of the first three formants for jaw, tongue and lips.
pub fn formants(position: [f32; 3], size: f32) -> [f32; 3] {
    std::array::from_fn(|i| LOW[i] + SPAN[i] * position[i] + SIZE_OCTAVES * (size - MAN))
}

/// Jaw, tongue and lips for the first three formants (log2 Hz) of a throat of
/// this size.
pub fn position(formants: [f32; 3], size: f32) -> [f32; 3] {
    std::array::from_fn(|i| (formants[i] - LOW[i] - SIZE_OCTAVES * (size - MAN)) / SPAN[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let hz = |p, s| formants(p, s).map(f32::exp2);
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a / b - 1.0).abs() < 1e-3);
        assert!(near(hz([0.0; 3], MAN), [250.0, 600.0, 1600.0]));
        assert!(near(hz([1.0; 3], MAN), [1000.0, 2400.0, 3200.0]));
        for size in [-1.0, 0.5, 1.0] {
            let p = [0.3, 0.8, 0.45];
            let back = position(formants(p, size), size);
            assert!(p.iter().zip(back).all(|(a, b)| (a - b).abs() < 1e-4), "{back:?}");
        }
        assert!(hz([0.5; 3], 1.0)[0] > 1.2 * hz([0.5; 3], MAN)[0], "a child has high formants");
    }
}
