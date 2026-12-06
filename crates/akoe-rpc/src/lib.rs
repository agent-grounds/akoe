//! The local protocol between Akoe's thin clients and `akoed`: one JSON request
//! per connection over three sockets whose paths are the permissions
//! (§AR-rpc, §AR-overview.2).
//!
//! `akoed`, `akoe` and `akoe-forge` all depend on this crate, and nothing else
//! defines a message. Each method has a request type implementing [`Call`],
//! which names its socket and its answer type; [`Request`] gathers them for
//! `akoed`'s decoding. The framing is [`frame`], the error codes [`error`],
//! `akoe`'s exit codes [`exit`], and [`client::Client`] is the blocking client
//! over a socket directory the caller names.

pub mod answer_admin;
pub mod answer_read;
pub mod answer_send;
pub mod client;
pub mod error;
pub mod exit;
pub mod frame;
pub mod request;
pub mod socket;
pub mod views;

pub use client::{Client, ClientError};
pub use error::{ErrorCode, NotFoundOf, RpcError};
pub use frame::{PROTOCOL_VERSION, SUPPORTED_VERSIONS, decode_request, encode_request};
pub use request::{Call, Request};
pub use socket::{AKOE_SOCKET_DIR, Method, Socket, SocketDir};
