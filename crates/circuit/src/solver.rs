//! The real-time circuit simulator.
//!
//! Per (oversampled) step: gather history currents and inputs, multiply by
//! the reduced network matrix (see [`crate::mna`]) to get what the junctions
//! would see with no device current, find the device currents by Newton's
//! method, then read capacitor voltages and outputs. Turning a pot is a
//! rank-one correction of the matrix per track segment, cheap enough to do
//! on every sample. Photoresistors are slow against the sound, so for the
//! length of a frame they are taken for the resistance they had at its start,
//! and then moved like a pot.

use crate::device::Photocell;
use crate::mna::{self, Key, Shaft, System, Term};
use crate::model::{Circuit, PartKind};
use crate::net::{self, Netlist};
use crate::oversample::Halfband;

mod core;
mod state;

use self::core::{Core, Snapshot};

/// Trapezoidal integration rings at the Nyquist frequency when a stiff
/// circuit is hit by an edge. This much damping (1 = none, 0 = backward
/// Euler) kills the ringing within a fraction of a millisecond and costs
/// under 0.1 dB at the top of the audio band.
const BETA: f64 = 0.96;
/// Pots follow their port with this time constant, seconds: fast enough for
/// envelopes and audio-rate wobble, slow enough to hide stepped values.
const POT_SECONDS: f64 = 0.4e-3;
/// A turning pot is worth a new matrix once a conductance is off by this
/// part: a sixth of a hundredth of a decibel. Slow sweeps need one only every
/// few samples.
const POT_STEP: f64 = 2e-4;
/// The same for a photoresistor: what this leaves out is 80 dB below the
/// sound (five times as much would be 67 dB below).
const CELL_STEP: f64 = 2e-4;
/// A photoresistor is at rest when its conductance moves by less than a
/// hundredth of itself, or of these siemens, while everything else is still.
const GLIMMER: f64 = 1e-8;
/// Frames between updates of the voltages and currents shown in the UI.
const PROBE_FRAMES: usize = 64;
/// Corner of the DC blocker on `ac` outputs, hertz.
const AC_HZ: f64 = 4.0;
/// Inputs are limited to this many times nominal.
const INPUT_LIMIT: f32 = 100.0;
/// A thermal whisper on the inputs, relative to full scale (−160 dB), so
/// that resonant circuits have something to start oscillating from.
const NOISE: f64 = 1e-8;
/// A circuit that nobody plays costs nothing: with silent inputs, untouched
/// pots, outputs below this level (−90 dB) and no voltage inside moving by
/// more than `STILL` volts for `REST_SECONDS`, it is frozen until something
/// happens. The wait is long enough for an oscillator to grow out of the
/// noise.
const HUSH: f32 = 3e-5;
const STILL: f64 = 5e-4;
const REST_SECONDS: f32 = 1.0;
/// Frame within a probe period at which stillness is looked at a second
/// time, so that no oscillation in step with the period goes unnoticed.
const SECOND_LOOK: usize = 23;

/// What Newton's method has been up to since the last `reset`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NewtonStats {
    /// Circuit steps taken (frames × oversampling).
    pub steps: u64,
    pub iterations: u64,
    /// Most iterations spent on one step.
    pub worst: u32,
    /// Steps that plain Newton iteration didn't solve: a sharp edge, or a
    /// trigger or oscillator flipping over.
    pub fallbacks: u64,
    /// Steps given up on and bridged with a linear guess.
    pub unconverged: u64,
    /// Times the state went bad and was restored.
    pub recoveries: u64,
}

/// Is there anything to compute?
#[derive(Clone, Debug, Default)]
struct Rest {
    /// Something happened on an input or output since the last look.
    stirred: bool,
    /// Looks in a row that found nothing moving.
    calm: u32,
    /// … after which the circuit is frozen.
    patience: u32,
    /// Voltages at the start of the calm.
    since: Vec<f64>,
}

impl Rest {
    fn frozen(&self) -> bool {
        self.calm > self.patience
    }
}

impl NewtonStats {
    pub fn average(&self) -> f64 {
        self.iterations as f64 / self.steps.max(1) as f64
    }
}

/// A pot in motion.
#[derive(Clone, Debug)]
struct Pot {
    shaft: Shaft,
    /// Index into the circuit's input ports.
    port: usize,
    at: f64,
}

