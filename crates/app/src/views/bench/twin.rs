//! Slow motion. The sound engine runs a circuit far too fast to watch, so
//! the bench runs a twin of it on a thread of its own: it takes over the
//! electrical state of the real one, gets the signals the real one got,
//! and notes every voltage and current on the way. The result is a [`Take`]
//! that can be played as slowly as you like, stopped and scrubbed.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use innards_circuit::{Circuit, CircuitSim};
use innards_dsp::fft::Fft;
use innards_ui::Waker;

use crate::parts::schematic::Moment;

/// Most points in time kept of one take.
const COLUMNS: usize = 1500;
const RESPONSE: usize = 16384;

pub struct Order {
    pub circuit: Arc<Circuit>,
    /// Changes with the circuit; see `schematic::fingerprint`.
    pub print: u64,
    pub sample_rate: f32,
    pub oversample: u32,
    /// State of the real circuit when `inputs` began; otherwise the twin
    /// goes on from where it was.
    pub state: Option<Vec<f32>>,
    /// One signal per input port, all of the same length.
    pub inputs: Vec<Vec<f32>>,
    /// Samples to run before the take, for things to settle.
    pub lead: usize,
    pub what: What,
    /// From the song, not a test tone.
    pub song: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Take,
    /// How loud each output is at every frequency.
    Response,
}

/// Everything that happened in a circuit for a moment.
pub struct Take {
    pub print: u64,
    pub song: bool,
    pub nets: usize,
    pub pins: usize,
    pub columns: usize,
    /// Seconds between columns.
    pub step: f32,
    volts: Vec<f32>,
    amps: Vec<f32>,
    ports: Vec<f32>,
    port_count: usize,
    mean: Moment,
}

impl Take {
    pub fn volts(&self, net: usize) -> impl Iterator<Item = f32> + '_ {
        self.volts.iter().skip(net).step_by(self.nets.max(1)).copied()
    }

    /// The state at a (fractional) column.
    pub fn at(&self, x: f32, now: &mut Moment) {
        let last = self.columns.saturating_sub(1);
        let i = (x.max(0.0) as usize).min(last);
        let (j, t) = ((i + 1).min(last), x.fract().clamp(0.0, 1.0));
        let mix = |v: &[f32], n: usize, out: &mut Vec<f32>| {
            out.clear();
            out.extend((0..n).map(|k| v[i * n + k] + (v[j * n + k] - v[i * n + k]) * t));
        };
        mix(&self.volts, self.nets, &mut now.volts);
        mix(&self.amps, self.pins, &mut now.amps);
        now.swing.clear();
    }

    /// Averages, and how far every net swings around them.
    pub fn mean(&self) -> &Moment {
        &self.mean
    }

    /// Value of input port `p` at a column.
    pub fn port(&self, x: f32, p: usize) -> Option<f32> {
        let i = (x.max(0.0) as usize).min(self.columns.saturating_sub(1));
        (p < self.port_count).then(|| self.ports[i * self.port_count + p])
    }

    /// Where a view of net `net` should begin to stand still: the steepest
    /// way up through the middle in the first quarter.
    pub fn trigger(&self, net: usize) -> usize {
        let v: Vec<f32> = self.volts(net).collect();
        let mid = v.iter().sum::<f32>() / v.len().max(1) as f32;
        let top = v.iter().fold(0.0f32, |m, x| m.max((x - mid).abs()));
        let rise = |i: &usize| v[*i] < mid && v[*i + 1] >= mid;
        let steep = |i: &usize| v[(*i + 3).min(v.len() - 1)] - v[*i];
        let best = (0..v.len() / 4).filter(rise).max_by(|a, b| steep(a).total_cmp(&steep(b)));
        best.filter(|_| top > 1e-5).unwrap_or(0)
    }
}

pub enum Reply {
    Take(Arc<Take>),
    /// Per output: decibels at evenly spaced frequencies up to `nyquist`.
    Response { nyquist: f32, db: Vec<Vec<f32>> },
    /// Why the circuit can't run.
    Broken { print: u64, why: String },
}

/// The thread that does it.
pub struct Twin {
    orders: Sender<Order>,
    replies: Receiver<Reply>,
    /// Orders not answered yet.
    pub waiting: usize,
}

