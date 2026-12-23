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
pub fn slice(c: &Clip, from: Tick, to: Tick) -> Clip {
    let (a, b) = (from.max(c.start), to.min(c.end()));
    let mut out = c.clone();
    out.start = a;
    out.len = b - a;
    out.offset = c.offset + a - c.start;
    if let Some(l) = c.loop_len.filter(|l| *l > 0) {
        out.offset = out.offset.rem_euclid(l);
    }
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
    let mut clips = Vec::with_capacity(t.clips.len() + 1);
    for c in &t.clips {
        if !hit(c) {
            clips.push(c.clone());
            continue;
        }
        let left = c.start < from;
        if left {
            clips.push(Arc::new(slice(c, c.start, from)));
        }
        if c.end() > to {
            let mut r = slice(c, to, c.end());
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
    let by = overlap(&p.tempo_map(), x, y);
    // The same sound at the same place adds up by itself.
    let round = !(same_take(x, y) && x.start - x.offset == y.start - y.offset && x.loop_len == y.loop_len);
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

/// Paste clips whose starts are relative to `at`. Clips of a single track go
/// to `onto` if they can be there, and `along` is their automation. Returns
/// the new ids.
pub fn paste(p: &mut Project, held: &[(u64, Clip)], along: &[Held], at: Tick, onto: Option<u64>) -> BTreeSet<u64> {
    let one = held.windows(2).all(|w| w[0].0 == w[1].0);
    let (mut done, mut went) = (BTreeSet::new(), HashMap::new());
    for (from, c) in held {
        let fit = |t: &u64| p.track(*t).is_some_and(|t| fits(c, t.kind));
        let any = p.tracks.iter().find(|t| fits(c, t.kind)).map(|t| t.id);
        let Some(to) = onto.filter(|_| one).filter(fit).or(Some(*from).filter(fit)).or(any) else { continue };
        let mut c = c.clone();
        c.id = p.fresh_id();
        c.start += at;
        // Several may end up on one track, if theirs are gone.
        lay(p, to, c.clone(), &BTreeSet::new());
        done.insert(c.id);
        went.insert(*from, to);
    }
    tidy(p);
    blocks::follow(p, along, at, true, |t| went.get(&t).copied().unwrap_or(t));
    done
}

/// Cut clips in two. Returns the ids of the right halves.
pub fn split(p: &mut Project, ids: &BTreeSet<u64>, at: Tick) -> BTreeSet<u64> {
    let mut out = BTreeSet::new();
    for (track, c) in clips(p, ids) {
        if at <= c.start || at >= c.end() {
            continue;
        }
        let (left, mut right) = (slice(&c, c.start, at), slice(&c, at, c.end()));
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
    let mut whole = first.clone();
    whole.len = parts.iter().map(|c| c.1.end()).max().unwrap_or(first.end()) - first.start;
    match &first.content {
        Content::Audio(_) => {
            let follows = |a: &Clip, b: &Clip| {
                a.end() == b.start && a.loop_len == b.loop_len && same_take(a, b) && continues(a, b)
            };
            if !parts.windows(2).all(|w| follows(&w[0].1, &w[1].1)) {
                return Err("Only neighbouring parts of the same recording can be joined");
            }
            if let (Content::Audio(a), Some((_, last))) = (&mut whole.content, rest.last())
                && let Content::Audio(b) = &last.content
            {
                a.fade_out = b.fade_out;
            }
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
    let Some(notes) = c.notes().filter(|_| !c.muted) else { return Vec::new() };
    let key = |k: u8| (k as i32 + c.transpose as i32).clamp(0, 127) as u8;
    let one = |(a, b, i): (Tick, Tick, usize)| Note { start: a - origin, len: b - a, key: key(notes[i].key), ..notes[i].clone() };
    c.sounding().into_iter().map(one).collect()
}

fn same_take(a: &Clip, b: &Clip) -> bool {
    match (&a.content, &b.content) {
        (Content::Audio(x), Content::Audio(y)) => {
            (&x.sample, x.start, x.gain_db, x.rate, x.reverse) == (&y.sample, y.start, y.gain_db, y.rate, y.reverse)
        }
        _ => false,
    }
}

fn continues(a: &Clip, b: &Clip) -> bool {
    let at = a.offset + a.len;
    match a.loop_len.filter(|l| *l > 0) {
        Some(l) => at.rem_euclid(l) == b.offset.rem_euclid(l),
        None => at == b.offset,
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

/// Let clips repeat what they show now. Does nothing to looped clips.
pub fn make_loop(p: &mut Project, ids: &BTreeSet<u64>) {
    let map = p.tempo_map();
    for (_, c) in clips(p, ids) {
        if c.loop_len.is_some_and(|l| l > 0) {
            continue;
        }
        let Some(m) = p.clip_mut(c.id) else { continue };
        m.loop_len = Some(c.len);
        if c.offset == 0 {
            continue;
        }
        // The loop starts at content time 0: move the content there.
        m.offset = 0;
        match &mut m.content {
            Content::Notes(n) => {
                let seen = c.offset..c.offset + c.len;
                let kept = n.iter().filter(|n| seen.contains(&n.start));
                *n = Arc::new(kept.map(|n| Note { start: n.start - c.offset, ..n.clone() }).collect());
            }
            Content::Audio(a) => {
                let skipped = map.seconds(c.start as f64) - map.seconds((c.start - c.offset) as f64);
                a.start += skipped * a.rate;
            }
        }
    }
}

/// Stop repeating: only the first round stays.
pub fn unloop(p: &mut Project, ids: &BTreeSet<u64>) {
    for id in ids {
        if let Some(c) = p.clip_mut(*id)
            && let Some(l) = c.loop_len.take().filter(|l| *l > 0)
        {
            c.offset = c.offset.rem_euclid(l);
            c.len = c.len.min(l - c.offset);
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

/// Move a track so that it is number `to` among its like (tracks or buses).
pub fn reorder(p: &mut Project, id: u64, to: usize) {
    let Some(i) = p.tracks.iter().position(|t| t.id == id) else { return };
    let t = p.tracks.remove(i);
    let like: Vec<usize> = (0..p.tracks.len()).filter(|i| is_bus(&p.tracks[*i]) == is_bus(&t)).collect();
    let at = match like.get(to) {
        Some(i) => *i,
        None => like.last().map_or(p.tracks.len(), |i| i + 1),
    };
    p.tracks.insert(at, t);
}

/// Open a gap of `len` ticks in the whole song.
pub fn insert_time(p: &mut Project, at: Tick, len: Tick) {
    let across: BTreeSet<u64> = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    split(p, &across, at);
    move_after(p, at, len);
    let later = |t: Tick| if t >= at { t + len } else { t };
    let (a, b) = p.loop_range;
    p.loop_range = (later(a), if b > at { b + len } else { b });
}

fn move_after(p: &mut Project, at: Tick, by: Tick) {
    let later = |t: Tick| if t >= at { t + by } else { t };
    for id in p.all_tracks().map(|t| t.id).collect::<Vec<_>>() {
        let Some(t) = p.track_mut(id) else { continue };
        for c in t.clips.iter_mut().filter(|c| c.start >= at) {
            Arc::make_mut(c).start += by;
        }
        for l in &mut t.automation {
            l.points.iter_mut().for_each(|q| q.tick = later(q.tick));
            l.cuts.iter_mut().for_each(|c| *c = later(*c));
        }
    }
    for m in &mut p.markers {
        m.tick = later(m.tick);
    }
    for q in p.tempo.iter_mut().filter(|q| q.tick > 0) {
        q.tick = later(q.tick);
    }
}

/// Cut a stretch of time out of the whole song.
pub fn delete_time(p: &mut Project, from: Tick, to: Tick) {
    let bpm = p.tempo_map().bpm_at(to as f64);
    let glide = p.tempo.iter().rfind(|q| q.tick <= to).is_some_and(|q| q.glide);
    let within = |t: Tick| t >= from && t < to;
    for id in p.all_tracks().map(|t| t.id).collect::<Vec<_>>() {
        carve(p, id, from, to, &BTreeSet::new());
        let Some(t) = p.track_mut(id) else { continue };
        for l in &mut t.automation {
            l.points.retain(|q| !within(q.tick));
            l.cuts.retain(|c| !within(*c));
        }
    }
    p.markers.retain(|m| !within(m.tick));
    p.tempo.retain(|q| q.tick <= 0 || !within(q.tick));
    move_after(p, to, from - to);
    if (p.tempo_map().bpm_at(from as f64) - bpm).abs() > 1e-9 {
        set_tempo(p, from, bpm);
        if let Some(q) = p.tempo.iter_mut().find(|q| q.tick == from.max(0)) {
            q.glide = glide;
        }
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
        insert_time(&mut p, 4 * PPQ, 4 * PPQ);
        assert_eq!(p.markers[0].tick, 12 * PPQ);
        assert_eq!(p.tempo[1].tick, 10 * PPQ);
        assert_eq!(heard(&p)[4].0, 8);
        delete_time(&mut p, 4 * PPQ, 8 * PPQ);
        assert_eq!(heard(&p), before);
        assert_eq!(p.markers[0].tick, 8 * PPQ);
        assert_eq!(p.tracks[0].automation[0].points[1].tick, 9 * PPQ);
        // Deleting a tempo change keeps the tempo that follows.
        delete_time(&mut p, 5 * PPQ, 7 * PPQ);
        assert_eq!(p.tempo_map().bpm_at(5.0 * PPQ as f64), 90.0);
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
        reorder(&mut p, new, 3);
        assert_eq!(p.tracks[3].id, new);
        reorder(&mut p, new, 0);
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
}
