// Sources that Tai has inside: its runtime for `--native`, and its parts written in Tai. They
// are 1 MB of text, so `build.rs` packs them and only what is used is unpacked.

/// A file of this project by its path from the root, such as `packed!("front/lex.tai")`.
macro_rules! packed {
    ($path:expr) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/packed/", $path)).as_slice()
    };
}

pub fn text(small: &[u8]) -> String {
    let all = miniz_oxide::inflate::decompress_to_vec(small).expect("build.rs made it");
    String::from_utf8(all).expect("sources are text")
}
#[cfg(test)]
mod tests {
    #[test]
    fn a_packed_file_is_the_same() {
        let small = packed!("src/packed.rs");
        assert_eq!(super::text(small), include_str!("packed.rs"));
        assert!(small.len() < include_str!("packed.rs").len())
    }
}
