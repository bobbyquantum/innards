//! Sound card and MIDI.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use cpal::ErrorKind;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_queue::ArrayQueue;
use innards_engine::Event;
use innards_song::{AudioSide, EarSender, LiveSender, MAX_FRAMES, Studio};

use crate::tape::{Heard, Tape};

/// The running output stream.
pub struct Speakers {
    _stream: cpal::Stream,
    pub device: String,
    news: Arc<AtomicU8>,
}

/// What the driver had to say about the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// Nothing that matters. That includes dropouts: the next buffer is fine.
    None,
    /// The sound goes on, through another device.
    Moved,
    /// No more sound will come out of this stream.
    Gone,
}

impl News {
    fn of(e: ErrorKind) -> Self {
        match e {
            ErrorKind::Xrun | ErrorKind::RealtimeDenied => News::None,
            ErrorKind::DeviceChanged => News::Moved,
            _ => News::Gone,
        }
    }
}

/// Why there is no sound, for the user.
pub fn plain(e: &anyhow::Error) -> String {
    let Some(e) = e.downcast_ref::<cpal::Error>() else { return e.to_string() };
    let text = match e.kind() {
        ErrorKind::DeviceBusy => "another program is using the sound device",
        ErrorKind::DeviceNotAvailable | ErrorKind::DeviceChanged | ErrorKind::StreamInvalidated => "the sound device was unplugged",
        ErrorKind::HostUnavailable => "the sound system isn't running",
        ErrorKind::PermissionDenied => "the system doesn't allow it. Look under Privacy in System Settings",
        ErrorKind::UnsupportedConfig | ErrorKind::UnsupportedOperation | ErrorKind::InvalidInput => "innards can't use this sound device. Choose another one in System Settings",
        _ => "the sound device doesn't work. Try another one, or plug it in again",
    };
    text.into()
}

/// Is there anything to play through?
pub fn has_output() -> bool {
    cpal::default_host().default_output_device().is_some()
}

fn name_of(d: &cpal::Device) -> String {
    d.description().map_or("default output".into(), |d| d.name().to_string())
}

impl Speakers {
    /// Open the default output and create a studio at its sample rate.
    pub fn open() -> Result<(Studio, Speakers)> {
        Self::start(None)
    }

    /// Like [`Speakers::open`], but nothing can be heard. Tells for each
    /// buffer what part of its time the music took.
    pub fn silent() -> Result<(Studio, Speakers, Arc<ArrayQueue<f32>>)> {
        let took = Arc::new(ArrayQueue::new(1 << 16));
        let (studio, speakers) = Self::start(Some(took.clone()))?;
        Ok((studio, speakers, took))
    }

    fn start(silent: Option<Arc<ArrayQueue<f32>>>) -> Result<(Studio, Speakers)> {
        let device = cpal::default_host().default_output_device().context("there is nothing to play through")?;
        let supported = device.default_output_config()?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            bail!("innards can't use this sound device. Choose another one in System Settings");
        }
        let config = supported.config();
        let (channels, sample_rate) = (config.channels as usize, config.sample_rate as f32);
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let (studio, mut audio) = Studio::new(config.sample_rate as f32, (cores / 2).saturating_sub(1).min(5));
        audio.go_live();
        let (mut l, mut r) = (vec![0.0f32; MAX_FRAMES], vec![0.0f32; MAX_FRAMES]);
        let news = Arc::new(AtomicU8::new(News::None as u8));
        let flag = news.clone();
        let stream = device.build_output_stream(
            config,
            move |data: &mut [f32], info| {
                let t = info.timestamp();
                audio.set_clock(seconds(t.callback), seconds(t.playback));
                let began = std::time::Instant::now();
                play(&mut audio, data, channels, &mut l, &mut r);
                if let Some(took) = &silent {
                    let time = data.len() as f32 / channels as f32 / sample_rate;
                    let _ = took.push(began.elapsed().as_secs_f32() / time);
                    data.fill(0.0);
                }
            },
            // Called on the audio thread for some errors: no printing.
            move |e| {
                flag.fetch_max(News::of(e.kind()) as u8, Ordering::Relaxed);
            },
            None,
        )?;
        stream.play()?;
        Ok((studio, Speakers { _stream: stream, device: name_of(&device), news }))
    }

    /// What happened since the last call.
    pub fn news(&mut self) -> News {
        match self.news.swap(News::None as u8, Ordering::Relaxed) {
            n if n == News::Gone as u8 => News::Gone,
            n if n == News::Moved as u8 => {
                self.device = cpal::default_host().default_output_device().map_or(String::new(), |d| name_of(&d));
                News::Moved
            }
            _ => News::None,
        }
    }
}

