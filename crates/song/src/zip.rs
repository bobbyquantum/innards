//! Zip files, as far as songs need them: sounds are written without packing,
//! since they hardly get smaller, and read the way any program writes them.

use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Seek, SeekFrom, Write};

/// Names with `/` between folders, and contents.
type Files = Vec<(String, Vec<u8>)>;

const FILE: u32 = 0x0403_4b50;
const ENTRY: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
/// The same for files beyond 4 GB, and where to find it.
const LONG_END: u32 = 0x0606_4b50;
const WHERE: u32 = 0x0706_4b50;
/// Stands for a number that is elsewhere, being too long.
const LONG: u32 = u32::MAX;
/// Names are UTF-8.
const UTF8: u16 = 1 << 11;

fn checksum(data: &[u8]) -> u32 {
    static TABLE: std::sync::LazyLock<[u32; 256]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }))
    });
    !data.iter().fold(!0, |c, b| TABLE[(c as u8 ^ b) as usize] ^ (c >> 8))
}

fn plain(e: std::io::Error) -> String {
    innards_dsp::words::plain(&e)
}

/// How much sound may come out of a file with `held` bytes. Packing hardly
/// makes sounds smaller, unless they are silent, so this is far more than
/// anybody needs. A small file made to do harm stands for terabytes.
pub fn most(held: u64) -> u64 {
    // A page has 2 GB for everything.
    let room = if innards_host::WEB { 256 << 20 } else { 1 << 30 };
    held.saturating_mul(4).saturating_add(room)
}

/// A file as it lies in a zip file, whether it can be unpacked or not.
pub struct Raw {
    packing: u16,
    sum: u32,
    /// Bytes of it unpacked.
    size: u32,
    data: Vec<u8>,
}

impl Raw {
    pub fn new(data: Vec<u8>) -> Self {
        Self { packing: 0, sum: checksum(&data), size: data.len().min(LONG as usize) as u32, data }
    }

    /// The contents, if they can be had. They may be damaged.
    pub fn unpack(self) -> Option<Vec<u8>> {
        match self.packing {
            0 => Some(self.data),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(&self.data, self.size as usize).ok(),
            _ => None,
        }
    }
}

/// Writes one file after the other, so that all of them never have to be in
/// memory at once.
pub struct Writer<W> {
    to: W,
    at: u64,
    names: BTreeSet<String>,
    count: usize,
    list: Vec<u8>,
}

impl<W: Write> Writer<W> {
    pub fn new(to: W) -> Self {
        Self::behind(to, 0)
    }

    /// Goes on in a file that has `at` bytes of something else already.
    pub fn behind(to: W, at: u64) -> Self {
        Self { to, at, names: BTreeSet::new(), count: 0, list: Vec::new() }
    }

    pub fn put(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        // Text gets a lot smaller.
        self.put_with(name, data, name.ends_with(".ron").then_some(6))
    }

    /// As small as it gets, which takes a while.
    pub fn put_packed(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        self.put_with(name, data, Some(9))
    }

    fn put_with(&mut self, name: &str, data: &[u8], effort: Option<u8>) -> Result<(), String> {
        if data.len() as u64 >= LONG as u64 {
            return Err(TOO_MUCH.into());
        }
        let (whole, sum) = (data.len() as u32, checksum(data));
        let packed = effort.map(|e| miniz_oxide::deflate::compress_to_vec(data, e)).filter(|p| p.len() < data.len());
        let packing = if packed.is_some() { 8 } else { 0 };
        self.add(name, packing, sum, whole, packed.as_deref().unwrap_or(data))
    }

    /// A file from another zip file, byte for byte: what is damaged stays as
    /// it is, and may be rescued some day.
    pub fn put_raw(&mut self, name: &str, r: &Raw) -> Result<(), String> {
        self.add(name, r.packing, r.sum, r.size, &r.data)
    }

