//! Native credential check. No URL, method, headers, body, or stored credential can
//! be supplied by a caller. The broker owns the pending handle and must show the
//! destination and chosen operation, then consume it only on fresh user approval.
use super::{load, registered, store_key, Provider, REGISTRY};
use std::time::{Duration, Instant};
use ureq::http::{header, HeaderValue, Request, StatusCode};

const LIFETIME: Duration = Duration::from_secs(120);
const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_KEY_BYTES: usize = 4096;

// Fixed integrations, not a general-purpose bearer transport. Match the saved
// registration byte-for-byte; never construct the destination from editable data.
const TARGETS: &[(&str, &str)] = &[
    ("OpenAI", "https://api.openai.com/v1/models"),
    ("OpenRouter", "https://openrouter.ai/api/v1/models"),
    ("Gemini", "https://generativelanguage.googleapis.com/v1beta/openai/models"),
    ("xAI", "https://api.x.ai/v1/models"),
];

/// Only these status codes can leave the connector. Verified means the endpoint
/// accepted the request, not a guarantee of account identity, quota or paid access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckStatus {
    Verified,
    Saved,
    Rejected,
    Expired,
    Changed,
    Unavailable,
    SaveFailed,
}

/// No Clone, serde, Debug, raw key, or user-provided URL. Bound to one registration.
pub(crate) struct ProviderCheck {
    id: &'static str,
    endpoint: &'static str,
    model: String,
    version: u64,
    issued: Instant,
}

pub(crate) fn prepare_check(provider_id: &str) -> Option<ProviderCheck> {
    let state = REGISTRY.lock().ok()?;
    ProviderCheck::bind(&load(), provider_id, state.version)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Test,
    TestAndSave,
    Save,
}

impl ProviderCheck {
    fn bind(list: &[Provider], provider_id: &str, version: u64) -> Option<Self> {
        let &(id, endpoint) = TARGETS.iter().find(|(id, _)| *id == provider_id)?;
        let p = registered(list, id)?;
        if p.base_url != endpoint.strip_suffix("/models")? || p.model.trim().is_empty() {
            return None;
        }
        Some(Self { id, endpoint, model: p.model, version, issued: Instant::now() })
    }

    pub(crate) fn provider_id(&self) -> &'static str {
        self.id
    }

    pub(crate) fn endpoint(&self) -> &'static str {
        self.endpoint
    }

    pub(crate) fn method(&self) -> &'static str {
        "GET"
    }

    pub(crate) fn version(&self) -> u64 {
        self.version
    }

    /// Blocking: call on a worker, not on the UI thread. The native broker provides
    /// the newly entered secret; this connector never retrieves a saved credential.
    pub(crate) fn execute(self, secret: &str, save: bool, live: impl Fn() -> bool) -> CheckStatus {
        let operation = if save { Operation::TestAndSave } else { Operation::Test };
        self.perform(secret, operation, live, Self::guard, send)
    }

    /// Separately confirmed save. No network operation or background model refresh.
    pub(crate) fn save_only(self, secret: &str, live: impl Fn() -> bool) -> CheckStatus {
        self.perform(secret, Operation::Save, live, Self::guard, send)
    }

    fn current(&self, list: &[Provider], version: u64) -> Result<Provider, CheckStatus> {
        if self.issued.elapsed() >= LIFETIME {
            return Err(CheckStatus::Expired);
        }
        let p = registered(list, self.id).ok_or(CheckStatus::Changed)?;
        if self.version != version || Some(p.base_url.as_str()) != self.endpoint.strip_suffix("/models") || p.model != self.model {
            return Err(CheckStatus::Changed);
        }
        Ok(p)
    }

    // Keep the validated registration locked through a potential write. Drop
    // this one-shot writer uncalled for preflight; never lock across transport.
    fn guard(&self) -> Result<impl FnOnce(&str) -> Result<(), CheckStatus> + 'static, CheckStatus> {
        let mut state = REGISTRY.lock().map_err(|_| CheckStatus::Unavailable)?;
        let p = self.current(&load(), state.version)?;
        Ok(move |secret: &str| {
            if !store_key(&p, secret) {
                return Err(CheckStatus::SaveFailed);
            }
            state.lists.remove(&p.name);
            state.version += 1;
            Ok(())
        })
    }

    // Inject only the I/O boundary for deterministic tests. There is no public
    // transport override or alternate production path for localhost and tests.
    fn perform<W>(
        self,
        secret: &str,
        operation: Operation,
        live: impl Fn() -> bool,
        mut guard: impl FnMut(&Self) -> Result<W, CheckStatus>,
        transport: impl FnOnce(Request<()>) -> Option<StatusCode>,
    ) -> CheckStatus
    where
        W: FnOnce(&str) -> Result<(), CheckStatus>,
    {
        if !valid_secret(secret) {
            return CheckStatus::Rejected;
        }
        if operation != Operation::Save {
            if let Err(status) = guard(&self) {
                return status;
            }
            let Some(request) = self.request(secret) else { return CheckStatus::Rejected };
            if !live() {
                return CheckStatus::Unavailable;
            }
            match transport(request) {
                Some(code) if code.is_success() => {}
                Some(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) => return CheckStatus::Rejected,
                _ => return CheckStatus::Unavailable,
            }
        }
        let write = match guard(&self) {
            Ok(write) => write,
            Err(status) => return status,
        };
        // Either network I/O or acquiring the registry can outlive the broker
        // session. A late 2xx is not consent to save or report success.
        if !live() {
            return CheckStatus::Unavailable;
        }
        if operation == Operation::Test {
            return CheckStatus::Verified;
        }
        match write(secret) {
            Ok(()) => CheckStatus::Saved,
            Err(status) => status,
        }
    }

    fn request(&self, secret: &str) -> Option<Request<()>> {
        let mut bytes = [b"Bearer ".as_slice(), secret.as_bytes()].concat();
        let value = HeaderValue::from_bytes(&bytes);
        bytes.fill(0);
        std::hint::black_box(&bytes);
        let mut value = value.ok()?;
        value.set_sensitive(true);
        Request::get(self.endpoint).header(header::AUTHORIZATION, value).body(()).ok()
    }
}