/// A photoresistor on its way.
#[derive(Clone, Debug)]
struct Cell {
    made: mna::Cell,
    /// See [`Photocell`].
    at: f64,
    /// Light since the frame began, summed over its steps.
    light: f64,
    /// `at` in the resting state, and when the circuit was last seen healthy.
    dc: f64,
    good: f64,
    /// Conductance at the start of a calm.
    since: f64,
}

#[derive(Clone, Debug)]
struct Out {
    part: u32,
    gain: f64,
    ac: bool,
    /// DC blocker's estimate, volts × gain.
    dc: f64,
    filters: [Halfband; 3],
    /// The latest output.
    last: f32,
}

/// One running circuit. Build it on the host thread; [`process`] and
/// everything else marked so is real-time safe.
///
/// [`process`]: CircuitSim::process
#[derive(Clone)]
pub struct CircuitSim {
    core: Core,
    netlist: Netlist,
    pots: Vec<Pot>,
    cells: Vec<Cell>,
    /// Seconds per frame.
    frame_seconds: f64,

    oversample: usize,
    /// Per audio input.
    ups: Vec<[Halfband; 3]>,
    up_buf: Vec<[f64; 4]>,
    outs: Vec<Out>,
    down_buf: Vec<[f64; 4]>,
    latency: usize,
    noise: u32,
    pot_coef: f64,
    /// [`POT_STEP`], or 0 to follow every movement.
    pot_step: f64,
    /// [`CELL_STEP`], likewise.
    cell_step: f64,
    ac_coef: f64,
    /// Pots jump to their port's value on the first frame.
    primed: bool,

    keys: Vec<Key>,
    port_keys: Vec<Key>,
    dc: Snapshot,
    last_good: Snapshot,
    recent_recoveries: u32,

    // Display.
    x: Vec<f64>,
    nodes: usize,
    terms: Vec<(usize, Term)>,
    part_terminal: Vec<Option<(usize, f32)>>,
    probe_wait: usize,
    /// All injections, pot corrections included.
    push: Vec<f64>,
    seg_amps: Vec<f64>,
    node_volts: Vec<f64>,
    terminal_sums: Vec<f64>,
    volts: Vec<f32>,
    peaks: Vec<f32>,
    rest: Rest,
    terminal_amps: Vec<f32>,
    part_amps: Vec<f32>,
}

/// Largest circuits accepted.
const MAX_NODES: usize = 400;
const MAX_PORTS: usize = 96;
/// Capacitors, coils and the tracks of pots together.
const MAX_MEMORIES: usize = 800;