    /// Is a file of this name in it already?
    pub fn has(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    fn add(&mut self, name: &str, packing: u16, sum: u32, whole: u32, data: &[u8]) -> Result<(), String> {
        if self.count + 1 >= u16::MAX as usize {
            return Err(TOO_MUCH.into());
        }
        let more = (data.len() + name.len() + 30) as u64;
        // Version, flags, packing, and the first of January 1980.
        let head = [20u16, UTF8, packing, 0, 0x21].map(u16::to_le_bytes).concat();
        let sizes = [sum, data.len() as u32, whole].map(u32::to_le_bytes).concat();
        let names = [name.len() as u16, 0].map(u16::to_le_bytes).concat();
        for part in [&FILE.to_le_bytes()[..], &head, &sizes, &names, name.as_bytes(), data] {
            self.to.write_all(part).map_err(plain)?;
        }
        let list = &mut self.list;
        list.extend(ENTRY.to_le_bytes());
        list.extend(20u16.to_le_bytes());
        list.extend(&head);
        list.extend(&sizes);
        let far = self.at >= LONG as u64;
        list.extend([name.len() as u16, if far { 12 } else { 0 }, 0, 0, 0, 0, 0].map(u16::to_le_bytes).concat());
        list.extend((if far { LONG } else { self.at as u32 }).to_le_bytes());
        list.extend(name.as_bytes());
        if far {
            list.extend([1u16, 8].map(u16::to_le_bytes).concat());
            list.extend(self.at.to_le_bytes());
        }
        self.names.insert(name.into());
        (self.at, self.count) = (self.at + more, self.count + 1);
        Ok(())
    }

    pub fn finish(mut self) -> Result<W, String> {
        let count = self.count as u16;
        let mut end = self.list;
        let len = end.len();
        let far = self.at >= LONG as u64;
        if far {
            let n = self.count as u64;
            end.extend(LONG_END.to_le_bytes());
            end.extend(44u64.to_le_bytes());
            end.extend([45u16, 45, 0, 0, 0, 0].map(u16::to_le_bytes).concat());
            end.extend([n, n, len as u64, self.at].map(u64::to_le_bytes).concat());
            end.extend([WHERE, 0].map(u32::to_le_bytes).concat());
            end.extend((self.at + len as u64).to_le_bytes());
            end.extend(1u32.to_le_bytes());
        }
        end.extend(END.to_le_bytes());
        end.extend([0, 0, count, count].map(u16::to_le_bytes).concat());
        end.extend([len as u32, if far { LONG } else { self.at as u32 }].map(u32::to_le_bytes).concat());
        end.extend([0, 0]);
        self.to.write_all(&end).and_then(|_| self.to.flush()).map_err(plain)?;
        Ok(self.to)
    }
}

pub fn write(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut w = Writer::new(Vec::with_capacity(files.iter().map(|f| f.1.len() + 2 * f.0.len() + 100).sum()));
    files.iter().try_for_each(|(name, data)| w.put(name, data))?;
    w.finish()
}

/// All files in it; what computers add for themselves is left out.
pub fn read(zip: &[u8]) -> Result<Files, String> {
    let mut z = Reader::new(std::io::Cursor::new(zip))?;
    let all = (0..z.names().len()).fold(0u64, |n, i| n.saturating_add(z.size(i) as u64));
    if all > most(zip.len() as u64) {
        return Err(TOO_MUCH.into());
    }
    (0..z.names().len()).map(|i| Ok((z.names()[i].clone(), z.get(i)?))).collect()
}

struct Entry {
    packing: usize,
    sum: u32,
    packed: usize,
    size: usize,
    place: u64,
}

/// Looks into a zip file without reading all of it.
pub struct Reader<R> {
    from: R,
    names: Vec<String>,
    /// The first of each name.
    places: HashMap<String, usize>,
    entries: Vec<Entry>,
}

fn two(z: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(z.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn four(z: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(z.get(at..at + 4)?.try_into().ok()?))
}

fn eight(z: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(z.get(at..at + 8)?.try_into().ok()?))
}

impl<R: Read + Seek> Reader<R> {
    pub fn new(mut from: R) -> Result<Self, String> {
        let len = from.seek(SeekFrom::End(0)).map_err(plain)?;
        let mut piece = |at: u64, n: u64| -> Option<Vec<u8>> {
            let mut v = Vec::new();
            from.seek(SeekFrom::Start(at)).ok()?;
            (&mut from).take(n).read_to_end(&mut v).ok()?;
            Some(v)
        };
        let mut look = || {
            // At the very end, but for a comment.
            let last = len.min(22 + u16::MAX as u64);
            let z = piece(len - last, last)?;
            let end = (0..=z.len().checked_sub(22)?).rev().find(|i| four(&z, *i) == Some(END))?;
            let (mut count, mut size, mut at) = (two(&z, end + 10)?, four(&z, end + 12)? as u64, four(&z, end + 16)? as u64);
            if at == LONG as u64 {
                let place = end.checked_sub(20).filter(|p| four(&z, *p) == Some(WHERE))?;
                let long = piece(eight(&z, place + 8)?, 56).filter(|l| four(l, 0) == Some(LONG_END))?;
                (count, size, at) = (eight(&long, 32)? as usize, eight(&long, 40)?, eight(&long, 48)?);
            }
            entries(&piece(at, size)?, count)
        };
        let (names, entries) = look().ok_or(DAMAGED)?;
        let places = names.iter().enumerate().rev().map(|(i, n)| (n.clone(), i)).collect();
        Ok(Self { from, names, places, entries })
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// The number of the file called `name`.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.places.get(name).copied()
    }

