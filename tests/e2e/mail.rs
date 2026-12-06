//! Mail end to end: the built `akoed` with the real mail adapter against the
//! test kit's scripted IMAP and SMTP servers, a synthetic IMAP account read
//! at refresh (§FS-record.1), driven only through `akoe-forge` and `akoe`.
//! Each test plays the example or the rule of the FS point it cites; the
//! world they share is [`world`].

mod activation;
mod authors;
mod cost;
mod deleted;
mod eight_bit;
mod five_cases;
mod forgotten;
mod generation;
mod lists;
mod logs;
mod moved;
mod names;
mod own;
mod own_sent;
mod quota;
mod read;
mod retire;
mod rooms;
mod scope;
mod settle;
mod split;
mod ties;
mod titles;
mod unobserved;
mod unpaired;
mod unreported;
mod wait;
mod world;
