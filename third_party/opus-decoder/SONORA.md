# opus-decoder (vendored)

Upstream: https://crates.io/crates/opus-decoder 0.1.1 (MIT OR Apache-2.0), unmodified except:

- `src/celt/vq.rs`, `extract_collapse_mask`: blocks past the 8th are skipped, as libopus does
  when it stores the mask in an `unsigned char`. Upstream shifted `1u8` by up to 15 bits, which
  panics in debug builds and sets the wrong bit in release builds. Found decoding a real YouTube
  Opus stream after a seek (T2.4).

Drop this copy when upstream releases a fix.
