//! Zip files, as far as songs need them: written without packing, since
//! sounds hardly get smaller, and read the way any program writes them.

/// Names with `/` between folders, and contents.
type Files = Vec<(String, Vec<u8>)>;

const FILE: u32 = 0x0403_4b50;
const ENTRY: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
/// Names are UTF-8.
const UTF8: u16 = 1 << 11;

fn checksum(data: &[u8]) -> u32 {
    static TABLE: std::sync::LazyLock<[u32; 256]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }))
    });
    !data.iter().fold(!0, |c, b| TABLE[(c as u8 ^ b) as usize] ^ (c >> 8))
}

pub fn write(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let size: usize = files.iter().map(|f| f.1.len() + 2 * f.0.len() + 100).sum();
    if size as u64 > u32::MAX as u64 || files.len() > u16::MAX as usize {
        return Err("it is too big for a zip file, which can have 4 GB".into());
    }
    let mut out = Vec::with_capacity(size);
    let mut list = Vec::new();
    for (name, data) in files {
        let at = out.len() as u32;
        let (n, sum) = (data.len() as u32, checksum(data));
        // Version, flags, unpacked, and the first of January 1980.
        let head = [20u16, UTF8, 0, 0, 0x21].map(u16::to_le_bytes).concat();
        let sizes = [sum, n, n].map(u32::to_le_bytes).concat();
        out.extend(FILE.to_le_bytes());
        out.extend(&head);
        out.extend(&sizes);
        out.extend([name.len() as u16, 0].map(u16::to_le_bytes).concat());
        out.extend(name.as_bytes());
        out.extend(data);
        list.extend(ENTRY.to_le_bytes());
        list.extend(20u16.to_le_bytes());
        list.extend(&head);
        list.extend(&sizes);
        list.extend([name.len() as u16, 0, 0, 0, 0, 0, 0].map(u16::to_le_bytes).concat());
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let (at, count) = (out.len() as u32, files.len() as u16);
    out.extend(&list);
    out.extend(END.to_le_bytes());
    out.extend([0, 0, count, count].map(u16::to_le_bytes).concat());
    out.extend([list.len() as u32, at].map(u32::to_le_bytes).concat());
    out.extend([0, 0]);
    Ok(out)
}

/// All files in it; what computers add for themselves is left out.
pub fn read(zip: &[u8]) -> Result<Files, String> {
    files(zip).ok_or("the zip file is damaged, or of an unusual kind".into())
}

fn files(z: &[u8]) -> Option<Files> {
    let two = |at: usize| Some(u16::from_le_bytes(z.get(at..at + 2)?.try_into().ok()?) as usize);
    let four = |at: usize| Some(u32::from_le_bytes(z.get(at..at + 4)?.try_into().ok()?));
    // At the very end, but for a comment.
    let first = z.len().saturating_sub(22 + u16::MAX as usize);
    let end = (first..=z.len().checked_sub(22)?).rev().find(|i| four(*i) == Some(END))?;
    let (count, mut at) = (two(end + 10)?, four(end + 16)? as usize);
    let mut out = Vec::new();
    for _ in 0..count {
        if four(at)? != ENTRY {
            return None;
        }
        let (packing, sum, packed, size) = (two(at + 10)?, four(at + 16)?, four(at + 20)? as usize, four(at + 24)? as usize);
        let (name, more, comment, place) = (two(at + 28)?, two(at + 30)?, two(at + 32)?, four(at + 42)? as usize);
        let title = String::from_utf8_lossy(z.get(at + 46..at + 46 + name)?).to_string();
        at += 46 + name + more + comment;
        let strange = title.starts_with('/') || title.contains('\\') || title.split('/').any(|p| p == "..");
        let last = title.rsplit('/').next().unwrap_or_default();
        if last.is_empty() || last == ".DS_Store" || last.starts_with("._") || title.starts_with("__MACOSX/") || strange {
            continue;
        }
        let from = place + 30 + two(place + 26)? + two(place + 28)?;
        let data = z.get(from..from.checked_add(packed)?)?;
        let data = match packing {
            0 => data.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, size).ok()?,
            _ => return None,
        };
        if checksum(&data) != sum {
            return None;
        }
        out.push((title, data));
    }
    Some(out)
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
        broken[60] ^= 1;
        assert!(read(&broken).is_err());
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
