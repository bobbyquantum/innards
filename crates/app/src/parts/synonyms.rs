//! Other words for things: what people type who know them from elsewhere.

/// By device id. Single words, lower case; the first ones fit best.
const DEVICES: &[(&str, &str)] = &[
    ("prism", "synthesizer wavetable subtractive poly analog analogue pluck"),
    ("haze", "supersaw super saw trance unison edm hypersaw detuned"),
    ("glass", "fm operator ep"),
    ("subline", "sub reese wobble dubstep mono"),
    ("squelch", "303 acid"),
    ("laddermono", "monosynth sub analog analogue"),
    ("drawbar", "organ church"),
    ("chip", "8bit 8-bit chiptune game arcade"),
    ("tangle", "noise drone modular weird"),
    ("silk", "strings ensemble analog"),
    ("kindred", "strings resonance sympathetic pad harp ambient evolving"),
    ("singer", "voice vocal vocals sing singing lyrics words"),
    ("anatomy", "voice vocal throat mouth tongue overtone formant monster singer lyrics words"),
    ("singer.live", "voice vocal vocals sing singing lyrics words"),
    ("puppet", "voice vocal follow mimic steer microphone sing singing morph change"),
    ("mouthwah", "wah talkbox mouth voice filter pedal"),
    ("steel", "guitar pedal lap slide dobro resonator bottleneck country americana"),
    ("brushes", "drums kit snare jazz country soft"),
    ("choral", "choir vocal vocals voices singing"),
    ("popvox", "vocal vocals autotune auto-tune singer singing pop lyrics words"),
    ("talkbox", "vocoder vocal robot"),
    ("grand", "piano acoustic classical upright"),
    ("tines", "piano ep epiano electric"),
    ("reeds", "piano ep epiano electric"),
    ("clavi", "funk"),
    ("harpsi", "harpsichord cembalo baroque"),
    ("celesta", "musicbox toy glockenspiel"),
    ("strum", "guitar acoustic electric ukulele chords banjo mandolin"),
    ("upright", "bass guitar double contrabass acoustic slap fretless"),
    ("contrabass", "double bass upright acoustic jazz walking contrabass standup"),
    ("bowed", "violin viola cello fiddle strings"),
    ("ensemble.strings", "violins orchestra orchestral strings cinematic"),
    ("wind", "flute sax saxophone clarinet recorder pan"),
    ("horns", "trumpet trombone brass horn tuba"),
    ("sitar", "tanpura india drone"),
    ("mallets", "marimba xylophone vibraphone vibes kalimba glockenspiel"),
    ("bells", "bell gong bowl tubular church"),
    ("kit", "drums drum drumkit acoustic beat rock"),
    ("kit.tight", "drums drum drumkit funk beat dry"),
    ("kit.room", "drums drum drumkit rock beat acoustic"),
    ("kit.dusty", "drums drum drumkit lofi lo-fi hiphop hip-hop boombap beat"),
    ("kit.eight", "808 drums drum machine trap hiphop hip-hop beat"),
    ("kit.nine", "909 drums drum machine house techno beat"),
    ("kit.break", "drums drum breakbeat breaks jungle dnb amen beat"),
    ("kit.metal", "drums drum drumkit rock beat"),
    ("kit.glitch", "drums drum idm clicks electronic beat"),
    ("kit.perc", "drums drum bongo conga congas shaker tambourine percussion"),
    ("thump", "drums drum machine kick 909 808 electronic synth"),
    ("breadboard", "drums drum machine 808 analog analogue circuit"),
    ("sampler", "sample ep piano keys"),
    ("slices", "sample chop slicer slice break loop"),
    ("grains", "granular sample texture"),
    ("deck", "tape loop sample varispeed"),
    ("eq", "equalizer equaliser parametric tone lowcut highpass lowpass"),
    ("comp", "compressor compression"),
    ("glue", "bus compressor compression"),
    ("limiter", "maximizer maximiser loud loudness brickwall"),
    ("gate", "noisegate noise"),
    ("transient", "attack punch shaper"),
    ("squash", "ott multiband compressor compression"),
    ("sat", "saturation distortion drive warm tube"),
    ("clip", "clipper softclip hardclip distortion"),
    ("utility", "gain volume mono stereo pan width phase"),
    ("duck", "sidechain side-chain pump pumping ducking"),
    ("channel", "strip console eq compressor"),
    ("master", "mastering loudness maximizer limiter"),
    ("chorus", "widen doubling"),
    ("phaser", "phase swirl"),
    ("rotary", "speaker organ"),
    ("tremolo", "autopan pan vibrato"),
    ("tape", "saturation wow flutter cassette warm"),
    ("vinyl", "crackle record lofi lo-fi dust"),
    ("lofi", "lo-fi bitcrusher bitcrush crush downsample 8bit"),
    ("filter", "lowpass highpass sweep cutoff lfo"),
    ("stutter", "glitch repeat gate tapestop buffer"),
    ("echo", "delay repeat pingpong ping-pong"),
    ("taps", "delay multitap echo"),
    ("dub", "delay echo reggae"),
    ("plate", "reverb verb vocal"),
    ("hall", "reverb verb space ambience big"),
    ("room", "reverb verb ambience small"),
    ("spring", "reverb verb surf guitar"),
    ("gated", "reverb verb reverse eighties 80s"),
    ("shimmer", "reverb verb octave ambient"),
    ("convolve", "convolution impulse ir reverb verb"),
    ("cloud", "granular reverb verb ambient texture"),
    ("tune", "autotune auto-tune autotuner pitch correction correct vocal tuning"),
    ("vocal", "vocals voice autotune auto-tune voice channel chain"),
    ("choir", "harmonizer harmoniser harmony vocals"),
    ("shift", "pitchshift pitchshifter transpose pitch detune"),
    ("octaver", "octave sub pitch"),
    ("freqshift", "frequency shifter"),
    ("vocoder", "robot voice talkbox"),
    ("freeze", "sustain hold drone pad"),
    ("denoise", "noise hum hiss reduction clean"),
    ("mangle", "glitch destroy distortion multi"),
    ("cleanamp", "amplifier guitar cabinet cab"),
    ("crunchamp", "amplifier guitar cabinet cab distortion overdrive rock"),
    ("highgain", "amplifier guitar cabinet cab distortion metal"),
    ("bassamp", "amplifier bass guitar cabinet cab"),
    ("overdrive", "drive distortion pedal guitar"),
    ("distortion", "dist drive pedal guitar"),
    ("germanium", "fuzz distortion pedal guitar"),
    ("silicon", "fuzz distortion pedal guitar"),
    ("octavefuzz", "distortion pedal guitar"),
    ("wah", "autowah pedal guitar"),
    ("valves", "tube tubes saturation distortion warm preamp"),
    ("transistors", "fet preamp saturation distortion"),
    ("fetcomp", "compressor compression 1176 limiter"),
    ("circuitfilter", "lowpass ladder analog analogue"),
];

/// Everything else a device goes by.
pub fn of(device: &str) -> &'static str {
    DEVICES.iter().find(|d| d.0 == device).map_or("", |d| d.1)
}

/// How well one typed word fits these names: 0 = not at all, 2 = one of the
/// first two, which say it best.
pub fn fit(names: &str, word: &str) -> i32 {
    match names.split(' ').position(|n| n.starts_with(word)) {
        Some(i) if i < 2 => 2,
        Some(_) => 1,
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_a_device() {
        for (id, names) in DEVICES {
            assert!(innards_devices::find(id).is_some(), "{id}");
            assert_eq!(*names, names.to_lowercase(), "{id}");
        }
    }
}
