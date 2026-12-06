//! Integration tests: crates joined across their seams, without a network
//! (§AR-testing.1). The frame holds the socket round trip and the ephor
//! contract's schema check; [`daemon`] runs the built `akoed` through the test
//! kit's harness (§AR-testing.4.1); [`read_mail`] and [`read_keeper`] drive the
//! read path on the fake network, scripted through [`script`]; the rest lands
//! with the parts they join.

mod daemon;
mod ephor_schema;
mod read_keeper;
mod read_mail;
mod script;
mod socket;
