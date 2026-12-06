//! Integration tests: crates joined across their seams, without a network
//! (§AR-testing.1). The frame holds the socket round trip and the ephor
//! contract's schema check; [`daemon`] runs the built `akoed` through the test
//! kit's harness (§AR-testing.4.1); [`read_mail`], [`read_keeper`] and
//! [`read_views`] drive the read path on the fake network, scripted through
//! [`script`]; [`send`] drives its send path, on the fake network and the
//! test mail servers; [`admin`] runs the person's commands on the admin
//! socket; [`ci`] holds the workflows to what they must run; [`readme`] runs
//! README's Run block as a person pastes it; [`docs`] holds the docs to the
//! test files they name; [`commands`] holds every test command the repository
//! gives to a workspace run; the rest lands with the parts they join.

mod admin;
mod ci;
mod commands;
mod daemon;
mod docs;
mod ephor_schema;
mod read_keeper;
mod read_mail;
mod read_split;
mod read_views;
mod readme;
mod script;
mod send;
mod socket;
