//! "Sign in with ChatGPT" for an app that runs on the user's computer.
//!
//! OpenAI's documented flow (developers.openai.com/siwc/token-sharing-open-source, read on
//! 2026-12-23): the system browser opens OpenAI's own page, the player signs in and allows the
//! use of their plan there, and the browser comes back to a listener on `127.0.0.1`. The app
//! never sees the password. The caller stores the [`Session`], encrypted.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{digest, rand::SecureRandom, signature};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{AiError, AiTransport};

/// Start of every address the browser is sent to.
pub const AUTHORIZE_URL: &str = "https://auth.openai.com/api/accounts/authorize";
/// Where the player sees and limits what the app uses.
pub const USAGE_URL: &str = "https://chatgpt.com/settings/usage";
const TOKEN_URL: &str = "https://auth.openai.com/api/accounts/oauth/token";
const REVOKE_URL: &str = "https://auth.openai.com/api/accounts/oauth/revoke";
const KEYS_URL: &str = "https://auth.openai.com/.well-known/jwks.json";
const ISSUER: &str = "https://auth.openai.com";
const RESOURCE: &str = "https://api.openai.com/v1";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// The permission without which the plan cannot be used.
const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
const APP_NAME: &str = "POE2 Manager";
/// `client_id` of a first sign-in; OpenAI then gives this computer its own.
const NEW_CLIENT: &str = "dynamic_agent_client";
const CALLBACK_PATH: &str = "/auth/callback";
const FORM: &str = "application/x-www-form-urlencoded";
/// The access token is renewed this long before it ends.
const MARGIN: u64 = 120;
/// Longest request line read from the browser.
const MAX_LINE: usize = 16 * 1024;
/// Whole time given to one connection: one that says nothing, or little, must not hold the
/// sign-in.
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(100);

/// A signed-in account. Contains secrets: encrypt it, never log it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Shown in the settings.
    pub email: String,
    subject: String,
    client_id: String,
    access_token: String,
    refresh_token: String,
    /// End of the access token, seconds since the Unix epoch.
    expires_at: u64,
}

/// Never shows a token.
impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Session(ChatGPT)")
    }
}

/// The first line a connection sends, if it is whole within `time`.
fn first_line(stream: &mut TcpStream, time: Duration) -> Option<String> {
    let deadline = Instant::now() + time;
    let mut read = Vec::new();
    let mut piece = [0_u8; 1024];
    loop {
        // `None` or zero: the time is over.
        let left = deadline.checked_duration_since(Instant::now())?;
        stream
            .set_read_timeout(Some(left.max(Duration::from_millis(1))))
            .ok()?;
        let count = stream.read(&mut piece).ok()?;
        read.extend_from_slice(&piece[..count]);
        if let Some(end) = read.iter().position(|byte| *byte == b'\n') {
            read.truncate(end);
            return String::from_utf8(read).ok();
        }
        if count == 0 || read.len() > MAX_LINE {
            return None;
        }
    }
}

fn sign_in_error(reason: impl Into<String>) -> AiError {
    AiError::SignIn(reason.into())
}

