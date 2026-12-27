//! Signing in with ChatGPT, the way OpenAI has it for open-source apps: the browser asks
//! the user and comes back to a port of this computer with a code, which is exchanged for
//! tokens. There is no key and no secret of ours in it.
//! <https://developers.openai.com/siwc/token-sharing-open-source/sign-in>

use anyhow::{Context as _, bail, ensure};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::web::encode;

const ISSUER: &str = "https://auth.openai.com";
const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
pub const TOKEN_URL: &str = "https://auth.openai.com/api/accounts/oauth/token";
/// Says where [`Account::matches`] finds the keys and where a sign-in is ended.
pub const DISCOVERY_URL: &str = "https://auth.openai.com/.well-known/openid-configuration";
/// Where the user sees and limits what Lamhix takes of the plan.
pub const USAGE_URL: &str = "https://chatgpt.com/settings/usage";
const RESOURCE: &str = "https://api.openai.com/v1";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// Without it the plan can't be used, only the name is known.
const PLAN: &str = "chatgpt.tokens.use.direct";
/// Who asks, until the first sign-in gives this copy an id of its own.
const NEW_CLIENT: &str = "dynamic_agent_client";
pub const CALLBACK: &str = "/auth/callback";

/// A ChatGPT account, as it is kept in the system's store.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub email: String,
    pub subject: String,
    pub client_id: String,
    /// This computer, the same for every sign-in.
    pub host_id: String,
    pub refresh_token: String,
    /// Lasts an hour, so it isn't kept; the refresh token gets another.
    #[serde(skip)]
    pub access_token: String,
    /// When the access token ends, in seconds since 1970.
    #[serde(skip)]
    pub expires: u64,
}

// The tokens stay out of logs.
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Account").finish_non_exhaustive()
    }
}

impl Account {
    /// The account from what [`Self::to_text`] made of it.
    pub fn from_text(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn signed_in(&self) -> bool {
        !self.refresh_token.is_empty()
    }

    /// Whether the access token ends within five minutes.
    pub fn is_stale(&self, now: u64) -> bool {
        self.expires < now + 300
    }

    /// Without its tokens; what is left makes the next sign-in the same client again.
    pub fn signed_out(self) -> Self {
        Self {
            client_id: self.client_id,
            host_id: self.host_id,
            subject: self.subject,
            email: self.email,
            ..Self::default()
        }
    }
}

fn random<const N: usize>() -> anyhow::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|err| anyhow::anyhow!("no random numbers: {err}"))?;
    Ok(bytes)
}

/// A new id for this computer.
pub fn host_id() -> anyhow::Result<String> {
    let mut bytes = random::<16>()?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let part = |range: std::ops::Range<usize>| &hex[range];
    Ok(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        part(0..8),
        part(8..12),
        part(12..16),
        part(16..20),
        part(20..32)
    ))
}

/// One sign-in on its way.
pub struct Attempt {
    /// The account as it was: empty but for `host_id` the first time.
    before: Account,
    state: String,
    nonce: String,
    verifier: String,
    redirect: String,
}

impl Attempt {
    /// `port` is where this computer listens for the browser.
    pub fn new(before: Account, port: u16) -> anyhow::Result<Self> {
        let secret = || random::<32>().map(|bytes| URL_SAFE_NO_PAD.encode(bytes));
        Ok(Self {
            before,
            state: secret()?,
            nonce: secret()?,
            verifier: secret()?,
            redirect: format!("http://127.0.0.1:{port}{CALLBACK}"),
        })
    }

