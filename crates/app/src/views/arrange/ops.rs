//! Edits of the arrangement as plain functions on a project, so that a
//! gesture can be previewed on a copy and then done for real.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use innards_dsp::Sample;
use innards_song::*;

use crate::parts::lanes::blocks::{self, Held};

/// Shortest clip.
pub const LEAST: Tick = PPQ / 8;
/// A fade that only prevents a click.
const NO_FADE: f32 = 0.003;

pub fn fits(clip: &Clip, kind: TrackKind) -> bool {
    match clip.content {
        Content::Notes(_) => kind == TrackKind::Instrument,
        Content::Audio(_) => kind == TrackKind::Audio,
    }
}

/// The part of a clip between two song positions.
pub fn slice(map: &TempoMap, c: &Clip, from: Tick, to: Tick) -> Clip {
    let (a, b) = (from.max(c.start), to.min(c.end()));
    let mut out = c.clone();
    out.start = a;
    out.len = b - a;
    out.offset = c.offset + a - c.start;
    if let Some(l) = c.loop_len.filter(|l| *l > 0) {
        out.offset = out.offset.rem_euclid(l);
    }
    out.pin(map);
    if let Content::Audio(au) = &mut out.content {
        if a > c.start {
            au.fade_in = NO_FADE;
        }
        if b < c.end() {
            au.fade_out = NO_FADE;
        }
    }
    out
}

/// Make room on a track: what lies between the two positions is cut away,
/// except from the clips in `keep`.
pub fn carve(p: &mut Project, track: u64, from: Tick, to: Tick, keep: &BTreeSet<u64>) {
    let mut next = p.next_id;
    let Some(t) = p.track(track) else { return };
    let hit = |c: &Clip| !keep.contains(&c.id) && c.start < to && c.end() > from;
    if !t.clips.iter().any(|c| hit(c)) {
        return;
    }
    let map = p.tempo_map();
    let mut clips = Vec::with_capacity(t.clips.len() + 1);
    for c in &t.clips {
        if !hit(c) {
            clips.push(c.clone());
            continue;
        }
        let left = c.start < from;
        if left {
            clips.push(Arc::new(slice(&map, c, c.start, from)));
        }
        if c.end() > to {
            let mut r = slice(&map, c, to, c.end());
            if left {
                r.id = next;
                next += 1;
            }
            clips.push(Arc::new(r));
        }
    }
    p.next_id = next;
    if let Some(t) = p.track_mut(track) {
        t.clips = clips;
    }
}

/// Put a clip on a track, on top of what is there.
pub fn put(p: &mut Project, track: u64, clip: Clip, keep: &BTreeSet<u64>) {
    carve(p, track, clip.start, clip.end(), keep);
    if let Some(t) = p.track_mut(track) {
        t.clips.push(Arc::new(clip));
        t.clips.sort_by_key(|c| c.start);
    }
}

/// After a clip has grown in place: it covers what it reaches over. Two
/// clips at the same time would both sound, with only one to be seen; but
/// sounds may go over into each other, see [`lay`].
pub fn settle(p: &mut Project, id: u64) {
    let Some((t, c)) = p.clip(id) else { return };
    let (track, clip) = (t.id, (**c).clone());
    // It can't have grown into what it lies within: it was put there.
    let within = |o: &Arc<Clip>| o.start < clip.start && o.end() > clip.end() && is_audio(o) && is_audio(&clip);
    let keep = t.clips.iter().filter(|o| within(o)).map(|o| o.id).chain([id]).collect();
    remove(p, &[id].into());
    lay(p, track, clip, &keep);
    tidy(p);
}

// ---- crossfades ------------------------------------------------------------------------

fn is_audio(c: &Clip) -> bool {
    matches!(c.content, Content::Audio(_))
}

/// `a` ends while `b` is on, which began later.
fn meets(a: &Clip, b: &Clip) -> bool {
    a.start < b.start && b.start < a.end() && a.end() < b.end()
}

/// Put a clip on a track, on top of what is there. Where the end of one sound
/// lies over the beginning of another, one goes over into the other; whatever
/// else is under it is cut away.
pub fn lay(p: &mut Project, track: u64, clip: Clip, keep: &BTreeSet<u64>) {
    let Some(t) = p.track(track).filter(|_| is_audio(&clip)) else { return put(p, track, clip, keep) };
    let others = || t.clips.iter().filter(|o| is_audio(o) && !keep.contains(&o.id) && o.id != clip.id);
    let before: Vec<u64> = others().filter(|o| meets(o, &clip)).map(|o| o.id).collect();
    let after: Vec<u64> = others().filter(|o| meets(&clip, o)).map(|o| o.id).collect();
    let id = clip.id;
    let keep = before.iter().chain(&after).chain(keep).copied().collect();
    put(p, track, clip, &keep);
    before.iter().for_each(|o| cross(p, *o, id));
    after.iter().for_each(|o| cross(p, id, *o));
}

/// Seconds in which both clips sound.
fn overlap(map: &TempoMap, a: &Clip, b: &Clip) -> f32 {
    (map.seconds(a.end() as f64) - map.seconds(b.start as f64)) as f32
}

/// The end of `a` goes over into the beginning of `b`.
fn cross(p: &mut Project, a: u64, b: u64) {
    let (Some((_, x)), Some((_, y))) = (p.clip(a), p.clip(b)) else { return };
    let map = p.tempo_map();
    let by = overlap(&map, x, y);
    // The same sound at the same place adds up by itself.
    let round = !in_step(&map, x, y);
    set_side(p, a, true, by, round);
    set_side(p, b, false, by, round);
}

fn set_side(p: &mut Project, id: u64, out: bool, seconds: f32, round: bool) {
    if let Some(Content::Audio(a)) = p.clip_mut(id).map(|c| &mut c.content) {
        if out {
            (a.fade_out, a.round.1) = (seconds, round);
        } else {
            (a.fade_in, a.round.0) = (seconds, round);
        }
    }
}

/// Sounds that end while another one has already begun.
pub fn overlaps(t: &Track) -> impl Iterator<Item = (&Clip, &Clip)> {
    let sounds = || t.clips.iter().map(|c| &**c).filter(|c| is_audio(c));
    sounds().flat_map(move |x| sounds().filter(|y| meets(x, y)).map(move |y| (x, y)))
}

/// Where one of these clips goes over into another, first the one that ends.
fn crossings(t: &Track, map: &TempoMap) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    for (x, y) in overlaps(t) {
        let (Content::Audio(a), Content::Audio(b)) = (&x.content, &y.content) else { continue };
        let by = overlap(map, x, y);
        let like = |s: f32| (s - by).abs() < 1e-3 + by * 0.02;
        if like(a.fade_out) && like(b.fade_in) {
            out.push((x.id, y.id));
        }
    }
    out
}

/// Clips that are about to move away or change their length: the crossfades
/// they are part of end, on the clips in `side` only. They come back if the
/// clips still meet afterwards.
fn uncross(p: &mut Project, ids: &BTreeSet<u64>, side: impl Fn(u64) -> bool) {
    let map = p.tempo_map();
    let usual = AudioClip::default();
    let pairs: Vec<(u64, u64)> = p.tracks.iter().flat_map(|t| crossings(t, &map)).collect();
    for (a, b) in pairs {
        if ids.contains(&a) == ids.contains(&b) {
            continue;
        }
        if side(a) {
            set_side(p, a, true, usual.fade_out, false);
        }
        if side(b) {
            set_side(p, b, false, usual.fade_in, false);
        }
    }
}

/// A long fade that led over to a sound which is no longer there becomes an
/// ordinary end again.
fn tidy(p: &mut Project) {
    let usual = AudioClip::default();
    let mut loose = Vec::new();
    for t in &p.tracks {
        for c in &t.clips {
            let Content::Audio(a) = &c.content else { continue };
            let meets = |out: bool| t.clips.iter().any(|o| is_audio(o) && if out { meets(c, o) } else { meets(o, c) });
            loose.extend([(true, a.round.1), (false, a.round.0)].into_iter().filter(|(out, on)| *on && !meets(*out)).map(|s| (c.id, s.0)));
        }
    }
    for (id, out) in loose {
        set_side(p, id, out, if out { usual.fade_out } else { usual.fade_in }, false);
    }
}

/// Take clips away for good.
pub fn delete(p: &mut Project, ids: &BTreeSet<u64>) {
    uncross(p, ids, |_| true);
    remove(p, ids);
    tidy(p);
}

/// Clips that sound together with each of these without going over into them:
/// someone laid them on top of each other, so they leave each other alone.
fn friends(p: &Project, ids: &BTreeSet<u64>) -> HashMap<u64, Vec<u64>> {
    let map = p.tempo_map();
    let mut out: HashMap<u64, Vec<u64>> = HashMap::new();
    for t in &p.tracks {
        let crossed = crossings(t, &map);
        for x in t.clips.iter().filter(|c| ids.contains(&c.id)) {
            let with = |y: &&Arc<Clip>| {
                !ids.contains(&y.id) && x.start < y.end() && y.start < x.end()
                    && !crossed.contains(&(x.id, y.id)) && !crossed.contains(&(y.id, x.id))
            };
            out.insert(x.id, t.clips.iter().filter(with).map(|y| y.id).collect());
        }
    }
    out
}