fn network(reason: String) -> AiError {
    AiError::Network {
        provider: "ChatGPT",
        reason,
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn random<const N: usize>() -> Result<[u8; N], AiError> {
    let mut bytes = [0; N];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| sign_in_error("no random numbers on this computer"))?;
    Ok(bytes)
}

/// A new identifier for this computer, to keep for every later sign-in. It is random: it says
/// nothing about the player.
///
/// # Errors
///
/// The system gives no random numbers.
pub fn new_host_id() -> Result<String, AiError> {
    let mut bytes: [u8; 16] = random()?;
    // Version 4, variant 1 (RFC 9562).
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

/// Percent-encodes everything but unreserved characters.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .filter(|_| bytes[i] == b'%')
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (hex, bytes[i]) {
            (Some(byte), _) => {
                out.push(byte);
                i += 2;
            }
            (None, b'+') => out.push(b' '),
            (None, byte) => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn form(fields: &[(&str, &str)]) -> String {
    let fields: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect();
    fields.join("&")
}

/// A sign-in waiting for the browser.
#[derive(Debug)]
pub struct SignIn {
    listener: TcpListener,
    redirect: String,
    state: String,
    nonce: String,
    verifier: String,
    /// Known when this computer already signed in with the account.
    client_id: Option<String>,
    url: String,
}

impl SignIn {
    /// Starts listening and prepares the address to open. `client_id`: the one of an earlier
    /// sign-in, if any.
    ///
    /// # Errors
    ///
    /// No local port or no random numbers.
    pub fn start(host_id: &str, client_id: Option<String>) -> Result<Self, AiError> {
        let failed = |error: std::io::Error| sign_in_error(format!("no local port: {error}"));
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        let redirect = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
        let state = URL_SAFE_NO_PAD.encode(random::<32>()?);
        let nonce = URL_SAFE_NO_PAD.encode(random::<32>()?);
        let verifier = URL_SAFE_NO_PAD.encode(random::<48>()?);
        let challenge =
            URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));
        let mut fields = vec![
            ("client_id", client_id.as_deref().unwrap_or(NEW_CLIENT)),
            ("ext_agent_host_id", host_id),
            ("response_type", "code"),
            ("redirect_uri", &redirect),
            ("scope", SCOPES),
            ("resource", RESOURCE),
            ("state", &state),
            ("nonce", &nonce),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
        ];
        if client_id.is_none() {
            fields.push(("agent_name_hint", APP_NAME));
        }
        let url = format!("{AUTHORIZE_URL}?{}", form(&fields));
        Ok(Self {
            listener,
            redirect,
            state,
            nonce,
            verifier,
            client_id,
            url,
        })
    }

    /// The address to open in the player's browser.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Waits for the browser to come back, then gets the session. `cancelled` is asked often.
    ///
    /// # Errors
    ///
    /// Refused, cancelled, too late, or an answer that does not check out.
    pub fn finish(
        self,
        transport: &impl AiTransport,
        timeout: Duration,
        cancelled: impl Fn() -> bool,
    ) -> Result<Session, AiError> {
        let deadline = Instant::now() + timeout;
        let query = loop {
            if cancelled() {
                return Err(sign_in_error("cancelled"));
            }
            if Instant::now() > deadline {
                return Err(sign_in_error("the browser did not come back in time"));
            }
            match self.listener.accept() {
                // Anything else than the callback (a favicon, another program) is ignored.
                Ok((stream, _)) => {
                    if let Some(query) = self.callback(stream) {
                        break query;
                    }
                }
                Err(_) => thread::sleep(POLL),
            }
        };
        self.exchange(transport, &query)
    }

    /// Reads one browser request; `Some(query)` when it is the callback of this sign-in.
    fn callback(&self, mut stream: TcpStream) -> Option<Vec<(String, String)>> {
        stream.set_nonblocking(false).ok()?;
        let line = first_line(&mut stream, READ_TIMEOUT)?;
        let query = line
            .strip_prefix("GET ")
            .and_then(|rest| rest.split(' ').next())
            .and_then(|target| target.strip_prefix(CALLBACK_PATH))
            .and_then(|rest| rest.strip_prefix('?'))
            .map(|query| {
                query
                    .split('&')
                    .filter_map(|pair| pair.split_once('='))
                    .map(|(name, value)| (name.to_owned(), decode(value)))
                    .collect::<Vec<_>>()
            })
            .filter(|query| field(query, "state") == Some(self.state.as_str()));
        let (status, text) = match &query {
            Some(_) => (
                "200 OK",
                "You can close this page and go back to POE2 Manager.",
            ),
            None => ("404 Not Found", "Nothing here."),
        };
        // The page is only a courtesy: a browser that left early changes nothing.
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
            text.len()
        );
        query
    }

    fn exchange(
        &self,
        transport: &impl AiTransport,
        query: &[(String, String)],
    ) -> Result<Session, AiError> {
        if let Some(error) = field(query, "error") {
            return Err(sign_in_error(match error {
                "access_denied" => "you did not allow it",
                _ => "OpenAI reported an error",
            }));
        }
        let code = field(query, "code").ok_or_else(|| sign_in_error("no code received"))?;
        let given = field(query, "client_id");
        let client_id = match (&self.client_id, given) {
            (Some(known), Some(given)) if known != given => {
                return Err(sign_in_error("another registration answered"));
            }
            (Some(known), _) => known.as_str(),
            (None, Some(given)) if given != NEW_CLIENT => given,
            (None, _) => return Err(sign_in_error("the registration is incomplete")),
        };
        let tokens = tokens(
            transport,
            &[
                ("grant_type", "authorization_code"),
                ("client_id", client_id),
                ("code", code),
                ("code_verifier", &self.verifier),
                ("redirect_uri", &self.redirect),
                ("resource", RESOURCE),
            ],
        )?;
        let id_token = tokens["id_token"].as_str().unwrap_or("");
        let keys = transport.get(KEYS_URL, &[]).map_err(network)?;
        let keys = serde_json::from_str(&keys.body).unwrap_or_default();
        let claims = verified_claims(id_token, &keys, client_id, &self.nonce)?;
        let granted = tokens["scope"].as_str().unwrap_or("");
        if !granted.split(' ').any(|scope| scope == PLAN_SCOPE) {
            return Err(sign_in_error(
                "the use of your ChatGPT plan was not allowed. Sign in again and allow it, or use an API key",
            ));
        }
        let text = |value: &Value| value.as_str().unwrap_or("").to_owned();
        session_from(
            &tokens,
            text(&claims["email"]),
            text(&claims["sub"]),
            client_id.to_owned(),
        )
    }
}

