# Isolated Unicorn x86-64 backend

This crate is a separate CPU-backend experiment for the SurrounDead Android runtime.

- Upstream: https://github.com/unicorn-engine/unicorn
- Pinned Rust binding: `unicorn-engine = 2.1.5`
- Component license: GPL-2.0-only (the main repository remains MIT).
- Supported guest architecture in this crate: x86-64.
- Intended host target: Android ARM64, subject to an actual NDK cross-build.

## Boundary

This crate provides CPU instruction execution, guest register access and bounded guest-memory mapping. It does **not** provide a Windows kernel, PE process loader, Win32 APIs, DLL lifecycle, exception dispatch/SEH, Unreal Engine services, graphics, audio or input.

It is not yet linked into the Android application or the existing MIT runtime. Keeping the dependency in this separate crate avoids silently changing the main crate's license. Any future combined distribution (including a shared library, APK or IPC helper) needs a component-by-component license and packaging review before release.

## Validation

Run:

```sh
cargo test --manifest-path cpu/unicorn-backend/Cargo.toml
```

The tests exercise a tiny synthetic x86-64 instruction sequence only. They do not establish compatibility with SurrounDead's executable.