/// Output and input share this clock.
fn seconds(t: cpal::StreamInstant) -> f64 {
    t.as_nanos() as f64 * 1e-9
}

fn play(audio: &mut AudioSide, data: &mut [f32], channels: usize, l: &mut [f32], r: &mut [f32]) {
    for out in data.chunks_mut(MAX_FRAMES * channels) {
        let n = out.len() / channels;
        audio.process(&mut l[..n], &mut r[..n]);
        for (i, f) in out.chunks_exact_mut(channels).enumerate() {
            match f {
                [m] => *m = (l[i] + r[i]) * 0.5,
                [a, b, rest @ ..] => {
                    (*a, *b) = (l[i], r[i]);
                    rest.fill(0.0);
                }
                [] => {}
            }
        }
    }
}

/// Records the default input while it exists.
pub struct Microphone {
    /// `None` in tests.
    stream: Option<cpal::Stream>,
    pub tape: Tape,
    gone: Arc<AtomicBool>,
}

impl Microphone {
    pub fn open() -> Result<Microphone> {
        let device = cpal::default_host().default_input_device().context("there is no microphone")?;
        let supported = device.default_input_config()?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            bail!("innards can't use this microphone. Choose another one in System Settings");
        }
        let config = supported.config();
        let channels = config.channels as usize;
        let mut m = Self::silent(config.sample_rate as f32);
        let (head, gone) = (m.tape.head.clone(), m.gone.clone());
        let stream = device.build_input_stream(
            config,
            move |data: &[f32], info| head.put(seconds(info.timestamp().capture), data.chunks_exact(channels).map(fold)),
            // Called on the audio thread for some errors: no printing.
            move |e| {
                if News::of(e.kind()) == News::Gone {
                    gone.store(true, Ordering::Relaxed);
                }
            },
            None,
        )?;
        stream.play()?;
        m.stream = Some(stream);
        Ok(m)
    }

    /// One that hears only what is put on its tape.
    pub fn silent(sample_rate: f32) -> Microphone {
        Microphone { stream: None, tape: Tape::new(sample_rate), gone: Arc::default() }
    }

    /// Nothing more will come from it: it was unplugged.
    pub fn is_gone(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }

    /// Stop and hand over what was recorded.
    pub fn finish(self) -> Heard {
        drop(self.stream);
        self.tape.finish()
    }
}

/// Puts the default input into the engine while it exists, so that whoever
/// sings hears themselves through a track.
pub struct Ears {
    _stream: cpal::Stream,
    gone: Arc<AtomicBool>,
    /// Something else than zeros has come.
    works: Arc<AtomicBool>,
}

/// Frames at a time: as few as is sensible, since every one is heard later.
const SOON: u32 = 128;