    /// Bytes of file `i`, unpacked.
    pub fn size(&self, i: usize) -> usize {
        self.entries[i].size
    }

    /// File `i` as it lies there, damaged or not; an error if it can't be told
    /// for sure where that is.
    pub fn raw(&mut self, i: usize) -> Result<Raw, String> {
        self.stored(i, true)
    }

    fn stored(&mut self, i: usize, sure: bool) -> Result<Raw, String> {
        let e = self.entries.get(i).ok_or(DAMAGED)?;
        let mut data = Vec::new();
        let mut head = [0; 30];
        self.from.seek(SeekFrom::Start(e.place)).map_err(plain)?;
        self.from.read_exact(&mut head).map_err(plain)?;
        let skip = two(&head, 26).zip(two(&head, 28)).filter(|_| !sure || four(&head, 0) == Some(FILE)).ok_or(DAMAGED)?;
        self.from.seek(SeekFrom::Current((skip.0 + skip.1) as i64)).map_err(plain)?;
        // Whatever the file claims, there can't be more than there is.
        (&mut self.from).take(e.packed as u64).read_to_end(&mut data).map_err(plain)?;
        if sure && data.len() != e.packed {
            return Err(DAMAGED.into());
        }
        Ok(Raw { packing: e.packing as u16, sum: e.sum, size: e.size as u32, data })
    }