fn field<'a>(query: &'a [(String, String)], name: &str) -> Option<&'a str> {
    query
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// Asks the token endpoint. A refusal means that the player has to sign in again.
fn tokens(transport: &impl AiTransport, fields: &[(&str, &str)]) -> Result<Value, AiError> {
    let reply = transport
        .post(TOKEN_URL, &[], FORM, &form(fields))
        .map_err(network)?;
    match reply.status {
        200 => serde_json::from_str(&reply.body)
            .map_err(|_| sign_in_error("OpenAI's answer cannot be read")),
        500.. => Err(AiError::Busy("ChatGPT")),
        _ => Err(AiError::Refused("ChatGPT")),
    }
}

fn session_from(
    tokens: &Value,
    email: String,
    subject: String,
    client_id: String,
) -> Result<Session, AiError> {
    let secret = |name: &str| {
        tokens[name]
            .as_str()
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| sign_in_error("OpenAI's answer is incomplete"))
    };
    Ok(Session {
        email,
        subject,
        client_id,
        access_token: secret("access_token")?,
        refresh_token: secret("refresh_token")?,
        expires_at: now() + tokens["expires_in"].as_u64().unwrap_or(0),
    })
}

/// Checks the signature and the content of an ID token (`OpenID` Connect Core, 3.1.3.7).
fn verified_claims(
    token: &str,
    keys: &Value,
    client_id: &str,
    nonce: &str,
) -> Result<Value, AiError> {
    let claims = signed_claims(token, keys)?;
    if claims_match(&claims, client_id, nonce) {
        Ok(claims)
    } else {
        Err(invalid())
    }
}

fn invalid() -> AiError {
    sign_in_error("OpenAI's identity proof does not check out")
}