impl Ears {
    pub fn open(to: EarSender) -> Result<Ears> {
        let device = cpal::default_host().default_input_device().context("there is no microphone")?;
        let supported = device.default_input_config()?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            bail!("innards can't use this microphone. Choose another one in System Settings");
        }
        let (gone, works) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let open = |size: cpal::BufferSize| {
            let config = cpal::StreamConfig { buffer_size: size, ..supported.config() };
            let (channels, rate) = (config.channels as usize, config.sample_rate as f32);
            let (to, gone, works) = (to.clone(), gone.clone(), works.clone());
            device.build_input_stream(
                config,
                move |data: &[f32], _| {
                    if !works.load(Ordering::Relaxed) && data.iter().any(|x| *x != 0.0) {
                        works.store(true, Ordering::Relaxed);
                    }
                    to.put(rate, data.chunks_exact(channels).map(fold));
                },
                // Called on the audio thread for some errors: no printing.
                move |e| {
                    if News::of(e.kind()) == News::Gone {
                        gone.store(true, Ordering::Relaxed);
                    }
                },
                None,
            )
        };
        let stream = open(cpal::BufferSize::Fixed(SOON)).or_else(|_| open(cpal::BufferSize::Default))?;
        stream.play()?;
        Ok(Ears { _stream: stream, gone, works })
    }

    pub fn is_gone(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }

    /// Nothing but zeros so far: what a microphone gives that isn't allowed
    /// to listen.
    pub fn is_deaf(&self) -> bool {
        !self.works.load(Ordering::Relaxed)
    }
}

/// All inputs of a device as two: odd ones left, even ones right. They aren't
/// made quieter for being many, since mostly one of them is in use.
fn fold(f: &[f32]) -> [f32; 2] {
    match f {
        [x] => [*x; 2],
        _ => [0, 1].map(|c| f.iter().skip(c).step_by(2).sum()),
    }
}

/// Plays every MIDI input there is. A thread of its own looks for new ones
/// and for those that have gone, since asking the system can take a while.
pub struct Midi {
    /// Where the notes go; the thread ends with it.
    live: Arc<Mutex<LiveSender>>,
    news: Receiver<Plugs>,
    pub names: Vec<String>,
}

/// What was plugged in or out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plugs {
    /// All inputs that are connected now.
    pub names: Vec<String>,
    pub came: Vec<String>,
    pub gone: Vec<String>,
}

impl Midi {
    pub fn open(live: LiveSender) -> Midi {
        let live = Arc::new(Mutex::new(live));
        let to = Arc::downgrade(&live);
        let (tx, news) = channel();
        std::thread::spawn(move || {
            let mut inputs = Inputs { system: System { list: None, to: to.clone() }, open: Vec::new() };
            let mut first = true;
            while to.strong_count() > 0 {
                let mut plugs = inputs.look();
                if plugs != Plugs::default() {
                    plugs.names = inputs.names();
                    if std::mem::take(&mut first) {
                        // They have been there all the time.
                        plugs.came.clear();
                    }
                    let _ = tx.send(plugs);
                }
                first = false;
                pause();
            }
        });
        Midi { live, news, names: Vec::new() }
    }

    /// Play another studio from now on.
    pub fn aim(&self, live: LiveSender) {
        *self.live.lock().unwrap_or_else(PoisonError::into_inner) = live;
    }

    /// What has changed since the last call.
    pub fn news(&mut self) -> Vec<Plugs> {
        let news: Vec<Plugs> = self.news.try_iter().collect();
        if let Some(last) = news.last() {
            self.names = last.names.clone();
        }
        news
    }
}

/// Wait before looking again. The system tells this thread what was plugged
/// in, and its lists only change when somebody listens.
#[cfg(target_os = "macos")]
fn pause() {
    use core_foundation::runloop::{CFRunLoop, CFRunLoopRunResult, kCFRunLoopDefaultMode};
    // SAFETY: a constant of the system.
    let mode = unsafe { kCFRunLoopDefaultMode };
    if CFRunLoop::run_in_mode(mode, LOOK, false) == CFRunLoopRunResult::Finished {
        std::thread::sleep(LOOK);
    }
}

#[cfg(not(target_os = "macos"))]
fn pause() {
    std::thread::sleep(LOOK);
}

/// Between two looks for MIDI inputs.
const LOOK: Duration = Duration::from_millis(700);

/// Where MIDI inputs come from: the system, or a test.
trait Ports {
    type Port: PartialEq;
    type Connection;
    fn list(&mut self) -> Vec<(Self::Port, String)>;
    fn connect(&mut self, port: &Self::Port) -> Option<Self::Connection>;
    /// End it, and let go of the keys that are still down.
    fn close(&mut self, c: Self::Connection);
}

