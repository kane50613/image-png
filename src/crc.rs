//! The CRC-32 a PNG chunk carries. <https://www.w3.org/TR/png-3/#5CRC-algorithm>
//!
//! WebAssembly has no CRC instruction, so there it folds 16 bytes at a time as `crc32fast`'s
//! baseline does, from tables built on first use instead of 16 KiB of tables in the binary.
//! Elsewhere it is `flate2::Crc`, which `crc32fast` runs on CRC instructions.

#[cfg(not(target_arch = "wasm32"))]
pub use flate2::Crc as Crc32;

#[cfg(target_arch = "wasm32")]
pub use folded::Crc32;

#[cfg(any(target_arch = "wasm32", test))]
mod folded {
    use std::sync::OnceLock;

    /// The CRC-32 polynomial, bit-reversed.
    const POLYNOMIAL: u32 = 0xedb8_8320;

    /// A running CRC-32 with the API of `flate2::Crc`.
    #[derive(Clone, Debug, Default)]
    pub struct Crc32 {
        state: u32,
    }

    impl Crc32 {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn update(&mut self, bytes: &[u8]) {
            let tables = tables();
            let mut crc = !self.state;
            let mut blocks = bytes.chunks_exact(16);

            for block in &mut blocks {
                crc = fold(tables, crc, block.try_into().unwrap());
            }

            for &byte in blocks.remainder() {
                crc = tables[0][usize::from(crc as u8 ^ byte)] ^ (crc >> 8);
            }

            self.state = !crc;
        }

        pub fn sum(&self) -> u32 {
            self.state
        }

        pub fn reset(&mut self) {
            self.state = 0;
        }
    }

    /// `tables[k][byte]` is the CRC of `byte` followed by `k` zero bytes.
    fn tables() -> &'static [[u32; 256]; 16] {
        static TABLES: OnceLock<[[u32; 256]; 16]> = OnceLock::new();

        TABLES.get_or_init(|| {
            let mut tables = [[0; 256]; 16];

            for (byte, entry) in tables[0].iter_mut().enumerate() {
                let mut crc = byte as u32;

                for _ in 0..8 {
                    crc = (crc >> 1) ^ (POLYNOMIAL & (crc & 1).wrapping_neg());
                }

                *entry = crc;
            }

            for k in 1..16 {
                for byte in 0..256 {
                    let previous = tables[k - 1][byte];

                    tables[k][byte] = (previous >> 8) ^ tables[0][(previous & 0xff) as usize];
                }
            }

            tables
        })
    }

    /// Folds `block` into `crc`, each byte through the table for the bytes that follow it.
    fn fold(tables: &[[u32; 256]; 16], crc: u32, block: &[u8; 16]) -> u32 {
        let first =
            (u32::from_le_bytes([block[0], block[1], block[2], block[3]]) ^ crc).to_le_bytes();
        let mut folded = 0;

        for (index, &byte) in first.iter().enumerate() {
            folded ^= tables[15 - index][usize::from(byte)];
        }

        for (index, &byte) in block[4..].iter().enumerate() {
            folded ^= tables[11 - index][usize::from(byte)];
        }

        folded
    }

    #[cfg(test)]
    mod tests {
        use super::Crc32;
        use rand::Rng;

        #[test]
        fn matches_flate2_at_every_length_and_split() {
            let mut rng = rand::rng();
            let bytes: Vec<u8> = (0..300).map(|_| rng.random()).collect();

            for length in 0..bytes.len() {
                let mut expected = flate2::Crc::new();

                expected.update(&bytes[..length]);

                let split = length / 3;
                let mut folded = Crc32::new();

                folded.update(&bytes[..split]);
                folded.update(&bytes[split..length]);

                assert_eq!(folded.sum(), expected.sum(), "length {length}");
            }
        }

        #[test]
        fn matches_the_check_value() {
            let mut crc = Crc32::new();

            crc.update(b"123456789");

            assert_eq!(crc.sum(), 0xcbf4_3926);
        }
    }
}