impl CircuitSim {
    /// Build a simulator for `circuit`, resting at its DC operating point
    /// with every pot at its `set`. `oversample` is 1, 2 or 4. Host thread.
    pub fn new(circuit: &Circuit, sample_rate: f32, oversample: u32) -> Result<Self, String> {
        // Every step here takes far more memory than the one before, so each
        // is preceded by its own question: files come from strangers.
        if let Some(why) = circuit.too_large() {
            return Err(why);
        }
        let netlist = net::nets(circuit);
        let extra = circuit.parts.iter().filter(|p| matches!(p.kind, PartKind::OpAmp { .. } | PartKind::Transformer { .. }));
        let nodes = netlist.count + extra.count();
        if nodes > MAX_NODES {
            return Err(format!("circuit is too large ({nodes} nets)"));
        }
        let sys = System::new(circuit, &netlist);
        let memories = sys.states.len() + sys.seg_count();
        if sys.ports.len() > MAX_PORTS || memories > MAX_MEMORIES {
            return Err(format!("circuit is too large ({} junctions, {memories} capacitors, coils and pots)", sys.ports.len()));
        }
        let oversample = match oversample {
            0 | 1 => 1,
            2 | 3 => 2,
            _ => 4,
        };
        let sample_rate = if sample_rate.is_finite() { sample_rate.clamp(4e3, 1e6) } else { 48e3 };
        let h = 1.0 / (sample_rate as f64 * oversample as f64);

        let ports = circuit.inputs();
        let port_of = |part: u32| {
            let label = circuit.part(part).map_or("", |p| p.label.as_str());
            ports
                .iter()
                .enumerate()
                .skip(sys.inputs.len())
                .find(|(_, p)| p.part == part || (!label.is_empty() && p.name == label))
                .map_or(usize::MAX, |(i, _)| i)
        };
        let pots: Vec<Pot> = sys
            .shafts
            .iter()
            .map(|s| {
                let port = port_of(s.part);
                // The gang's leader decides where they all rest.
                let set = ports.get(port).map_or(s.set, |p| p.default as f64);
                Pot {
                    at: unit(set as f32, 0.5),
                    port,
                    shaft: s.clone(),
                }
            })
            .collect();

        let mut seg_set = vec![0.0; sys.seg_count()];
        for p in &pots {
            for (seg, k) in p.shaft.segs.iter().zip(p.shaft.conductances(p.at)) {
                if let Some(seg) = seg {
                    seg_set[*seg] = k;
                }
            }
        }
        let mut core = Core::new(&sys);
        let resting = settle_with_cells(&mut core, &sys, &mut seg_set)?;

        // The running matrix is corrected from mid-travel settings.
        let mut seg_ref = seg_set.clone();
        for p in &pots {
            for seg in p.shaft.segs.into_iter().flatten() {
                seg_ref[seg] = 4.0 / p.shaft.ohms;
            }
        }
        for c in &sys.cells {
            // In the middle between dark and lit, as resistances go.
            seg_ref[c.seg] = (c.law.conductance(0.0) * c.law.conductance(1.0)).sqrt();
        }
        let reduced = sys.reduce(h, BETA, &seg_ref)?;
        core.load(&sys, &reduced, h, BETA, &seg_ref);
        core.settle_tilts();
        core.stats = NewtonStats::default();

        let halfbands = [
            // 20 kHz to 28 kHz at a base rate of 48k, then a gentler one.
            Halfband::new(1.0 / 12.0),
            Halfband::new(0.2),
            Halfband::new(0.2),
        ];
        let delay = match oversample {
            1 => 0.0,
            2 => 2.0 * halfbands[0].delay(),
            _ => 2.0 * halfbands[0].delay() + halfbands[1].delay(),
        };
        let outs: Vec<Out> = sys
            .outputs
            .iter()
            .map(|o| Out {
                part: o.part,
                gain: o.gain,
                ac: o.ac,
                dc: 0.0,
                last: 0.0,
                filters: halfbands,
            })
            .collect();
        let part_terminal = main_terminals(circuit, &netlist);
        let dc = Snapshot::of(&core);
        let mut sim = CircuitSim {
            oversample,
            ups: vec![halfbands; sys.inputs.len()],
            up_buf: vec![[0.0; 4]; sys.inputs.len()],
            down_buf: vec![[0.0; 4]; outs.len()],
            outs,
            latency: delay.round() as usize,
            noise: 1,
            pot_step: POT_STEP,
            cell_step: CELL_STEP,
            frame_seconds: 1.0 / sample_rate as f64,
            pot_coef: 1.0 - (-1.0 / (POT_SECONDS * sample_rate as f64)).exp(),
            ac_coef: 1.0 - (-2.0 * std::f64::consts::PI * AC_HZ / sample_rate as f64).exp(),
            primed: false,
            keys: sys.states.iter().map(|s| s.key).collect(),
            port_keys: sys.ports.iter().map(|p| p.key).collect(),
            last_good: dc.clone(),
            dc,
            recent_recoveries: 0,
            x: reduced.x,
            nodes: sys.nodes,
            probe_wait: 0,
            push: vec![0.0; sys.cols()],
            seg_amps: vec![0.0; sys.seg_count()],
            node_volts: vec![0.0; sys.nodes],
            terminal_sums: vec![0.0; sys.terminals],
            volts: vec![0.0; netlist.count],
            peaks: vec![0.0; netlist.count],
            rest: Rest {
                patience: (2.0 * REST_SECONDS * sample_rate / PROBE_FRAMES as f32) as u32,
                since: vec![0.0; sys.states.len()],
                ..Default::default()
            },
            terminal_amps: vec![0.0; sys.terminals],
            part_amps: vec![0.0; circuit.parts.len()],
            part_terminal,
            terms: sys.terms,
            pots,
            cells: sys
                .cells
                .iter()
                .zip(resting)
                .map(|(c, at)| Cell { made: *c, at, light: 0.0, dc: at, good: at, since: 0.0 })
                .collect(),
            core,
            netlist,
        };
        sim.sync_pots();
        sim.sync_cells();
        sim.rest_filters();
        sim.probe();
        Ok(sim)
    }

    /// Back to the DC operating point found at construction. Real-time safe.
    pub fn reset(&mut self) {
        self.core.restore(&self.dc);
        self.core.save(&mut self.last_good);
        self.cells.iter_mut().for_each(|c| (c.at, c.good) = (c.dc, c.dc));
        self.sync_cells();
        self.core.stats = NewtonStats::default();
        self.recent_recoveries = 0;
        self.noise = 1;
        self.primed = false;
        self.rest.calm = 0;
        self.rest_filters();
        self.probe();
    }