impl Twin {
    pub fn new(waker: Waker) -> Twin {
        let (orders, inbox) = channel::<Order>();
        let (out, replies) = channel();
        std::thread::spawn(move || {
            let mut runner = Runner::default();
            while let Ok(o) = inbox.recv() {
                if out.send(runner.run(&o)).is_err() {
                    break;
                }
                waker.wake();
            }
        });
        Twin { orders, replies, waiting: 0 }
    }

    pub fn order(&mut self, o: Order) {
        if self.orders.send(o).is_ok() {
            self.waiting += 1;
        }
    }

    /// Finished work; waits for it if `patient` (pictures and tests).
    pub fn collect(&mut self, patient: bool) -> Vec<Reply> {
        let mut out: Vec<Reply> = Vec::new();
        while self.waiting > 0 {
            let next = if patient { self.replies.recv().ok() } else { self.replies.try_recv().ok() };
            let Some(r) = next else { break };
            self.waiting -= 1;
            out.push(r);
        }
        out
    }
}

/// A simulator and what it was made from.
type Running = ((u64, u32, u32), CircuitSim);

#[derive(Default)]
struct Runner {
    sim: Option<Running>,
}

impl Runner {
    fn run(&mut self, o: &Order) -> Reply {
        let made_from = (o.print, o.sample_rate as u32, o.oversample);
        if self.sim.as_ref().is_none_or(|s| s.0 != made_from) {
            match CircuitSim::new(&o.circuit, o.sample_rate, o.oversample) {
                Ok(mut new) => {
                    if let Some((_, old)) = &self.sim {
                        new.copy_state_from(old);
                    }
                    self.sim = Some((made_from, new));
                }
                Err(why) => return Reply::Broken { print: o.print, why },
            }
        }
        let Some((_, sim)) = &mut self.sim else {
            return Reply::Broken { print: o.print, why: String::new() };
        };
        match o.what {
            What::Take => Reply::Take(Arc::new(take(sim, o))),
            What::Response => Reply::Response { nyquist: o.sample_rate / 2.0, db: response(sim, o) },
        }
    }
}

fn take(sim: &mut CircuitSim, o: &Order) -> Take {
    if let Some(s) = &o.state {
        sim.set_state(s);
    }
    let n = o.inputs.iter().map(Vec::len).min().unwrap_or(o.lead + COLUMNS).max(1);
    let lead = o.lead.min(n - 1);
    let mut outs = vec![vec![0.0; n]; o.circuit.outputs().len()];
    let mut advance = |sim: &mut CircuitSim, from: usize, to: usize| {
        let x: Vec<&[f32]> = o.inputs.iter().map(|x| &x[from..to]).collect();
        let mut y: Vec<&mut [f32]> = outs.iter_mut().map(|y| &mut y[from..to]).collect();
        sim.process(&x, &mut y);
    };
    advance(sim, 0, lead);
    let step = (n - lead).div_ceil(COLUMNS).max(1);
    let columns = ((n - lead) / step).max(1);
    let (nets, pins) = (sim.net_voltages().len(), sim.terminal_currents().len());
    let mut t = Take {
        print: o.print,
        song: o.song,
        nets,
        pins,
        columns,
        step: step as f32 / o.sample_rate,
        volts: Vec::with_capacity(columns * nets),
        amps: Vec::with_capacity(columns * pins),
        ports: Vec::with_capacity(columns * o.inputs.len()),
        port_count: o.inputs.len(),
        mean: Moment::default(),
    };
    for c in 0..columns {
        let from = lead + c * step;
        advance(sim, from, (from + step).min(n));
        sim.look();
        t.volts.extend_from_slice(sim.net_voltages());
        t.amps.extend_from_slice(sim.terminal_currents());
        t.ports.extend(o.inputs.iter().map(|x| x[from.min(x.len() - 1)]));
    }
    let mean = |v: &[f32], n: usize| -> Vec<f32> {
        let mut m = vec![0.0; n];
        v.chunks_exact(n.max(1)).for_each(|c| m.iter_mut().zip(c).for_each(|(m, x)| *m += x / columns as f32));
        m
    };
    t.mean.volts = mean(&t.volts, nets);
    t.mean.amps = mean(&t.amps, pins);
    let mut swing = vec![0.0f32; nets];
    for c in t.volts.chunks_exact(nets.max(1)) {
        swing.iter_mut().zip(c).zip(&t.mean.volts).for_each(|((s, x), m)| *s = s.max((x - m).abs()));
    }
    t.mean.swing = swing;
    t
}