    /// The page to open in the browser.
    pub fn url(&self) -> String {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&self.verifier));
        let mut query = vec![
            ("response_type", "code"),
            ("redirect_uri", &self.redirect),
            ("scope", SCOPES),
            ("resource", RESOURCE),
            ("state", &self.state),
            ("nonce", &self.nonce),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
            ("ext_agent_host_id", &self.before.host_id),
        ];
        if self.before.client_id.is_empty() {
            query.extend([("client_id", NEW_CLIENT), ("agent_name_hint", "Lamhix")]);
        } else {
            query.push(("client_id", &self.before.client_id));
            if !self.before.email.is_empty() {
                query.push(("login_hint", &self.before.email));
            }
        }
        format!("{AUTHORIZE}?{}", form(&query))
    }

    /// Whether the browser came back from this very sign-in, also when it went wrong.
    pub fn is_ours(&self, target: &str) -> bool {
        parameter(target, "state").as_ref() == Some(&self.state)
    }

    /// Read what the browser came back with (`/auth/callback?code=…`): the id of this copy
    /// and the form that exchanges the code.
    pub fn callback(&self, target: &str) -> anyhow::Result<(String, String)> {
        ensure!(
            target.starts_with(CALLBACK),
            "not the page that was expected"
        );
        // Another page of the browser could have sent it.
        ensure!(self.is_ours(target), "not our sign-in");
        let get = |name: &str| parameter(target, name);
        match get("error").as_deref() {
            None => {}
            Some("access_denied") => bail!("You didn't allow it in the browser."),
            Some(error) => bail!("ChatGPT says: {error}"),
        }
        let code = get("code").context("ChatGPT sent no code")?;
        let given = get("client_id");
        let client = if self.before.client_id.is_empty() {
            given
                .filter(|id| id != NEW_CLIENT)
                .context("ChatGPT sent no id")?
        } else {
            let same = given.is_none_or(|id| id == self.before.client_id);
            ensure!(same, "ChatGPT answered for another copy");
            self.before.client_id.clone()
        };
        let form = form(&[
            ("grant_type", "authorization_code"),
            ("client_id", &client),
            ("code", &code),
            ("code_verifier", &self.verifier),
            ("redirect_uri", &self.redirect),
            ("resource", RESOURCE),
        ]);
        Ok((client, form))
    }

    /// The account, from the reply to the exchange. `keys` is what the `jwks_uri` of
    /// [`DISCOVERY_URL`] has.
    pub fn finish(
        &self,
        client: &str,
        reply: &str,
        keys: &str,
        now: u64,
    ) -> anyhow::Result<Account> {
        let tokens: Tokens = serde_json::from_str(reply).context("a reply we can't read")?;
        let id_token = tokens.id_token.as_deref().context("no name in the reply")?;
        let claims = verified(id_token, keys)?;
        ensure!(claims["iss"] == ISSUER, "signed by someone else");
        let audience = &claims["aud"];
        let ours = audience == client
            || audience
                .as_array()
                .is_some_and(|all| all.iter().any(|one| one == client));
        ensure!(ours, "meant for someone else");
        ensure!(
            claims["nonce"] == self.nonce.as_str(),
            "not of this sign-in"
        );
        ensure!(claims["exp"].as_u64() > Some(now), "too old");
        let subject = claims["sub"].as_str().context("no account in the reply")?;
        let scope = tokens.scope.as_deref().unwrap_or_default();
        ensure!(
            scope.split(' ').any(|one| one == PLAN),
            "Lamhix may not use your ChatGPT plan. Sign in again and allow it."
        );
        let account = Account {
            email: claims["email"].as_str().unwrap_or_default().into(),
            subject: subject.into(),
            client_id: client.into(),
            host_id: self.before.host_id.clone(),
            ..Account::default()
        };
        tokens.into_account(account, now)
    }
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    expires_in: Option<u64>,
    scope: Option<String>,
}

impl Tokens {
    fn into_account(self, mut account: Account, now: u64) -> anyhow::Result<Account> {
        account.access_token = self.access_token;
        // Each refresh token works once.
        if let Some(token) = self.refresh_token {
            account.refresh_token = token;
        }
        ensure!(account.signed_in(), "the sign-in would last only an hour");
        account.expires = now + self.expires_in.unwrap_or(3600);
        Ok(account)
    }
}