fn lift(p: &mut Project, ids: &BTreeSet<u64>) -> Vec<(u64, Clip)> {
    let from: Vec<(u64, Clip)> = clips(p, ids);
    remove(p, ids);
    from
}

/// The clips with these ids and their tracks, by time.
pub fn clips(p: &Project, ids: &BTreeSet<u64>) -> Vec<(u64, Clip)> {
    let all = p.tracks.iter().flat_map(|t| t.clips.iter().map(|c| (t.id, c)));
    let mut v: Vec<_> = all.filter(|(_, c)| ids.contains(&c.id)).map(|(t, c)| (t, (**c).clone())).collect();
    v.sort_by_key(|(_, c)| c.start);
    v
}

pub fn remove(p: &mut Project, ids: &BTreeSet<u64>) {
    let tracks: Vec<u64> = p.tracks.iter().filter(|t| t.clips.iter().any(|c| ids.contains(&c.id))).map(|t| t.id).collect();
    for t in tracks {
        if let Some(t) = p.track_mut(t) {
            t.clips.retain(|c| !ids.contains(&c.id));
        }
    }
}

/// First start and last end.
pub fn extent(p: &Project, ids: &BTreeSet<u64>) -> Option<(Tick, Tick)> {
    let c = clips(p, ids);
    Some((c.iter().map(|c| c.1.start).min()?, c.iter().map(|c| c.1.end()).max()?))
}

/// Where moved clips go.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Across {
    #[default]
    Same,
    /// This many tracks further down among those that can hold them.
    By(i32),
    /// Onto new tracks, each like the one they come from.
    New,
}

/// Move or copy clips by `by` ticks. Returns the ids of the moved clips. With
/// `along` they take the automation under them with them.
pub fn shift(p: &mut Project, ids: &BTreeSet<u64>, by: Tick, across: Across, copy: bool, along: bool) -> BTreeSet<u64> {
    let held = if along { blocks::under_clips(p, &clips(p, ids)) } else { vec![] };
    let first = extent(p, ids).map_or(0, |e| e.0);
    let by = by.max(-first);
    let (done, went) = carry(p, ids, by, across, copy);
    blocks::follow(p, &held, by, copy, |t| went.get(&t).copied().unwrap_or(t));
    done
}

/// Clips go by `by`, and nothing else. Also returns which track those of a
/// track are on now.
fn carry(p: &mut Project, ids: &BTreeSet<u64>, by: Tick, across: Across, copy: bool) -> (BTreeSet<u64>, HashMap<u64, u64>) {
    let friends = if copy { HashMap::new() } else { friends(p, ids) };
    let mut moved = if copy {
        // The copies begin without the crossfades of what they are copied from.
        let mut q = p.clone();
        uncross(&mut q, ids, |id| ids.contains(&id));
        clips(&q, ids)
    } else {
        uncross(p, ids, |_| true);
        lift(p, ids)
    };
    if copy {
        for (_, c) in &mut moved {
            c.id = p.fresh_id();
        }
    }
    let mut new = HashMap::new();
    if across == Across::New {
        for (t, _) in &moved {
            new.entry(*t).or_insert_with(|| twin_track(p, *t).unwrap_or(*t));
        }
    }
    let done: BTreeSet<u64> = moved.iter().map(|c| c.1.id).collect();
    let rows: BTreeSet<u64> = moved.iter().map(|c| c.0).collect();
    let mut went = HashMap::new();
    for (track, mut c) in moved {
        c.start += by;
        let to = match across {
            Across::Same => track,
            Across::By(n) => neighbour(p, track, n, &rows),
            Across::New => new.get(&track).copied().unwrap_or(track),
        };
        went.insert(track, to);
        let keep = friends.get(&c.id).into_iter().flatten().chain(&done).copied().collect();
        lay(p, to, c, &keep);
    }
    tidy(p);
    (done, went)
}

/// The track `n` further among those of the same kind. All of `with` stop as
/// soon as one of them is at the end, so that they don't end up on top of
/// each other.
fn neighbour(p: &Project, track: u64, n: i32, with: &BTreeSet<u64>) -> u64 {
    let Some(kind) = p.track(track).map(|t| t.kind) else { return track };
    let like: Vec<u64> = p.tracks.iter().filter(|t| t.kind == kind).map(|t| t.id).collect();
    let index = |id: u64| like.iter().position(|t| *t == id).map(|i| i as i32);
    let i = index(track).unwrap_or(0);
    let all = || with.iter().filter_map(|t| index(*t)).chain([i]);
    let (first, last) = (all().min().unwrap_or(i), all().max().unwrap_or(i));
    let n = n.clamp(-first, like.len() as i32 - 1 - last);
    like.get((i + n) as usize).copied().unwrap_or(track)
}

/// An empty track with the same sound, below the last one.
fn twin_track(p: &mut Project, track: u64) -> Option<u64> {
    let id = duplicate_track(p, track)?;
    let t = p.track_mut(id)?;
    t.clips.clear();
    t.automation.clear();
    t.show_automation = false;
    let i = p.tracks.iter().position(|t| t.id == id)?;
    let t = p.tracks.remove(i);
    p.tracks.push(t);
    Some(id)
}

/// Copies right after the originals. Returns the ids of the copies.
pub fn duplicate(p: &mut Project, ids: &BTreeSet<u64>, along: bool) -> BTreeSet<u64> {
    match extent(p, ids) {
        Some((a, b)) => shift(p, ids, b - a, Across::Same, true, along),
        None => BTreeSet::new(),
    }
}

/// Repeat what clips play from `range.0` to `range.1` right after it, in place
/// of what is there.
pub fn duplicate_part(p: &mut Project, ids: &BTreeSet<u64>, range: (Tick, Tick), along: bool) -> BTreeSet<u64> {
    let ((a, b), map) = (range, p.tempo_map());
    let mut parts = clips(p, ids);
    parts.retain(|(_, c)| c.start < b && c.end() > a);
    let tracks: BTreeSet<u64> = parts.iter().map(|c| c.0).filter(|_| along).collect();
    let held: Vec<Held> = tracks.iter().flat_map(|t| blocks::under(p, *t, &[range])).collect();
    let mut done = BTreeSet::new();
    for (track, c) in parts {
        let mut c = slice(&map, &c, a, b);
        (c.id, c.start) = (p.fresh_id(), c.start + b - a);
        done.insert(c.id);
        put(p, track, c, &done);
    }
    tidy(p);
    blocks::follow(p, &held, b - a, true, |t| t);
    done
}

/// Paste clips whose starts are relative to `at`. Clips of a single track go
/// to `onto` if they can be there, and `along` is their automation. Returns
/// the new ids.
pub fn paste(p: &mut Project, held: &[(u64, Clip)], along: &[Held], at: Tick, onto: Option<u64>) -> BTreeSet<u64> {
    let one = held.windows(2).all(|w| w[0].0 == w[1].0);
    let (mut done, mut went) = (BTreeSet::new(), HashMap::new());
    // Those from the same track lie as they lay there.
    let mut like: HashMap<u64, BTreeSet<u64>> = HashMap::new();
    for (from, c) in held {
        let fit = |t: &u64| p.track(*t).is_some_and(|t| fits(c, t.kind));
        let any = p.tracks.iter().find(|t| fits(c, t.kind)).map(|t| t.id);
        let Some(to) = onto.filter(|_| one).filter(fit).or(Some(*from).filter(fit)).or(any) else { continue };
        let mut c = c.clone();
        c.id = p.fresh_id();
        c.start += at;
        // Several may end up on one track, if theirs are gone.
        let mine = like.entry(*from).or_default();
        lay(p, to, c.clone(), mine);
        mine.insert(c.id);
        done.insert(c.id);
        went.insert(*from, to);
    }
    tidy(p);
    blocks::follow(p, along, at, true, |t| went.get(&t).copied().unwrap_or(t));
    done
}

/// Cut clips in two. Returns the ids of the right halves.
pub fn split(p: &mut Project, ids: &BTreeSet<u64>, at: Tick) -> BTreeSet<u64> {
    let map = p.tempo_map();
    let mut out = BTreeSet::new();
    for (track, c) in clips(p, ids) {
        if at <= c.start || at >= c.end() {
            continue;
        }
        let (left, mut right) = (slice(&map, &c, c.start, at), slice(&map, &c, at, c.end()));
        right.id = p.fresh_id();
        out.insert(right.id);
        if let Some(t) = p.track_mut(track) {
            t.clips.retain(|x| x.id != c.id);
            t.clips.extend([Arc::new(left), Arc::new(right)]);
        }
    }
    out
}

/// Why clips can't be joined.
pub type Refusal = &'static str;