    /// Delay added by the oversampling filters, in samples.
    pub fn latency(&self) -> usize {
        self.latency
    }

    /// The connectivity this simulator was built from; `net_voltages` and
    /// `terminal_currents` are indexed by it.
    pub fn netlist(&self) -> &Netlist {
        &self.netlist
    }

    /// Voltage of every net against ground, refreshed every 64 frames.
    pub fn net_voltages(&self) -> &[f32] {
        &self.volts
    }

    /// Largest recent |voltage| of every net, falling back over ~0.1 s.
    pub fn net_peaks(&self) -> &[f32] {
        &self.peaks
    }

    /// The main current through each part, amperes, indexed like
    /// `Circuit::parts`. Two-terminal parts and pots: from the first to the
    /// last terminal. Transistors and valves: collector, drain or plate
    /// current in its natural direction. Op-amps, rails, batteries and
    /// inputs: current delivered.
    pub fn part_currents(&self) -> &[f32] {
        &self.part_amps
    }

    /// Current into every terminal of every part, flat; see
    /// [`Netlist::terminal_offsets`]. Ground and output terminals read 0.
    pub fn terminal_currents(&self) -> &[f32] {
        &self.terminal_amps
    }

    /// Has the circuit come to rest, so that running it is free?
    pub fn at_rest(&self) -> bool {
        self.rest.frozen()
    }

    pub fn newton_stats(&self) -> NewtonStats {
        self.core.stats
    }

    /// Nonlinear unknowns solved for on every step.
    pub fn nonlinear_ports(&self) -> usize {
        self.core.np
    }

