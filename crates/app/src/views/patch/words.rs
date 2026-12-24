//! Everyday and trade words for parts, for searching. What the part's own
//! name says already isn't repeated here.

use innards_engine::{NodeKind, Prim};

/// Words for a part.
pub fn of(k: &NodeKind) -> String {
    match k {
        NodeKind::Prim(Prim::Const(_)) => also("const").into(),
        NodeKind::Prim(Prim::Param(_)) => also("param").into(),
        NodeKind::Prim(Prim::Circuit { circuit, .. }) => circuit_words(&circuit.name.to_lowercase()).into(),
        NodeKind::Prim(p) => also(&p.name()).into(),
        _ => String::new(),
    }
}

fn circuit_words(name: &str) -> &'static str {
    match name {
        n if n.contains("filter") || n.contains("ladder") => "vcf lowpass low pass",
        "low-pass gate" => "lpg vcf vca lowpass pluck bongo light ldr photoresistor opto",
        n if n.contains("fuzz") || n.contains("screamer") || n.contains("clip") => "distortion overdrive",
        n if n.contains("tone") || n.contains("stack") => "eq treble bass",
        _ => "",
    }
}

/// How well `q` (lower case) fits these words: a word that starts with it,
/// or all of its words in any order. 0..1.
pub fn fit(q: &str, words: &str) -> Option<f32> {
    let words = words.to_lowercase();
    let starts = |w: &str| words.starts_with(w) || words.contains(&format!(" {w}"));
    if starts(q) {
        let place = words.find(q).unwrap_or(0) as f32;
        let whole = words.split(' ').any(|w| w == q);
        return Some((if whole { 1.0 } else { 0.8 }) - (place / 400.0).min(0.3));
    }
    let all: Vec<&str> = q.split_whitespace().filter(|w| w.len() > 1).collect();
    (all.len() > 1 && all.iter().all(|w| starts(w))).then_some(0.4)
}

/// By the short name of a primitive or kernel.
fn also(kind: &str) -> &'static str {
    match kind {
        "osc" => "vco waveform wave sine saw sawtooth square pulse triangle tone generator",
        "supersaw" => "detuned saws unison trance hoover wide",
        "wavetable" => "morphing waves digital scan",
        "op" => "fm operator phase modulation sine",
        "fm4" => "fm synth operators bell electric piano",
        "additive" => "partials harmonics organ drawbars",
        "chaos" => "random lorenz unpredictable strange attractor drift",
        "noise" => "random hiss white pink wind",
        "pulse.train" => "clock metronome geiger impulse trigger",
        "click" => "impulse tick transient exciter",
        "lfo" => "low frequency oscillator vibrato tremolo wobble modulation random movement",
        "adsr" => "envelope generator eg contour attack decay sustain release",
        "ahd" => "envelope generator eg percussive drum decay attack hold pluck",
        "env.points" => "envelope breakpoint shape curve multi-stage",
        "steps" => "sequencer pattern arpeggio notes melody ratchet rhythm",
        "s&h" => "random stepped sample and hold",
        "slew" => "smooth glide portamento lag slide",
        "quantize" => "scale notes tune key",
        "string" => "pluck guitar karplus harp",
        "bow" => "violin cello",
        "reed" => "clarinet saxophone organ pipe blow",
        "flute" => "blow pipe wind",
        "modal" => "bell marimba vibraphone mallet resonator metal wood glass",
        "membrane" => "drum tom kick skin",
        "sampler" => "sample player audio file",
        "slicer" => "sample loop chop breakbeat",
        "granular" => "grains cloud texture sample",
        "singer" => "vocal choir speech",
        "words" => "lyrics singer syllables speech",
        "cords" => "vocal voice glottis larynx singer",
        "throat" => "vocal voice formant vowel tract overtone singer mouth",
        "svf" => "lowpass highpass bandpass low pass high pass band pass notch vcf cutoff",
        "ladder" => "filter vcf analog fat cutoff lowpass low pass",
        "acid" => "filter vcf squelch cutoff lowpass low pass",
        "comb" => "resonator flanger metallic",
        "formant" => "vowel talk speech mouth",
        "eq8" => "equalizer eq parametric tone",
        "eqband" => "equalizer eq bell shelf",
        "tilt" => "tone bright dark equalizer",
        "crossover" => "multiband split bands",
        "dcblock" => "highpass offset clean",
        "allpass" => "diffusion phase reverb",
        "comp" => "compressor compression punch",
        "glue" => "bus compressor compression",
        "limiter" => "loud maximizer ceiling protect",
        "gate" => "noise gate expander silence",
        "sat" => "distortion overdrive warm tube drive",
        "clipper" => "distortion hard clip loud",
        "duck" => "sidechain side chain pump",
        "follow" => "level detector loudness amplitude sidechain envelope",
        "delay" => "echo time wait",
        "echo" => "delay tape dub repeats",
        "chorus" => "wide detune thicken",
        "ensemble" => "strings chorus wide",
        "phaser" => "swirl sweep",
        "rotary" => "organ spinning",
        "tremolo" => "pan autopan wobble volume",
        "lofi" => "bitcrusher crush bits sample rate",
        "stutter" => "repeat glitch ratchet",
        "plate" | "hall" | "room" | "spring" | "nonlin" | "shimmer" | "convolve" => "reverb space echo tail",
        "pitch.shift" => "transpose octave harmonizer",
        "freqshift" => "ring modulator detune barber pole",
        "autotune" => "tune vocal correction",
        "const" => "constant value fixed",
        "param" => "control dial macro parameter",
        "mul" => "vca gain volume ring modulation amplifier attenuate level",
        "add" => "mix sum plus offset",
        "sub" => "minus difference invert",
        "div" => "ratio",
        "gt" => "compare threshold gate comparator",
        "select" => "switch if choose route",
        "mix" => "crossfade blend fade",
        "clamp" => "limit range",
        "tanh" => "distortion saturate soft clip drive",
        "abs" => "rectify octave up full wave",
        "wrap" => "saw modulo fraction",
        "sin" => "sine shaper wavefolder",
        "floor" => "round steps quantize",
        "exp2" => "octaves to ratio exponential pitch",
        "log2" => "logarithm octaves",
        "z⁻¹" => "feedback loop sample delay",
        "voice.random" => "random note humanize drift",
        "voice.note" => "key pitch midi",
        "voice.gate" => "key held note on",
        "voice.trig" => "key struck note on start",
        "voice.vel" => "how hard dynamics",
        "voice.pressure" => "aftertouch",
        "voice.sum" => "poly to mono mix voices polyphony",
        "beat" => "clock time position transport",
        "tempo" => "bpm speed clock",
        _ => "",
    }
}
