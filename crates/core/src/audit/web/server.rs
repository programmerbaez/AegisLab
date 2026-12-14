//! Fixture HTTP en memoria. No interpreta solicitudes externas ni abre conexiones.
use super::Case;

#[derive(Default)]
pub(super) struct Server {
    logged_in: bool,
}

pub(super) struct Response {
    pub(super) status: u16,
    pub(super) headers: Vec<(&'static str, &'static str)>,
    pub(super) body: String,
}

impl Response {
    fn new(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: String::new(),
        }
    }

    fn header(mut self, name: &'static str, value: &'static str) -> Self {
        self.headers.push((name, value));
        self
    }

    fn text(mut self, body: impl Into<String>) -> Self {
        self.body = body.into();
        self
    }
}

impl Server {
    pub(super) fn handle(&mut self, case: Case) -> Response {
        match case {
            Case::Headers => Response::new(200)
                .header("Content-Security-Policy", "default-src 'none'")
                .header("X-Content-Type-Options", "nosniff"),
            Case::Cookie => Response::new(200).header(
                "Set-Cookie",
                "sid=fixture; Secure; HttpOnly; SameSite=Strict",
            ),
            Case::Login | Case::Logout => {
                self.logged_in = matches!(case, Case::Login);
                Response::new(204)
            }
            Case::Session => protected(self.logged_in),
            Case::Cors => cors("unknown"),
            // Sin transporte: esta respuesta no aporta evidencia sobre TLS.
            Case::Tls => Response::new(200),
            Case::Methods => Response::new(204).header("Allow", "GET, HEAD"),
            Case::Debug => Response::new(200).text("ok"),
            Case::Error => Response::new(500).text("error"),
            Case::Redirect => redirect("/done"),
            Case::Form => form(None),
            Case::Upload => upload("application/octet-stream"),
            Case::Sql => search("O'Neil"),
            Case::Xss => html_text("A & B"),
            Case::Csrf => submit(None),
            Case::Ssrf => destination("unknown"),
            Case::Path => lookup("missing"),
            Case::Access => protected(false),
            Case::Input => quantity("invalid"),
        }
    }
}

fn protected(authenticated: bool) -> Response {
    Response::new(if authenticated { 200 } else { 401 })
}

fn cors(origin: &str) -> Response {
    let response = Response::new(200);
    if origin == "fixture" {
        response.header("Access-Control-Allow-Origin", "fixture")
    } else {
        response
    }
}

fn redirect(target: &str) -> Response {
    if target == "/done" {
        Response::new(303).header("Location", "/done")
    } else {
        Response::new(403)
    }
}

fn form(name: Option<&str>) -> Response {
    Response::new(if name.unwrap_or_default().trim().is_empty() {
        422
    } else {
        204
    })
}

fn upload(media_type: &str) -> Response {
    Response::new(if media_type == "text/plain" { 204 } else { 415 })
}

fn search(name: &str) -> Response {
    let count = rusqlite::Connection::open_in_memory().and_then(|db| {
        db.query_row(
            "WITH names(name) AS (VALUES ('O''Neil'), ('O''Neill'), ('Smith'))
             SELECT count(*) FROM names WHERE name = ?1",
            [name],
            |row| row.get::<_, i64>(0),
        )
    });
    match count {
        Ok(value) => Response::new(200).text(value.to_string()),
        Err(_) => Response::new(500).text("error"),
    }
}

fn html_text(value: &str) -> Response {
    let escaped = value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    Response::new(200).text(escaped)
}

fn submit(token: Option<&str>) -> Response {
    Response::new(if token == Some("fixture") { 204 } else { 403 })
}

fn destination(id: &str) -> Response {
    Response::new(if id == "fixture" { 200 } else { 403 })
}

fn lookup(id: &str) -> Response {
    let catalog = ["help", "about"];
    Response::new(if catalog.contains(&id) { 200 } else { 404 })
}

fn quantity(value: &str) -> Response {
    Response::new(if value.parse::<u32>().is_ok() {
        204
    } else {
        422
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_is_local_and_logout_revokes_it() {
        let mut server = Server::default();
        assert_eq!(server.handle(Case::Session).status, 401);
        assert_eq!(server.handle(Case::Login).status, 204);
        assert_eq!(server.handle(Case::Session).status, 200);
        assert_eq!(server.handle(Case::Access).status, 401);
        assert_eq!(Server::default().handle(Case::Session).status, 401);
        assert_eq!(server.handle(Case::Logout).status, 204);
        assert_eq!(server.handle(Case::Session).status, 401);
    }

    #[test]
    fn only_known_targets_and_tokens_are_accepted() {
        let mut server = Server::default();
        assert!(server.handle(Case::Cors).headers.is_empty());
        assert_eq!(
            cors("fixture").headers,
            [("Access-Control-Allow-Origin", "fixture")]
        );
        assert_eq!(
            server.handle(Case::Redirect).headers,
            [("Location", "/done")]
        );
        assert_eq!(redirect("/other").status, 403);
        assert_eq!(server.handle(Case::Ssrf).status, 403);
        assert_eq!(destination("fixture").status, 200);
        assert_eq!(server.handle(Case::Path).status, 404);
        assert_eq!(lookup("help").status, 200);
        assert_eq!(server.handle(Case::Csrf).status, 403);
        assert_eq!(submit(Some("other")).status, 403);
        assert_eq!(submit(Some("fixture")).status, 204);
    }

    #[test]
    fn validates_fields_and_upload_metadata() {
        let mut server = Server::default();
        assert_eq!(server.handle(Case::Form).status, 422);
        assert_eq!(form(Some(" ")).status, 422);
        assert_eq!(form(Some("Ada")).status, 204);
        assert_eq!(server.handle(Case::Upload).status, 415);
        assert_eq!(upload("text/plain").status, 204);
        assert_eq!(server.handle(Case::Input).status, 422);
        assert_eq!(quantity("12").status, 204);
    }

    #[test]
    fn matches_literal_names_and_escapes_html_text() {
        let mut server = Server::default();
        assert_eq!(server.handle(Case::Sql).body, "1");
        assert_eq!(search("O'Ne").body, "0");
        assert_eq!(server.handle(Case::Xss).body, "A &amp; B");
        assert_eq!(html_text("A").body, "A");
        assert_eq!(html_text("1 < 2 > 0").body, "1 &lt; 2 &gt; 0");
    }
}
