//! Integration tests: crates joined across their seams, without a network
//! (§AR-testing.1). The frame holds the socket round trip and the ephor
//! contract's schema check; [`daemon`] runs the built `akoed` through the test
//! kit's harness (§AR-testing.4.1); [`read_mail`], [`read_keeper`] and
//! [`read_views`] drive the read path on the fake network, scripted through
//! [`script`], and [`send`] its send path, on the fake network and the test
//! mail servers; the rest lands with the parts they join.

mod daemon;
mod ephor_schema;
mod read_keeper;
mod read_mail;
mod read_views;
mod script;
mod send;
mod socket;