struct Inputs<P: Ports> {
    system: P,
    open: Vec<(P::Port, String, P::Connection)>,
}

impl<P: Ports> Inputs<P> {
    fn look(&mut self) -> Plugs {
        let there = self.system.list();
        let mut plugs = Plugs::default();
        let (stay, gone) = std::mem::take(&mut self.open).into_iter().partition(|o| there.iter().any(|t| t.0 == o.0));
        self.open = stay;
        let gone: Vec<(P::Port, String, P::Connection)> = gone;
        for (_, name, connection) in gone {
            self.system.close(connection);
            plugs.gone.push(name);
        }
        for (port, name) in there {
            if self.open.iter().all(|o| o.0 != port)
                && let Some(c) = self.system.connect(&port)
            {
                plugs.came.push(name.clone());
                self.open.push((port, name, c));
            }
        }
        plugs
    }

    fn names(&self) -> Vec<String> {
        self.open.iter().map(|o| o.1.clone()).collect()
    }
}

struct System {
    /// Only for asking what there is.
    list: Option<midir::MidiInput>,
    to: Weak<Mutex<LiveSender>>,
}

fn play_live(to: &Weak<Mutex<LiveSender>>, ev: Event) {
    if let Some(live) = to.upgrade() {
        live.lock().unwrap_or_else(PoisonError::into_inner).send(ev);
    }
}

impl Ports for System {
    type Port = midir::MidiInputPort;
    type Connection = midir::MidiInputConnection<Pedal>;

    fn list(&mut self) -> Vec<(Self::Port, String)> {
        if self.list.is_none() {
            self.list = midir::MidiInput::new("innards").ok();
        }
        let Some(m) = &self.list else { return Vec::new() };
        m.ports().into_iter().map(|p| (m.port_name(&p).unwrap_or_default(), p)).map(|(n, p)| (p, n)).collect()
    }

    fn connect(&mut self, port: &Self::Port) -> Option<Self::Connection> {
        let to = self.to.clone();
        let hear = move |_, msg: &[u8], pedal: &mut Pedal| pedal.follow(msg, |ev| play_live(&to, ev));
        midir::MidiInput::new("innards").ok()?.connect(port, "innards-in", hear, Pedal::default()).ok()
    }

    fn close(&mut self, c: Self::Connection) {
        let (_, mut pedal) = c.close();
        pedal.let_go(|ev| play_live(&self.to, ev));
    }
}

/// The sustain pedal: while it is down, keys that are let go sound on.
#[derive(Default)]
struct Pedal {
    down: bool,
    /// Keys let go meanwhile, one bit each.
    waiting: u128,
    /// Keys that sound, whether held or only by the pedal.
    sounding: u128,
    bent: bool,
}

impl Pedal {
    fn follow(&mut self, msg: &[u8], mut send: impl FnMut(Event)) {
        if let [s, 64, v] = *msg
            && s & 0xf0 == 0xb0
        {
            self.down = v >= 64;
            if !self.down {
                let keys = std::mem::take(&mut self.waiting);
                self.sounding &= !keys;
                (0..128).filter(|k| keys >> k & 1 == 1).for_each(|k| send(Event::off(k)));
            }
            return;
        }
        let Some(ev) = parse(msg) else { return };
        match ev {
            Event::NoteOff { key } if self.down => {
                self.waiting |= 1 << (key & 127);
                return;
            }
            Event::NoteOff { key } => self.sounding &= !(1 << (key & 127)),
            Event::NoteOn { key, .. } => {
                self.waiting &= !(1 << (key & 127));
                self.sounding |= 1 << (key & 127);
            }
            Event::AllNotesOff => (self.waiting, self.sounding) = (0, 0),
            Event::Bend(x) => self.bent = x != 0.0,
            _ => {}
        }
        send(ev);
    }