/// Make one clip of several on the same track. Returns its id.
pub fn join(p: &mut Project, ids: &BTreeSet<u64>) -> Result<u64, Refusal> {
    let parts = clips(p, ids);
    let [(track, first), rest @ ..] = &parts[..] else { return Err("Select the clips to join") };
    if rest.is_empty() {
        return Err("Select two or more clips to join");
    }
    if rest.iter().any(|(t, _)| t != track) {
        return Err("Only clips on the same track can be joined");
    }
    if rest.iter().any(|(_, c)| c.muted != first.muted) {
        return Err("Some of these are muted. Make them all sound, or none, to join them");
    }
    let mut whole = first.clone();
    whole.len = parts.iter().map(|c| c.1.end()).max().unwrap_or(first.end()) - first.start;
    let between = |c: &Arc<Clip>| !ids.contains(&c.id) && c.start < whole.end() && c.end() > whole.start;
    match &first.content {
        Content::Audio(_) => {
            let map = p.tempo_map();
            let follows = |a: &Clip, b: &Clip| a.end() == b.start && in_step(&map, a, b);
            if !parts.windows(2).all(|w| follows(&w[0].1, &w[1].1)) {
                return Err("Only neighbouring parts of the same recording can be joined");
            }
            if let (Content::Audio(a), Some((_, last))) = (&mut whole.content, rest.last())
                && let Content::Audio(b) = &last.content
            {
                a.fade_out = b.fade_out;
            }
        }
        Content::Notes(_) if p.track(*track).is_some_and(|t| t.clips.iter().any(between)) => {
            return Err("Another clip lies between these. Select it as well to join them");
        }
        Content::Notes(_) => {
            let notes = parts.iter().flat_map(|(_, c)| flat(c, first.start)).collect::<Vec<_>>();
            whole.content = Content::Notes(Arc::new(sorted(notes)));
            (whole.offset, whole.loop_len, whole.transpose) = (0, None, 0);
        }
    }
    remove(p, ids);
    let id = whole.id;
    put(p, *track, whole, &BTreeSet::new());
    Ok(id)
}

fn sorted(mut n: Vec<Note>) -> Vec<Note> {
    n.sort_by_key(|n| (n.start, n.key));
    n
}

/// The notes a clip plays, written out, starting from `origin`.
fn flat(c: &Clip, origin: Tick) -> Vec<Note> {
    let Some(notes) = c.notes() else { return Vec::new() };
    let key = |k: u8| (k as i32 + c.transpose as i32).clamp(0, 127) as u8;
    let one = |(a, b, i): (Tick, Tick, usize)| Note { start: a - origin, len: b - a, key: key(notes[i].key), ..notes[i].clone() };
    c.sounding().into_iter().map(one).collect()
}

/// Both play the same recording, and would play the same place in it at the
/// same time.
fn in_step(map: &TempoMap, a: &Clip, b: &Clip) -> bool {
    let (Content::Audio(x), Content::Audio(y)) = (&a.content, &b.content) else { return false };
    if a.loop_len != b.loop_len || (&x.sample, x.gain_db, x.rate, x.reverse) != (&y.sample, y.gain_db, y.rate, y.reverse) {
        return false;
    }
    let same = |s: f64, t: f64| (s - t).abs() < 1e-4;
    let zero = |c: &Clip| c.start - c.offset;
    match a.loop_len.filter(|l| *l > 0) {
        Some(l) => same(x.start, y.start) && (zero(a) - zero(b)) % l == 0,
        None => {
            // Where they would be at the beginning of the song.
            let first = |c: &Clip, a: &AudioClip| a.start / a.rate - map.seconds(zero(c) as f64);
            same(first(a, x), first(b, y))
        }
    }
}

/// Move the left (`left`) or right edge of clips by `by` ticks. They cover
/// other clips, but not each other.
pub fn resize(p: &mut Project, ids: &BTreeSet<u64>, left: bool, by: Tick) {
    let map = p.tempo_map();
    let friends = friends(p, ids);
    let pairs: Vec<(u64, u64)> = p.tracks.iter().flat_map(|t| crossings(t, &map)).collect();
    uncross(p, ids, |_| true);
    let all = clips(p, ids);
    for (track, c) in all.iter().cloned() {
        let mut c = c;
        let room = sound_room(p, &c, &map);
        let others = || all.iter().filter(|(t, o)| *t == track && o.id != c.id).map(|o| &o.1);
        let by = if left {
            by.max(others().map(|o| o.end() - c.start).filter(|d| *d <= 0).max().unwrap_or(Tick::MIN))
        } else {
            by.min(others().map(|o| o.start - c.end()).filter(|d| *d >= 0).min().unwrap_or(Tick::MAX))
        };
        if left {
            let least = room.map_or(-c.start, |r| r.0.max(-c.start));
            let by = by.clamp(least.min(0), c.len - LEAST.min(c.len));
            c.start += by;
            c.len -= by;
            c.offset += by;
            if let Some(l) = c.loop_len.filter(|l| *l > 0) {
                c.offset = c.offset.rem_euclid(l);
            }
            c.pin(&map);
        } else {
            let most = room.map_or(Tick::MAX, |r| r.1.max(0));
            c.len = (c.len + by.min(most)).max(LEAST.min(c.len));
        }
        remove(p, &[c.id].into());
        let keep = friends.get(&c.id).into_iter().flatten().chain(ids).copied().collect();
        lay(p, track, c, &keep);
    }
    for (a, b) in pairs.into_iter().filter(|(a, b)| ids.contains(a) && ids.contains(b)) {
        if let (Some(x), Some(y)) = (p.clip(a), p.clip(b))
            && meets(x.1, y.1)
        {
            cross(p, a, b);
        }
    }
    tidy(p);
}

/// How far the edges of an audio clip can move before the recording ends.
fn sound_room(p: &Project, c: &Clip, map: &TempoMap) -> Option<(Tick, Tick)> {
    let Content::Audio(a) = &c.content else { return None };
    if c.loop_len.is_some_and(|l| l > 0) {
        return None;
    }
    let s = p.samples.get(&a.sample)?;
    let zero = map.seconds((c.start - c.offset) as f64);
    let first = map.tick(zero - a.start / a.rate).ceil() as Tick;
    let last = map.tick(zero + (s.seconds() as f64 - a.start) / a.rate).ceil() as Tick;
    Some((first - c.start, last - c.end()))
}

/// The tick at which an audio clip that plays through runs out of sound.
fn sound_end(p: &Project, c: &Clip, map: &TempoMap) -> Option<Tick> {
    sound_room(p, c, map).map(|r| c.end() + r.1)
}

/// Clips keep their length in beats, recordings in seconds. After the tempo
/// around them has changed (or they went to where there is another one), clips
/// that showed a recording to its end show it to its end again, as far as the
/// next clip lets them, and crossfades last as long as the overlap. `was` is
/// the song before the edit, `first` before the gesture it belongs to.
pub fn keep_ends(first: &Project, was: &Project, p: &mut Project) {
    let still = was.tempo == p.tempo;
    let same = |t: &Arc<Track>| still && was.track(t.id).is_none_or(|o| Arc::ptr_eq(o, t));
    let tracks: Vec<u64> = p.tracks.iter().filter(|t| t.kind == TrackKind::Audio && !same(t)).map(|t| t.id).collect();
    if tracks.is_empty() {
        return;
    }
    let (began, old, map) = (first.tempo_map(), was.tempo_map(), p.tempo_map());
    /// What the end of the sound depends on, apart from the tempo.
    fn plays(c: &Clip) -> Option<(&str, f64, f64, Tick)> {
        let Content::Audio(a) = &c.content else { return None };
        c.loop_len.is_none().then_some((&a.sample, a.start, a.rate, c.offset))
    }
    for id in tracks {
        let Some(t) = p.track(id) else { continue };
        let crossed = if still { crossings(t, &map) } else { was.track(id).map_or(vec![], |t| crossings(t, &old)) };
        let mut lens = Vec::new();
        for c in t.clips.iter().filter(|c| plays(c).is_some()) {
            let Some(w) = was.clip(c.id).map(|w| w.1).filter(|w| w.len == c.len && plays(w) == plays(c)) else { continue };
            if still && w.start == c.start {
                continue;
            }
            // In a gesture many small steps would add up.
            let (o, om) = match first.clip(c.id).filter(|o| plays(o.1) == plays(c)) {
                Some(o) => (o.1, &began),
                None => (w, &old),
            };
            let (Some(before), Some(now)) = (sound_end(first, o, om), sound_end(p, c, &map)) else { continue };
            // Lengths are rounded up to whole ticks.
            if (before - o.end()).abs() > 2 {
                continue;
            }
            let end = c.start + o.len;
            let now = if (now - end).abs() <= 1 { end } else { now };
            let next = t.clips.iter().filter(|n| n.id != c.id && n.end() > end && n.start > c.start);
            let most = next.map(|n| if n.start >= end { n.start } else { n.end() - 1 }).min().unwrap_or(Tick::MAX);
            lens.push((c.id, (now.min(most.max(end)) - c.start).max(LEAST.min(o.len))));
        }
        for (c, len) in lens {
            if let Some(c) = p.clip_mut(c).filter(|c| c.len != len) {
                c.len = len;
            }
        }
        for (a, b) in crossed {
            let (Some((_, x)), Some((_, y))) = (p.clip(a), p.clip(b)) else { continue };
            let by = overlap(&map, x, y);
            if meets(x, y) && let (Content::Audio(u), Content::Audio(v)) = (&x.content, &y.content) && (u.fade_out, v.fade_in) != (by, by) {
                let round = (u.round.1, v.round.0);
                set_side(p, a, true, by, round.0);
                set_side(p, b, false, by, round.1);
            }
        }
    }
}

