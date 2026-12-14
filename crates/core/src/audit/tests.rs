use super::*;
use crate::AppError;
use std::{fs, time::Duration};
use tokio::time::{sleep, timeout};

fn fixture() -> (tempfile::TempDir, Arc<Store>, i64) {
    let tmp = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&tmp.path().join("test.sqlite3")).unwrap());
    let root = tmp.path().join("project");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("main.rs"), "fn main() {}").unwrap();
    fs::write(root.join("ignore.js"), "").unwrap();
    #[cfg(unix)]
    let root = root.canonicalize().unwrap();
    let id = store
        .add_project("Fixture".into(), root.to_str().unwrap().into())
        .unwrap()[0]
        .id;
    (tmp, store, id)
}

#[test]
fn dependency_snapshot_obeys_project_scope_and_exclusions() {
    let (tmp, store, project) = fixture();
    let root = tmp.path().join("project");
    fs::write(root.join("requirements.txt"), "requests==2.32.3\n").unwrap();
    fs::write(
        root.join("package.json"),
        r#"{"dependencies":{"private":"1.0.0"}}"#,
    )
    .unwrap();
    let worker = Arc::new(Orchestrator::new(store, |_| {}).unwrap());
    let mut detector = Detector::default();
    let cache = tmp.path().join("sca.sqlite3");
    let report = worker
        .begin_detection()
        .unwrap()
        .dependencies(
            &mut detector,
            project,
            &["package.json".into()],
            Some(&cache),
            false,
        )
        .unwrap();
    assert!(!cache.exists());
    assert!(serde_json::to_value(report).unwrap()["partial"]
        .as_bool()
        .unwrap());
    assert!(detector.dependency_sbom(project + 1).is_err());
    let bom: serde_json::Value =
        serde_json::from_str(&detector.dependency_sbom(project).unwrap()).unwrap();
    assert_eq!(bom["bomFormat"], "CycloneDX");
    assert_eq!(bom["specVersion"], "1.5");
    assert_eq!(bom["components"].as_array().unwrap().len(), 1);
    assert_eq!(bom["components"][0]["name"], "requests");
    assert_eq!(bom["components"][0]["version"], "2.32.3");
}