    /// The keyboard is gone: nobody will let go of its keys any more.
    fn let_go(&mut self, mut send: impl FnMut(Event)) {
        let was = std::mem::take(self);
        (0..128).filter(|k| was.sounding >> k & 1 == 1).for_each(|k| send(Event::off(k)));
        if was.bent {
            send(Event::Bend(0.0));
        }
    }
}

fn parse(msg: &[u8]) -> Option<Event> {
    let unit = |v: u8| v as f32 / 127.0;
    Some(match *msg {
        [s, k, 0] if s & 0xf0 == 0x90 => Event::off(k),
        [s, k, v] if s & 0xf0 == 0x90 => Event::on(k, unit(v)),
        [s, k, _] if s & 0xf0 == 0x80 => Event::off(k),
        [s, 1, v] if s & 0xf0 == 0xb0 => Event::ModWheel(unit(v)),
        [s, 120 | 123, _] if s & 0xf0 == 0xb0 => Event::AllNotesOff,
        [s, v] if s & 0xf0 == 0xd0 => Event::Pressure(unit(v)),
        [s, lo, hi] if s & 0xf0 == 0xe0 => {
            let v = (hi as i32) << 7 | lo as i32;
            Event::Bend((v - 8192) as f32 / 8192.0 * 2.0)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropouts_do_not_stop_the_music() {
        assert_eq!(News::of(ErrorKind::Xrun), News::None);
        assert_eq!(News::of(ErrorKind::DeviceChanged), News::Moved);
        assert_eq!(News::of(ErrorKind::StreamInvalidated), News::Gone);
        assert_eq!(News::of(ErrorKind::DeviceNotAvailable), News::Gone);
    }

    #[test]
    fn one_microphone_on_a_big_interface_is_mono_and_not_quiet() {
        let heard = |f: &dyn Fn(usize) -> Vec<f32>| Heard {
            sample_rate: 48_000.0,
            sound: (0..100).map(|i| fold(&f(i))).collect(),
            first: None,
        };
        let x = |i: usize| (i as f32).sin() * 0.5;
        let one = heard(&|i| (0..8).map(|c| if c == 1 { x(i) } else { 0.0 }).collect());
        assert_eq!(one.channels(), [(0..100).map(x).collect::<Vec<_>>()]);
        assert_eq!(heard(&|i| vec![x(i)]).channels().len(), 1);
        assert_eq!(heard(&|i| vec![x(i), x(i + 1)]).channels().len(), 2);
    }

    #[test]
    fn midi_messages() {
        assert_eq!(parse(&[0x93, 60, 127]), Some(Event::on(60, 1.0)));
        assert_eq!(parse(&[0x90, 60, 0]), Some(Event::off(60)));
        assert_eq!(parse(&[0xe0, 0, 64]), Some(Event::Bend(0.0)));
        assert_eq!(parse(&[0xf8]), None);
    }

    #[test]
    fn the_pedal_holds_notes() {
        let (mut p, mut out) = (Pedal::default(), Vec::new());
        let mut send = |m: &[u8]| {
            p.follow(m, |e| out.push(e));
            std::mem::take(&mut out)
        };
        send(&[0x90, 60, 100]);
        assert_eq!(send(&[0xb0, 64, 127]), []);
        send(&[0x90, 64, 100]);
        assert_eq!(send(&[0x80, 60, 0]), []);
        assert_eq!(send(&[0x90, 64, 0]), []);
        // Struck again and held: this one isn't let go by the pedal.
        assert_eq!(send(&[0x90, 64, 127]), [Event::on(64, 1.0)]);
        assert_eq!(send(&[0xb0, 64, 0]), [Event::off(60)]);
        assert_eq!(send(&[0x80, 64, 0]), [Event::off(64)]);
    }

    /// Ports by name; a connection is a pedal whose keys are pressed here.
    #[derive(Default)]
    struct Fake {
        there: Vec<&'static str>,
        broken: bool,
        sent: Vec<Event>,
    }

    impl Ports for Fake {
        type Port = &'static str;
        type Connection = Pedal;
        fn list(&mut self) -> Vec<(&'static str, String)> {
            self.there.iter().map(|n| (*n, n.to_string())).collect()
        }
        fn connect(&mut self, _: &&'static str) -> Option<Pedal> {
            (!self.broken).then(Pedal::default)
        }
        fn close(&mut self, mut c: Pedal) {
            c.let_go(|e| self.sent.push(e));
        }
    }

    #[test]
    fn keyboards_come_and_go_without_hanging_notes() {
        let mut m = Inputs { system: Fake::default(), open: Vec::new() };
        assert_eq!(m.look(), Plugs::default());
        m.system.there = vec!["a", "b"];
        assert_eq!(m.look().came, ["a", "b"]);
        assert_eq!(m.look(), Plugs::default());
        // One key held, one only by the pedal, one let go; the wheel is up.
        let a = &mut m.open[0].2;
        for msg in [[0x90, 60, 99], [0x90, 62, 99], [0x90, 64, 99], [0x80, 62, 0], [0xb0, 64, 127], [0x80, 64, 0], [0xe0, 0, 100]] {
            a.follow(&msg, |_| {});
        }
        m.open[1].2.follow(&[0x90, 70, 99], |_| {});
        m.system.there = vec!["b"];
        assert_eq!(m.look().gone, ["a"]);
        assert_eq!(m.system.sent, [Event::off(60), Event::off(64), Event::Bend(0.0)]);
        assert_eq!(m.names(), ["b"]);
        // One that can't be opened yet is tried again.
        (m.system.there, m.system.broken) = (vec!["b", "c"], true);
        assert_eq!(m.look(), Plugs::default());
        m.system.broken = false;
        assert_eq!(m.look().came, ["c"]);
    }

    /// A keyboard made of software, in another process: it plays a note and
    /// is unplugged before that ends.
    #[test]
    #[ignore = "other programs can see its MIDI port"]
    #[cfg(target_os = "macos")]
    fn a_real_port_is_noticed() {
        use midir::os::unix::VirtualOutput;
        const NAME: &str = "innards test keyboard";
        let long = Duration::from_millis(2500);
        if std::env::var("INNARDS_TEST_KEYBOARD").is_ok() {
            let mut port = midir::MidiOutput::new("test").unwrap().create_virtual(NAME).unwrap();
            std::thread::sleep(long);
            port.send(&[0x90, 60, 100]).unwrap();
            std::thread::sleep(Duration::from_millis(200));
            return;
        }
        let (studio, _audio) = Studio::new(48_000.0, 0);
        let mut midi = Midi::open(studio.live_sender());
        std::thread::sleep(Duration::from_millis(1500));
        midi.news();
        let me = std::env::current_exe().unwrap();
        let args = ["--ignored", "--exact", "audio::tests::a_real_port_is_noticed"];
        let mut other = std::process::Command::new(me).args(args).env("INNARDS_TEST_KEYBOARD", "1").spawn().unwrap();
        let start = std::time::Instant::now();
        let mut wait = |what: &str, done: &mut dyn FnMut(&mut Midi) -> bool| {
            let from = std::time::Instant::now();
            while !done(&mut midi) {
                assert!(from.elapsed() < Duration::from_secs(5), "{what}");
                std::thread::sleep(Duration::from_millis(20));
            }
            println!("{what} after {:.2} s", start.elapsed().as_secs_f32());
        };
        wait("noticed", &mut |m| m.news().iter().any(|n| n.came == [NAME]));
        let mut heard = Vec::new();
        wait("played", &mut |_| {
            heard.extend(studio.heard());
            matches!(heard[..], [Event::NoteOn { key: 60, .. }])
        });
        other.wait().unwrap();
        println!("unplugged after {:.2} s", start.elapsed().as_secs_f32());
        wait("let go", &mut |m| m.news().iter().any(|n| n.gone == [NAME]) && studio.heard() == [Event::off(60)]);
    }
}