/// Let clips repeat what they show now. Does nothing to looped clips.
pub fn make_loop(p: &mut Project, ids: &BTreeSet<u64>) {
    let map = p.tempo_map();
    for (_, c) in clips(p, ids) {
        // What is shorter than this is no loop to `Clip::repair` either.
        if c.loop_len.is_some_and(|l| l > 0) || c.len < PPQ / 64 {
            continue;
        }
        let Some(m) = p.clip_mut(c.id) else { continue };
        // The loop starts at content time 0: move the content there.
        m.pin(&map);
        m.loop_len = Some(c.len);
        if m.offset == 0 {
            continue;
        }
        m.offset = 0;
        if let Content::Notes(n) = &mut m.content {
            let seen = c.offset..c.offset + c.len;
            let kept = n.iter().filter(|n| seen.contains(&n.start));
            *n = Arc::new(kept.map(|n| Note { start: n.start - c.offset, ..n.clone() }).collect());
        }
    }
}

/// Stop repeating: only the first round stays.
pub fn unloop(p: &mut Project, ids: &BTreeSet<u64>) {
    let map = p.tempo_map();
    for id in ids {
        if let Some(c) = p.clip_mut(*id)
            && let Some(l) = c.loop_len.take().filter(|l| *l > 0)
        {
            c.offset = c.offset.rem_euclid(l);
            c.len = c.len.min(l - c.offset);
            c.pin(&map);
        }
    }
}

pub fn transpose(p: &mut Project, ids: &BTreeSet<u64>, by: i8) {
    for id in ids {
        if let Some(c) = p.clip_mut(*id).filter(|c| c.notes().is_some()) {
            c.transpose = c.transpose.saturating_add(by).clamp(-48, 48);
        }
    }
}

/// Mute all, or unmute if all are muted.
pub fn toggle_mute(p: &mut Project, ids: &BTreeSet<u64>) {
    let on = clips(p, ids).iter().any(|c| !c.1.muted);
    for id in ids {
        if let Some(c) = p.clip_mut(*id) {
            c.muted = on;
        }
    }
}

/// An empty note clip, on a new track if there is none to put it on.
pub fn draw_clip(p: &mut Project, track: Option<u64>, from: Tick, to: Tick, hue: f32) -> u64 {
    let ok = |t: &u64| p.track(*t).is_some_and(|t| t.kind == TrackKind::Instrument);
    let track = track.filter(ok).unwrap_or_else(|| {
        let n = p.tracks.iter().filter(|t| t.kind == TrackKind::Instrument).count() + 1;
        p.add_track(&format!("Track {n}"), TrackKind::Instrument, hue)
    });
    let name = p.track(track).map_or(String::new(), |t| t.name.clone());
    carve(p, track, from, to, &BTreeSet::new());
    p.add_notes(track, from, to - from, &name, Vec::new())
}

/// A clip that plays a whole sample, on a new track unless `track` is an
/// audio track. Returns track and clip.
pub fn add_sample(p: &mut Project, track: Option<u64>, at: Tick, name: &str, s: &Arc<Sample>, hue: f32) -> (u64, u64) {
    let map = p.tempo_map();
    let end = map.tick(map.seconds(at as f64) + s.seconds() as f64).ceil() as Tick;
    let short = &crate::parts::sample_name(name);
    if p.samples.get(name).is_none() {
        p.samples.insert(name, s.clone());
    }
    let ok = |t: &u64| p.track(*t).is_some_and(|t| t.kind == TrackKind::Audio);
    let track = track.filter(ok).unwrap_or_else(|| p.add_track(short, TrackKind::Audio, hue));
    let id = p.fresh_id();
    let content = Content::Audio(AudioClip { sample: name.into(), ..Default::default() });
    let c = Clip { id, start: at, len: (end - at).max(LEAST), name: short.clone(), content, ..Default::default() };
    lay(p, track, c, &BTreeSet::new());
    (track, id)
}

/// A copy of a track right below it, with devices and clips of its own.
pub fn duplicate_track(p: &mut Project, id: u64) -> Option<u64> {
    let mut t = (**p.tracks.iter().find(|t| t.id == id)?).clone();
    t.id = p.fresh_id();
    let mut renamed = HashMap::new();
    for d in t.instrument.iter_mut().chain(&mut t.inserts) {
        let new = p.fresh_id();
        renamed.insert(d.id, new);
        d.id = new;
    }
    for c in &mut t.clips {
        Arc::make_mut(c).id = p.fresh_id();
    }
    for l in &mut t.automation {
        if let Target::Param { device, .. } = &mut l.target
            && let Some(new) = renamed.get(device)
        {
            *device = *new;
        }
    }
    t.strip.solo = false;
    let (new, i) = (t.id, p.tracks.iter().position(|t| t.id == id)?);
    p.tracks.insert(i + 1, Arc::new(t));
    Some(new)
}

/// Is this one of the rows at the bottom?
pub fn is_bus(t: &Track) -> bool {
    t.kind == TrackKind::Bus
}

/// Move a track so that it is number `to` among its like (tracks or buses),
/// into a group or out of all.
pub fn reorder(p: &mut Project, id: u64, to: usize, group: Option<u64>) {
    let Some(i) = p.tracks.iter().position(|t| t.id == id) else { return };
    let mut t = p.tracks.remove(i);
    if t.group != group {
        Arc::make_mut(&mut t).group = group;
    }
    let like: Vec<usize> = (0..p.tracks.len()).filter(|i| is_bus(&p.tracks[*i]) == is_bus(&t)).collect();
    let at = match like.get(to) {
        Some(i) => *i,
        None => like.last().map_or(p.tracks.len(), |i| i + 1),
    };
    p.tracks.insert(at, t);
    p.tidy_groups();
}

/// Put tracks into a new group, where the first of them is.
pub fn make_group(p: &mut Project, tracks: &[u64]) -> Option<u64> {
    let all: Vec<_> = p.tracks.iter().filter(|t| tracks.contains(&t.id) && !is_bus(t)).cloned().collect();
    let first = all.first()?;
    let drums = |t: &Arc<Track>| t.instrument.as_ref().is_some_and(|d| d.patch.meta.category == "drums");
    let taken = |name: &str| p.groups.iter().any(|g| g.name == name);
    let name = if all.iter().all(drums) && !taken("Drums") {
        "Drums".to_string()
    } else {
        (1..).map(|i| format!("Group {i}")).find(|n| !taken(n))?
    };
    let (id, hue) = (p.fresh_id(), first.hue);
    p.groups.push(Group { id, name, hue, folded: false });
    for t in all {
        p.track_mut(t.id)?.group = Some(id);
    }
    p.tidy_groups();
    Some(id)
}

/// Put tracks at the end of a group, or right below the one they are in.
pub fn into_group(p: &mut Project, tracks: &[u64], group: Option<u64>) {
    for id in tracks {
        let Some(i) = p.tracks.iter().position(|t| t.id == *id && t.group != group && !is_bus(t)) else { continue };
        let mut t = p.tracks.remove(i);
        let beside = group.or(t.group);
        Arc::make_mut(&mut t).group = group;
        let last = p.tracks.iter().rposition(|o| o.group == beside);
        p.tracks.insert(last.map_or(i, |l| l + 1), t);
    }
    p.tidy_groups();
}

/// Move a whole group so that `to` of the other tracks are above it.
pub fn move_group(p: &mut Project, group: u64, to: usize) {
    let (mine, mut rest): (Vec<_>, Vec<_>) = std::mem::take(&mut p.tracks).into_iter().partition(|t| t.group == Some(group));
    let like: Vec<usize> = (0..rest.len()).filter(|i| !is_bus(&rest[*i])).collect();
    let at = like.get(to).copied().unwrap_or(like.last().map_or(0, |i| i + 1));
    rest.splice(at..at, mine);
    p.tracks = rest;
    p.tidy_groups();
}

/// Open a gap of `len` ticks in the whole song.
pub fn insert_time(p: &mut Project, at: Tick, len: Tick) {
    let across: BTreeSet<u64> = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    split(p, &across, at);
    if let Some((i, bpm)) = glide_at(p, at) {
        // The tempo glides up to the gap, waits, and glides on after it.
        if p.tempo[i + 1].tick > at {
            p.tempo.insert(i + 1, TempoPoint { tick: at, bpm, glide: true });
        }
        move_after(p, at, len);
        p.tempo.insert(i + 1, TempoPoint { tick: at, bpm, glide: false });
    } else {
        move_after(p, at, len);
    }
    each_track(p, |t| blocks::open_time(t, at, len));
    let later = |t: Tick| if t >= at { t + len } else { t };
    let (a, b) = p.loop_range;
    p.loop_range = (later(a), if b > at { b + len } else { b });
}

