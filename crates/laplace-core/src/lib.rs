//! Laplace Daemon core: an integer-only context-mixing compressor.
//!
//! The crate is `no_std` (with `alloc`) and contains no floating point at all, so the
//! encoder and decoder make bit-identical predictions on every CPU and on WebAssembly.
#![no_std]
#![deny(clippy::float_arithmetic)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod apm;
pub mod codec;
pub mod coder;
pub mod container;
pub mod counter;
pub mod crc;
pub mod model;
pub mod retain;
pub mod surprise;
pub mod synth;
pub mod tables;
pub mod templates;
pub mod twin;