async fn wait(store: &Store, id: &str, state: State) -> Job {
    timeout(Duration::from_secs(5), async {
        loop {
            let job = store
                .list_audits()
                .unwrap()
                .into_iter()
                .find(|j| j.id == id)
                .unwrap();
            if job.state == state {
                return job;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

fn run(test: impl std::future::Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(test);
}

#[test]
fn database_rejects_sql_rows_bad_references_and_implicit_lab() {
    let table = serde_json::json!({
        "columns":[{"type":"integer","nullable":false}],
        "primaryKey":[0],"unique":[],"indexes":[],"foreignKeys":[]
    });
    let doc = serde_json::json!({"engine":"sqlite","tables":[table]});
    let accepted =
        |value: &serde_json::Value| DatabasePlan::parse(Some(&value.to_string()), false).is_ok();
    assert!(accepted(&doc));
    assert!(DatabasePlan::parse(None, false).is_err());
    assert!(DatabasePlan::parse(Some(&doc.to_string()), true).is_err());
    assert!(DatabasePlan::parse(Some(&" ".repeat(131073)), false).is_err());
    for key in ["sql", "rows", "path", "credentials", "name"] {
        let mut bad = doc.clone();
        bad["tables"][0][key] = "private".into();
        assert!(!accepted(&bad));
    }
    let mut bad = doc.clone();
    bad["tables"][0]["foreignKeys"] =
        serde_json::json!([{"columns":[0],"target":1,"references":[0]}]);
    assert!(!accepted(&bad));
    for key in [serde_json::json!([0, 0]), serde_json::json!([1])] {
        let mut bad = doc.clone();
        bad["tables"][0]["primaryKey"] = key;
        assert!(!accepted(&bad));
    }
    let mut bad = doc;
    bad["tables"] = serde_json::Value::Array(vec![table; 33]);
    assert!(!accepted(&bad));
}

#[test]
fn database_metadata_runs_only_after_approval_and_never_persists_the_input() {
    run(async {
        let (tmp, store, project) = fixture();
        let worker = Arc::new(Orchestrator::new(store.clone(), |_| {}).unwrap());
        assert!(worker
            .plan(project, Profile::Custom, vec![], vec!["database".into()])
            .is_err());
        assert!(worker
            .plan(project, Profile::Full, vec![], vec![])
            .unwrap()
            .engines
            .iter()
            .any(|e| e.id == "database" && e.skip.is_some()));
        let mut doc = serde_json::json!({
            "engine":"sqlite","foreignKeysEnabled":true,"atomicWrites":true,"durable":true,
            "backup":true,"restoreTested":true,"integrityOk":true,
            "migrationVersion":2,"schemaVersion":2,"fullScans":0,"lockWaits":0,
            "tables":[
                {"columns":[{"type":"integer","nullable":false,"sensitive":false}],
                 "primaryKey":[0],"indexes":[],"unique":[],"foreignKeys":[]},
                {"columns":[{"type":"integer","nullable":false,"sensitive":true,"publicRead":false}],
                 "primaryKey":[0],"indexes":[],"unique":[],
                 "foreignKeys":[{"columns":[0],"target":0,"references":[0]}]}
            ]
        });
        let execute = |plan: Plan, state| {
            assert_eq!(plan.concurrency, 1);
            let db = store.clone();
            let id = worker.approve(&plan.id).unwrap();
            assert!(worker.approve(&plan.id).is_err());
            async move {
                let job = wait(&db, &id, state).await;
                let output = serde_json::to_string(&job).unwrap();
                assert!(!output.contains("publicRead") && !output.contains("foreignKeysEnabled"));
                let result = job
                    .results
                    .into_iter()
                    .find(|r| r.engine == "database")
                    .unwrap();
                assert!(!result.database_checks.is_empty());
                result
            }
        };
        let plan = |d: &serde_json::Value| {
            worker
                .plan_database(project, Some(&d.to_string()), false)
                .unwrap()
        };
        let clean = plan(&doc);
        assert!(store.list_audits().unwrap().is_empty());
        assert_eq!(execute(clean, State::Completed).await.metrics["failed"], 0);
        doc["schemaVersion"] = 1.into();
        doc["tables"][1]["primaryKey"] = serde_json::json!([]);
        doc["tables"][1]["columns"][0] = serde_json::json!({"type":"text","nullable":true,"required":true,"sensitive":true,"publicRead":true});
        doc["fullScans"] = 3.into();
        doc["superuser"] = true.into();
        doc["tls"] = false.into();
        doc["strictMode"] = false.into();
        doc["backup"] = serde_json::Value::Null;
        for dialect in ["postgresql", "mysql"] {
            doc["engine"] = dialect.into();
            let result = execute(plan(&doc), State::Partial).await;
            assert_eq!(result.metrics["blocked"], 1);
            let failed = |category: &str, name: &str| {
                result.database_checks.iter().any(|c| {
                    c.category == category
                        && c.name.contains(name)
                        && c.status == CheckStatus::Failed
                        && !c.recommendation.is_empty()
                })
            };
            assert!(
                failed("Integridad", "Migraciones") && failed("Integridad", "tipos y unicidad")
            );
            assert!(failed("Integridad", "obligatorios") && failed("Seguridad", "públicas: [0]"));
            assert!(failed("Seguridad", "administrativos") && failed("Seguridad", "cifrado"));
            assert!(
                failed("Rendimiento", "Recorridos") && failed("Rendimiento", "índice de origen")
            );
            assert_eq!(failed("Integridad", "Modo estricto"), dialect == "mysql");
        }
        let lab = worker.plan_database(project, None, true).unwrap();
        let state = if cfg!(target_os = "macos") {
            State::Completed
        } else {
            State::Partial
        };
        let result = execute(lab, state).await;
        assert_eq!(result.metrics["failed"], 0);
        assert_eq!(fs::read_dir(tmp.path().join("project")).unwrap().count(), 2);
    });
}

#[test]
fn api_lab_freezes_contracts_and_replays_one_case_without_project_writes() {
    run(async {
        let (tmp, store, project) = fixture();
        let worker = Arc::new(Orchestrator::new(store.clone(), |_| {}).unwrap());
        let endpoint = serde_json::json!({"path":"/v1/items","method":"DELETE","status":200,"auth":true,
            "fields":[{"name":"id","kind":"integer","required":true,"nullable":false,"min":1,"max":3}],
            "array":true,"incomplete":false});
        let mut config = serde_json::json!({"fixture":"correct","endpoints":[endpoint,endpoint,endpoint,endpoint]});
        config["endpoints"][1]["path"] = "/v2/items".into();
        config["endpoints"][2]["method"] = "GRAPHQL".into();
        config["endpoints"][3]["method"] = "WEBSOCKET".into();
        let plan = |data: &serde_json::Value| {
            worker.plan_with_labs(
                project,
                Profile::Custom,
                vec![],
                vec!["apiLab".into()],
                None,
                Some(serde_json::from_value(data.clone()).unwrap()),
            )
        };
        assert!(worker
            .plan(project, Profile::Custom, vec![], vec!["apiLab".into()])
            .is_err());
        assert!(worker
            .plan(project, Profile::Deep, vec![], vec![])
            .unwrap()
            .engines
            .iter()
            .any(|e| e.id == "apiLab" && e.skip.is_some()));
        for path in [
            "https://invalid.test",
            "//host",
            "/../x",
            "/?token=x",
            "/a\\b",
        ] {
            let mut bad = config.clone();
            bad["endpoints"][0]["path"] = path.into();
            assert!(plan(&bad).is_err());
        }
        let execute = |p: Plan, state| {
            assert_eq!(p.concurrency, 1);
            let id = worker.approve(&p.id).unwrap();
            assert!(worker.approve(&p.id).is_err());
            let db = store.clone();
            async move {
                let job = wait(&db, &id, state).await;
                assert_eq!(job.plan.api, p.api);
                job.results
                    .into_iter()
                    .find(|r| r.engine == "apiLab")
                    .unwrap()
                    .cases
            }
        };
        let correct = plan(&config).unwrap();
        assert!(store.list_audits().unwrap().is_empty());
        let cases = execute(correct, State::Completed).await;
        assert!(cases.iter().all(|c| c.status != CheckStatus::Failed));
        assert!(cases
            .iter()
            .any(|c| c.id == "1:compat" && c.status == CheckStatus::Passed));
        config["fixture"] = "incorrect".into();
        config["endpoints"][1]["fields"][0]["required"] = false.into();
        let cases = execute(plan(&config).unwrap(), State::Completed).await;
        for id in [
            "0:login", "0:role", "0:method", "0:status", "0:schema", "0:null", "0:bounds",
            "0:extra", "0:error", "0:page", "0:repeat", "0:limit", "1:compat", "2:cost", "3:frame",
        ] {
            assert!(
                cases
                    .iter()
                    .any(|c| c.id == id && c.status == CheckStatus::Failed),
                "{id}"
            );
        }
        config["only"] = "0:cost".into();
        assert!(plan(&config).is_err());
        config["only"] = "2:cost".into();
        let one = execute(plan(&config).unwrap(), State::Completed).await;
        assert_eq!(
            one,
            vec![cases.into_iter().find(|c| c.id == "2:cost").unwrap()]
        );
        let imported = import_api_contract(r#"{
          "info":{"schema":"https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},
          "event":[{"listen":"prerequest","script":{"exec":["discard-me"]}}],
          "item":[{"request":{"method":"POST","url":"https://discard-me.invalid/v1/demo?key=discard-me",
              "body":{"raw":"discard-me"}}}]
        }"#).unwrap();
        let reduced = serde_json::json!({"fixture":"correct","endpoints":imported});
        let approved = plan(&reduced).unwrap();
        assert!(!serde_json::to_string(&approved.api)
            .unwrap()
            .contains("discard-me"));
        let cases = execute(approved, State::Partial).await;
        assert!(cases
            .iter()
            .any(|c| c.id == "0:coverage" && c.status == CheckStatus::Blocked));
        assert_eq!(
            fs::read_to_string(tmp.path().join("project/main.rs")).unwrap(),
            "fn main() {}"
        );
    });
}

#[test]
fn auth_lab_freezes_expectations_and_detects_policy_regressions() {
    run(async {
        let (_tmp, store, project) = fixture();
        let worker = Arc::new(Orchestrator::new(store.clone(), |_| {}).unwrap());
        let off = [false; 4];
        let on = [true; 4];
        let mut config = serde_json::json!({
            "fixture":"correct",
            "accounts":[{"role":"reader","org":1},{"role":"editor","org":1},{"role":"admin","org":2}],
            "permissions":[
                {"own":[false,true,false,false],"peer":off,"admin":false},
                {"own":on,"peer":off,"admin":false},
                {"own":on,"peer":on,"admin":true}
            ]
        });
        let plan = |value: &serde_json::Value| {
            worker.plan_with_auth(
                project,
                Profile::Custom,
                vec![],
                vec!["authLab".into()],
                Some(serde_json::from_value(value.clone()).unwrap()),
            )
        };
        assert!(worker
            .plan(project, Profile::Custom, vec![], vec!["authLab".into()])
            .is_err());
        for profile in [
            Profile::Quick,
            Profile::Full,
            Profile::Deep,
            Profile::Performance,
        ] {
            assert!(worker
                .plan(project, profile, vec![], vec![])
                .unwrap()
                .engines
                .iter()
                .any(|e| e.id == "authLab" && e.skip.is_some()));
        }
        let mut invalid = config.clone();
        invalid["accounts"][2]["org"] = 1.into();
        assert!(plan(&invalid).is_err());
        invalid["accounts"][0]["password"] = "forbidden".into();
        assert!(serde_json::from_value::<AuthConfig>(invalid).is_err());
        let correct = plan(&config).unwrap();
        assert_eq!(correct.concurrency, 1);
        config["fixture"] = "incorrect".into();
        let incorrect = plan(&config).unwrap();
        assert!(store.list_audits().unwrap().is_empty());
        let execute = |p: Plan| {
            let id = worker.approve(&p.id).unwrap();
            assert!(worker.approve(&p.id).is_err());
            let db = store.clone();
            async move {
                let job = wait(&db, &id, State::Completed).await;
                assert_eq!(job.plan.auth, p.auth);
                job.results
                    .into_iter()
                    .find(|r| r.engine == "authLab")
                    .unwrap()
            }
        };
        let result = execute(correct).await;
        assert_eq!(result.matrix.len(), 39);
        assert_eq!(result.metrics["failed"], 0);
        assert_eq!(result.checks.len(), 27);
        assert_eq!(result.metrics["matched"], 66);
        let stored = serde_json::to_string(&result).unwrap();
        assert!(!stored.contains("eyJhbGci"));
        assert!(!stored.contains("\"password\""));
        assert_eq!(result.passed, 0);
        let bad = execute(incorrect).await;
        assert_eq!(bad.metrics["failed"], 9);
        assert!(bad
            .checks
            .iter()
            .any(|check| check.status == CheckStatus::Failed));
        let matrix = serde_json::to_value(&bad.matrix).unwrap();
        for (user, target, action) in [(1, "U2", "read"), (3, "U1", "read"), (2, "admin", "access")]
        {
            assert!(matrix.as_array().unwrap().iter().any(|d| d["user"] == user
                && d["target"] == target
                && d["action"] == action
                && d["expected"] == false
                && d["observed"] == true));
        }
        config["fixture"] = "correct".into();
        config["accounts"][2]["org"] = 1.into();
        config["accounts"][1]["org"] = 2.into();
        config["permissions"][0]["own"][3] = true.into();
        let edited = execute(plan(&config).unwrap()).await;
        assert_eq!(edited.metrics["failed"], 1);
        assert!(edited.matrix.iter().any(|d| d.expected && !d.observed));
    });
}

#[test]
fn web_lab_requires_custom_approval_and_persists_only_synthetic_results() {
    run(async {
        let (_tmp, store, project) = fixture();
        let worker = Arc::new(Orchestrator::new(store.clone(), |_| {}).unwrap());
        for profile in [
            Profile::Quick,
            Profile::Full,
            Profile::Deep,
            Profile::Performance,
            Profile::Custom,
        ] {
            let plan = worker.plan(project, profile, vec![], vec![]).unwrap();
            assert!(plan
                .engines
                .iter()
                .any(|e| e.id == "webLab" && e.skip.is_some()));
        }
        assert!(worker
            .plan(
                project,
                Profile::Custom,
                vec![],
                vec!["http://127.0.0.1:8080/".into()]
            )
            .is_err());
        let plan = worker
            .plan(project, Profile::Custom, vec![], vec!["webLab".into()])
            .unwrap();
        assert_eq!(plan.concurrency, 1);
        assert!(store.list_audits().unwrap().is_empty());
        let job = wait(&store, &worker.approve(&plan.id).unwrap(), State::Partial).await;
        let report = job.results.iter().find(|r| r.engine == "webLab").unwrap();
        assert_eq!(report.state, State::Partial);
        assert_eq!(report.passed, 0);
        assert_eq!(report.metrics["requests"], 19);
        assert_eq!(report.metrics["matched"], 19);
        assert_eq!(report.metrics["blocked"], 1);
        assert_eq!(report.metrics["failed"], 0);
        assert_eq!(report.checks.len(), 20);
        assert!(report.checks.iter().all(|c| !c.expected.is_empty()
            && !c.observed.is_empty()
            && !c.evidence.is_empty()
            && !c.confidence.is_empty()
            && !c.reference.is_empty()));
        assert!(!serde_json::to_string(report).unwrap().contains("sid="));
    });
}

#[test]
fn approved_inventory_is_single_use_and_survives_reopen() {
    run(async {
        let (tmp, store, project) = fixture();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = Arc::new(
            Orchestrator::new(store.clone(), move |event| tx.send(event).unwrap()).unwrap(),
        );
        let plan = worker
            .plan(
                project,
                Profile::Custom,
                vec!["ignore.js".into()],
                vec!["inventory".into()],
            )
            .unwrap();
        assert!(store.list_audits().unwrap().is_empty());
        let id = worker.approve(&plan.id).unwrap();
        assert_ne!(id, plan.id);
        assert!(worker.approve(&plan.id).is_err());
        let job = wait(&store, &id, State::Completed).await;
        assert_eq!(job.progress, 100);
        assert_eq!(job.results[0].metrics["files"], 1);
        assert_eq!(job.results[0].passed, 0);
        assert!(job.plan.exclusions.is_empty());
        let events: Vec<_> = rx.try_iter().map(|e| e.state).collect();
        assert_eq!(events[0], State::Queued);
        assert!(events.contains(&State::Running));
        assert_eq!(events.last(), Some(&State::Completed));
        drop(worker);
        drop(store);
        let db = Store::open(&tmp.path().join("test.sqlite3")).unwrap();
        assert_eq!(db.list_audits().unwrap()[0].id, id);
        let count: i64 = db
            .connection()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM metrics WHERE name='inventory.files' AND value=1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    });
}

#[test]
fn quality_respects_scope_reuses_results_and_never_persists_source() {
    run(async {
        let (tmp, store, project) = fixture();
        let root = tmp.path().join("project");
        fs::write(
            root.join("main.rs"),
            "// TODO: private-marker\nfn pending() { todo!(); }\n",
        )
        .unwrap();
        fs::write(root.join("ignored.rs"), "// TODO: ignored").unwrap();
        fs::write(root.join(".gitignore"), "ignored.rs\n").unwrap();
        fs::write(root.join("ignore.js"), "// TODO: excluded").unwrap();
        let worker = Arc::new(Orchestrator::new(store.clone(), |_| {}).unwrap());
        let start = || {
            let plan = worker
                .plan(
                    project,
                    Profile::Custom,
                    vec!["ignore.js".into()],
                    vec!["quality".into()],
                )
                .unwrap();
            worker.approve(&plan.id).unwrap()
        };
        for reused in [0, 1] {
            let job = wait(&store, &start(), State::Completed).await;
            let report = job.results.iter().find(|r| r.engine == "quality").unwrap();
            assert_eq!(report.passed, 0);
            assert_eq!(report.metrics["files"], 1);
            assert_eq!(report.metrics["reused"], reused);
            assert_eq!(report.findings.len(), 2);
            assert!(report.findings.iter().all(|f| f.file == "main.rs"));
            assert!(report.findings[0].confirmed);
            assert!(!report.findings[1].confirmed);
            assert_eq!(report.findings[1].line, 2);
            assert!(!serde_json::to_string(&job)
                .unwrap()
                .contains("private-marker"));
        }
        fs::write(root.join("main.rs"), "fn done() {}\n").unwrap();
        let changed = wait(&store, &start(), State::Completed).await;
        let quality = changed
            .results
            .iter()
            .find(|r| r.engine == "quality")
            .unwrap();
        assert_eq!(quality.metrics["reused"], 0);
        assert!(quality.findings.is_empty());
        worker.clear_source_cache();
        let cleared = wait(&store, &start(), State::Completed).await;
        let quality = cleared
            .results
            .iter()
            .find(|r| r.engine == "quality")
            .unwrap();
        assert_eq!(quality.metrics["reused"], 0);
        fs::write(root.join("main.rs"), [0, 1, 2]).unwrap();
        let incomplete = wait(&store, &start(), State::Partial).await;
        let quality = incomplete
            .results
            .iter()
            .find(|r| r.engine == "quality")
            .unwrap();
        assert_eq!(quality.metrics["limited"], 1);
    });
}

#[test]
fn secrets_are_local_redacted_deduplicated_and_reviewable() {
    run(async {
        let (tmp, store, project) = fixture();
        let root = tmp.path().join("project");
        let synthetic = "Synt4tic-Only!xY98Q_z";
        let body = format!("password = \"{synthetic}\"\n");
        fs::write(root.join("config.toml"), body.repeat(2)).unwrap();
        fs::write(root.join(".gitignore"), "ignored.env\n").unwrap();
        fs::write(root.join("ignored.env"), "password=simulated_ignored").unwrap();
        fs::write(root.join("excluded.env"), "password=simulated_excluded").unwrap();
        let worker = Arc::new(Orchestrator::new(store.clone(), |_| {}).unwrap());
        for profile in [Profile::Full, Profile::Deep] {
            let plan = worker.plan(project, profile, vec![], vec![]).unwrap();
            assert!(plan
                .engines
                .iter()
                .any(|e| e.id == "secrets" && e.skip.is_none()));
            assert!(plan
                .engines
                .iter()
                .any(|e| e.id == "gitHistory" && e.skip.is_some()));
        }
        let start = || {
            let plan = worker
                .plan(
                    project,
                    Profile::Custom,
                    vec!["excluded.env".into()],
                    vec!["secrets".into()],
                )
                .unwrap();
            worker.approve(&plan.id).unwrap()
        };
        let job = wait(&store, &start(), State::Completed).await;
        let findings = &job
            .results
            .iter()
            .find(|r| r.engine == "secrets")
            .unwrap()
            .findings;
        assert_eq!(findings.len(), 1);
        let id = &findings[0].id;
        assert!(id.starts_with("secrets.password:"));
        assert_eq!(findings[0].file, "config.toml");
        assert!(!serde_json::to_string(&job).unwrap().contains(synthetic));
        assert!(store
            .review_finding(&job.id, "quality", id, Some(Review::Synthetic))
            .is_err());
        store
            .review_finding(&job.id, "secrets", id, Some(Review::FalsePositive))
            .unwrap();
        let saved = store.list_audits().unwrap().remove(0);
        let saved_secrets = saved
            .results
            .iter()
            .find(|r| r.engine == "secrets")
            .unwrap();
        assert_eq!(
            saved_secrets.findings[0].review,
            Some(Review::FalsePositive)
        );
        let restored = store.review_finding(&job.id, "secrets", id, None).unwrap();
        let restored_secrets = restored
            .results
            .iter()
            .find(|r| r.engine == "secrets")
            .unwrap();
        assert!(restored_secrets.findings[0].review.is_none());
        let second = wait(&store, &start(), State::Completed).await;
        let second_secrets = second
            .results
            .iter()
            .find(|r| r.engine == "secrets")
            .unwrap();
        assert_ne!(second_secrets.findings[0].id, *id);
        drop(worker);
        drop(store);
        for entry in fs::read_dir(tmp.path()).unwrap().flatten() {
            if entry.file_type().unwrap().is_file() {
                assert!(!fs::read(entry.path())
                    .unwrap()
                    .windows(synthetic.len())
                    .any(|w| w == synthetic.as_bytes()));
            }
        }
    });
}

#[test]
fn quality_is_opt_in_for_custom_and_bounded_for_full() {
    run(async {
        let (tmp, store, project) = fixture();
        fs::write(
            tmp.path().join("project/main.rs"),
            "// TODO: pending\n".repeat(110),
        )
        .unwrap();
        let worker = Arc::new(Orchestrator::new(store.clone(), |_| {}).unwrap());
        for profile in [Profile::Quick, Profile::Custom, Profile::Performance] {
            let plan = worker.plan(project, profile, vec![], vec![]).unwrap();
            assert_eq!(plan.engines[1].skip.as_deref(), Some("profile"));
        }
        let plan = worker.plan(project, Profile::Full, vec![], vec![]).unwrap();
        let job = wait(&store, &worker.approve(&plan.id).unwrap(), State::Partial).await;
        let quality = job.results.iter().find(|r| r.engine == "quality").unwrap();
        assert_eq!(quality.findings.len(), 100);
        assert_eq!(quality.metrics["limited"], 1);
        assert_eq!(quality.passed, 0);
    });
}

#[test]
fn stale_empty_or_unapproved_plans_cannot_run() {
    run(async {
        let (_tmp, store, project) = fixture();
        let worker = Arc::new(Orchestrator::new(store.clone(), |_| {}).unwrap());
        assert!(worker.approve("forged").is_err());
        for profile in [Profile::Performance, Profile::Custom] {
            let plan = worker.plan(project, profile, vec![], vec![]).unwrap();
            assert_eq!(plan.engines[0].skip.as_deref(), Some("profile"));
            assert!(worker.approve(&plan.id).is_err());
        }
        let plan = worker.plan(project, Profile::Deep, vec![], vec![]).unwrap();
        store
            .update_project(project, "Renamed".into(), plan.path.clone())
            .unwrap();
        assert!(worker.approve(&plan.id).is_err());
        assert!(store.list_audits().unwrap().is_empty());
    });
}

struct Probe(&'static str);

#[test]
fn stop_revokes_pending_reads_plans_and_queue_across_restart() {
    run(async {
        let (_tmp, store, project) = fixture();
        let worker = Arc::new(Orchestrator::new(store.clone(), |_| {}).unwrap());
        let manual = worker.begin_detection().unwrap();
        assert!(worker.begin_detection().is_err());
        let plan = || worker.plan(project, Profile::Quick, vec![], vec![]);
        let queued = worker.approve(&plan().unwrap().id).unwrap();
        let pending = plan().unwrap();
        worker.stop_all().unwrap();
        assert!(worker.stopped() && plan().is_err() && worker.begin_detection().is_err());
        worker.resume().unwrap();
        assert!(worker.approve(&pending.id).is_err());
        assert!(manual.run(&mut Detector::default(), project, &[]).is_err());
        wait(&store, &queued, State::Cancelled).await;
        worker.stop_all().unwrap();
        drop(worker);
        let reopened = Arc::new(Orchestrator::new(store.clone(), |_| {}).unwrap());
        assert!(reopened.stopped());
        reopened.resume().unwrap();
        reopened
            .begin_detection()
            .unwrap()
            .run(&mut Detector::default(), project, &[])
            .unwrap();
        assert_eq!(store.list_audits().unwrap().len(), 1);
    });
}

#[test]
fn marker_error_keeps_gate_closed() {
    let (_tmp, store, _) = fixture();
    fs::create_dir(store.stop_marker()).unwrap();
    let worker = Orchestrator::new(store, |_| {}).unwrap();
    assert!(worker.resume().is_err());
    assert!(worker.stopped());
}

#[test]
fn replaced_root_and_unrecognized_arguments_are_denied() {
    run(async {
        let (tmp, store, project) = fixture();
        let worker = Arc::new(Orchestrator::new(store.clone(), |_| {}).unwrap());
        for (profile, engines) in [
            (Profile::Custom, vec!["unknown".into()]),
            (Profile::Quick, vec!["inventory".into()]),
            (
                Profile::Custom,
                vec!["inventory".into(), "inventory".into()],
            ),
        ] {
            assert!(worker.plan(project, profile, vec![], engines).is_err());
        }
        let plan = worker
            .plan(project, Profile::Quick, vec![], vec![])
            .unwrap();
        fs::rename(&plan.path, tmp.path().join("original")).unwrap();
        fs::create_dir(&plan.path).unwrap();
        assert!(worker.approve(&plan.id).is_err());
        assert!(store.list_audits().unwrap().is_empty());
    });
}

impl Scanner for Probe {
    fn descriptor(&self) -> Engine {
        let mut e = Inventory.descriptor();
        e.id = self.0.into();
        if self.0 == "slow" {
            e.timeout_ms = 30;
        }
        if self.0 == "unsafe" {
            e.risk = "dynamic".into();
        }
        e
    }

    fn run(&self, ctx: Context<'_>) -> Result<Report, &'static str> {
        match self.0 {
            "panic" => panic!("test only"),
            "error" => return Err("fixture"),
            "wait" | "slow" => {
                ctx.progress(42);
                for _ in 0..1000 {
                    if ctx.cancelled() {
                        return Err("stopped");
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            _ => {}
        }
        Ok(Report {
            passed: 1,
            ..Report::default()
        })
    }
}

#[test]
fn isolated_failures_timeout_and_skips_never_pass() {
    run(async {
        let (_tmp, store, project) = fixture();
        let mut worker = Orchestrator::new(store.clone(), |_| {}).unwrap();
        worker.engines = ["panic", "error", "unsafe", "slow", "ok"]
            .into_iter()
            .map(|name| Arc::new(Probe(name)) as Arc<dyn Scanner>)
            .collect();
        let worker = Arc::new(worker);
        let plan = worker.plan(project, Profile::Full, vec![], vec![]).unwrap();
        let id = worker.approve(&plan.id).unwrap();
        let job = wait(&store, &id, State::Partial).await;
        assert_eq!(
            job.results
                .iter()
                .map(|r| (r.state, r.passed))
                .collect::<Vec<_>>(),
            [
                (State::Failed, 0),
                (State::Failed, 0),
                (State::Skipped, 0),
                (State::TimedOut, 0),
                (State::Completed, 1),
            ]
        );
    });
}

#[test]
fn concurrency_progress_and_cooperative_cancellation() {
    run(async {
        let (_tmp, store, project) = fixture();
        let mut worker = Orchestrator::new(store.clone(), |_| {}).unwrap();
        worker.engines = vec![Arc::new(Probe("wait"))];
        let worker = Arc::new(worker);
        let mut ids = vec![];
        for _ in 0..3 {
            let plan = worker
                .plan(project, Profile::Quick, vec![], vec![])
                .unwrap();
            ids.push(worker.approve(&plan.id).unwrap());
        }
        timeout(Duration::from_secs(3), async {
            while store
                .list_audits()
                .unwrap()
                .iter()
                .filter(|j| j.progress == 42)
                .count()
                != 2
            {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let queued = store
            .list_audits()
            .unwrap()
            .into_iter()
            .find(|j| j.state == State::Queued)
            .unwrap();
        assert!(matches!(
            store.remove_project(project),
            Err(AppError::ActiveAudit)
        ));
        worker.cancel(&queued.id).unwrap();
        assert!(wait(&store, &queued.id, State::Cancelled)
            .await
            .results
            .is_empty());
        worker.cancel_all();
        for id in ids {
            let job = wait(&store, &id, State::Cancelled).await;
            assert!(job.progress < 100 && job.results.iter().all(|r| r.passed == 0));
        }
    });
}

#[test]
fn recovery_keeps_completed_engines_without_restarting() {
    let (tmp, store, project) = fixture();
    let worker = Orchestrator::new(store.clone(), |_| {}).unwrap();
    let job = Job {
        id: "interrupted".into(),
        plan: worker
            .plan(project, Profile::Quick, vec![], vec![])
            .unwrap(),
        state: State::Running,
        progress: 50,
        elapsed_ms: 12,
        results: vec![Outcome {
            database_checks: vec![],
            cases: vec![],
            matrix: vec![],
            checks: vec![],
            findings: vec![],
            engine: "first".into(),
            state: State::Completed,
            metrics: BTreeMap::new(),
            passed: 1,
            elapsed_ms: 11,
            error: None,
        }],
    };
    store.create_audit(&job).unwrap();
    drop(worker);
    drop(store);
    let db = Arc::new(Store::open(&tmp.path().join("test.sqlite3")).unwrap());
    let _worker = Orchestrator::new(db.clone(), |_| {}).unwrap();
    let jobs = db.list_audits().unwrap();
    assert_eq!(jobs[0].state, State::Interrupted);
    assert_eq!(jobs[0].results[0].passed, 1);
    assert!(db.remove_project(project).is_ok());
}