/// The answer to a tiny click, as decibels over frequency.
fn response(sim: &CircuitSim, o: &Order) -> Vec<Vec<f32>> {
    const CLICK: f32 = 1e-3;
    const SETTLE: usize = 4800;
    let n = SETTLE + RESPONSE;
    let audio = o.circuit.inputs().iter().take_while(|p| p.min < 0.0).count();
    let rest: Vec<f32> = o.inputs.iter().map(|x| x.last().copied().unwrap_or(0.0)).collect();
    let run = |click: f32| {
        let mut sim = sim.clone();
        sim.reset();
        let at_rest = rest.iter().enumerate();
        let mut x: Vec<Vec<f32>> = at_rest.map(|(k, v)| vec![if k < audio { 0.0 } else { *v }; n]).collect();
        if let Some(x) = x.first_mut().filter(|_| audio > 0) {
            x[SETTLE] = click;
        }
        let x: Vec<&[f32]> = x.iter().map(Vec::as_slice).collect();
        let mut y = vec![vec![0.0; n]; o.circuit.outputs().len()];
        sim.process(&x, &mut y.iter_mut().map(Vec::as_mut_slice).collect::<Vec<_>>());
        y
    };
    // What the circuit does by itself is not its answer.
    let (with, without) = (run(CLICK), run(0.0));
    let fft = Fft::new(RESPONSE);
    let decibels = |a: &[f32], b: &[f32]| {
        let mut re: Vec<f32> = a[SETTLE..].iter().zip(&b[SETTLE..]).map(|(a, b)| (a - b) / CLICK).collect();
        let mut im = vec![0.0; RESPONSE];
        fft.forward(&mut re, &mut im);
        (0..RESPONSE / 2).map(|k| 20.0 * re[k].hypot(im[k]).max(1e-6).log10()).collect()
    };
    with.iter().zip(&without).map(|(a, b)| decibels(a, b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_circuit::stock;

    fn order(key: &str, what: What) -> Order {
        let circuit = Arc::new(stock::by_key(key).expect("stock").circuit);
        let sine = |p: &innards_circuit::PortInfo, i: usize| {
            if p.min < 0.0 { (i as f32 * 0.05).sin() * 0.2 } else { p.default }
        };
        let inputs = circuit.inputs().iter().map(|p| (0..2000).map(|i| sine(p, i)).collect()).collect();
        Order { circuit, print: 1, sample_rate: 48e3, oversample: 2, state: None, inputs, lead: 100, what, song: false }
    }

    #[test]
    fn takes_show_the_signal() {
        let Reply::Take(t) = Runner::default().run(&order("rc-lowpass", What::Take)) else { panic!("no take") };
        assert_eq!(t.columns, 950);
        let mut now = Moment::default();
        t.at(10.5, &mut now);
        assert_eq!((now.volts.len(), now.amps.len()), (t.nets, t.pins));
        let swing = &t.mean().swing;
        let net = (0..t.nets).max_by(|a, b| swing[*a].total_cmp(&swing[*b])).unwrap_or(0);
        assert!(swing[net] > 0.1, "{swing:?}");
        let from = t.trigger(net);
        let v: Vec<f32> = t.volts(net).collect();
        assert!(from > 0 && v[from] < v[from + 3]);
    }

    #[test]
    fn a_low_pass_answers_like_one() {
        let Reply::Response { db, nyquist } = Runner::default().run(&order("rc-lowpass", What::Response)) else {
            panic!("no response")
        };
        let at = |hz: f32| db[0][(hz / nyquist * db[0].len() as f32) as usize];
        assert!(at(15_000.0) < at(1500.0) - 15.0 && at(20.0) > at(1500.0), "{} {} {}", at(20.0), at(1500.0), at(15e3));
    }
}
