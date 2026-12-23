//! Injectable HTTP transport: tests never touch the network.

use std::time::Duration;

/// A model can think for a while before its first word.
const TIMEOUT: Duration = Duration::from_secs(240);
/// Largest answer read. A streamed answer repeats its text several times.
const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// Says what the program is, nothing about the player.
const USER_AGENT: &str = "poe2-manager/0.1";

/// Status and body of an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiReply {
    /// HTTP status code.
    pub status: u16,
    /// Response body.
    pub body: String,
}

/// Sends requests. An HTTP error status is returned in the reply; `Err` is a network failure.
/// Header values carry credentials: an implementation must never log or quote them.
pub trait AiTransport {
    /// `POST` of `body`, whose type is `content_type`.
    ///
    /// # Errors
    ///
    /// The network failed; the text never contains a header value.
    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        content_type: &str,
        body: &str,
    ) -> Result<AiReply, String>;

    /// `GET`.
    ///
    /// # Errors
    ///
    /// Same as [`AiTransport::post`].
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<AiReply, String>;
}

/// The real transport (system TLS). It follows no redirect: a credential only goes to the
/// address written in this crate.
#[derive(Debug)]
pub struct UreqAiTransport {
    agent: ureq::Agent,
}

impl Default for UreqAiTransport {
    fn default() -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .user_agent(USER_AGENT)
            .timeout_global(Some(TIMEOUT))
            .max_redirects(0)
            .http_status_as_error(false)
            .tls_config(tls)
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
        }
    }
}

fn read(
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<AiReply, String> {
    let mut response = response.map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_BYTES)
        .read_to_string()
        .map_err(|error| error.to_string())?;
    Ok(AiReply { status, body })
}

impl AiTransport for UreqAiTransport {
    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        content_type: &str,
        body: &str,
    ) -> Result<AiReply, String> {
        let mut request = self.agent.post(url).header("Content-Type", content_type);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        read(request.send(body))
    }

    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<AiReply, String> {
        let mut request = self.agent.get(url);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        read(request.call())
    }
}
