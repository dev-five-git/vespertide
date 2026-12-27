//! The `SeaORM` export of `models/`, compiled.
//!
//! A snapshot shows what the export looks like, not whether `sea-orm` and
//! vespera take it. These models hold the shapes that got past the snapshots.
//! `src/models` is not checked in, so write it first:
//!
//! ```sh
//! cd tests/export-seaorm
//! cargo run --manifest-path ../../Cargo.toml -p vespertide-cli -- export --orm seaorm
//! cargo test
//! ```

pub mod models;
