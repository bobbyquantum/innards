//! What went wrong with a file, in words for whoever makes music with this:
//! no numbers of the system, and what to do about it where that is known.
//! They go on after "Can't open Song: ".

use std::io::{Error, ErrorKind};

/// An error of the file system.
pub fn plain(e: &Error) -> String {
    // Our own words, sent through a system error.
    if let Some(own) = e.get_ref() {
        return own.downcast_ref::<Error>().map_or_else(|| own.to_string(), plain);
    }
    let text = match e.kind() {
        ErrorKind::NotFound => "it isn't there. It may have been moved, renamed or deleted, or its disk isn't connected",
        ErrorKind::PermissionDenied => "the system doesn't let innards in there. Allow it, or choose another place",
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "the disk is full",
        ErrorKind::ReadOnlyFilesystem => "nothing can be written to that disk. Choose another place",
        ErrorKind::FileTooLarge => "the file gets too long for that kind of disk",
        ErrorKind::InvalidFilename => "that disk can't have a name like this. Try a shorter one",
        ErrorKind::NotADirectory | ErrorKind::AlreadyExists => "there is a file where its folder should be",
        ErrorKind::IsADirectory => "it is a folder and not a file",
        ErrorKind::InvalidData | ErrorKind::UnexpectedEof => "the file is damaged",
        ErrorKind::ResourceBusy | ErrorKind::ExecutableFileBusy | ErrorKind::WouldBlock => "another program is using it",
        ErrorKind::OutOfMemory => "there isn't enough memory",
        ErrorKind::TimedOut
        | ErrorKind::HostUnreachable
        | ErrorKind::NetworkUnreachable
        | ErrorKind::NetworkDown
        | ErrorKind::NotConnected
        | ErrorKind::ConnectionReset
        | ErrorKind::StaleNetworkFileHandle => "the disk or server doesn't answer. Is it still connected?",
        // Those have no kind of their own yet: no such device, and the two
        // for a broken disk or cable and for too many open files.
        _ => match e.raw_os_error() {
            Some(6 | 19) => "its disk isn't connected any more",
            Some(5) => "the disk doesn't work as it should. It may be damaged or have been unplugged",
            Some(23 | 24) => "too many files are open. Close some other programs",
            _ => "the system refused, and doesn't say why",
        },
    };
    text.into()
}

/// An error of reading or writing a WAV file.
pub fn plain_wav(e: hound::Error) -> String {
    match e {
        // The reader has its own words for a file that ends too early.
        hound::Error::IoError(e) if e.get_ref().is_some() => "the file is damaged".into(),
        hound::Error::IoError(e) => plain(&e),
        hound::Error::FormatError(_) | hound::Error::UnfinishedSample => "it isn't a WAV file, or it is damaged".into(),
        _ => "innards can't read this kind of WAV file. Those with 16, 24 or 32 bits work".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_system_error_shows_its_number() {
        // All that macOS and Linux have.
        for code in 1..=140 {
            let text = plain(&Error::from_raw_os_error(code));
            assert!(!text.contains("os error") && !text.contains(char::is_numeric), "{code}: {text}");
            assert_eq!(text, plain(&Error::other(Error::from_raw_os_error(code))));
        }
        assert_eq!(plain(&Error::other("the disk is full")), "the disk is full");
    }
}
