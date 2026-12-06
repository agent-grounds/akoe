//! A keeper's streams end to end: the built `akoed` keeps a fake WhatsApp
//! account and is read only through `akoe-forge`, with ephor's exact
//! requests, and through `akoe` ([`keeper`], scripted with [`fixture`]). Each
//! test plays the example or the rule of the point it cites: episodes ([`episodes`], §FS-names.1.5),
//! exchanges in a room read `addressed` ([`exchanges`], §FS-names.1.6), forced
//! seals ([`seals`], §FS-names.6), the lease ([`lease`], §FS-record.3.2), gaps
//! and downtime ([`gaps`], [`downtime`], §FS-record.3.4, §FS-record.3.6),
//! edits and deletions ([`edits`], §FS-record.6.2, §FS-record.6.4), a
//! retired unit's return ([`retire`], §FS-record.4.1) and the
//! `akoe:attention` row ([`attention`], §FS-interfaces.8).

mod attention;
mod downtime;
mod edits;
mod episodes;
mod exchanges;
mod fixture;
mod gaps;
mod keeper;
mod lease;
mod retire;
mod seals;