    /// The contents of file `i`, unpacked.
    pub fn get(&mut self, i: usize) -> Result<Vec<u8>, String> {
        let r = self.stored(i, false)?;
        let (size, sum) = (r.size as usize, r.sum);
        r.unpack().filter(|d| d.len() == size && checksum(d) == sum).ok_or(DAMAGED.into())
    }
}

const TOO_MUCH: &str = "there is too much in it for one file";
const DAMAGED: &str = "the file is damaged, or of an unusual kind";

fn entries(z: &[u8], count: usize) -> Option<(Vec<String>, Vec<Entry>)> {
    let (mut names, mut entries, mut at) = (Vec::new(), Vec::new(), 0);
    for _ in 0..count {
        if four(z, at)? != ENTRY {
            return None;
        }
        let mut e = Entry {
            packing: two(z, at + 10)?,
            sum: four(z, at + 16)?,
            packed: four(z, at + 20)? as usize,
            size: four(z, at + 24)? as usize,
            place: four(z, at + 42)? as u64,
        };
        let (name, more, comment) = (two(z, at + 28)?, two(z, at + 30)?, two(z, at + 32)?);
        let title = String::from_utf8_lossy(z.get(at + 46..at + 46 + name)?).to_string();
        if e.place == LONG as u64 {
            // Of the long numbers, only those are there that didn't fit.
            let mut extra = z.get(at + 46 + name..at + 46 + name + more)?;
            while two(extra, 0)? != 1 {
                extra = extra.get(4 + two(extra, 2)?..)?;
            }
            let before = [e.packed, e.size].iter().filter(|n| **n == LONG as usize).count();
            e.place = eight(extra, 4 + 8 * before)?;
        }
        at += 46 + name + more + comment;
        let strange = title.starts_with('/') || title.contains('\\') || title.split('/').any(|p| p == "..");
        let last = title.rsplit('/').next().unwrap_or_default();
        if last.is_empty() || last == ".DS_Store" || last.starts_with("._") || title.starts_with("__MACOSX/") || strange {
            continue;
        }
        names.push(title);
        entries.push(e);
    }
    Some((names, entries))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_in_comes_out() {
        assert_eq!(checksum(b"123456789"), 0xcbf4_3926);
        let all = vec![("Näh.innards/project.ron".to_string(), b"(version: 1)".to_vec()), ("a/b/c".into(), vec![0; 5000])];
        let z = write(&all).unwrap();
        assert_eq!(read(&z).unwrap(), all);
        assert!(read(&z[..z.len() - 30]).is_err() && read(b"").is_err());
        let mut broken = z.clone();
        broken[2000] ^= 1;
        assert!(read(&broken).is_err());
    }

    #[test]
    fn damaged_files_are_passed_on_as_they_are() {
        let all: [(String, Vec<u8>); 2] = [("a.ron".into(), b"la la ".repeat(100)), ("b.wav".into(), vec![7; 300])];
        let mut z = write(&all).unwrap();
        let from = z.len() - 400;
        z[from] ^= 1;
        let mut old = Reader::new(std::io::Cursor::new(&z)).unwrap();
        assert!(old.get(0).is_ok() && old.get(1).is_err());
        let mut w = Writer::new(Vec::new());
        for (i, (name, _)) in all.iter().enumerate() {
            w.put_raw(name, &old.raw(i).unwrap()).unwrap();
        }
        assert!(w.has("a.ron") && !w.has("c"));
        assert_eq!(w.finish().unwrap(), z);
        // Where its beginning is damaged nobody knows what to copy.
        let head = z.windows(4).rposition(|w| w == FILE.to_le_bytes()).unwrap();
        z[head] ^= 1;
        assert!(Reader::new(std::io::Cursor::new(&z)).unwrap().raw(1).is_err());
    }

    #[test]
    fn a_small_file_does_not_unfold_without_end() {
        let zeros = Raw { packing: 8, sum: 0, size: 900 << 20, data: vec![0; 1000] };
        let mut w = Writer::new(Vec::new());
        w.put_raw("a", &zeros).unwrap();
        w.put_raw("b", &zeros).unwrap();
        assert_eq!(read(&w.finish().unwrap()).unwrap_err(), TOO_MUCH);
    }

    /// A file whose beginning isn't there, however long it is.
    struct Tail(std::io::Cursor<Vec<u8>>, u64);

    impl Read for Tail {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(b)
        }
    }
    impl Seek for Tail {
        fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
            let to = if let SeekFrom::Start(n) = to { SeekFrom::Start(n.checked_sub(self.1).expect("in the tail")) } else { to };
            self.0.seek(to).map(|n| n + self.1)
        }
    }

    #[test]
    fn it_can_be_longer_than_4_gb() {
        let before = 5 << 30;
        let mut w = Writer::new(Vec::new());
        w.at = before;
        let text = "(la: 1), ".repeat(500);
        w.put("project.ron", text.as_bytes()).unwrap();
        let wav = vec![7; 100_000];
        w.put("samples/x.wav", &wav).unwrap();
        let mut r = Reader::new(Tail(std::io::Cursor::new(w.finish().unwrap()), before)).unwrap();
        assert_eq!(r.names(), ["project.ron", "samples/x.wav"]);
        assert!(r.entries[0].packed < text.len() / 10 && r.size(0) == text.len());
        assert_eq!((r.get(0).unwrap(), r.get(1).unwrap()), (text.into_bytes(), wav));
    }

    /// The system's own tools understand it, and we them.
    #[test]
    #[cfg(target_os = "macos")]
    fn others_can_read_and_write_it() {
        let dir = std::env::temp_dir().join(format!("innards-zip-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("in/S.innards/samples")).unwrap();
        let text = "hello ".repeat(1000);
        std::fs::write(dir.join("in/S.innards/project.ron"), &text).unwrap();
        std::fs::write(dir.join("in/S.innards/samples/x.wav"), [1, 2, 3]).unwrap();
        let run = |args: &[&str]| assert!(std::process::Command::new(args[0]).args(&args[1..]).current_dir(&dir).status().unwrap().success());
        run(&["ditto", "-c", "-k", "--keepParent", "in/S.innards", "a.zip"]);
        let mut all = read(&std::fs::read(dir.join("a.zip")).unwrap()).unwrap();
        all.sort();
        assert_eq!(all, [("S.innards/project.ron".into(), text.into_bytes()), ("S.innards/samples/x.wav".into(), vec![1, 2, 3])]);
        std::fs::write(dir.join("b.zip"), write(&all).unwrap()).unwrap();
        run(&["ditto", "-x", "-k", "b.zip", "out"]);
        assert_eq!(std::fs::read(dir.join("out/S.innards/samples/x.wav")).unwrap(), [1, 2, 3]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
