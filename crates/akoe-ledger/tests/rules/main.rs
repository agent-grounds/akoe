//! The ledger's rules on an in-memory store and the scripted network
//! (§AR-testing.2): every row of §FS-sending.6 and every bullet of
//! §FS-sending.9 has a test here, and so does each step of admission, the
//! attempt, recovery, the generation and resolving (§AR-ledger).

mod admission;
mod attempt;
mod five_cases;
mod fixtures;
mod generation;
mod keys;
mod memory;
mod never;
mod resolve;
mod state;
mod streams;
mod world;
