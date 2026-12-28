//! Files on disks that have no memory for a moment.
//!
//! Disks of Windows under WSL are read over 9P, whose buffers need memory in
//! one piece. When it is in fragments a read fails with ENOMEM, though
//! gigabytes are free; a little later, or in smaller parts, it succeeds.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Duration;

/// Pauses after failures in a row: some minutes together.
const PAUSES: [u64; 9] = [1, 2, 4, 8, 15, 30, 45, 60, 60];
/// Bytes read or written at once, and as few as that after failures.
const LARGE: usize = 1 << 20;
const SMALL: usize = 16 << 10;
/// What was written is on the disk at least after so many bytes, so that no
/// more has to be written again.
const SURE: u64 = 64 << 20;

/// Is it only the system that has no memory now?
pub fn is_passing(e: &io::Error) -> bool {
    e.raw_os_error() == Some(12)
}

/// Does something again until it succeeds or fails for another reason.
pub fn patiently<T>(op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    with(&mut std::thread::sleep, op)
}

fn with<T>(wait: &mut dyn FnMut(Duration), mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for s in PAUSES {
        match op() {
            Err(e) if is_passing(&e) => wait(Duration::from_secs(s)),
            other => return other,
        }
    }
    op()
}

/// Opens a file for reading.
pub fn open(path: &Path) -> io::Result<Patient<File>> {
    Ok(Patient::new(patiently(|| File::open(path))?))
}

/// Reads and writes in parts that get smaller when there is no memory.
pub struct Patient<F> {
    file: F,
    part: usize,
    wait: fn(Duration),
}

impl<F> Patient<F> {
    pub fn new(file: F) -> Self {
        Self {
            file,
            part: LARGE,
            wait: std::thread::sleep,
        }
    }

    pub fn get_ref(&self) -> &F {
        &self.file
    }

    fn part(
        &mut self,
        len: usize,
        mut op: impl FnMut(&mut F, usize) -> io::Result<usize>,
    ) -> io::Result<usize> {
        let (file, part) = (&mut self.file, &mut self.part);
        let n = with(&mut self.wait, || {
            let done = op(file, len.min(*part));
            if done.as_ref().is_err_and(is_passing) {
                *part = (*part / 4).max(SMALL);
            }
            done
        })?;
        *part = (*part * 2).min(LARGE);
        Ok(n)
    }
}

impl<F: Read> Read for Patient<F> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.part(buf.len(), |f, n| f.read(&mut buf[..n]))
    }
}

impl<F: Write> Write for Patient<F> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.part(buf.len(), |f, n| f.write(&buf[..n]))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl<F: Seek> Seek for Patient<F> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

/// A file that is told to write what it holds back.
pub trait Sync {
    fn sync(&mut self) -> io::Result<()>;
}

impl Sync for File {
    fn sync(&mut self) -> io::Result<()> {
        self.sync_all()
    }
}

/// Copies all of `from`; `None` if `halted` said so. After a failure it goes on
/// from where the copy is known to be on the disk.
pub fn copy<R: Read + Seek, W: Write + Seek + Sync>(
    from: &mut Patient<R>,
    to: &mut Patient<W>,
    halted: &dyn Fn() -> bool,
) -> io::Result<Option<u64>> {
    let mut buf = vec![0; LARGE];
    let (mut sure, mut at) = (0, 0);
    let mut failed = 0;
    loop {
        if halted() {
            return Ok(None);
        }
        let n = from.read(&mut buf)?;
        to.write_all(&buf[..n])?;
        at += n as u64;
        if n > 0 && at - sure < SURE {
            continue;
        }
        match to.file.sync() {
            Ok(()) => {
                (sure, failed) = (at, 0);
                if n == 0 {
                    return Ok(Some(at));
                }
            }
            // What could not be written is forgotten by the system, and it
            // tells that only as EIO.
            Err(e) if failed < PAUSES.len() && (is_passing(&e) || e.raw_os_error() == Some(5)) => {
                (to.wait)(Duration::from_secs(PAUSES[failed]));
                failed += 1;
                at = sure;
                from.seek(SeekFrom::Start(at))?;
                to.seek(SeekFrom::Start(at))?;
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Fails with ENOMEM for large parts, always or some times.
    #[derive(Default)]
    struct Tired {
        data: Cursor<Vec<u8>>,
        /// Largest part it can do.
        most: usize,
        fails: u32,
        /// Syncs that fail, and lose everything since the last one.
        lost: u32,
        kept: Vec<u8>,
    }

    impl Tired {
        fn check(&mut self, n: usize) -> io::Result<()> {
            if n > self.most || self.fails > 0 {
                self.fails = self.fails.saturating_sub(1);
                return Err(io::Error::from_raw_os_error(12));
            }
            Ok(())
        }
    }

    impl Read for Tired {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.check(buf.len())?;
            self.data.read(buf)
        }
    }

    impl Write for Tired {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.check(buf.len())?;
            self.data.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Seek for Tired {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.data.seek(to)
        }
    }

    impl Sync for Tired {
        fn sync(&mut self) -> io::Result<()> {
            if self.lost > 0 {
                self.lost -= 1;
                let end = self.data.get_ref().len();
                self.data.get_mut()[self.kept.len()..end].fill(0);
                return Err(io::Error::from_raw_os_error(5));
            }
            self.kept.clone_from(self.data.get_ref());
            Ok(())
        }
    }

    fn patient(file: Tired) -> Patient<Tired> {
        Patient {
            wait: |_| {},
            ..Patient::new(file)
        }
    }

    #[test]
    fn a_moment_without_memory_is_waited_out() {
        let tries = |fails: usize, code: i32| {
            let (mut n, mut waited) = (0, 0);
            let done = with(&mut |d| waited += d.as_secs(), || {
                n += 1;
                if n <= fails {
                    return Err(io::Error::from_raw_os_error(code));
                }
                Ok(())
            });
            (done.is_ok(), n, waited)
        };
        assert_eq!(tries(0, 12), (true, 1, 0));
        assert_eq!(tries(3, 12), (true, 4, 7));
        assert_eq!(tries(99, 12), (false, 10, 225));
        assert_eq!(tries(1, 2), (false, 1, 0));
    }

    #[test]
    fn a_copy_goes_on_where_it_was_broken_off() {
        let data: Vec<u8> = (0..(SURE as usize * 2 + 12_345))
            .map(|i| (i / 7) as u8)
            .collect();
        let mut from = patient(Tired {
            data: Cursor::new(data.clone()),
            most: 100_000,
            fails: 3,
            ..Tired::default()
        });
        let mut to = patient(Tired {
            most: SMALL,
            lost: 2,
            ..Tired::default()
        });
        let n = copy(&mut from, &mut to, &|| false).unwrap();
        assert_eq!(n, Some(data.len() as u64));
        assert!(to.file.kept == data);
        let mut none = patient(Tired::default());
        assert_eq!(copy(&mut from, &mut none, &|| true).unwrap(), None);
        // For good.
        let mut from = patient(Tired {
            data: Cursor::new(vec![1; 9]),
            ..Tired::default()
        });
        let e = copy(&mut from, &mut none, &|| false).unwrap_err();
        assert!(is_passing(&e));
    }
}