/// Where the keys are and where a sign-in is ended, from the page at [`DISCOVERY_URL`].
pub fn endpoints(page: &str) -> anyhow::Result<(String, String)> {
    let page: Value = serde_json::from_str(page).context("a page we can't read")?;
    let get = |name: &str| {
        let url = page[name]
            .as_str()
            .filter(|url| url.starts_with("https://auth.openai.com/"));
        url.map(String::from).with_context(|| format!("no {name}"))
    };
    Ok((get("jwks_uri")?, get("revocation_endpoint")?))
}

/// The form that asks for a new access token.
pub fn refresh_form(account: &Account) -> String {
    form(&[
        ("grant_type", "refresh_token"),
        ("client_id", &account.client_id),
        ("refresh_token", &account.refresh_token),
        ("resource", RESOURCE),
    ])
}

pub fn refreshed(account: Account, reply: &str, now: u64) -> anyhow::Result<Account> {
    let tokens: Tokens = serde_json::from_str(reply).context("a reply we can't read")?;
    tokens.into_account(account, now)
}

/// The form that ends the sign-in, for the `revocation_endpoint` of [`DISCOVERY_URL`].
pub fn revoke_form(account: &Account) -> String {
    form(&[
        ("token", &account.refresh_token),
        ("token_type_hint", "refresh_token"),
        ("client_id", &account.client_id),
    ])
}

/// Whether the refusal of a refresh means that only signing in again helps.
pub fn is_over(reply: &str) -> bool {
    let reply: Value = serde_json::from_str(reply).unwrap_or_default();
    let code = reply["error"].as_str().or(reply["error"]["code"].as_str());
    code.is_some_and(|code| {
        code == "invalid_grant" || code == "token_expired" || code.contains("refresh_token")
    })
}

/// The claims of a token, once its signature is right.
fn verified(token: &str, keys: &str) -> anyhow::Result<Value> {
    let (signed, signature) = token.rsplit_once('.').context("not a token")?;
    let (header, claims) = signed.split_once('.').context("not a token")?;
    let read = |part: &str| -> anyhow::Result<Value> {
        Ok(serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part)?)?)
    };
    let header = read(header)?;
    ensure!(header["alg"] == "RS256", "signed in a way we don't know");
    let keys: Value = serde_json::from_str(keys).context("no keys to check with")?;
    let key = keys["keys"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|key| key["kid"] == header["kid"])
        .context("signed with a key we don't know")?;
    let number = |name: &str| -> anyhow::Result<Vec<u8>> {
        Ok(URL_SAFE_NO_PAD.decode(key[name].as_str().context("a key we can't read")?)?)
    };
    ring::signature::RsaPublicKeyComponents {
        n: number("n")?,
        e: number("e")?,
    }
    .verify(
        &ring::signature::RSA_PKCS1_2048_8192_SHA256,
        signed.as_bytes(),
        &URL_SAFE_NO_PAD.decode(signature)?,
    )
    .map_err(|_| anyhow::anyhow!("the signature is wrong"))?;
    read(claims)
}

fn form(fields: &[(&str, &str)]) -> String {
    let fields: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect();
    fields.join("&")
}

/// One of the values after the "?" of an address.
fn parameter(target: &str, name: &str) -> Option<String> {
    let pairs = target.split_once('?')?.1.split('&');
    pairs
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| decode(value))
}