    /// Run the circuit. `inputs` are in the order of [`Circuit::inputs`]
    /// (audio in volts-per-unit, pots 0..=1), `outputs` in the order of
    /// [`Circuit::outputs`]. Missing inputs rest at their default. Real-time
    /// safe for any number of frames.
    pub fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
        let frames = match outputs.iter().map(|o| o.len()).min() {
            Some(n) => n,
            None => inputs.iter().map(|i| i.len()).min().unwrap_or(0),
        };
        for n in 0..frames {
            if self.rest.frozen() {
                if !self.touched(inputs, n) {
                    self.hold(outputs, n);
                    continue;
                }
                self.rest.calm = 0;
            }
            self.follow_pots(inputs, n);
            self.frame(inputs, n);
            for (k, o) in outputs.iter_mut().enumerate() {
                o[n] = if k < self.outs.len() { self.collect(k) } else { 0.0 };
            }
            self.probe_wait += 1;
            if self.probe_wait == SECOND_LOOK {
                self.watch_rest();
            } else if self.probe_wait >= PROBE_FRAMES {
                self.probe_wait = 0;
                self.watch_rest();
                self.checkpoint();
                self.probe();
            }
        }
    }

    /// Does anything on the inputs ask for the circuit to run?
    #[inline(always)]
    fn touched(&self, inputs: &[&[f32]], n: usize) -> bool {
        let at = |port: usize| inputs.get(port).and_then(|i| i.get(n)).copied();
        (0..self.ups.len()).any(|k| at(k).is_some_and(|s| s != 0.0))
            || self.pots.iter().any(|p| at(p.port).is_some_and(|v| unit(v, p.at) != p.at))
    }

    /// One frame of a circuit at rest.
    #[inline(always)]
    fn hold(&mut self, outputs: &mut [&mut [f32]], n: usize) {
        for (k, o) in outputs.iter_mut().enumerate() {
            o[n] = self.outs.get(k).map_or(0.0, |out| out.last);
        }
        self.probe_wait += 1;
        if self.probe_wait >= PROBE_FRAMES {
            self.probe_wait = 0;
            for (p, v) in self.peaks.iter_mut().zip(&self.volts) {
                *p = (*p * 0.985).max(v.abs());
            }
        }
    }

    /// Notice whether the circuit has come to rest.
    fn watch_rest(&mut self) {
        let core = &self.core;
        let volts = &core.y[core.np..][..core.ns];
        let rest = &mut self.rest;
        let still = !rest.stirred && volts.iter().zip(&rest.since).all(|(v, s)| (v - s).abs() < STILL);
        // A photoresistor that is still climbing shows nowhere else, but the
        // next sound would meet it.
        let mut moved = false;
        for c in &self.cells {
            let g = c.made.law.conductance(c.at);
            moved |= (g - c.since).abs() > 0.01 * (c.since + GLIMMER);
        }
        let still = still && !moved;
        rest.stirred = false;
        if still {
            rest.calm += 1;
        } else {
            rest.calm = 0;
            rest.since.copy_from_slice(volts);
            self.cells.iter_mut().for_each(|c| c.since = c.made.law.conductance(c.at));
        }
    }

    /// Run the circuit steps of one frame, filling `down_buf`.
    #[inline(always)]
    fn frame(&mut self, inputs: &[&[f32]], n: usize) {
        let u0 = self.core.np + self.core.ns;
        for (k, up) in self.ups.iter_mut().enumerate() {
            let s = inputs.get(k).and_then(|i| i.get(n)).copied().unwrap_or(0.0);
            self.rest.stirred |= s != 0.0;
            let s = if s.is_finite() { s.clamp(-INPUT_LIMIT, INPUT_LIMIT) } else { 0.0 };
            self.noise = self.noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let s = s as f64 + NOISE * (self.noise as i32 as f64 / 2_147_483_648.0);
            self.up_buf[k] = match self.oversample {
                1 => [s; 4],
                2 => {
                    let [a, b] = up[0].up(s);
                    [a, b, 0.0, 0.0]
                }
                _ => {
                    let [a, b] = up[0].up(s);
                    let ([a, b], [c, d]) = (up[1].up(a), up[1].up(b));
                    [a, b, c, d]
                }
            };
        }
        for os in 0..self.oversample {
            for (w, u) in self.core.w[u0..].iter_mut().zip(&self.up_buf) {
                *w = u[os];
            }
            self.core.step();
            for c in &mut self.cells {
                c.light += Photocell::light(self.core.port_amps(c.made.led));
            }
            for (buf, v) in self.down_buf.iter_mut().zip(self.core.outputs()) {
                buf[os] = *v;
            }
        }
        if !self.core.healthy() {
            self.recover();
        } else if !self.cells.is_empty() {
            self.follow_light();
        }
    }

    /// Let the photoresistors see the light of the frame just over, and
    /// correct the matrix.
    fn follow_light(&mut self) {
        for c in &mut self.cells {
            let light = c.light / self.oversample as f64;
            c.light = 0.0;
            c.at = c.made.law.step(c.at, light, self.frame_seconds);
            let (g, seg) = (c.made.law.conductance(c.at), c.made.seg);
            if (g - self.core.seg_now[seg]).abs() > self.cell_step * g {
                self.core.set_segment(seg, g);
            }
        }
    }

    fn sync_cells(&mut self) {
        for c in &mut self.cells {
            c.light = 0.0;
            self.core.set_segment(c.made.seg, c.made.law.conductance(c.at));
        }
    }

    /// Decimate, DC-block and scale output `k`.
    #[inline(always)]
    fn collect(&mut self, k: usize) -> f32 {
        let out = &mut self.outs[k];
        let b = self.down_buf[k];
        let y = match self.oversample {
            1 => b[0],
            2 => out.filters[0].down([b[0], b[1]]),
            _ => {
                let a = out.filters[1].down([b[0], b[1]]);
                let b = out.filters[1].down([b[2], b[3]]);
                out.filters[0].down([a, b])
            }
        };
        let y = if out.ac {
            out.dc += self.ac_coef * (y - out.dc);
            y - out.dc
        } else {
            y
        };
        let y = (y * out.gain) as f32;
        let y = if y.is_finite() { y.clamp(-1e4, 1e4) } else { 0.0 };
        // Only what passes a DC blocker can be told from a resting voltage.
        self.rest.stirred |= if out.ac { y.abs() > HUSH } else { (y - out.last).abs() > HUSH };
        out.last = y;
        y
    }

    /// Move pots towards their ports and correct the matrix.
    #[inline(always)]
    fn follow_pots(&mut self, inputs: &[&[f32]], n: usize) {
        for k in 0..self.pots.len() {
            let pot = &mut self.pots[k];
            let Some(value) = inputs.get(pot.port).and_then(|i| i.get(n)) else { continue };
            let target = unit(*value, pot.at);
            let gap = target - pot.at;
            if gap == 0.0 {
                continue;
            }
            self.rest.stirred = true;
            let arrived = gap.abs() < 1e-6 || !self.primed;
            pot.at = if arrived { target } else { pot.at + self.pot_coef * gap };
            self.sync_pot(k, if arrived { 0.0 } else { self.pot_step });
        }
        self.primed = true;
    }

    /// Bring the matrix in line with pot `k`'s position, unless it is right
    /// but for a fraction `slack`.
    fn sync_pot(&mut self, k: usize, slack: f64) {
        let shaft = &self.pots[k].shaft;
        let segs = shaft.segs;
        let g = shaft.conductances(self.pots[k].at);
        for (seg, g) in segs.into_iter().zip(g) {
            if let Some(seg) = seg
                && (g - self.core.seg_now[seg]).abs() > slack * g
            {
                self.core.set_segment(seg, g);
            }
        }
    }

    fn sync_pots(&mut self) {
        for k in 0..self.pots.len() {
            self.sync_pot(k, 0.0);
        }
    }

    /// The state went bad: go back to the last good one, or, if that keeps
    /// happening, to the operating point.
    #[cold]
    fn recover(&mut self) {
        self.core.stats.recoveries += 1;
        self.recent_recoveries += 1;
        if self.recent_recoveries > 3 {
            self.recent_recoveries = 0;
            self.core.restore(&self.dc);
            self.core.save(&mut self.last_good);
            self.cells.iter_mut().for_each(|c| (c.at, c.good) = (c.dc, c.dc));
        } else {
            self.core.restore(&self.last_good);
            self.cells.iter_mut().for_each(|c| c.at = c.good);
        }
        self.sync_cells();
        let core = &self.core;
        for (buf, v) in self.down_buf.iter_mut().zip(core.outputs()) {
            *buf = [*v; 4];
        }
    }

    fn checkpoint(&mut self) {
        // Let dying resonances reach true zero before they turn denormal.
        let core = &mut self.core;
        for s in &mut core.w[core.np..core.np + core.ns] {
            if s.abs() < 1e-60 {
                *s = 0.0;
            }
        }
        self.core.save(&mut self.last_good);
        self.cells.iter_mut().for_each(|c| c.good = c.at);
        self.recent_recoveries = 0;
    }

    /// Settle filters and DC blockers on the present output voltages.
    fn rest_filters(&mut self) {
        for up in &mut self.ups {
            up.iter_mut().for_each(Halfband::clear);
        }
        for (o, v) in self.outs.iter_mut().zip(self.core.outputs()) {
            o.dc = *v;
            o.filters.iter_mut().for_each(|f| f.fill(*v));
        }
    }

    /// Work out node voltages and part currents for display.
    fn probe(&mut self) {
        let core = &self.core;
        let n = self.nodes;
        let pushed = core.w.len();
        self.push[..pushed].copy_from_slice(&core.w);
        for k in 0..core.ns {
            self.push[core.np + k] = core.history(k);
        }
        // Pots away from their reference act as extra injections.
        for q in 0..core.nq {
            let r = core.np + core.ns + core.no + q;
            let v = core.reading(r, &self.push[..pushed]);
            self.push[pushed + q] = (core.seg_ref[q] - core.seg_now[q]) * v;
            self.seg_amps[q] = core.seg_now[q] * v;
        }
        for j in 0..core.np {
            self.push[j] = core.port_amps(j);
        }
        let push = &self.push;
        self.node_volts.fill(0.0);
        if n > 0 {
            for (w, col) in push.iter().zip(self.x.chunks_exact(n)) {
                for (v, x) in self.node_volts.iter_mut().zip(col) {
                    *v += w * x;
                };
            }
        }
        let node = |i: usize| self.node_volts[i];
        for (v, x) in self.volts.iter_mut().zip(&self.node_volts) {
            *v = *x as f32;
        }
        for (p, v) in self.peaks.iter_mut().zip(&self.volts) {
            *p = (*p * 0.985).max(v.abs());
        }
        self.terminal_sums.fill(0.0);
        for (t, term) in &self.terms {
            self.terminal_sums[*t] += match *term {
                Term::Cond { a, b, g } => g * (node(a) - node(b)),
                Term::Port { port, k } => k * push[port],
                Term::Half { port, way, k } => k * (way * push[port]).max(0.0),
                Term::State { state, k } => k * core.is[state],
                Term::Seg { seg, k } => k * self.seg_amps[seg],
                Term::Branch { node: b, k } => k * node(b),
                Term::Input { input, k } => k * push[core.np + core.ns + input],
                Term::Const(i) => i,
            };
        }
        for (amps, sum) in self.terminal_amps.iter_mut().zip(&self.terminal_sums) {
            *amps = *sum as f32;
        }
        for (amps, main) in self.part_amps.iter_mut().zip(&self.part_terminal) {
            *amps = main.map_or(0.0, |(t, sign)| sign * self.terminal_amps[t]);
        }
    }

    /// Take over the electrical state of `old`, an earlier edit of the same
    /// circuit: capacitor voltages, inductor currents, pot positions and what
    /// photoresistors still have of the light carry over by part id,
    /// everything new starts at its operating point.
    /// Real-time safe.
    pub fn copy_state_from(&mut self, old: &CircuitSim) {
        for k in 0..self.pots.len() {
            let id = self.pots[k].shaft.part;
            if let Some(o) = old.pots.iter().find(|o| o.shaft.part == id) {
                self.pots[k].at = o.at;
                self.sync_pot(k, 0.0);
            }
        }
        for c in &mut self.cells {
            if let Some(o) = old.cells.iter().find(|o| o.made.part == c.made.part) {
                (c.at, c.good) = (o.at, o.at);
            }
        }
        self.sync_cells();
        let (core, was) = (&mut self.core, &old.core);
        for (k, key) in self.keys.iter().enumerate() {
            let from = old.keys.iter().position(|o| o == key);
            if let Some(o) = from.filter(|o| was.cap[*o] == core.cap[k]) {
                core.set_state(k, was.y[was.np + o], was.is[o]);
            }
        }
        for (k, key) in self.port_keys.iter().enumerate() {
            if let Some(o) = old.port_keys.iter().position(|o| o == key) {
                core.v[k] = was.v[o];
                core.v1[k] = was.v[o];
            }
        }
        core.wake_all();
        if self.oversample == old.oversample {
            for (new, old) in self.ups.iter_mut().zip(&old.ups) {
                *new = *old;
            }
        }
        for out in &mut self.outs {
            if let Some(o) = old.outs.iter().find(|o| o.part == out.part) {
                out.dc = o.dc;
                if self.oversample == old.oversample {
                    out.filters = o.filters;
                }
            }
        }
        self.noise = old.noise;
        self.rest.calm = 0;
        self.primed = old.primed;
        self.core.save(&mut self.last_good);
    }
}

