//! Ready-made singers.

/// A voice character: values for the `singer` ports it cares about.
#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub name: &'static str,
    pub blurb: &'static str,
    /// Comfortable range as MIDI notes.
    pub range: (u8, u8),
    pub ports: &'static [(&'static str, f32)],
}

impl Preset {
    pub fn get(&self, port: &str) -> Option<f32> {
        self.ports.iter().find(|p| p.0 == port).map(|p| p.1)
    }
}

macro_rules! voice {
    ($name:literal, $blurb:literal, $range:expr, breath $br:literal, vib $v:literal $r:literal $d:literal,
     tension $t:literal, gender $g:literal, bright $b:literal, growl $gr:literal, drift $dr:literal, ring $ri:literal, scoop $s:literal,
     phrasing $ph:literal, attack $at:literal, register $re:literal, breaths $bs:literal) => {
        Preset {
            name: $name,
            blurb: $blurb,
            range: $range,
            ports: &[
                ("breath", $br),
                ("vibrato", $v),
                ("vibrato rate", $r),
                ("vibrato delay", $d),
                ("tension", $t),
                ("gender", $g),
                ("brightness", $b),
                ("growl", $gr),
                ("drift", $dr),
                ("ring", $ri),
                ("scoop", $s),
                ("phrasing", $ph),
                ("attack", $at),
                ("register", $re),
                ("breaths", $bs),
            ],
        }
    };
}

#[rustfmt::skip]
pub const PRESETS: &[Preset] = &[
    voice!("Ada", "soft alto, close to the microphone", (53, 74),
        breath 0.30, vib 0.22 5.4 0.45, tension 0.35, gender 0.42, bright 0.0, growl 0.0, drift 0.35, ring 0.15, scoop 0.40,
        phrasing 0.80, attack 0.80, register 0.80, breaths 0.70),
    voice!("Milo", "clear tenor lead", (48, 69),
        breath 0.12, vib 0.30 5.6 0.40, tension 0.55, gender -0.38, bright 0.05, growl 0.0, drift 0.35, ring 0.45, scoop 0.35,
        phrasing 0.70, attack 0.90, register 0.70, breaths 0.50),
    voice!("Wren", "airy pop soprano, tuned tight", (55, 77),
        breath 0.38, vib 0.12 5.8 0.60, tension 0.45, gender 0.58, bright 0.25, growl 0.0, drift 0.15, ring 0.10, scoop 0.08,
        phrasing 0.50, attack 0.80, register 0.70, breaths 0.80),
    voice!("Bram", "deep bass", (36, 60),
        breath 0.10, vib 0.28 5.0 0.45, tension 0.50, gender -0.85, bright 0.05, growl 0.03, drift 0.35, ring 0.45, scoop 0.40,
        phrasing 0.70, attack 0.90, register 0.40, breaths 0.40),
    voice!("Sprite", "small and bright, like a child", (60, 84),
        breath 0.20, vib 0.05 6.2 0.80, tension 0.40, gender 1.0, bright 0.10, growl 0.0, drift 0.45, ring 0.0, scoop 0.30,
        phrasing 0.50, attack 0.70, register 0.30, breaths 0.50),
    voice!("Rook", "rough rock voice", (45, 67),
        breath 0.22, vib 0.22 5.5 0.50, tension 0.80, gender -0.50, bright 0.15, growl 0.45, drift 0.45, ring 0.45, scoop 0.55,
        phrasing 0.80, attack 1.00, register 0.20, breaths 0.80),
    voice!("Juno", "belting pop alto", (53, 76),
        breath 0.10, vib 0.32 5.7 0.45, tension 0.80, gender 0.40, bright 0.15, growl 0.04, drift 0.30, ring 0.30, scoop 0.40,
        phrasing 0.80, attack 1.00, register 0.40, breaths 0.60),
];

/// Four sections for a choir: use several lanes of each.
#[rustfmt::skip]
pub const CHOIR: &[Preset] = &[
    voice!("Choir soprano", "section voice, high", (60, 81),
        breath 0.25, vib 0.35 5.7 0.25, tension 0.35, gender 0.55, bright -0.05, growl 0.0, drift 0.9, ring 0.15, scoop 0.30,
        phrasing 0.50, attack 0.50, register 0.70, breaths 0.35),
    voice!("Choir alto", "section voice, middle", (53, 74),
        breath 0.22, vib 0.30 5.5 0.25, tension 0.35, gender 0.35, bright -0.05, growl 0.0, drift 0.9, ring 0.15, scoop 0.30,
        phrasing 0.50, attack 0.50, register 0.70, breaths 0.35),
    voice!("Choir tenor", "section voice, tenor", (48, 69),
        breath 0.18, vib 0.32 5.4 0.25, tension 0.42, gender -0.40, bright -0.05, growl 0.0, drift 0.9, ring 0.45, scoop 0.30,
        phrasing 0.50, attack 0.50, register 0.70, breaths 0.35),
    voice!("Choir bass", "section voice, low", (38, 60),
        breath 0.15, vib 0.28 5.1 0.25, tension 0.42, gender -0.75, bright -0.05, growl 0.0, drift 0.9, ring 0.45, scoop 0.30,
        phrasing 0.50, attack 0.50, register 0.40, breaths 0.35),
];

/// Find a preset by name, any case.
pub fn preset(name: &str) -> Option<&'static Preset> {
    PRESETS.iter().chain(CHOIR).find(|p| p.name.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn values_fit_the_ports() {
        let def = crate::find("singer").unwrap();
        for p in PRESETS.iter().chain(CHOIR) {
            for (name, v) in p.ports {
                let port = def.inputs.iter().find(|i| i.name == *name).unwrap();
                assert!((port.min..=port.max).contains(v), "{}: {name} {v}", p.name);
            }
        }
        assert_eq!(preset("wren").unwrap().name, "Wren");
    }
}
