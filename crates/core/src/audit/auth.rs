//! Laboratorio cerrado: el plan solo contiene categorías, nunca credenciales.
mod session;

use super::{CheckStatus, Context, Engine, Inventory, Profile, Report, Scanner, WebCheck};
use serde::{Deserialize, Serialize};
use session::Session;

pub(super) struct Lab;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Role {
    Reader,
    Editor,
    Admin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Fixture {
    Correct,
    Incorrect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Account {
    role: Role,
    org: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Permissions {
    own: [bool; 4],
    peer: [bool; 4],
    admin: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthConfig {
    fixture: Fixture,
    accounts: [Account; 3],
    // Orden fijo del contrato IPC: lector, editor y administrador.
    permissions: [Permissions; 3],
}

impl AuthConfig {
    pub(super) fn valid(&self) -> bool {
        self.accounts.iter().all(|a| matches!(a.org, 1 | 2))
            && self.accounts.iter().any(|a| a.org != self.accounts[0].org)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Action {
    Create,
    Read,
    Update,
    Delete,
    Access,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Decision {
    user: u8,
    role: Role,
    target: String,
    action: Action,
    pub expected: bool,
    pub observed: bool,
}

// El servidor no recibe las expectativas. Los registros se reinician por operación
// para que una eliminación no cambie el resultado de otro usuario.
struct App {
    accounts: [Account; 3],
    fixture: Fixture,
}

struct Record {
    owner: u8,
    org: u8,
    revision: u8,
}

impl App {
    fn request(&self, session: &Session, owner: u8, action: Action) -> bool {
        let incorrect = self.fixture == Fixture::Incorrect;
        let Some(user) = session.principal() else {
            return incorrect && action == Action::Access;
        };
        let Some(actor) = user
            .checked_sub(1)
            .and_then(|id| self.accounts.get(usize::from(id)))
        else {
            return false;
        };
        if action == Action::Access {
            return incorrect || actor.role == Role::Admin;
        }
        let mut records = self
            .accounts
            .iter()
            .enumerate()
            .map(|(i, account)| Record {
                owner: i as u8 + 1,
                org: account.org,
                revision: 1,
            })
            .collect::<Vec<_>>();
        let Some(record) = records.iter_mut().find(|r| r.owner == owner) else {
            return false;
        };
        let allowed = actor.org == record.org
            && (actor.role == Role::Admin
                || (user == record.owner
                    && (actor.role == Role::Editor || action == Action::Read)));
        if !(allowed || incorrect && action == Action::Read) {
            return false;
        }
        match action {
            Action::Create => {
                let org = record.org;
                records.push(Record {
                    owner,
                    org,
                    revision: 1,
                });
                records.iter().filter(|r| r.owner == owner).count() == 2
            }
            Action::Read => record.revision == 1,
            Action::Update => {
                record.revision += 1;
                record.revision == 2
            }
            Action::Delete => {
                records.retain(|r| r.owner != owner);
                records.len() == 2
            }
            Action::Access => false,
        }
    }
}

fn check(name: &str, expected: &str, observed: &str, reference: &str) -> WebCheck {
    WebCheck {
        name: name.into(),
        expected: expected.into(),
        observed: observed.into(),
        evidence: "Estado final de la sesión sintética".into(),
        confidence: "Alta para este caso sintético".into(),
        reference: reference.into(),
        status: if expected == observed {
            CheckStatus::Passed
        } else {
            CheckStatus::Failed
        },
    }
}

impl Scanner for Lab {
    fn descriptor(&self) -> Engine {
        Engine {
            id: "authLab".into(),
            capabilities: vec!["authLab".into()],
            parameters: vec![],
            timeout_ms: 2_000,
            ..Inventory.descriptor()
        }
    }

    fn run(&self, ctx: Context<'_>) -> Result<Report, &'static str> {
        let config = ctx.plan.auth.as_ref().ok_or("scope")?;
        if !config.valid()
            || ctx.plan.profile != Profile::Custom
            || ctx.plan.concurrency != 1
            || !ctx.plan.engines.contains(&self.descriptor())
        {
            return Err("scope");
        }
        crate::budget::checkpoint(ctx.cancel).map_err(|_| "resources")?;
        let app = App {
            accounts: config.accounts,
            fixture: config.fixture,
        };
        let mut checks = session::checks(1);
        let anonymous = Session::default();
        for (name, action) in [
            ("Middleware de administración", Action::Access),
            ("Middleware de registros", Action::Read),
        ] {
            checks.push(check(
                name,
                "Denegado sin sesión",
                if app.request(&anonymous, 1, action) {
                    "Permitido sin sesión"
                } else {
                    "Denegado sin sesión"
                },
                "WSTG-ATHZ-02",
            ));
        }
        let mut matrix = Vec::with_capacity(39);
        for (index, account) in config.accounts.iter().enumerate() {
            let user = index as u8 + 1;
            let role = account.role;
            let policy = &config.permissions[role as usize];
            let mut session = Session::default();
            if !session.login(user) || session.principal() != Some(user) {
                return Err("session");
            }
            for (i, target) in config.accounts.iter().enumerate() {
                crate::budget::checkpoint(ctx.cancel).map_err(|_| "resources")?;
                let owner = i as u8 + 1;
                let permissions = if user == owner {
                    policy.own
                } else {
                    policy.peer
                };
                for action in [Action::Create, Action::Read, Action::Update, Action::Delete] {
                    matrix.push(Decision {
                        user,
                        role,
                        target: format!("U{owner}"),
                        action,
                        expected: account.org == target.org && permissions[action as usize],
                        observed: app.request(&session, owner, action),
                    });
                }
            }
            matrix.push(Decision {
                user,
                role,
                target: "admin".into(),
                action: Action::Access,
                expected: policy.admin,
                observed: app.request(&session, user, Action::Access),
            });
            ctx.progress(user * 33);
        }
        let failed = matrix.iter().filter(|d| d.expected != d.observed).count()
            + checks
                .iter()
                .filter(|c| c.status != CheckStatus::Passed)
                .count();
        let matched = matrix.len() + checks.len() - failed;
        Ok(Report {
            matrix,
            checks,
            metrics: [
                ("matched".into(), matched as u64),
                ("failed".into(), failed as u64),
            ]
            .into(),
            ..Report::default()
        })
    }
}