/// The content of a token signed by one of `keys`.
fn signed_claims(token: &str, keys: &Value) -> Result<Value, AiError> {
    let json = |part: &str| -> Option<Value> {
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).ok()?).ok()
    };
    let (signed, signature) = token.rsplit_once('.').ok_or_else(invalid)?;
    let (header, payload) = signed.split_once('.').ok_or_else(invalid)?;
    let header = json(header).ok_or_else(invalid)?;
    let claims = json(payload).ok_or_else(invalid)?;
    let key = keys["keys"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|key| key["kid"] == header["kid"] && key["kty"] == "RSA")
        .filter(|_| header["alg"] == "RS256")
        .ok_or_else(invalid)?;
    let number = |name: &str| {
        key[name]
            .as_str()
            .and_then(|text| URL_SAFE_NO_PAD.decode(text).ok())
            .ok_or_else(invalid)
    };
    signature::RsaPublicKeyComponents {
        n: number("n")?,
        e: number("e")?,
    }
    .verify(
        &signature::RSA_PKCS1_2048_8192_SHA256,
        signed.as_bytes(),
        &URL_SAFE_NO_PAD.decode(signature).map_err(|_| invalid())?,
    )
    .map_err(|_| invalid())?;
    Ok(claims)
}

fn claims_match(claims: &Value, client_id: &str, nonce: &str) -> bool {
    let audience = &claims["aud"];
    let for_us = audience == client_id
        || audience
            .as_array()
            .is_some_and(|list| list.len() == 1 && list[0] == client_id);
    claims["iss"] == ISSUER
        && for_us
        && claims["nonce"] == nonce
        && claims["exp"].as_u64().is_some_and(|end| end > now())
        && claims["sub"].as_str().is_some_and(|sub| !sub.is_empty())
}

impl Session {
    /// `client_id` to give [`SignIn::start`] for the same account.
    #[must_use]
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// The token to ask a question with. Renew first when [`Session::must_renew`].
    #[must_use]
    pub fn access_token(&self) -> &str {
        &self.access_token
    }

    /// Whether the access token ends too soon to be used.
    #[must_use]
    pub fn must_renew(&self) -> bool {
        now() + MARGIN >= self.expires_at
    }

    /// Gets new tokens. The old ones stop working: save the result before using it.
    ///
    /// # Errors
    ///
    /// [`AiError::Refused`]: the player has to sign in again.
    pub fn renew(&self, transport: &impl AiTransport) -> Result<Self, AiError> {
        let tokens = tokens(
            transport,
            &[
                ("grant_type", "refresh_token"),
                ("client_id", &self.client_id),
                ("refresh_token", &self.refresh_token),
                ("resource", RESOURCE),
            ],
        )?;
        session_from(
            &tokens,
            self.email.clone(),
            self.subject.clone(),
            self.client_id.clone(),
        )
    }

