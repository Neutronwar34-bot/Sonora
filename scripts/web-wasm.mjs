// Builds the YouTube Music parsers to WebAssembly for the web version
// (crates/ytm-wasm → web/ytm.wasm). Needs `rustup target add wasm32-unknown-unknown`.
// The .wasm is committed, so deploying the site needs no Rust.
import { execFileSync } from "node:child_process";
import { copyFileSync, statSync } from "node:fs";

const target = "wasm32-unknown-unknown";
execFileSync("cargo", ["build", "-p", "sonora-ytm-wasm", "--release", "--target", target], {
  stdio: "inherit",
});
const out = `target/${target}/release/sonora_ytm_wasm.wasm`;
copyFileSync(out, "web/ytm.wasm");
console.log(`web/ytm.wasm: ${(statSync("web/ytm.wasm").size / 1024).toFixed(0)} KB`);
