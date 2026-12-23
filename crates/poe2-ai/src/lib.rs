//! Asks one question to the AI provider the player chose (ADR-0008).
//!
//! Three providers with an API key (Claude, OpenAI, Gemini), plus the ChatGPT plan through
//! OpenAI's official "Sign in with ChatGPT" flow for apps that run on the user's computer
//! (module [`chatgpt`]). Claude and Gemini subscriptions cannot be used by another app: there
//! is deliberately no code for them here.
//!
//! This crate knows nothing about the game and stores nothing: the caller gives the
//! instructions, the question and the credential, and keeps the secrets. No error text ever
//! contains a credential.

pub mod chatgpt;
mod http;
mod providers;

pub use http::{AiReply, AiTransport, UreqAiTransport};
pub use providers::{Answer, Credential, Prompt, ask};

/// Why a question got no answer. The texts are shown to the player as they are.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AiError {
    /// The provider could not be reached.
    #[error("{provider} cannot be reached: {reason}")]
    Network {
        /// Who was asked.
        provider: &'static str,
        /// What the network layer said.
        reason: String,
    },
    /// The key or the sign-in is not accepted (any more).
    #[error("{0} refused this key or sign-in: check it in Settings")]
    Refused(&'static str),
    /// A quota, a spending limit or a missing payment.
    #[error("{provider} usage limit reached, or no credit left. {detail}")]
    Limit {
        /// Who was asked.
        provider: &'static str,
        /// What the provider said.
        detail: String,
    },
    /// The provider is overloaded or down.
    #[error("{0} is overloaded or unavailable: try again in a minute")]
    Busy(&'static str),
    /// The model declined to answer.
    #[error("{0} declined to answer this question")]
    Declined(&'static str),
    /// Anything else the provider answered.
    #[error("{provider} answered with an error ({status}): {detail}")]
    Provider {
        /// Who was asked.
        provider: &'static str,
        /// HTTP status, 200 when the error came inside a normal answer.
        status: u16,
        /// What the provider said, shortened.
        detail: String,
    },
    /// The sign-in did not complete.
    #[error("Sign-in not completed: {0}")]
    SignIn(String),
}