    /// Tells OpenAI to forget the session. Returns whether OpenAI confirmed.
    pub fn revoke(&self, transport: &impl AiTransport) -> bool {
        let fields = form(&[
            ("token", &self.refresh_token),
            ("token_type_hint", "refresh_token"),
            ("client_id", &self.client_id),
        ]);
        transport
            .post(REVOKE_URL, &[], FORM, &fields)
            .is_ok_and(|reply| reply.status == 200)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::AiReply;

    struct Fake(RefCell<Vec<String>>, u16, String);

    impl AiTransport for Fake {
        fn post(
            &self,
            url: &str,
            _: &[(&str, &str)],
            _: &str,
            body: &str,
        ) -> Result<AiReply, String> {
            self.0.borrow_mut().push(format!("{url} {body}"));
            Ok(AiReply {
                status: self.1,
                body: self.2.clone(),
            })
        }

        fn get(&self, _: &str, _: &[(&str, &str)]) -> Result<AiReply, String> {
            Ok(AiReply {
                status: 200,
                body: "{\"keys\":[]}".to_owned(),
            })
        }
    }

    fn fake(status: u16, body: &str) -> Fake {
        Fake(RefCell::default(), status, body.to_owned())
    }

    fn session() -> Session {
        Session {
            email: "a@b.c".to_owned(),
            subject: "s".to_owned(),
            client_id: "oaiapp_1".to_owned(),
            access_token: "old-secret".to_owned(),
            refresh_token: "refresh-secret".to_owned(),
            expires_at: 0,
        }
    }

    /// Plays the browser: opens the callback of `sign_in` with `query`.
    fn browser(sign_in: &SignIn, query: &str) -> thread::JoinHandle<String> {
        let address = sign_in.listener.local_addr().expect("address");
        let request = format!("GET {CALLBACK_PATH}?{query} HTTP/1.1\r\n\r\n");
        thread::spawn(move || {
            let mut stream = TcpStream::connect(address).expect("connect");
            stream.write_all(request.as_bytes()).expect("send");
            let mut page = String::new();
            // Windows can reset a connection whose request was not read to the end.
            let _ = stream.read_to_string(&mut page);
            page
        })
    }

    #[test]
    fn the_first_sign_in_registers_this_computer() {
        let host = new_host_id().expect("id");
        assert_eq!(host.len(), "urn:uuid:".len() + 36);
        assert_ne!(host, new_host_id().expect("id"));

        let first = SignIn::start(&host, None).expect("start");
        assert!(first.url().starts_with(AUTHORIZE_URL));
        assert!(first.url().contains("client_id=dynamic_agent_client"));
        assert!(first.url().contains("agent_name_hint=POE2%20Manager"));
        assert!(!first.url().contains(&first.verifier), "stays here");

        let again = SignIn::start(&host, Some("oaiapp_1".to_owned())).expect("start");
        assert!(again.url().contains("client_id=oaiapp_1"));
        assert!(!again.url().contains("agent_name_hint"));
    }

    #[test]
    fn a_refusal_in_the_browser_stops_there() {
        let sign_in = SignIn::start("host", None).expect("start");
        let query = format!("error=access_denied&state={}", sign_in.state);
        let page = browser(&sign_in, &query);
        let transport = fake(200, "{}");

        let error = sign_in.finish(&transport, Duration::from_secs(10), || false);

        assert_eq!(error, Err(sign_in_error("you did not allow it")));
        assert!(transport.0.borrow().is_empty(), "nothing exchanged");
        page.join().expect("browser");
    }

    #[test]
    fn an_answer_with_another_state_is_ignored() {
        let sign_in = SignIn::start("host", None).expect("start");
        let page = browser(&sign_in, "code=stolen&client_id=x&state=other");

        let error = sign_in.finish(&fake(200, "{}"), Duration::from_millis(600), || false);

        assert_eq!(
            error,
            Err(sign_in_error("the browser did not come back in time"))
        );
        page.join().expect("browser");
    }

    #[test]
    fn an_unproven_identity_is_refused() {
        let sign_in = SignIn::start("host", None).expect("start");
        let query = format!("code=c%2F1&client_id=oaiapp_1&state={}", sign_in.state);
        let page = browser(&sign_in, &query);
        let transport = fake(
            200,
            r#"{"access_token":"a","refresh_token":"r","id_token":"e30.e30.AAAA","scope":"chatgpt.tokens.use.direct"}"#,
        );

        let error = sign_in.finish(&transport, Duration::from_secs(10), || false);

        assert!(matches!(error, Err(AiError::SignIn(_))), "{error:?}");
        let sent = transport.0.borrow();
        assert!(sent[0].contains("code=c%2F1&code_verifier="), "{}", sent[0]);
        page.join().expect("browser");
    }

    #[test]
    fn it_can_be_cancelled() {
        let sign_in = SignIn::start("host", None).expect("start");
        let error = sign_in.finish(&fake(200, "{}"), Duration::from_secs(60), || true);
        assert_eq!(error, Err(sign_in_error("cancelled")));
    }

    /// Signed example of RFC 7515, appendix A.2.
    #[test]
    fn a_signature_is_checked() {
        const KEY: &str = "ofgWCuLjybRlzo0tZWJjNiuSfb4p4fAkd_wWJcyQoTbji9k0l8W26mPddxHmfHQp-Vaw-4qPCJrcS2mJPMEzP1Pt0Bm4d4QlL-yRT-SFd2lZS-pCgNMsD1W_YpRPEwOWvG6b32690r2jZ47soMZo9wGzjb_7OMg0LOL-bSf63kpaSHSXndS5z5rexMdbBYUsLA9e-KXBdQOS-UTo7WTBEMa2R2CapHg665xsmtdVMTBQY4uDZlxvb3qCo5ZwKh9kG4LT6_I5IhlJH7aGhyxXFvUK-DWNmoudF8NAco9_h9iaGNj8q2ethFkMLs91kzk2PAcDTW9gb54h4FRWyuXpoQ";
        const TOKEN: &str = "eyJhbGciOiJSUzI1NiJ9.eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ.cC4hiUPoj9Eetdgtv3hF80EGrhuB__dzERat0XF9g2VtQgr9PJbu3XOiZj5RZmh7AAuHIm4Bh-0Qc_lF5YKt_O8W2Fp5jujGbds9uJdbF9CUAr7t1dnZcAcQjbKBYNX4BAynRFdiuB--f_nZLgrnbyTyWzO75vRK5h6xBArLIARNPvkSjtQBMHlb1L07Qe7K0GarZRmB_eSN9383LcOLn6_dO--xi12jzDwusC-eOkHWEsqtFZESc6BfI7noOPqvhJ1phCnvWh6IeYI2w9QOYEUipUTI8np6LbgGY9Fs98rqVt5AXLIhWkWywlVmtVrBp0igcN_IoypGlUPQGe77Rw";
        let keys = serde_json::json!({"keys": [{"kty": "RSA", "n": KEY, "e": "AQAB"}]});

        assert_eq!(signed_claims(TOKEN, &keys).expect("valid")["iss"], "joe");

        let forged = TOKEN.replacen("eyJpc3MiOiJqb2Ui", "eyJpc3MiOiJqb2Uj", 1);
        assert_ne!(forged, TOKEN);
        assert!(signed_claims(&forged, &keys).is_err());
        assert!(signed_claims(TOKEN, &serde_json::json!({"keys": []})).is_err());
    }

    #[test]
    fn every_claim_counts() {
        let good = serde_json::json!({
            "iss": ISSUER, "aud": "me", "nonce": "n", "exp": now() + 60, "sub": "s"
        });
        assert!(claims_match(&good, "me", "n"));
        for (name, value) in [
            ("iss", Value::from("https://evil.example")),
            ("aud", Value::from("someone else")),
            ("nonce", Value::from("old")),
            ("exp", Value::from(1)),
            ("sub", Value::from("")),
        ] {
            let mut bad = good.clone();
            bad[name] = value;
            assert!(!claims_match(&bad, "me", "n"), "{name}");
        }
    }

    #[test]
    fn renewing_replaces_both_tokens() {
        let transport = fake(
            200,
            r#"{"access_token":"new","refresh_token":"new-refresh","expires_in":3600}"#,
        );
        assert!(session().must_renew());

        let renewed = session().renew(&transport).expect("renewed");

        assert_eq!(renewed.access_token(), "new");
        assert_eq!(renewed.refresh_token, "new-refresh");
        assert!(!renewed.must_renew());
        assert_eq!(
            session().renew(&fake(400, "{}")),
            Err(AiError::Refused("ChatGPT"))
        );
        assert!(!format!("{:?}", session()).contains("secret"));
    }

    #[test]
    fn a_connection_that_says_little_does_not_hold_the_sign_in() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("port");
        let address = listener.local_addr().expect("address");
        let talker = thread::spawn(move || {
            let mut stream = TcpStream::connect(address).expect("connected");
            while stream.write_all(b"G").is_ok() {
                thread::sleep(Duration::from_millis(50));
            }
        });
        let (mut stream, _) = listener.accept().expect("accepted");
        let started = Instant::now();
        assert_eq!(first_line(&mut stream, Duration::from_millis(300)), None);
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(stream);
        talker.join().expect("ended");
    }
}
