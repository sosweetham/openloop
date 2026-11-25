//! A gzipped tar archive for bug reports, written by hand: POSIX ustar headers for regular
//! files only, which is all a dump holds and what every `tar` reads.

use std::io::{self, Read, Write};

use flate2::Compression;
use flate2::write::GzEncoder;

const BLOCK: usize = 512;

pub struct Archive<W: Write> {
    out: GzEncoder<W>,
    /// The folder every entry goes in.
    root: String,
    mtime: u64,
}

impl<W: Write> Archive<W> {
    pub fn new(out: W, root: &str, mtime_s: u64) -> Self {
        Archive {
            out: GzEncoder::new(out, Compression::default()),
            root: root.to_owned(),
            mtime: mtime_s,
        }
    }

    pub fn add(&mut self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.add_from(name, bytes.len() as u64, &mut &bytes[..])
    }

    /// Adds `size` bytes read from `input` as `name`.
    pub fn add_from(&mut self, name: &str, size: u64, input: &mut impl Read) -> io::Result<()> {
        let path = format!("{}/{}", self.root, name);
        self.out.write_all(&header(&path, size, self.mtime)?)?;
        let copied = io::copy(&mut input.take(size), &mut self.out)?;
        if copied != size {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                format!("{name} ended after {copied} of {size} bytes"),
            ));
        }
        let pad = (BLOCK - (size as usize % BLOCK)) % BLOCK;
        self.out.write_all(&[0; BLOCK][..pad])
    }

    /// Writes the end-of-archive blocks and the gzip trailer.
    pub fn finish(mut self) -> io::Result<W> {
        self.out.write_all(&[0; 2 * BLOCK])?;
        self.out.finish()
    }
}

fn octal(field: &mut [u8], value: u64) {
    let digits = field.len() - 1;
    let text = format!("{value:0digits$o}");
    field[..digits].copy_from_slice(&text.as_bytes()[text.len() - digits..]);
    field[digits] = 0;
}

/// A ustar header for a regular file. A path over 100 bytes is split into prefix and name at a
/// `/`, as ustar allows.
fn header(path: &str, size: u64, mtime: u64) -> io::Result<[u8; BLOCK]> {
    let too_long = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{path} is too long for tar"),
        )
    };
    if size >= 1 << 33 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "an entry over 8 GB",
        ));
    }
    let (prefix, name) = if path.len() <= 100 {
        ("", path)
    } else {
        let split = path[..path.len().min(156)]
            .rfind('/')
            .ok_or_else(too_long)?;
        (&path[..split], &path[split + 1..])
    };
    if name.len() > 100 || prefix.len() > 155 {
        return Err(too_long());
    }
    let mut h = [0u8; BLOCK];
    h[..name.len()].copy_from_slice(name.as_bytes());
    octal(&mut h[100..108], 0o644);
    octal(&mut h[108..116], 0);
    octal(&mut h[116..124], 0);
    octal(&mut h[124..136], size);
    octal(&mut h[136..148], mtime);
    h[148..156].fill(b' ');
    h[156] = b'0';
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    h[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
    let text = format!("{sum:06o}\0 ");
    h[148..156].copy_from_slice(text.as_bytes());
    Ok(h)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn tar_reads_what_the_archive_writes() {
        let dir = std::env::temp_dir().join(format!("olt-tar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let long = format!("apps/{}.log", "a".repeat(90));
        let block = vec![7u8; BLOCK * 3];
        let mut short = Archive::new(Vec::new(), "dump", 0);
        assert!(short.add_from("short", 10, &mut &b"abc"[..]).is_err());
        assert!(
            short.add(&"b".repeat(101), b"").is_err(),
            "a name over 100 bytes"
        );

        let mut archive = Archive::new(Vec::new(), "dump", 1_700_000_000);
        archive.add("hello.txt", b"hello\n").unwrap();
        archive
            .add_from(&long, block.len() as u64, &mut &block[..])
            .unwrap();
        archive.add("empty", b"").unwrap();
        let path = dir.join("t.tar.gz");
        std::fs::write(&path, archive.finish().unwrap()).unwrap();
        let listed = Command::new("tar").arg("-tzf").arg(&path).output().unwrap();
        assert!(listed.status.success(), "{listed:?}");
        let names = String::from_utf8(listed.stdout).unwrap();
        assert_eq!(
            names.lines().collect::<Vec<_>>(),
            ["dump/hello.txt", &format!("dump/{long}"), "dump/empty"]
        );
        let out = Command::new("tar")
            .arg("-xzf")
            .arg(&path)
            .arg("-C")
            .arg(&dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            std::fs::read(dir.join("dump/hello.txt")).unwrap(),
            b"hello\n"
        );
        assert_eq!(
            std::fs::read(dir.join(format!("dump/{long}"))).unwrap(),
            block
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
