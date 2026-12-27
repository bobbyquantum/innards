//! How the disk image looks when it is opened. The Finder keeps that in a
//! file named `.DS_Store`, and writes it while somebody drags icons about in
//! a window. Written here, no window has to open for it.
//!
//! Apple never described the file; others have found out how it works. It is
//! a small disk of its own, whose blocks are powers of two in size and begin
//! at multiples of it. One of them lists all blocks and what is still free,
//! one leads to a tree of records, and one is the tree, which has a single
//! leaf here.

use std::io::Write;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};

/// Of the window, and of what is in it, in points.
pub const WINDOW: (u32, u32) = (560, 360);
pub const ICON: u32 = 128;

/// Block numbers.
const LIST: u32 = 0;
const TREE: u32 = 1;
const LEAF: u32 = 2;
/// Where they are, and which power of two they take.
const PLACES: [(u32, u32); 3] = [(0x800, 11), (0x20, 5), (0x1000, 12)];
/// All that the file could ever hold.
const WHOLE: u32 = 31;

struct Record {
    name: String,
    /// What it says about it, and as what.
    code: &'static [u8; 4],
    kind: &'static [u8; 4],
    data: Vec<u8>,
}

impl Record {
    fn blob(name: &str, code: &'static [u8; 4], data: &[u8]) -> Self {
        let mut all = (data.len() as u32).to_be_bytes().to_vec();
        all.extend(data);
        Self { name: name.into(), code, kind: b"blob", data: all }
    }

    fn write(&self, out: &mut Vec<u8>) {
        let name: Vec<u16> = self.name.encode_utf16().collect();
        out.extend((name.len() as u32).to_be_bytes());
        name.iter().for_each(|c| out.extend(c.to_be_bytes()));
        out.extend(self.code);
        out.extend(self.kind);
        out.extend(&self.data);
    }
}

/// A window of this height with these things in it, each with the middle of its icon.
pub fn layout(h: u32, things: &[(&str, (u32, u32))]) -> Result<Vec<u8>> {
    let w = WINDOW.0;
    let window = format!(
        "<dict><key>ContainerShowSidebar</key><false/><key>ShowSidebar</key><false/><key>ShowStatusBar</key><false/>\
         <key>ShowTabView</key><false/><key>ShowToolbar</key><false/><key>ShowPathbar</key><false/>\
         <key>WindowBounds</key><string>{{{{240, 200}}, {{{w}, {h}}}}}</string></dict>"
    );
    let icons = format!(
        "<dict><key>viewOptionsVersion</key><integer>1</integer><key>arrangeBy</key><string>none</string>\
         <key>backgroundType</key><integer>0</integer><key>backgroundColorRed</key><real>1</real>\
         <key>backgroundColorGreen</key><real>1</real><key>backgroundColorBlue</key><real>1</real>\
         <key>gridOffsetX</key><real>0</real><key>gridOffsetY</key><real>0</real><key>gridSpacing</key><real>100</real>\
         <key>iconSize</key><real>{ICON}</real><key>textSize</key><real>13</real><key>labelOnBottom</key><true/>\
         <key>showIconPreview</key><true/><key>showItemInfo</key><false/></dict>"
    );
    let mut all = vec![
        Record::blob(".", b"bwsp", &binary(&window)?),
        Record::blob(".", b"icvp", &binary(&icons)?),
        Record { name: ".".into(), code: b"vSrn", kind: b"long", data: 1u32.to_be_bytes().to_vec() },
    ];
    for (name, (x, y)) in things {
        let mut at = Vec::new();
        for n in [*x, *y, u32::MAX, 0xffff_0000] {
            at.extend(n.to_be_bytes());
        }
        all.push(Record::blob(name, b"Iloc", &at));
    }
    // The Finder looks for them in this order.
    all.sort_by_key(|r| (r.name.to_lowercase(), r.code));
    file(&all)
}

