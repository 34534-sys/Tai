// The signature that a Mac wants in every program for its own CPUs, with nobody's name in it.
// It is byte for byte the one that libsui makes, whose way of it is most of the time of
// `tai build`: it takes the SHA-256 of each page, and here all cores share them.
use super::R;
use sha2::{Digest, Sha256};

const PAGE: usize = 4096;
/// The SHA-256 of every 4096 bytes, one after another.
pub fn pages(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0; data.len().div_ceil(PAGE) * 32];
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let part = data.len().div_ceil(PAGE).div_ceil(cores).max(64);
    let hash = |(data, out): (&[u8], &mut [u8])| {
        for (page, out) in data.chunks(PAGE).zip(out.chunks_mut(32)) {
            out.copy_from_slice(&Sha256::digest(page))
        }
    };
    std::thread::scope(|all| {
        for x in data.chunks(part * PAGE).zip(out.chunks_mut(part * 32)) {
            all.spawn(move || hash(x));
        }
    });
    out
}
/// Whether a program is of the kind that `sign` knows: 64 bits for ARM.
pub fn fits(program: &[u8]) -> bool {
    program.starts_with(&[0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0, 0, 1])
}
/// Replaces the signature at the end of a program, for which it has a place already.
pub fn sign(mut program: Vec<u8>) -> R<Vec<u8>> {
    const SEGMENT: u64 = 0x19;
    const SIGNATURE: u64 = 0x1d;
    const NAME: &[u8] = b"a.out\0";
    let wrong = || "the tai runtime is not a supported executable".to_string();
    let get = |at: usize, bytes: usize| {
        let mut x = [0; 8];
        x[..bytes].copy_from_slice(program.get(at..at + bytes)?);
        Some(u64::from_le_bytes(x))
    };
    let (mut end, mut last, mut code) = (None, None, None);
    let mut at = 32;
    for _ in 0..get(16, 4).ok_or_else(wrong)? {
        let (kind, size) = get(at, 4).zip(get(at + 4, 4)).ok_or_else(wrong)?;
        // One without a size would stay here for as many times as the file says.
        if size < 8 {
            return Err(wrong());
        }
        let name = program.get(at + 8..at + 24);
        // Where it starts in the file, and its size there.
        let place = get(at + 40, 8).zip(get(at + 48, 8));
        match (kind, name) {
            (SIGNATURE, _) => end = Some(at).zip(get(at + 8, 4)),
            (SEGMENT, Some(b"__LINKEDIT\0\0\0\0\0\0")) => last = Some(at).zip(place),
            (SEGMENT, Some(b"__TEXT\0\0\0\0\0\0\0\0\0\0")) => code = place,
            _ => {}
        }
        at += size as usize
    }
    let ((command, end), (last, place), code) = match (end, last, code) {
        (Some(a), Some(b), Some(c)) => (a, b, c),
        _ => return Err(wrong()),
    };
    let start = end as usize;
    if start > program.len() || place.0 > end {
        return Err(wrong());
    }
    let count = start.div_ceil(PAGE);
    // What is before the hashes: two parts of 20 bytes in all, the directory, and the name.
    let before = 20 + 88 + NAME.len();
    let size = before + 32 * count;
    program[command + 12..command + 16].copy_from_slice(&(size as u32).to_le_bytes());
    let held = (end - place.0 + size as u64).to_le_bytes();
    program[last + 32..last + 40].copy_from_slice(&held);
    program[last + 48..last + 56].copy_from_slice(&held);
    program.truncate(start);
    let hashes = pages(&program);
    let mut four = |all: &[u32]| all.iter().for_each(|x| program.extend(x.to_be_bytes()));
    four(&[0xfade_0cc0, size as u32, 1, 0, 20]);
    // The directory: signed by nobody, as a linker does.
    four(&[0xfade_0c02, size as u32 - 20, 0x20400, 0x20002]);
    four(&[88 + NAME.len() as u32, 88, 0, count as u32, end as u32]);
    // 32 bytes of SHA-256 for each page of 2 to the power of 12.
    four(&[0x2002_000c, 0, 0, 0, 0, 0, 0]);
    for x in [code.0, code.1, 1] {
        program.extend(x.to_be_bytes())
    }
    program.extend(NAME);
    program.extend(hashes);
    Ok(program)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_hashed_one_by_one() {
        for size in [0, 1, PAGE, PAGE + 1, 300 * PAGE + 7, 5000 * PAGE] {
            let data: Vec<_> = (0..size).map(|i| (i * i / 7) as u8).collect();
            let one = data.chunks(PAGE).flat_map(Sha256::digest);
            assert_eq!(pages(&data), one.collect::<Vec<_>>(), "{size}")
        }
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn the_signature_is_that_of_libsui() {
        let exe = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        for size in [1, 100_000] {
            let add = || {
                let new = libsui::Macho::from(exe.clone()).unwrap();
                new.write_section("taiapp", vec![7; size]).unwrap()
            };
            let (mut theirs, mut plain) = (vec![], vec![]);
            add().build_and_sign(&mut theirs).unwrap();
            add().build(&mut plain).unwrap();
            assert!(fits(&plain) && sign(plain).unwrap() == theirs, "{size}")
        }
        // Damaged files are an error and no crash.
        let mut plain = vec![];
        let new = libsui::Macho::from(exe).unwrap();
        new.build(&mut plain).unwrap();
        for i in 8..4000 {
            let mut bad = plain[..100_000].to_vec();
            bad[i] ^= 0xff;
            let _ = sign(bad);
        }
    }
}
