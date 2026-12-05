//! Integration tests: crates joined across their seams, without a network
//! (§AR-testing.1). The frame holds the socket round trip and the ephor
//! contract's schema check; the rest lands with the parts they join.

mod ephor_schema;
mod socket;
