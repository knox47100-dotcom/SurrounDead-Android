// Isolated harness so IoStore parser/reader tests can run even while unrelated
// translator modules are being developed in parallel.
#[path = "../translator/src/iostore_toc.rs"]
mod iostore_toc;
#[path = "../translator/src/iostore_reader.rs"]
mod iostore_reader;

#[path = "../translator/src/iostore_decode.rs"]
mod iostore_decode;
