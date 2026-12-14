//! Sesiones exclusivamente sintéticas. No se aceptan credenciales ni JWT externos.
use super::{super::WebCheck, check};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use ring::hmac;

const HEADER: &str = r#"{"alg":"HS256","typ":"JWT"}"#;
const TTL: u64 = 60;
const MAX_FAILURES: u8 = 3;

fn fixture_key() -> hmac::Key {
    // Material público de prueba, sin uso fuera de esta simulación.
    hmac::Key::new(hmac::HMAC_SHA256, &[0x42; 32])
}

fn issue(header: &str, payload: &str) -> String {
    let input = format!("{}.{}", B64.encode(header), B64.encode(payload));
    let signature = hmac::sign(&fixture_key(), input.as_bytes());
    format!("{input}.{}", B64.encode(signature))
}

struct Grant {
    user: u8,
    issued: u64,
    expires: u64,
    id: u64,
}

impl Grant {
    fn claims(&self) -> String {
        format!(
            r#"{{"iss":"laboratorio","aud":"matriz","sub":"{}","iat":{},"exp":{},"jti":"{}"}}"#,
            self.user, self.issued, self.expires, self.id
        )
    }

    fn verify(&self, jwt: &str, now: u64) -> Option<u8> {
        if now < self.issued || now >= self.expires {
            return None;
        }
        let (input, signature) = jwt.rsplit_once('.')?;
        let (header, payload) = input.split_once('.')?;
        let signature = B64.decode(signature).ok()?;
        hmac::verify(&fixture_key(), input.as_bytes(), &signature).ok()?;
        // Solo admitimos la representación exacta emitida para esta concesión.
        if header != B64.encode(HEADER) || payload != B64.encode(self.claims()) {
            return None;
        }
        Some(self.user)
    }
}

#[derive(Default)]
pub(super) struct Session {
    now: u64,
    generation: u64,
    grant: Option<Grant>,
    jwt: String,
}

impl Session {
    pub(super) fn login(&mut self, user: u8) -> bool {
        self.logout();
        let (Some(id), Some(expires)) = (self.generation.checked_add(1), self.now.checked_add(TTL))
        else {
            return false;
        };
        self.generation = id;
        let grant = Grant {
            user,
            issued: self.now,
            expires,
            id,
        };
        self.jwt = issue(HEADER, &grant.claims());
        self.grant = Some(grant);
        self.principal() == Some(user)
    }

    pub(super) fn principal(&self) -> Option<u8> {
        self.grant.as_ref()?.verify(&self.jwt, self.now)
    }

    fn revoke(&mut self) {
        self.grant = None;
    }

    fn logout(&mut self) {
        self.revoke();
        self.jwt.clear();
    }
}

#[derive(Clone, Copy)]
struct Cookie {
    secure: bool,
    http_only: bool,
    same_site_strict: bool,
}

impl Cookie {
    fn accepted(self) -> bool {
        self.secure && self.http_only && self.same_site_strict
    }
}

fn password_policy(length: usize, common: bool) -> bool {
    length >= 15 && !common
}

struct MockMfa {
    approved_for: Option<u8>,
}

impl MockMfa {
    fn confirm(&mut self, user: u8) -> bool {
        self.approved_for.take() == Some(user)
    }
}

#[derive(Default)]
struct TestAccount {
    failures: u8,
    recovery_pending: bool,
}

impl TestAccount {
    fn available(&self) -> bool {
        self.failures < MAX_FAILURES
    }

    fn record_failure(&mut self) {
        if self.available() {
            self.failures += 1;
        }
    }

    fn recover(&mut self) -> bool {
        std::mem::take(&mut self.recovery_pending)
    }
}

fn control(name: &str, expected: bool, observed: bool, reference: &str) -> WebCheck {
    let result = |ok| if ok { "aceptado" } else { "rechazado" };
    check(name, result(expected), result(observed), reference)
}

