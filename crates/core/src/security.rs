//! Política sin E/S. Una coincidencia de alcance no habilita transporte ni ejecución.

use std::time::{Duration, Instant};

pub fn static_allowed(risk: &str, requirements: &[String]) -> bool {
    risk == "readOnly" && matches!(requirements, [only] if only == "local")
}

pub enum Purpose {
    LocalTest,
    Ai,
    Updates,
}

#[derive(Clone, Copy)]
pub enum Proxy {
    Disabled,
    System,
    Environment,
    Explicit,
}

pub const MAX_ENDPOINT_BYTES: usize = 2048;

#[derive(Default)]
pub struct Scope {
    target: Option<String>,
}

impl Scope {
    /// Lista positiva mínima: sin resolución, normalización, credenciales ni escapes.
    pub fn approve_local(target: &str) -> Option<Self> {
        if target.len() > MAX_ENDPOINT_BYTES {
            return None;
        }
        let endpoint = target
            .strip_prefix("http://127.0.0.1:")
            .or_else(|| target.strip_prefix("http://[::1]:"))?;
        let (port, path) = endpoint.split_once('/')?;
        if port.starts_with('0')
            || port.len() > 5
            || !port.bytes().all(|b| b.is_ascii_digit())
            || port.parse::<u16>().is_err()
            || (!path.is_empty()
                && path.split('/').any(|part| {
                    part.is_empty()
                        || matches!(part, "." | "..")
                        || !part.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~')
                        })
                }))
        {
            return None;
        }
        Some(Self {
            target: Some(target.to_owned()),
        })
    }

    pub fn allows(&self, purpose: Purpose, target: &str, proxy: Proxy) -> bool {
        matches!((purpose, proxy), (Purpose::LocalTest, Proxy::Disabled))
            && self.target.as_deref() == Some(target)
    }

    /// Solo valida Location; no sigue redirecciones. Ni siquiera cambia la ruta.
    pub fn allows_redirect(
        &self,
        purpose: Purpose,
        from: &str,
        location: &str,
        proxy: Proxy,
    ) -> bool {
        if !self.allows(purpose, from, proxy) {
            return false;
        }
        let endpoint = &from["http://".len()..];
        location == from
            || endpoint
                .find('/')
                .is_some_and(|i| location == &endpoint[i..])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub cpu_percent: u8,
    pub memory_mib: u32,
    pub timeout: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denied {
    InvalidLimits,
    Capacity,
    UnverifiedIsolation(&'static [Guarantee]),
    UnsupportedPlatform,
    TreeStillActive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guarantee {
    MacSandbox,
    MacDescendantContainment,
    WindowsJobObjectKillOnCloseNoBreakaway,
    WindowsRestrictedEnvironment,
}

#[derive(Clone, Copy)]
pub enum Platform {
    MacOs,
    Windows,
    Unsupported,
}

// Contrato privado: ningún consumidor puede inyectar comandos ni certificar aislamiento.
// Solo devolver un árbol ya confinado, con cuotas y plazo independientes del sondeo,
// red y proxy bloqueados, y cierre de todos los descendientes al perder el controlador.
trait Backend {
    fn acquire(&self, limits: Limits, deadline: Instant) -> Result<Box<dyn Tree>, Denied>;
}

impl Backend for Platform {
    fn acquire(&self, _: Limits, _: Instant) -> Result<Box<dyn Tree>, Denied> {
        use Guarantee::*;
        // Requisitos pendientes, no pruebas de que el SO los haya aplicado.
        Err(match self {
            Self::MacOs => Denied::UnverifiedIsolation(&[MacSandbox, MacDescendantContainment]),
            Self::Windows => Denied::UnverifiedIsolation(&[
                WindowsJobObjectKillOnCloseNoBreakaway,
                WindowsRestrictedEnvironment,
            ]),
            Self::Unsupported => Denied::UnsupportedPlatform,
        })
    }
}

trait Tree {
    fn empty(&self) -> bool;
    fn terminate_and_reap(&mut self);
}

struct Child {
    id: u64,
    limits: Limits,
    deadline: Instant,
    stopping: bool,
    tree: Box<dyn Tree>,
}

pub struct Supervisor {
    backend: Box<dyn Backend>,
    budget: Limits,
    concurrency: usize,
    next_id: u64,
    active: Vec<Child>,
}

impl Supervisor {
    pub fn new(budget: Limits, concurrency: usize) -> Result<Self, Denied> {
        if !(1..=100).contains(&budget.cpu_percent)
            || !(1..=65536).contains(&budget.memory_mib)
            || budget.timeout.is_zero()
            || !(1..=32).contains(&concurrency)
        {
            return Err(Denied::InvalidLimits);
        }
        let platform = match std::env::consts::OS {
            "macos" => Platform::MacOs,
            "windows" => Platform::Windows,
            _ => Platform::Unsupported,
        };
        Ok(Self {
            backend: Box::new(platform),
            budget,
            concurrency,
            next_id: 0,
            active: Vec::new(),
        })
    }

    pub fn admit(&mut self, limits: Limits) -> Result<u64, Denied> {
        if limits.cpu_percent == 0
            || limits.memory_mib == 0
            || limits.timeout.is_zero()
            || limits.timeout > self.budget.timeout
        {
            return Err(Denied::InvalidLimits);
        }
        self.tick()?;
        let mut available = self.budget;
        for child in &self.active {
            available.cpu_percent -= child.limits.cpu_percent;
            available.memory_mib -= child.limits.memory_mib;
        }
        if self.active.len() >= self.concurrency
            || limits.cpu_percent > available.cpu_percent
            || limits.memory_mib > available.memory_mib
        {
            return Err(Denied::Capacity);
        }
        let deadline = Instant::now()
            .checked_add(limits.timeout)
            .ok_or(Denied::InvalidLimits)?;
        let id = self.next_id.checked_add(1).ok_or(Denied::Capacity)?;
        let tree = self.backend.acquire(limits, deadline)?;
        self.next_id = id;
        self.active.push(Child {
            id,
            limits,
            deadline,
            stopping: false,
            tree,
        });
        Ok(id)
    }

    pub fn cancel(&mut self, id: u64) -> Result<(), Denied> {
        if let Some(child) = self.active.iter_mut().find(|c| c.id == id) {
            child.stopping = true;
        }
        self.tick()
    }

    pub fn cancel_all(&mut self) -> Result<(), Denied> {
        for child in &mut self.active {
            child.stopping = true;
        }
        self.tick()
    }

    pub fn tick(&mut self) -> Result<(), Denied> {
        self.reconcile(Instant::now())
    }

    fn reconcile(&mut self, now: Instant) -> Result<(), Denied> {
        self.active.retain_mut(|child| {
            if child.tree.empty() {
                return false;
            }
            if now >= child.deadline || child.stopping {
                child.stopping = true;
                child.tree.terminate_and_reap();
                return !child.tree.empty();
            }
            true
        });
        // No liberar recursos ni admitir más hijos sin confirmar el cierre del árbol.
        if self.active.iter().any(|c| c.stopping) {
            return Err(Denied::TreeStillActive);
        }
        Ok(())
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        let _ = self.cancel_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn no_implicit_permissions() {
        let local = ["local".to_owned()];
        assert!(static_allowed("readOnly", &local));
        assert!(!static_allowed("dynamic", &local));
        assert!(!static_allowed("readOnly", &[]));
        assert!(!static_allowed("readOnly", &["local".into(), "net".into()]));
        for target in ["http://127.0.0.1:1/", "http://[::1]:65535/a/b-1.txt"] {
            assert!(!Scope::default().allows(Purpose::LocalTest, target, Proxy::Disabled));
            let scope = Scope::approve_local(target).unwrap();
            assert!(scope.allows(Purpose::LocalTest, target, Proxy::Disabled));
            for purpose in [Purpose::Ai, Purpose::Updates] {
                assert!(!scope.allows(purpose, target, Proxy::Disabled));
            }
        }
    }

    #[test]
    fn bounded_endpoint_and_no_proxy() {
        let base = "http://127.0.0.1:80/";
        let target = format!("{base}{}", "a".repeat(MAX_ENDPOINT_BYTES - base.len()));
        let scope = Scope::approve_local(&target).unwrap();
        assert!(Scope::approve_local(&format!("{target}a")).is_none());
        for proxy in [Proxy::System, Proxy::Environment, Proxy::Explicit] {
            assert!(!scope.allows(Purpose::LocalTest, &target, proxy));
            assert!(!scope.allows_redirect(Purpose::LocalTest, &target, &target, proxy));
        }
    }

    #[test]
    fn only_canonical_literals() {
        for endpoint in [
            "localhost:80/",
            "127.1:80/",
            "127.0.0.2:80/",
            "2130706433:80/",
            "[::ffff:127.0.0.1]:80/",
            "[::1%25en0]:80/",
            "127.0.0.1:80@host/",
            "127.0.0.1:80",
            "[::1]/",
            "[::1]:0/",
            "[::1]:080/",
            "[::1]:+80/",
            "[::1]:65536/",
            "[::1]:80//host",
            "[::1]:80/a/../b",
            "[::1]:80/.",
            "[::1]:80/%2f",
            "[::1]:80/\\host",
            "[::1]:80/?q",
            "[::1]:80/#f",
            "[::1]:80/\r\n",
            "[::1]:80/a//b",
        ] {
            assert!(
                Scope::approve_local(&format!("http://{endpoint}")).is_none(),
                "{endpoint}"
            );
        }
        assert!(Scope::approve_local("https://127.0.0.1:443/").is_none());
    }

    #[test]
    fn redirect_requires_both_ends_in_scope() {
        let url = "http://127.0.0.1:8080/test";
        let scope = Scope::approve_local(url).unwrap();
        assert!(scope.allows_redirect(Purpose::LocalTest, url, url, Proxy::Disabled));
        assert!(scope.allows_redirect(Purpose::LocalTest, url, "/test", Proxy::Disabled));
        assert!(!scope.allows_redirect(Purpose::Ai, url, url, Proxy::Disabled));
        for other in [
            "http://[::1]:8080/test",
            "http://127.0.0.1:8081/test",
            "//127.0.0.1:8080/test",
            "/test/next",
            "/%74est",
            "./test",
            "",
        ] {
            assert!(!scope.allows_redirect(Purpose::LocalTest, url, other, Proxy::Disabled));
            assert!(!scope.allows_redirect(Purpose::LocalTest, other, url, Proxy::Disabled));
        }
    }

    const UNIT: Limits = Limits {
        cpu_percent: 30,
        memory_mib: 256,
        timeout: Duration::from_secs(60),
    };

    #[test]
    fn no_native_execution() {
        use Guarantee::*;
        for (platform, denial) in [
            (
                Platform::MacOs,
                Denied::UnverifiedIsolation(&[MacSandbox, MacDescendantContainment]),
            ),
            (
                Platform::Windows,
                Denied::UnverifiedIsolation(&[
                    WindowsJobObjectKillOnCloseNoBreakaway,
                    WindowsRestrictedEnvironment,
                ]),
            ),
            (Platform::Unsupported, Denied::UnsupportedPlatform),
        ] {
            let mut supervisor = Supervisor::new(UNIT, 1).unwrap();
            supervisor.backend = Box::new(platform);
            assert_eq!(supervisor.admit(UNIT), Err(denial));
            assert!(supervisor.active.is_empty());
        }
    }

    #[derive(Clone, Default)]
    struct Fake {
        live: Rc<Cell<usize>>,
        stuck: Rc<Cell<bool>>,
    }

    impl Backend for Fake {
        fn acquire(&self, _: Limits, _: Instant) -> Result<Box<dyn Tree>, Denied> {
            self.live.set(self.live.get() + 1);
            Ok(Box::new(FakeTree(Some(self.clone()))))
        }
    }

    struct FakeTree(Option<Fake>);
    impl Tree for FakeTree {
        fn empty(&self) -> bool {
            self.0.is_none()
        }

        fn terminate_and_reap(&mut self) {
            if let Some(fake) = &self.0 {
                if !fake.stuck.get() {
                    fake.live.set(fake.live.get() - 1);
                    self.0 = None;
                }
            }
        }
    }

    #[test]
    fn cancel_all_requires_every_tree_to_close() {
        let fake = Fake::default();
        let mut s = Supervisor::new(
            Limits {
                cpu_percent: 60,
                memory_mib: 512,
                ..UNIT
            },
            2,
        )
        .unwrap();
        s.backend = Box::new(fake.clone());
        s.admit(UNIT).unwrap();
        s.admit(UNIT).unwrap();
        fake.stuck.set(true);
        assert_eq!(s.cancel_all(), Err(Denied::TreeStillActive));
        assert_eq!(fake.live.get(), 2);
        fake.stuck.set(false);
        s.tick().unwrap();
        assert_eq!(fake.live.get(), 0);
        assert!(s.active.is_empty());
        s.cancel_all().unwrap();
    }

    #[test]
    fn aggregate_limits_deadline_cancel_and_drop() {
        let fake = Fake::default();
        let mut s = Supervisor::new(
            Limits {
                cpu_percent: 100,
                memory_mib: 1024,
                ..UNIT
            },
            2,
        )
        .unwrap();
        s.backend = Box::new(fake.clone());
        let id = s.admit(UNIT).unwrap();
        assert_eq!(
            s.admit(Limits {
                timeout: Duration::from_secs(61),
                ..UNIT
            }),
            Err(Denied::InvalidLimits)
        );
        assert_eq!(
            s.admit(Limits {
                cpu_percent: 71,
                ..UNIT
            }),
            Err(Denied::Capacity)
        );
        assert_eq!(
            s.admit(Limits {
                memory_mib: 769,
                ..UNIT
            }),
            Err(Denied::Capacity)
        );
        s.admit(UNIT).unwrap();
        assert_eq!(s.admit(UNIT), Err(Denied::Capacity));
        assert_eq!(fake.live.get(), 2);
        fake.stuck.set(true);
        assert_eq!(s.cancel(id), Err(Denied::TreeStillActive));
        assert_eq!(s.admit(UNIT), Err(Denied::TreeStillActive));
        fake.stuck.set(false);
        s.tick().unwrap();
        assert_eq!(fake.live.get(), 1);
        s.reconcile(s.active[0].deadline).unwrap();
        assert_eq!(fake.live.get(), 0);
        s.admit(UNIT).unwrap();
        drop(s);
        assert_eq!(fake.live.get(), 0);
    }
}