fn valid_secret(secret: &str) -> bool {
    !secret.is_empty() && secret.len() <= MAX_KEY_BYTES && secret.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
}

fn client() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .proxy(None)
        .http_status_as_error(false)
        .max_redirects(0)
        .max_response_header_size(32 * 1024)
        .timeout_global(Some(TIMEOUT))
        .build()
        .into()
}

fn send(request: Request<()>) -> Option<StatusCode> {
    // Never read response bytes, location, error details, or echoed values.
    client().run(request).ok().map(|response| response.status())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn fixture() -> Provider {
        Provider { name: "OpenAI".into(), base_url: "https://api.openai.com/v1".into(), model: "fixture-model".into() }
    }

    fn no_write(_: &str) -> Result<(), CheckStatus> {
        panic!("unexpected keychain write")
    }

    fn pending() -> ProviderCheck {
        ProviderCheck::bind(&[fixture()], "OpenAI", 7).unwrap()
    }

    #[test]
    fn only_fixed_registered_id_and_exact_address_bind() {
        assert!(ProviderCheck::bind(&[], "OpenAI", 1).is_none());
        assert!(ProviderCheck::bind(&[fixture(), fixture()], "OpenAI", 1).is_none());
        for id in ["openai", "OpenAI ", "Other", "https://api.openai.com/v1", "OpenRouter"] {
            assert!(ProviderCheck::bind(&[fixture()], id, 1).is_none());
        }
        for base in [
            "http://api.openai.com/v1",
            "https://api.openai.com:443/v1",
            "https://api.openai.com./v1",
            "https://api.openai.com.evil.invalid/v1",
            "https://api.openai.com@evil.invalid/v1",
            "https://api.openai.com/v1/",
            "https://api.openai.com/v1?x",
            "https://api.openai.com/v1#x",
            "https://api.openai.com/v1/../other",
            "https://api.openai.com/%76%31",
            "https://api.openai.com/v1%2fother",
            "https://127.0.0.1/v1",
        ] {
            let p = Provider { base_url: base.into(), ..fixture() };
            assert!(ProviderCheck::bind(&[p], "OpenAI", 1).is_none());
        }
        for &(id, endpoint) in TARGETS {
            let p = Provider { name: id.into(), base_url: endpoint.strip_suffix("/models").unwrap().into(), ..fixture() };
            let check = ProviderCheck::bind(&[p], id, 4).unwrap();
            assert_eq!((check.provider_id(), check.method(), check.endpoint(), check.version()), (id, "GET", endpoint, 4));
        }
    }

    #[test]
    fn use_once_only_gets_the_fixed_resource_and_does_not_save() {
        let client = client();
        assert!(client.config().https_only());
        assert!(client.config().proxy().is_none());
        assert_eq!(client.config().max_redirects(), 0);
        assert_eq!(client.config().timeouts().global, Some(TIMEOUT));
        assert_eq!(client.config().max_response_header_size(), 32 * 1024);
        let requests = Cell::new(0);
        let status = pending().perform(
            "dummy-token",
            Operation::Test,
            || true,
            |_| Ok(no_write),
            |request| {
                requests.set(requests.get() + 1);
                assert_eq!(request.method(), "GET");
                assert_eq!(request.uri(), "https://api.openai.com/v1/models");
                assert_eq!(request.headers().len(), 1);
                let header = &request.headers()[header::AUTHORIZATION];
                assert!(header.is_sensitive());
                assert_eq!(header.as_bytes(), b"Bearer dummy-token");
                assert!(!format!("{request:?}").contains("dummy-token"));
                Some(StatusCode::OK)
            },
        );
        assert_eq!(requests.get(), 1);
        assert_eq!(status, CheckStatus::Verified);
    }

    #[test]
    fn expiry_changes_and_invalid_input_fail_before_io() {
        let mut expired = pending();
        expired.issued -= LIFETIME;
        assert!(matches!(expired.current(&[fixture()], 7), Err(CheckStatus::Expired)));
        let check = pending();
        assert!(matches!(check.current(&[fixture()], 8), Err(CheckStatus::Changed)));
        for p in [Provider { model: "other".into(), ..fixture() }, Provider { base_url: "https://other.invalid".into(), ..fixture() }] {
            assert!(matches!(check.current(&[p], 7), Err(CheckStatus::Changed)));
        }
        let result = check.perform(
            "dummy",
            Operation::TestAndSave,
            || true,
            |_| Err::<fn(&str) -> _, _>(CheckStatus::Changed),
            |_| panic!("stale request"),
        );
        assert_eq!(result, CheckStatus::Changed);
        for bad in ["", " ", "token\n", "key\r\nInjected: x", "a b", "a\0b", "ø", &"x".repeat(MAX_KEY_BYTES + 1)] {
            let result = pending().perform(bad, Operation::TestAndSave, || true, |_| Ok(no_write), |_| panic!("bad key sent"));
            assert_eq!(result, CheckStatus::Rejected);
        }
    }

    #[test]
    fn redirects_errors_and_network_failures_never_save() {
        for code in [None, Some(301), Some(302), Some(303), Some(307), Some(308), Some(401), Some(403), Some(429), Some(500)] {
            let result = pending().perform(
                "dummy",
                Operation::TestAndSave,
                || true,
                |_| Ok(no_write),
                |_| code.map(|n| StatusCode::from_u16(n).unwrap()),
            );
            let expected = if matches!(code, Some(401 | 403)) { CheckStatus::Rejected } else { CheckStatus::Unavailable };
            assert_eq!(result, expected);
        }
    }

    #[test]
    fn revoked_broker_never_sends_or_saves_even_after_late_success() {
        for operation in [Operation::Test, Operation::TestAndSave, Operation::Save] {
            // Revoked while waiting for the provider registry (including Save only).
            let live = Cell::new(true);
            let result = pending().perform(
                "dummy",
                operation,
                || live.get(),
                |_| {
                    live.set(false);
                    Ok(no_write)
                },
                |_| panic!("revoked request was sent"),
            );
            assert_eq!(result, CheckStatus::Unavailable);
        }
        for operation in [Operation::Test, Operation::TestAndSave] {
            let live = Cell::new(true);
            let result = pending().perform(
                "dummy",
                operation,
                || live.get(),
                |_| Ok(no_write),
                |_| {
                    assert!(live.replace(false));
                    Some(StatusCode::OK)
                },
            );
            assert!(!live.get(), "the synthetic request must have run");
            assert_eq!(result, CheckStatus::Unavailable);
        }
    }

    #[test]
    fn rechecks_after_io_and_only_explicit_save_can_persist() {
        let stale = Cell::new(false);
        let result = pending().perform(
            "dummy",
            Operation::TestAndSave,
            || true,
            |_| if stale.get() { Err(CheckStatus::Changed) } else { Ok(no_write) },
            |_| {
                stale.set(true);
                Some(StatusCode::OK)
            },
        );
        assert_eq!(result, CheckStatus::Changed);
        let saves = Cell::new(0);
        let status = pending().perform(
            "dummy",
            Operation::TestAndSave,
            || true,
            |_| Ok(|value: &str| {
                assert_eq!(value, "dummy");
                saves.set(saves.get() + 1);
                Ok(())
            }),
            |_| Some(StatusCode::OK),
        );
        assert_eq!((status, saves.get()), (CheckStatus::Saved, 1));
        let status = pending().perform(
            "dummy",
            Operation::Save,
            || true,
            |_| Ok(|value: &str| {
                assert_eq!(value, "dummy");
                Err(CheckStatus::SaveFailed)
            }),
            |_| panic!("save only must not send"),
        );
        assert_eq!(status, CheckStatus::SaveFailed);
    }
}