/// Everything from `at` on, apart from curves, goes by `by`.
fn move_after(p: &mut Project, at: Tick, by: Tick) {
    let later = |t: Tick| if t >= at { t + by } else { t };
    for id in p.all_tracks().map(|t| t.id).collect::<Vec<_>>() {
        let Some(t) = p.track_mut(id) else { continue };
        for c in t.clips.iter_mut().filter(|c| c.start >= at) {
            Arc::make_mut(c).start += by;
        }
    }
    for m in &mut p.markers {
        m.tick = later(m.tick);
    }
    p.ends_at = p.ends_at.map(later);
    for q in p.tempo.iter_mut().filter(|q| q.tick > 0) {
        q.tick = later(q.tick);
    }
}

/// How fast it is just when a glide that began before it comes by at `t`, and
/// the number of the point where that begins.
fn glide_at(p: &Project, t: Tick) -> Option<(usize, f64)> {
    let i = p.tempo.iter().rposition(|q| q.tick < t).filter(|i| p.tempo[*i].glide)?;
    let (q, next) = (p.tempo[i], p.tempo.get(i + 1)?);
    Some((i, q.bpm + (next.bpm - q.bpm) * (t - q.tick) as f64 / (next.tick - q.tick) as f64))
}

fn each_track(p: &mut Project, f: impl Fn(&mut Track)) {
    for id in p.all_tracks().map(|t| t.id).collect::<Vec<_>>() {
        p.track_mut(id).into_iter().for_each(&f);
    }
}

/// Cut a stretch of time out of the whole song.
pub fn delete_time(p: &mut Project, from: Tick, to: Tick) {
    let bpm = p.tempo_map().bpm_at(to as f64);
    let glide = p.tempo.iter().rfind(|q| q.tick <= to).is_some_and(|q| q.glide);
    // A glide that is cut off comes as far as it had come.
    let cut = glide_at(p, from - 1).filter(|(i, _)| p.tempo[i + 1].tick > from).map(|c| c.1);
    let within = |t: Tick| t >= from && t < to;
    for id in p.all_tracks().map(|t| t.id).collect::<Vec<_>>() {
        carve(p, id, from, to, &BTreeSet::new());
    }
    each_track(p, |t| blocks::close_time(t, from, to));
    p.markers.retain(|m| !within(m.tick));
    p.ends_at = p.ends_at.map(|t| if within(t) { from } else { t }).filter(|t| *t > 0);
    p.tempo.retain(|q| q.tick <= 0 || !within(q.tick));
    move_after(p, to, from - to);
    if (p.tempo_map().bpm_at(from as f64) - bpm).abs() > 1e-9 {
        set_tempo(p, from, bpm);
        if let Some(q) = p.tempo.iter_mut().find(|q| q.tick == from.max(0)) {
            q.glide = glide;
        }
    }
    if let Some(bpm) = cut {
        set_tempo(p, from - 1, bpm);
        p.tempo.iter_mut().filter(|q| q.tick == from - 1).for_each(|q| q.glide = false);
    }
    let earlier = |t: Tick| if t >= to { t - (to - from) } else { t.min(from) };
    let (a, b) = p.loop_range;
    p.loop_range = (earlier(a), earlier(b));
}