/// A property list in the form that the Finder writes.
fn binary(dict: &str) -> Result<Vec<u8>> {
    let mut p = Command::new("plutil").args(["-convert", "binary1", "-o", "-", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let text = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">{dict}</plist>");
    p.stdin.take().context("plutil doesn't listen")?.write_all(text.as_bytes())?;
    let out = p.wait_with_output()?;
    ensure!(out.status.success(), "plutil: {}", String::from_utf8_lossy(&out.stdout));
    Ok(out.stdout)
}

fn numbers(all: impl IntoIterator<Item = u32>) -> Vec<u8> {
    all.into_iter().flat_map(u32::to_be_bytes).collect()
}

fn file(records: &[Record]) -> Result<Vec<u8>> {
    let mut leaf = numbers([0, records.len() as u32]);
    records.iter().for_each(|r| r.write(&mut leaf));
    // First leaf, levels above it, records, blocks of the tree, their size.
    let tree = numbers([LEAF, 0, records.len() as u32, 1, 1 << PLACES[LEAF as usize].1]);
    let list = list();
    let end = PLACES.iter().map(|(at, power)| at + (1 << power)).max().unwrap_or_default();
    let mut disk = vec![0; end as usize];
    let (at, power) = PLACES[LIST as usize];
    disk[..4].copy_from_slice(b"Bud1");
    disk[4..32].copy_from_slice(&numbers([at, 1 << power, at, 0x100c, 0, 0, 0]));
    for (block, data) in [(LIST, list), (TREE, tree), (LEAF, leaf)] {
        let (at, power) = PLACES[block as usize];
        ensure!(data.len() <= 1 << power, "too much for a window");
        disk[at as usize..][..data.len()].copy_from_slice(&data);
    }
    // The file has one number before all this.
    Ok([numbers([1]), disk].concat())
}

/// Every block, the name of the tree, and what is free.
fn list() -> Vec<u8> {
    let mut out = numbers([PLACES.len() as u32, 0]);
    let mut places = [0; 256];
    for (p, (at, power)) in places.iter_mut().zip(PLACES) {
        // Places are multiples of 32, so the size fits in the last bits.
        *p = at | power;
    }
    out.extend(numbers(places));
    out.extend(numbers([1]));
    out.extend(b"\x04DSDB");
    out.extend(numbers([TREE]));
    for free in free() {
        out.extend(numbers([free.len() as u32]));
        out.extend(numbers(free));
    }
    out
}

/// Free places of every power of two: halve the whole until what is taken
/// fills its half.
fn free() -> [Vec<u32>; 32] {
    fn split(at: u32, power: u32, taken: &[(u32, u32)], out: &mut [Vec<u32>; 32]) {
        if taken.contains(&(at, power)) {
            return;
        }
        let end = |at: u32, power: u32| at as u64 + (1 << power);
        if !taken.iter().any(|t| (t.0 as u64) < end(at, power) && (at as u64) < end(t.0, t.1)) {
            return out[power as usize].push(at);
        }
        split(at, power - 1, taken, out);
        split(at + (1 << (power - 1)), power - 1, taken, out);
    }
    let mut out = [const { Vec::new() }; 32];
    // The head of the file has the first 32 bytes.
    let taken = [&PLACES[..], &[(0, 5)]].concat();
    split(0, WHOLE, &taken, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(d: &[u8], at: usize) -> usize {
        u32::from_be_bytes(d[at..at + 4].try_into().unwrap()) as usize
    }

    #[test]
    fn free_and_taken_make_up_the_whole() {
        let free = free();
        // As in files that the Finder wrote.
        assert_eq!(free[6..11], [vec![0x40], vec![0x80], vec![0x100], vec![0x200], vec![0x400]]);
        assert!(free[11].is_empty() && free[12].is_empty());
        assert_eq!((&free[13], &free[30], free[31].len()), (&vec![0x2000], &vec![0x4000_0000], 0));
        let room: u64 = (0..32).map(|p| (free[p].len() as u64) << p).sum();
        assert_eq!(room + 32 + PLACES.iter().map(|p| 1u64 << p.1).sum::<u64>(), 1 << WHOLE);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_window_can_be_read_back() {
        let d = layout(360, &[("innards.app", (150, 160)), ("Applications", (410, 160))]).unwrap();
        assert_eq!((number(&d, 0), &d[4..8]), (1, &b"Bud1"[..]));
        let d = &d[4..];
        let list = number(d, 4);
        let place = |block: usize| number(d, list + 8 + 4 * block) & !31;
        let names = list + 8 + 4 * 256;
        assert_eq!((number(d, names), &d[names + 4..names + 9]), (1, &b"\x04DSDB"[..]));
        let tree = place(number(d, names + 9));
        let mut at = place(number(d, tree)) + 4;
        let n = number(d, at);
        assert_eq!(n, number(d, tree + 8));
        at += 4;
        let mut seen = Vec::new();
        for _ in 0..n {
            let len = number(d, at);
            let name: Vec<u16> = (0..len).map(|i| u16::from_be_bytes([d[at + 4 + 2 * i], d[at + 5 + 2 * i]])).collect();
            at += 4 + 2 * len;
            let (code, kind) = (&d[at..at + 4], &d[at + 4..at + 8]);
            seen.push(format!("{} {}", String::from_utf16(&name).unwrap(), String::from_utf8_lossy(code)));
            if code == b"Iloc" {
                assert_eq!(number(d, at + 16), 160);
            }
            at += 12 + if kind == b"blob" { number(d, at + 8) } else { 0 };
        }
        assert_eq!(seen, [". bwsp", ". icvp", ". vSrn", "Applications Iloc", "innards.app Iloc"]);
    }
}