/// A pot position from outside; nonsense leaves the pot where it is.
#[inline(always)]
fn unit(v: f32, was: f64) -> f64 {
    if v.is_finite() { v.clamp(0.0, 1.0) as f64 } else { was }
}

/// Find the DC operating point by letting the circuit settle in ever longer
/// backward-Euler steps from the unpowered state. Unlike plain Newton this
/// follows the path a real circuit takes when switched on.
fn settle(core: &mut Core, sys: &System, segs: &[f64]) -> Result<(), String> {
    let mut good = Snapshot::of(core);
    let mut h = 1e-7;
    while h < 1e6 {
        let reduced = sys.reduce(h, 0.0, segs)?;
        core.load(sys, &reduced, h, 0.0, segs);
        for _ in 0..3 {
            core.step();
            core.v1.copy_from_slice(&core.v);
        }
        if !core.healthy() {
            // Half-drawn circuits may have no resting point to find. Start
            // from the last sound moment; better a thump than no sound.
            core.restore(&good);
            break;
        }
        core.save(&mut good);
        h *= 4.0;
    }
    Ok(())
}

/// The same for a circuit with photoresistors, whose resistance depends on
/// the operating point and the other way round: take turns until both agree.
/// Leaves their conductances in `segs` and returns their states.
fn settle_with_cells(core: &mut Core, sys: &System, segs: &mut [f64]) -> Result<Vec<f64>, String> {
    /// Circuits that go to and fro for ever (a light that puts itself out)
    /// start from wherever they are then.
    const TURNS: usize = 24;
    let mut at = vec![0.0; sys.cells.len()];
    for turn in 0..TURNS {
        for (c, m) in sys.cells.iter().zip(&at) {
            segs[c.seg] = c.law.conductance(*m);
        }
        settle(core, sys, segs)?;
        let mut off = 0.0f64;
        for (c, m) in sys.cells.iter().zip(&mut at) {
            let to = Photocell::settled(Photocell::light(core.port_amps(c.led)));
            off = off.max((to - *m).abs());
            // Straight there at first, then half way, which calms most quarrels.
            *m = if turn == 0 { to } else { 0.5 * (*m + to) };
        }
        if off < 1e-4 {
            break;
        }
    }
    Ok(at)
}