/// Undo [`encode`], and "+" for a space.
fn decode(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [byte, after @ ..] = rest {
        let digit = |at: usize| after.get(at).and_then(|byte| (*byte as char).to_digit(16));
        rest = after;
        match (byte, digit(0), digit(1)) {
            (b'%', Some(high), Some(low)) => {
                bytes.push((high * 16 + low) as u8);
                rest = &after[2..];
            }
            (b'+', ..) => bytes.push(b' '),
            _ => bytes.push(*byte),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Signed once with a key that is gone; its public part is in [`keys`].
    const TOKEN: &str = "eyJhbGciOiJSUzI1NiIsImtpZCI6Im9uZSJ9.eyJpc3MiOiJodHRwczovL2F1dGgub3BlbmFpLmNvbSIsImF1ZCI6WyJvYWlhcHBfMSJdLCJzdWIiOiJ1c2VyLTEiLCJlbWFpbCI6InNhbUBleGFtcGxlLmNvbSIsIm5vbmNlIjoiYSBub25jZSIsImV4cCI6NDAwMDAwMDAwMH0.fsUxTkIslMuNDhZp1oKS-hOTzw20P83db66AmI5myLD-g7c7EV7cqgrURpMiVx2WMYYmo6wX6Yw-elhoYXeIh7I1mGU4Gt9jr3zBwJ3-huVgn0g1c8HBEN683dZUHDMGBZXPwwcYsSq0vEjWOwrDFm3GdecGwRO0Tbier68VZASpfSEH9mhF1uBshEY1nxEcEL-Orz9nJrdKvpXU4gMK5Bw0jUAbirWyd_mUkNdWJF6AtQFUpi5QR3tXz2C16nML7yfYpPx_nf8UduKAnBqBxzwUMpSXbG6oqwRmezIvSYWlFAjoMO7mY7hZKkP5DFF2gc485FpABHVWuhpWAcWKrg";

    fn keys() -> String {
        let n = "m16ZHEVmqol1UlDJfrTzHjxYVcXToKd1ojCM6nfYwp_fnEtDb9qpyGJqt8j-78M7ESbA-dXi5TQeYIYaptW9QpynQ7XbrmjbwzST9xF9i5tTdk04b3UOvC3uyDLmb_oJzRPVg82TvcW53MLr6te2480gU14Afc9-e5VA6KstXpO4QzCpYianR4K8ujeuZgvXXsUhgx9u3T1mzfiLaZ8HFZZvwpd_zYbvfcREFQB_3yXbEhSaVoDvpdr9ejrMcbkylwyg74F9Ynu-X4WbRAOp_s_5H_r0dxstEF_wTcmQ3qimQ6cSttsO748ZEdaZWVLYY-5ERqi3jz-9cCGaYN0q0Q";
        format!(r#"{{"keys":[{{"kid":"other"}},{{"kid":"one","n":"{n}","e":"AQAB"}}]}}"#)
    }

    fn attempt(before: Account) -> Attempt {
        Attempt {
            state: "a state".into(),
            nonce: "a nonce".into(),
            ..Attempt::new(before, 4321).unwrap()
        }
    }

    fn new_account() -> Account {
        Account {
            host_id: "urn:uuid:1".into(),
            ..Account::default()
        }
    }

    fn reply(scope: &str) -> String {
        serde_json::json!({
            "access_token": "at", "refresh_token": "rt", "id_token": TOKEN,
            "expires_in": 3600, "scope": scope,
        })
        .to_string()
    }

    #[test]
    fn a_first_sign_in() {
        let attempt = attempt(new_account());
        let url = attempt.url();
        assert!(url.starts_with("https://auth.openai.com/api/accounts/authorize?"));
        for part in [
            "client_id=dynamic_agent_client",
            "agent_name_hint=Lamhix",
            "redirect_uri=http%3A%2F%2F127.0.0.1%3A4321%2Fauth%2Fcallback",
            "ext_agent_host_id=urn%3Auuid%3A1",
            "state=a%20state",
        ] {
            assert!(url.contains(part), "{part} in {url}");
        }
        let back = "/auth/callback?code=c%2F1&state=a+state&client_id=oaiapp_1";
        let (client, form) = attempt.callback(back).unwrap();
        assert_eq!(client, "oaiapp_1");
        assert!(form.contains("code=c%2F1&") && form.contains("client_id=oaiapp_1"));

        let account = attempt
            .finish(&client, &reply(SCOPES), &keys(), 1000)
            .unwrap();
        assert_eq!(account.email, "sam@example.com");
        assert_eq!(account.expires, 4600);
        assert!(account.signed_in() && !account.is_stale(1000) && account.is_stale(4400));
        assert_eq!(format!("{account:?}"), "Account { .. }");

        // Without the plan, or for another copy, nothing is kept.
        assert!(
            attempt
                .finish(&client, &reply("openid email"), &keys(), 1000)
                .is_err()
        );
        assert!(
            attempt
                .finish("oaiapp_2", &reply(SCOPES), &keys(), 1000)
                .is_err()
        );
        assert!(
            attempt
                .finish(&client, &reply(SCOPES), &keys(), 4_000_000_001)
                .is_err()
        );
    }

    #[test]
    fn signing_in_again_is_the_same_copy() {
        let before = Account {
            client_id: "oaiapp_1".into(),
            email: "sam@example.com".into(),
            refresh_token: "rt".into(),
            ..new_account()
        };
        let attempt = attempt(before.signed_out());
        let url = attempt.url();
        assert!(url.contains("client_id=oaiapp_1") && !url.contains("agent_name_hint"));
        assert!(url.contains("login_hint=sam%40example.com"));
        let (client, _) = attempt
            .callback("/auth/callback?code=c&state=a%20state")
            .unwrap();
        assert_eq!(client, "oaiapp_1");
        let other = "/auth/callback?code=c&state=a%20state&client_id=oaiapp_2";
        assert!(attempt.callback(other).is_err());
    }

    #[test]
    fn what_did_not_come_from_our_sign_in_is_turned_down() {
        let attempt = attempt(new_account());
        for target in [
            "/",
            "/auth/callback",
            "/auth/callback?code=c&client_id=x",
            "/auth/callback?code=c&state=other&client_id=x",
            "/auth/callback?code=c&state=a%20state",
            "/auth/callback?error=access_denied&state=a%20state",
        ] {
            assert!(attempt.callback(target).is_err(), "{target}");
        }
        // One letter of the claims changed.
        let mut forged = TOKEN.to_string();
        let at = forged.find('.').unwrap() + 5;
        let letter = if &forged[at..=at] == "A" { "B" } else { "A" };
        forged.replace_range(at..=at, letter);
        assert!(verified(TOKEN, &keys()).is_ok());
        assert!(verified(&forged, &keys()).is_err());
        assert!(verified(TOKEN, r#"{"keys":[]}"#).is_err());
    }

    #[test]
    fn a_refresh_takes_the_new_token() {
        let old = Account {
            client_id: "oaiapp_1".into(),
            refresh_token: "first".into(),
            ..new_account()
        };
        assert!(refresh_form(&old).contains("refresh_token=first"));
        let reply = r#"{"access_token":"new","refresh_token":"second","expires_in":60}"#;
        let new = refreshed(old, reply, 100).unwrap();
        assert_eq!((new.access_token.as_str(), new.expires), ("new", 160));
        assert_eq!(new.refresh_token, "second");
        // What is kept has no access token in it.
        let kept = Account::from_text(&new.to_text()).unwrap();
        assert_eq!(
            (kept.refresh_token.as_str(), kept.access_token.as_str()),
            ("second", "")
        );
        assert!(kept.is_stale(100));
        assert!(is_over(r#"{"error":"invalid_grant"}"#));
        assert!(is_over(r#"{"error":{"code":"refresh_token_reused"}}"#));
        assert!(!is_over("<html>busy</html>"));
    }

    #[test]
    fn only_the_issuer_says_where_to_go() {
        let page = |host: &str| {
            format!(r#"{{"jwks_uri":"{host}/jwks","revocation_endpoint":"{host}/revoke"}}"#)
        };
        let (keys, _) = endpoints(&page("https://auth.openai.com")).unwrap();
        assert_eq!(keys, "https://auth.openai.com/jwks");
        assert!(endpoints(&page("https://elsewhere.example")).is_err());
    }

    #[test]
    fn a_host_has_an_id_of_its_own() {
        let id = host_id().unwrap();
        assert_eq!((id.len(), id.matches('-').count()), (45, 4), "{id}");
        assert_ne!(id, host_id().unwrap());
    }

    #[test]
    fn undoes_percent_encoding() {
        assert_eq!(decode("a%20b+c%2F%C3%A9%"), "a b c/é%");
    }
}
