# x64 instruction inventory prototype

This crate is the first executable-code analysis stage for the SurrounDead x64-to-ARM64 feasibility work.

It uses the Rust `iced-x86` decoder to linearly decode x64 bytes and count instruction mnemonics and control-flow instructions. Its CLI opens a PE image, selects code sections, and prints bounded instruction statistics. Unit tests cover a short known instruction sequence, an invalid encoding and control-flow mnemonic classification. The formatting check and all three tests have passed in GitHub Actions.

## Run

```sh
cargo test --manifest-path translator/Cargo.toml --all-targets
cargo run --release --manifest-path translator/Cargo.toml -- path/to/SurrounDead-Win64-Shipping.exe
```

## Strict limits

- This is a **decoder/inventory**, not an x64-to-ARM64 translator.
- It does not execute the game, patch the EXE, unpack assets, or write to game files.
- Linear decoding is approximate: executable sections may contain embedded data, jump tables, padding or unreachable bytes. A correct translator needs control-flow recovery, relocation awareness and function-level validation.
- The current report does not identify every indirect branch, dynamically loaded library, exception edge or self-modifying code path.
- No proprietary game binary or asset belongs in this repository. Run it locally against the user's own extracted copy.

The CLI now also reads x64 `.pdata` runtime-function records and, when ranges map safely into an executable section, decodes those function ranges individually instead of sweeping the entire section. `.pdata` is not a complete function list: leaf functions and code without unwind entries may be absent. The next proof gate is to build a control-flow graph for selected functions, preserve instruction boundaries and relocation targets, then implement a deliberately small fail-closed ARM64 translation subset with differential tests. Unsupported instructions must stop the translation rather than silently emit incorrect code.