/// The terminal whose current speaks for each part, and its sign.
fn main_terminals(circuit: &Circuit, nets: &Netlist) -> Vec<Option<(usize, f32)>> {
    use crate::model::PartKind::*;
    circuit
        .parts
        .iter()
        .zip(nets.terminal_offsets())
        .map(|(p, t0)| {
            let (t, sign) = match p.kind {
                Npn(_) | Njf | Nmos | Triode(_) => (1, 1.0),
                Pnp(_) | Pmos => (2, 1.0),
                OpAmp { .. } => (2, -1.0),
                Ota { .. } => (2, 1.0),
                Rail(_) | Battery(_) | Input { .. } => (0, -1.0),
                Ground | Output { .. } => return None,
                _ => (0, 1.0),
            };
            Some((t0 + t, sign))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stock;

    /// A sweep that skips tiny pot movements against one that doesn't.
    #[test]
    fn lazy_pots_sound_the_same() {
        let circuit = stock::by_key("diode-ladder").expect("factory circuit").circuit;
        let cutoff = circuit.inputs().iter().position(|p| p.name == "Cutoff").expect("a cutoff pot");
        let n = 24_000;
        let sweep = |step: f64| {
            let mut sim = CircuitSim::new(&circuit, 48_000.0, 1).expect("it runs");
            sim.pot_step = step;
            let saw: Vec<f32> = (0..n).map(|i| (i as f32 * 98.0 / 48_000.0).fract() * 0.6 - 0.3).collect();
            let pot: Vec<f32> = (0..n).map(|i| 0.2 + 0.6 * (-((i % 8000) as f32) / 3000.0).exp()).collect();
            let rest: Vec<Vec<f32>> = circuit.inputs().iter().map(|p| vec![p.default; n]).collect();
            let mut inputs: Vec<&[f32]> = rest.iter().map(|r| &r[..]).collect();
            (inputs[0], inputs[cutoff]) = (&saw, &pot);
            let mut out = vec![0.0; n];
            sim.process(&inputs, &mut [&mut out]);
            out
        };
        let (exact, lazy) = (sweep(0.0), sweep(POT_STEP));
        let rms = |x: &mut dyn Iterator<Item = f32>| (x.map(|x| (x * x) as f64).sum::<f64>() / n as f64).sqrt();
        let level = rms(&mut exact.iter().copied());
        let error = rms(&mut exact.iter().zip(&lazy).map(|(a, b)| a - b));
        assert!(level > 1e-3 && error > 0.0, "{level} {error}");
        assert!(20.0 * (error / level).log10() < -70.0, "{} dB", 20.0 * (error / level).log10());
    }

    /// The same for photoresistors: a struck note and a light that sings
    /// along, with and without the small changes left out.
    #[test]
    fn lazy_photoresistors_sound_the_same() {
        let circuit = stock::by_key("low-pass-gate").expect("factory circuit").circuit;
        let n = 48_000;
        let tone = |i: usize, hz: f32| (i as f32 * hz / 48_000.0).fract() * 0.6 - 0.3;
        let struck: Vec<f32> = (0..n).map(|i| if i % 24_000 < 200 { 1.0 } else { 0.0 }).collect();
        let sung: Vec<f32> = (0..n).map(|i| 0.4 + tone(i, 190.0)).collect();
        for (what, control) in [("struck", struck), ("sung", sung)] {
            let run = |step: f64| {
                let mut sim = CircuitSim::new(&circuit, 48_000.0, 2).expect("it runs");
                sim.cell_step = step;
                let saw: Vec<f32> = (0..n).map(|i| tone(i, 98.0)).collect();
                let mut out = vec![0.0; n];
                sim.process(&[&saw, &control], &mut [&mut out]);
                out
            };
            let (exact, lazy) = (run(0.0), run(CELL_STEP));
            for (a, b) in exact.chunks(480).zip(lazy.chunks(480)) {
                let level = a.iter().map(|x| (x * x) as f64).sum::<f64>().sqrt();
                let error = a.iter().zip(b).map(|(a, b)| ((a - b) * (a - b)) as f64).sum::<f64>().sqrt();
                let off = 20.0 * (error / level.max(1e-3)).log10();
                assert!(off < -80.0, "{what}: off by {off:.1} dB");
            }
        }
    }
}