pub(super) fn checks(user: u8) -> Vec<WebCheck> {
    const SESSION: &str = "ASVS 4.0.3 V3";
    const JWT: &str = "ASVS 4.0.3 V3.5";
    const AUTH: &str = "ASVS 4.0.3 V2";
    let mut session = Session::default();
    let anonymous = session.principal().is_some();
    let login = session.login(user);
    let valid = session.principal() == Some(user);
    let input = session.jwt.rsplit_once('.').map_or("", |(input, _)| input);
    let damaged = format!("{input}.{}", B64.encode([0; 32]));
    let accepted = |jwt: &str| {
        session
            .grant
            .as_ref()
            .and_then(|grant| grant.verify(jwt, session.now))
            .is_some()
    };
    let claims = session
        .grant
        .as_ref()
        .map(Grant::claims)
        .unwrap_or_default();
    let bad_signature = accepted(&damaged);
    let bad_algorithm = accepted(&issue(r#"{"alg":"HS512","typ":"JWT"}"#, &claims));
    let bad_claims = accepted(&issue(HEADER, &claims.replace("matriz", "otra")));
    session.now = TTL - 1;
    let before = session.principal() == Some(user);
    session.now = TTL;
    let expired = session.principal().is_some();
    let renewed = session.login(user);
    session.revoke();
    let revoked = session.principal().is_some();
    let reopened = session.login(user);
    session.logout();
    let closed = session.principal().is_some();

    let cookie = Cookie {
        secure: true,
        http_only: true,
        same_site_strict: true,
    };
    let insecure = Cookie {
        secure: false,
        ..cookie
    };
    let readable = Cookie {
        http_only: false,
        ..cookie
    };
    let cross_site = Cookie {
        same_site_strict: false,
        ..cookie
    };
    let mut account = TestAccount {
        recovery_pending: true,
        ..Default::default()
    };
    let recovered = account.recover();
    let reused = account.recover();
    let mut mfa = MockMfa {
        approved_for: Some(user),
    };
    let confirmed = mfa.confirm(user);
    let missing = mfa.confirm(user);

    // Tres eventos sintéticos sobre la misma cuenta; no hay un cuarto intento.
    account.record_failure();
    account.record_failure();
    let after_two = account.available();
    account.record_failure();
    let after_three = account.available();
    vec![
        control("Acceso sin sesión", false, anonymous, SESSION),
        control("Inicio de sesión", true, login, SESSION),
        control("JWT válido", true, valid, JWT),
        control("JWT con firma incorrecta", false, bad_signature, JWT),
        control("JWT con algoritmo distinto", false, bad_algorithm, JWT),
        control("JWT con destinatario distinto", false, bad_claims, JWT),
        control("Acceso antes de caducar", true, before, SESSION),
        control("Acceso al caducar", false, expired, SESSION),
        control("Nueva sesión tras caducar", true, renewed, SESSION),
        control("Acceso tras revocar", false, revoked, SESSION),
        control("Nueva sesión tras revocar", true, reopened, SESSION),
        control("Acceso tras cerrar sesión", false, closed, SESSION),
        control("Cookie protegida", true, cookie.accepted(), SESSION),
        control("Cookie sin Secure", false, insecure.accepted(), SESSION),
        control("Cookie sin HttpOnly", false, readable.accepted(), SESSION),
        control(
            "Cookie sin SameSite estricto",
            false,
            cross_site.accepted(),
            SESSION,
        ),
        control("Recuperación inicial", true, recovered, AUTH),
        control("Recuperación reutilizada", false, reused, AUTH),
        control("Segundo factor confirmado", true, confirmed, AUTH),
        control("Segundo factor ausente", false, missing, AUTH),
        control(
            "Contraseña de longitud admitida",
            true,
            password_policy(15, false),
            AUTH,
        ),
        control("Contraseña corta", false, password_policy(14, false), AUTH),
        control("Contraseña común", false, password_policy(20, true), AUTH),
        control("Acceso habilitado tras dos fallos", true, after_two, AUTH),
        control(
            "Acceso habilitado tras tres fallos",
            false,
            after_three,
            AUTH,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_signature_header_and_signed_claims() {
        let mut session = Session::default();
        assert!(session.login(7));
        let claims = session.grant.as_ref().unwrap().claims();
        let (input, _) = session.jwt.rsplit_once('.').unwrap();
        session.jwt = format!("{input}.{}", B64.encode([0; 32]));
        assert_eq!(session.principal(), None);
        session.jwt = issue(r#"{"alg":"HS512","typ":"JWT"}"#, &claims);
        assert_eq!(session.principal(), None);
        session.jwt = issue(HEADER, &claims.replace("laboratorio", "otro"));
        assert_eq!(session.principal(), None);
        session.jwt = issue(HEADER, &claims.replace("matriz", "otra"));
        assert_eq!(session.principal(), None);
        session.jwt = issue(HEADER, &claims.replace("\"7\"", "\"8\""));
        assert_eq!(session.principal(), None);
        session.jwt = issue(HEADER, "{}");
        assert_eq!(session.principal(), None);
    }

    #[test]
    fn expiry_revocation_and_logout_invalidate_session() {
        let mut session = Session {
            now: 10,
            ..Default::default()
        };
        assert!(session.login(1));
        session.now = 9;
        assert_eq!(session.principal(), None);
        session.now = 10 + TTL - 1;
        assert_eq!(session.principal(), Some(1));
        session.now += 1;
        assert_eq!(session.principal(), None);
        assert!(session.login(1));
        let previous = session.jwt.clone();
        session.revoke();
        assert_eq!(session.principal(), None);
        assert!(session.login(1));
        session.jwt = previous;
        assert_eq!(session.principal(), None);
        assert!(session.login(2));
        session.logout();
        assert_eq!(session.principal(), None);
    }

    #[test]
    fn controls_match_expected_results_and_mfa_is_bound_to_user() {
        let mut mfa = MockMfa {
            approved_for: Some(1),
        };
        assert!(!mfa.confirm(2));
        let results = checks(1);
        assert!(!results.is_empty());
        for result in results {
            assert_eq!(result.observed, result.expected, "{}", result.name);
        }
    }
}