/// Tempo from `at` on. In the middle of a glide, the rest of it goes on from
/// there.
pub fn set_tempo(p: &mut Project, at: Tick, bpm: f64) {
    let at = at.max(0);
    let glide = p.tempo.iter().rfind(|q| q.tick <= at).is_some_and(|q| q.glide);
    p.tempo.retain(|q| q.tick != at);
    p.tempo.push(TempoPoint { tick: at, bpm, glide });
    p.tempo.sort_by_key(|q| q.tick);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> (Project, u64, u64) {
        let mut p = Project::new("t", 120.0);
        let t = p.add_track("a", TrackKind::Instrument, 0.0);
        let notes = (0..16).map(|i| Note::new(i as f64, 0.5, 60 + i, 0.8)).collect();
        let c = p.add_notes(t, 0, 16 * PPQ, "c", notes);
        (p, t, c)
    }

    fn heard(p: &Project) -> Vec<(Tick, u8)> {
        let mut v = Vec::new();
        for c in p.tracks.iter().flat_map(|t| &t.clips) {
            let n = c.notes().unwrap();
            v.extend(c.sounding().iter().map(|s| (s.0 / PPQ, (n[s.2].key as i32 + c.transpose as i32) as u8)));
        }
        v.sort();
        v
    }

    #[test]
    fn a_clip_that_grew_covers_its_neighbours() {
        let (mut p, t, c) = song();
        let d = p.add_notes(t, 20 * PPQ, 4 * PPQ, "", vec![Note::new(0.0, 1.0, 1, 1.0), Note::new(2.0, 1.0, 2, 1.0)]);
        p.clip_mut(c).unwrap().len = 22 * PPQ;
        settle(&mut p, c);
        let d = p.clip(d).unwrap().1;
        assert_eq!((d.start, d.end(), d.sounding().len()), (22 * PPQ, 24 * PPQ, 1));
    }

    #[test]
    fn clips_moved_or_stretched_together_do_not_land_on_each_other() {
        let mut p = Project::new("t", 120.0);
        let t: Vec<u64> = (0..3).map(|_| p.add_track("a", TrackKind::Instrument, 0.0)).collect();
        let audio = p.add_track("b", TrackKind::Audio, 0.0);
        let ids: BTreeSet<u64> = t[..2].iter().map(|t| p.add_notes(*t, 0, 4 * PPQ, "", vec![])).collect();
        let rows = |p: &Project| p.tracks.iter().map(|t| t.clips.len()).collect::<Vec<_>>();
        shift(&mut p, &ids, 0, Across::By(5), false, false);
        assert_eq!(rows(&p), [0, 1, 1, 0]);
        shift(&mut p, &ids, 0, Across::By(-5), false, false);
        assert_eq!(rows(&p), [1, 1, 0, 0]);
        // Onto new tracks: each kind on one of its own.
        let id = p.fresh_id();
        let content = Content::Audio(AudioClip::default());
        put(&mut p, audio, Clip { id, content, ..Default::default() }, &BTreeSet::new());
        let all = ids.iter().copied().chain([id]).collect();
        shift(&mut p, &all, 0, Across::New, false, false);
        assert_eq!(rows(&p), [0, 0, 0, 0, 1, 1, 1]);
        assert!(p.tracks.iter().all(|t| t.clips.iter().all(|c| fits(c, t.kind))));

        let (mut p, _, c) = song();
        let right = split(&mut p, &[c].into(), 8 * PPQ);
        let both = right.iter().copied().chain([c]).collect();
        let edges = |p: &Project| p.tracks[0].clips.iter().map(|c| (c.start / PPQ, c.end() / PPQ)).collect::<Vec<_>>();
        resize(&mut p, &both, false, 2 * PPQ);
        assert_eq!(edges(&p), [(0, 8), (8, 18)]);
        resize(&mut p, &both, true, -2 * PPQ);
        assert_eq!(edges(&p), [(0, 8), (8, 18)]);
        // Shorter works for all.
        resize(&mut p, &both, false, -2 * PPQ);
        assert_eq!(edges(&p), [(0, 6), (8, 16)]);
    }

    #[test]
    fn splitting_and_joining_changes_nothing_you_hear() {
        let (mut p, _, c) = song();
        p.clip_mut(c).unwrap().loop_len = Some(6 * PPQ);
        p.clip_mut(c).unwrap().transpose = 5;
        let before = heard(&p);
        let right = split(&mut p, &[c].into(), 7 * PPQ);
        let right2 = split(&mut p, &right, 11 * PPQ);
        assert_eq!(p.tracks[0].clips.len(), 3);
        assert_eq!(heard(&p), before);
        let all = [c].into_iter().chain(right).chain(right2).collect();
        let id = join(&mut p, &all).unwrap();
        assert_eq!((p.tracks[0].clips.len(), id), (1, c));
        assert_eq!(heard(&p), before);
    }

    #[test]
    fn a_clip_dropped_onto_another_covers_it() {
        let (mut p, t, c) = song();
        let id = draw_clip(&mut p, Some(t), 4 * PPQ, 8 * PPQ, 0.0);
        let mut at: Vec<_> = p.tracks[0].clips.iter().map(|c| (c.start / PPQ, c.len / PPQ, c.offset / PPQ)).collect();
        at.sort();
        assert_eq!(at, [(0, 4, 0), (4, 4, 0), (8, 8, 8)]);
        assert!(p.clip(c).is_some() && p.clip(id).is_some());
        // Every id is still unique.
        let ids: BTreeSet<u64> = p.tracks[0].clips.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), 3);
    }

    #[test]
    fn looping_what_is_visible() {
        let (mut p, _, c) = song();
        resize(&mut p, &[c].into(), true, 4 * PPQ);
        resize(&mut p, &[c].into(), false, -10 * PPQ);
        assert_eq!(heard(&p), [(4, 64), (5, 65)]);
        make_loop(&mut p, &[c].into());
        resize(&mut p, &[c].into(), false, 2 * PPQ);
        assert_eq!(heard(&p), [(4, 64), (5, 65), (6, 64), (7, 65)]);
        unloop(&mut p, &[c].into());
        assert_eq!(heard(&p), [(4, 64), (5, 65)]);
    }

    #[test]
    fn audio_stops_where_the_recording_ends() {
        let mut p = Project::new("t", 120.0);
        let s = Arc::new(Sample::mono("s", 1000.0, vec![0.1; 4000]));
        let (_, id) = add_sample(&mut p, None, 8 * PPQ, "x/s", &s, 0.3);
        assert_eq!(p.clip(id).unwrap().1.len, 8 * PPQ);
        assert_eq!(p.clip(id).unwrap().1.name, "s");
        resize(&mut p, &[id].into(), false, 5 * PPQ);
        assert_eq!(p.clip(id).unwrap().1.len, 8 * PPQ);
        resize(&mut p, &[id].into(), true, 3 * PPQ);
        resize(&mut p, &[id].into(), true, -5 * PPQ);
        let c = p.clip(id).unwrap().1;
        assert_eq!((c.start, c.offset, c.len), (8 * PPQ, 0, 8 * PPQ));
        let right = split(&mut p, &[id].into(), 10 * PPQ);
        let both: BTreeSet<u64> = right.iter().copied().chain([id]).collect();
        assert!(join(&mut p, &both).is_ok());
        assert_eq!(p.clip(id).unwrap().1.len, 8 * PPQ);
    }

    /// Two seconds each: a from 0 to 4 beats, b from 4 to 8.
    fn sounds() -> (Project, u64, u64) {
        let mut p = Project::new("t", 120.0);
        let long = |x: f32| Arc::new(Sample::mono("s", 1000.0, vec![x; 6000]));
        let (t, a) = add_sample(&mut p, None, 0, "a", &long(0.1), 0.3);
        resize(&mut p, &[a].into(), false, -8 * PPQ);
        let (_, b) = add_sample(&mut p, Some(t), 4 * PPQ, "b", &long(0.2), 0.3);
        resize(&mut p, &[b].into(), false, -8 * PPQ);
        (p, a, b)
    }

    fn beats(p: &Project) -> Vec<(Tick, Tick)> {
        p.tracks[0].clips.iter().map(|c| (c.start / PPQ, c.end() / PPQ)).collect()
    }

    fn audio(p: &Project, id: u64) -> AudioClip {
        let Content::Audio(a) = &p.clip(id).unwrap().1.content else { panic!() };
        a.clone()
    }

    #[test]
    fn sounds_that_meet_go_over_into_each_other() {
        let (p, a, b) = sounds();
        assert_eq!(beats(&p), [(0, 4), (4, 8)]);
        let usual = AudioClip::default();
        let mut q = p.clone();
        resize(&mut q, &[a].into(), false, 2 * PPQ);
        assert_eq!(beats(&q), [(0, 6), (4, 8)]);
        assert_eq!((audio(&q, a).fade_out, audio(&q, b).fade_in), (1.0, 1.0));
        assert_eq!((audio(&q, a).round, audio(&q, b).round), ((false, true), (true, false)));
        assert_eq!(crossings(&q.tracks[0], &q.tempo_map()), [(a, b)]);
        // Moving one of them changes the crossfade, or ends it.
        let mut r = q.clone();
        shift(&mut r, &[b].into(), PPQ, Across::Same, false, false);
        assert_eq!((beats(&r), audio(&r, a).fade_out, audio(&r, b).fade_in), (vec![(0, 6), (5, 9)], 0.5, 0.5));
        shift(&mut r, &[b].into(), 3 * PPQ, Across::Same, false, false);
        assert_eq!((audio(&r, a).fade_out, audio(&r, b).fade_in, audio(&r, b).round), (usual.fade_out, usual.fade_in, (false, false)));
        // Right over it, it still covers it; in the middle it cuts a hole.
        let mut r = q.clone();
        shift(&mut r, &[b].into(), -4 * PPQ, Across::Same, false, false);
        assert_eq!(beats(&r), [(0, 4), (4, 6)]);
        let mut r = p.clone();
        resize(&mut r, &[b].into(), false, -2 * PPQ);
        shift(&mut r, &[b].into(), -3 * PPQ, Across::Same, false, false);
        assert_eq!(beats(&r), [(0, 1), (1, 3), (3, 4)]);
        // Without the other one, an end is an end.
        let mut r = q.clone();
        delete(&mut r, &[b].into());
        assert_eq!((audio(&r, a).fade_out, audio(&r, a).round), (usual.fade_out, (false, false)));
        // Both longer: still a crossfade, as long as the overlap.
        let mut r = q.clone();
        resize(&mut r, &[a, b].into(), false, PPQ);
        assert_eq!((beats(&r), audio(&r, a).fade_out, audio(&r, b).fade_in), (vec![(0, 7), (4, 9)], 1.5, 1.5));
        // A copy takes only itself.
        let mut r = q.clone();
        let c = shift(&mut r, &[b].into(), 8 * PPQ, Across::Same, true, false);
        let c = *c.first().unwrap();
        assert_eq!((audio(&r, c).fade_in, audio(&r, b).fade_in), (usual.fade_in, 1.0));
        // The halves of one sound add up to what it was.
        let mut r = p.clone();
        let right = split(&mut r, &[a].into(), 2 * PPQ);
        resize(&mut r, &[a].into(), false, PPQ);
        assert_eq!((beats(&r)[0], audio(&r, a).round, audio(&r, *right.first().unwrap()).fade_in), ((0, 3), (false, false), 0.5));
    }

    #[test]
    fn sounds_on_top_of_each_other_stay_whole() {
        let (mut p, a, b) = sounds();
        p.clip_mut(a).unwrap().len = 12 * PPQ;
        let before = p.clip(a).unwrap().1.clone();
        // b lies within a, as in some demos.
        shift(&mut p, &[b].into(), PPQ, Across::Same, false, false);
        assert_eq!((beats(&p), &before), (vec![(0, 12), (5, 9)], p.clip(a).unwrap().1));
        resize(&mut p, &[b].into(), false, PPQ);
        shift(&mut p, &[a].into(), PPQ, Across::Same, false, false);
        assert_eq!(beats(&p), [(1, 13), (5, 10)]);
        settle(&mut p, b);
        assert_eq!(beats(&p), [(1, 13), (5, 10)]);
        // Notes too: one of them rings into the next.
        let mut p = Project::new("t", 120.0);
        let t = p.add_track("Buoy", TrackKind::Instrument, 0.1);
        let clip = |id, start, len| Arc::new(Clip { id, start: start * PPQ, len: len * PPQ, content: Content::Notes(Arc::new(vec![])), ..Default::default() });
        p.track_mut(t).unwrap().clips = vec![clip(91, 0, 5), clip(92, 4, 5), clip(93, 12, 4)];
        shift(&mut p, &[92].into(), -PPQ, Across::Same, false, false);
        assert_eq!(beats(&p), [(0, 5), (3, 8), (12, 16)]);
        shift(&mut p, &[92].into(), 8 * PPQ, Across::Same, false, false);
        assert_eq!(beats(&p), [(0, 5), (11, 16)], "what it wasn't on before is covered");
    }

    #[test]
    fn time_can_be_inserted_and_deleted() {
        let (mut p, t, _) = song();
        let before = heard(&p);
        p.markers = vec![Marker { tick: 8 * PPQ, name: "x".into() }];
        set_tempo(&mut p, 6 * PPQ, 90.0);
        p.track_mut(t).unwrap().lane_mut(Target::Gain).points = vec![Point::new(2.0, 0.0), Point::new(9.0, -6.0)];
        p.ends_at = Some(20 * PPQ);
        insert_time(&mut p, 4 * PPQ, 4 * PPQ);
        assert_eq!((p.markers[0].tick, p.ends_at), (12 * PPQ, Some(24 * PPQ)));
        assert_eq!(p.tempo[1].tick, 10 * PPQ);
        assert_eq!(heard(&p)[4].0, 8);
        delete_time(&mut p, 4 * PPQ, 8 * PPQ);
        assert_eq!(heard(&p), before);
        assert_eq!((p.markers[0].tick, p.ends_at), (8 * PPQ, Some(20 * PPQ)));
        assert_eq!(p.tracks[0].automation[0].points[1].tick, 9 * PPQ);
        // Deleting a tempo change keeps the tempo that follows.
        delete_time(&mut p, 5 * PPQ, 7 * PPQ);
        assert_eq!(p.tempo_map().bpm_at(5.0 * PPQ as f64), 90.0);
    }

    /// Whatever is done with groups: no track is lost, those of a group are
    /// next to each other, and there is none without tracks.
    #[test]
    fn groups_stay_together() {
        let mut x = 7u64;
        let mut dice = |n: usize| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 33) as usize % n
        };
        let mut p = Project::new("t", 120.0);
        for i in 0..9 {
            p.add_track(&format!("{i}"), if i % 4 == 3 { TrackKind::Bus } else { TrackKind::Instrument }, 0.0);
        }
        let mut ids: Vec<u64> = p.tracks.iter().map(|t| t.id).collect();
        for step in 0..3000 {
            let t = ids[dice(ids.len())];
            let g = p.groups.get(dice(4)).map(|g| g.id);
            match dice(7) {
                0 => _ = make_group(&mut p, &[t, ids[dice(ids.len())], ids[dice(ids.len())]]),
                1 => into_group(&mut p, &[t, ids[dice(ids.len())]], g),
                2 => reorder(&mut p, t, dice(10), g),
                3 => g.into_iter().for_each(|g| move_group(&mut p, g, dice(10))),
                4 if ids.len() < 14 => ids.extend(duplicate_track(&mut p, t)),
                5 if ids.len() > 5 => {
                    p.remove_track(t);
                    ids.retain(|o| *o != t);
                }
                _ => p.groups.retain(|o| Some(o.id) != g),
            }
            p.tidy_groups();
            let mut now: Vec<u64> = p.tracks.iter().map(|t| t.id).collect();
            now.sort();
            ids.sort();
            assert_eq!(now, ids, "step {step}");
            for g in &p.groups {
                let at: Vec<usize> = p.tracks.iter().enumerate().filter(|(_, t)| t.group == Some(g.id)).map(|x| x.0).collect();
                assert!(!at.is_empty() && at[at.len() - 1] - at[0] + 1 == at.len(), "step {step}: {at:?}");
            }
            assert!(p.tracks.iter().all(|t| t.group.is_none_or(|g| p.group(g).is_some() && !is_bus(t))));
        }
    }

    /// A track that joins a group goes there, and not the group to it.
    #[test]
    fn a_group_stays_where_it_is_when_it_grows() {
        let mut p = Project::new("t", 120.0);
        let ids: Vec<u64> = (0..6).map(|i| p.add_track(&format!("{i}"), TrackKind::Instrument, 0.0)).collect();
        let order = |p: &Project| p.tracks.iter().map(|t| t.name.clone()).collect::<String>();
        let g = make_group(&mut p, &ids[2..4]).unwrap();
        into_group(&mut p, &[ids[0]], Some(g));
        assert_eq!(order(&p), "123045");
        into_group(&mut p, &[ids[2]], None);
        assert_eq!(order(&p), "130245");
        move_group(&mut p, g, 0);
        assert_eq!(order(&p), "301245");
        move_group(&mut p, g, 4);
        assert_eq!(order(&p), "124530");
    }

    #[test]
    fn duplicated_tracks_share_nothing() {
        let mut p = crate::fixture::song();
        let id = p.tracks[0].id;
        let d = p.tracks[0].instrument.as_ref().unwrap().id;
        p.track_mut(id).unwrap().lane_mut(Target::Param { device: d, name: "cutoff".into() });
        let new = duplicate_track(&mut p, id).unwrap();
        assert_eq!(p.tracks[1].id, new);
        let t = p.track(new).unwrap();
        let mine = t.instrument.as_ref().unwrap().id;
        assert_ne!(mine, d);
        assert_eq!(t.automation[0].target, Target::Param { device: mine, name: "cutoff".into() });
        assert_ne!(t.clips[0].id, p.tracks[0].clips[0].id);
        reorder(&mut p, new, 3, None);
        assert_eq!(p.tracks[3].id, new);
        reorder(&mut p, new, 0, None);
        assert_eq!(p.tracks[0].id, new);
    }

    #[test]
    fn clips_only_go_where_they_fit() {
        let mut p = crate::fixture::song();
        let bass = p.tracks[0].clips[0].id;
        shift(&mut p, &[bass].into(), 0, Across::By(9), false, false);
        assert!(p.tracks[2].clips.iter().any(|c| c.id == bass));
        let n = p.tracks.len();
        let copy = shift(&mut p, &[bass].into(), PPQ, Across::New, true, false);
        assert_eq!(p.tracks.len(), n + 1);
        assert_eq!(p.tracks[n].clips.len(), 1);
        assert!(copy.contains(&p.tracks[n].clips[0].id) && p.tracks[n].instrument.is_some());
    }

    /// Seconds into the recording at which a clip begins, as the engine plays it.
    fn first(p: &Project, id: u64) -> f64 {
        let (c, map) = (p.clip(id).unwrap().1, p.tempo_map());
        let Content::Audio(a) = &c.content else { panic!() };
        a.start + (map.seconds(c.start as f64) - map.seconds((c.start - c.offset) as f64)) * a.rate
    }

    fn all(p: &Project) -> Vec<Clip> {
        p.tracks.iter().flat_map(|t| &t.clips).map(|c| (**c).clone()).collect()
    }

    #[test]
    fn a_chop_plays_the_same_words_at_any_tempo() {
        let (p, a, b) = sounds();
        let mut desk = crate::desk::Desk::offline();
        desk.open(p, None);
        desk.edit("Trim", |p| resize(p, &[b].into(), true, PPQ));
        let right = desk.edit("Split", |p| split(p, &[a].into(), 2 * PPQ));
        let right = *right.first().unwrap();
        assert_eq!((first(&desk.p, b), first(&desk.p, right)), (0.5, 1.0));
        let before = desk.p.clone();
        for bpm in [101.0, 60.0, 174.0] {
            desk.edit("Tempo", |p| set_tempo(p, 0, bpm));
            assert_eq!((first(&desk.p, b), first(&desk.p, right)), (0.5, 1.0), "at {bpm}");
        }
        desk.edit("Tempo there", |p| set_tempo(p, 5 * PPQ, 90.0));
        desk.edit("Move", |p| shift(p, &[b].into(), 9 * PPQ, Across::Same, false, false));
        assert_eq!(first(&desk.p, b), 0.5);
        (0..5).for_each(|_| desk.undo());
        assert_eq!(all(&desk.p), all(&before));
        // What was one is still one, also where the tempo changes within it.
        desk.edit("Tempo there", |p| set_tempo(p, PPQ, 90.0));
        let mut p = desk.p.clone();
        let whole = p.clip(right).unwrap().1.clone();
        let more = split(&mut p, &[right].into(), 3 * PPQ);
        assert!(join(&mut p, &more.into_iter().chain([right]).collect()).is_ok());
        assert_eq!(first(&p, right), 1.0);
        assert_eq!(*p.clip(right).unwrap().1, whole);
    }

    #[test]
    fn songs_from_before_begin_their_recordings_where_they_did() {
        let (mut p, a, _) = sounds();
        set_tempo(&mut p, PPQ, 90.0);
        p.clip_mut(a).unwrap().offset = 3 * PPQ;
        p.clip_mut(a).unwrap().start = 2 * PPQ;
        let was = first(&p, a);
        let mut desk = crate::desk::Desk::offline();
        desk.open(p, None);
        assert_eq!((desk.p.clip(a).unwrap().1.offset, first(&desk.p, a), desk.is_dirty()), (0, was, false));
    }

    #[test]
    fn a_recording_is_heard_to_its_end_at_any_tempo() {
        // Six seconds each, twelve beats; b begins right after a, and is cut.
        let mut p = Project::new("t", 120.0);
        let long = Arc::new(Sample::mono("s", 1000.0, vec![0.1; 6000]));
        let (t, a) = add_sample(&mut p, None, 0, "a", &long, 0.3);
        let (_, b) = add_sample(&mut p, Some(t), 20 * PPQ, "b", &long, 0.3);
        let (_, c) = add_sample(&mut p, Some(t), 40 * PPQ, "c", &long, 0.3);
        resize(&mut p, &[c].into(), false, -4 * PPQ);
        let mut desk = crate::desk::Desk::offline();
        desk.open(p.clone(), None);
        // By the wheel, in small steps that are one.
        let ends = |d: &crate::desk::Desk| -> Vec<Tick> { d.p.tracks[0].clips.iter().map(|c| c.len / PPQ).collect() };
        for bpm in 121..=180 {
            desk.drag("Change tempo", 1, |p| set_tempo(p, 0, bpm as f64));
        }
        assert_eq!(ends(&desk), [18, 18, 8]);
        for bpm in (100..180).rev().step_by(4) {
            desk.drag("Change tempo", 1, |p| set_tempo(p, 0, bpm as f64));
        }
        desk.drag("Change tempo", 1, |p| set_tempo(p, 0, 120.0));
        assert_eq!(all(&desk.p), all(&p), "there and back again");
        // Only as far as the next one lets it.
        desk.drag("Change tempo", 1, |p| set_tempo(p, 0, 240.0));
        assert_eq!(ends(&desk), [20, 20, 8]);
        desk.undo();
        assert_eq!(all(&desk.p), all(&p));
        // Into another tempo.
        desk.edit("Tempo there", |p| set_tempo(p, 60 * PPQ, 60.0));
        desk.edit("Move", |p| shift(p, &[b].into(), 40 * PPQ, Across::Same, false, false));
        assert_eq!(desk.p.clip(b).unwrap().1.len, 6 * PPQ);
        assert_eq!(desk.p.clip(a).unwrap().1.len, 12 * PPQ);
    }

    #[test]
    fn crossfades_last_as_long_as_the_overlap_at_any_tempo() {
        let (mut p, a, b) = sounds();
        resize(&mut p, &[a].into(), false, 2 * PPQ);
        let mut desk = crate::desk::Desk::offline();
        desk.open(p, None);
        desk.edit("Tempo", |p| set_tempo(p, 0, 60.0));
        assert_eq!((audio(&desk.p, a).fade_out, audio(&desk.p, b).fade_in), (2.0, 2.0));
        assert_eq!(crossings(&desk.p.tracks[0], &desk.p.tempo_map()), [(a, b)]);
    }

    /// A lane that opens within a stretch of time, or goes up evenly.
    fn ridden(points: &[(f64, f32)]) -> Project {
        let (mut p, t, _) = song();
        p.track_mut(t).unwrap().lane_mut(Target::Pan).points = points.iter().map(|q| Point::new(q.0, q.1)).collect();
        p
    }

    fn pan(p: &Project, beat: f64) -> f32 {
        let l = &p.tracks[0].automation[0];
        let spec = innards_song::score::pan_spec();
        let at = crate::parts::lanes::position(&l.points, &spec, beat * PPQ as f64).unwrap();
        (spec.from_unit(at) * 100.0).round() / 100.0
    }

    #[test]
    fn what_a_curve_came_to_in_deleted_time_stays() {
        // It opens over a beat and stays open.
        let mut p = ridden(&[(0.0, -1.0), (8.0, -1.0), (9.0, 1.0)]);
        delete_time(&mut p, 8 * PPQ, 12 * PPQ);
        assert_eq!([4.0, 7.9, 8.0, 15.0].map(|b| pan(&p, b)), [-1.0, -1.0, 1.0, 1.0]);
        // In the middle of a way: as before it, then as after it.
        let mut p = ridden(&[(0.0, -1.0), (16.0, 1.0)]);
        delete_time(&mut p, 4 * PPQ, 8 * PPQ);
        assert_eq!([2.0, 3.99, 4.0, 8.0, 12.0].map(|b| pan(&p, b)), [-0.75, -0.5, 0.0, 0.5, 1.0]);
        // From the start of the song.
        let mut p = ridden(&[(0.0, -1.0), (2.0, 0.5)]);
        delete_time(&mut p, 0, 4 * PPQ);
        assert_eq!((pan(&p, 0.0), pan(&p, 5.0), p.tracks[0].automation[0].points.len()), (0.5, 0.5, 1));
        // A lane that stands still stays as it is.
        let mut p = ridden(&[(1.0, 0.5), (20.0, 0.5)]);
        delete_time(&mut p, 4 * PPQ, 8 * PPQ);
        assert_eq!(p.tracks[0].automation[0].points, [Point::new(1.0, 0.5), Point::new(16.0, 0.5)]);
        // A step on the seam stays, whatever comes after.
        let step = |b: f64, v: f32| Point { hold: true, ..Point::new(b, v) };
        let mut p = ridden(&[]);
        p.tracks[0] = Arc::new({
            let mut t = (*p.tracks[0]).clone();
            t.automation[0].points = vec![step(0.0, -1.0), step(8.0, 0.5), step(14.0, 1.0)];
            t
        });
        delete_time(&mut p, 8 * PPQ, 12 * PPQ);
        assert_eq!([7.9, 8.0, 9.9, 10.0].map(|b| pan(&p, b)), [-1.0, 0.5, 0.5, 1.0]);
    }

    #[test]
    fn curves_hold_still_in_time_that_is_put_in() {
        let mut p = ridden(&[(0.0, -1.0), (8.0, 1.0)]);
        p.tempo = vec![TempoPoint { tick: 0, bpm: 100.0, glide: true }, TempoPoint::new(8 * PPQ, 180.0)];
        insert_time(&mut p, 4 * PPQ, 4 * PPQ);
        assert_eq!([2.0, 4.0, 6.0, 8.0, 10.0, 12.0].map(|b| pan(&p, b)), [-0.5, 0.0, 0.0, 0.0, 0.5, 1.0]);
        let bpm = |b: f64| p.tempo_map().bpm_at(b * PPQ as f64).round();
        assert_eq!([2.0, 4.0, 7.0, 8.0, 10.0, 12.0].map(bpm), [120.0, 140.0, 140.0, 140.0, 160.0, 180.0]);
        // Out again, all is as before.
        delete_time(&mut p, 4 * PPQ, 8 * PPQ);
        assert_eq!(p.tracks[0].automation[0].points, [Point::new(0.0, -1.0), Point::new(8.0, 1.0)]);
        // A jump stays a jump, and one that ends just there is over.
        let mut p = ridden(&[(0.0, -1.0), (4.0 - 1.0 / 960.0, -1.0), (4.0, 1.0)]);
        insert_time(&mut p, 4 * PPQ, 4 * PPQ);
        assert_eq!([4.0, 7.9, 8.0].map(|b| pan(&p, b)), [-1.0, -1.0, 1.0]);
        let mut p = ridden(&[(0.0, -1.0), (4.0, 1.0)]);
        insert_time(&mut p, 4 * PPQ, 4 * PPQ);
        assert_eq!([2.0, 4.0, 7.9, 8.0].map(|b| pan(&p, b)), [0.0, 1.0, 1.0, 1.0]);
        // Where nothing moves there is nothing to add.
        let mut p = ridden(&[(0.0, 0.5), (8.0, 0.5)]);
        insert_time(&mut p, 4 * PPQ, 4 * PPQ);
        assert_eq!(p.tracks[0].automation[0].points, [Point::new(0.0, 0.5), Point::new(12.0, 0.5)]);
    }

    #[test]
    fn deleted_time_in_a_glide_leaves_the_rest_of_it() {
        let (mut p, _, _) = song();
        p.tempo = vec![TempoPoint { tick: 0, bpm: 100.0, glide: true }, TempoPoint::new(16 * PPQ, 180.0)];
        delete_time(&mut p, 4 * PPQ, 8 * PPQ);
        let bpm = |b: f64| p.tempo_map().bpm_at(b * PPQ as f64).round();
        assert_eq!([2.0, 4.0, 8.0, 12.0].map(bpm), [110.0, 140.0, 160.0, 180.0]);
    }

    #[test]
    fn a_swept_part_is_repeated_alone() {
        let (mut p, t, c) = song();
        let new = duplicate_part(&mut p, &[c].into(), (4 * PPQ, 6 * PPQ), false);
        assert_eq!(heard(&p)[..10].iter().map(|n| n.1).collect::<Vec<_>>(), [60, 61, 62, 63, 64, 65, 64, 65, 68, 69]);
        assert_eq!(p.clip(*new.first().unwrap()).map(|c| (c.0.id, c.1.start, c.1.len)), Some((t, 6 * PPQ, 2 * PPQ)));
    }

    #[test]
    fn joining_loses_nobodys_notes() {
        let (mut p, t, a) = song();
        p.clip_mut(a).unwrap().len = 4 * PPQ;
        let one = |p: &mut Project, at: Tick, key| p.add_notes(t, at * PPQ, 4 * PPQ, "", vec![Note::new(0.0, 1.0, key, 1.0)]);
        let (b, c) = (one(&mut p, 4, 1), one(&mut p, 8, 2));
        let before = p.clone();
        assert!(join(&mut p, &[a, c].into()).is_err(), "b lies between them");
        p.clip_mut(a).unwrap().muted = true;
        assert!(join(&mut p, &[a, b].into()).is_err(), "one of them is muted");
        p.clip_mut(b).unwrap().muted = true;
        join(&mut p, &[a, b].into()).unwrap();
        let (_, whole) = p.clip(a).unwrap();
        assert_eq!((whole.muted, whole.notes().unwrap().len()), (true, 5));
        let mut p = before;
        join(&mut p, &[a, b, c].into()).unwrap();
        assert_eq!(heard(&p).len(), 6);
    }

    #[test]
    fn pasted_sounds_lie_on_each_other_as_they_did() {
        let (mut p, a, b) = sounds();
        p.clip_mut(a).unwrap().len = 12 * PPQ;
        let held = clips(&p, &[a, b].into());
        let track = p.tracks[0].id;
        paste(&mut p, &held, &[], 20 * PPQ, Some(track));
        assert_eq!(beats(&p), [(0, 12), (4, 8), (20, 32), (24, 28)]);
    }
}
