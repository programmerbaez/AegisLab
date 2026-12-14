# CI/CD

GitHub Actions runs the locked workspace checks on pushes, pull requests, and manual dispatches. The native compile/check matrix uses macOS 13 and Windows; it does not produce installers or signed application bundles.

The workflow runs `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked`, `cargo test --workspace --locked`, and `cargo check --workspace --locked`, plus the frontend checks `npm ci`, `npm run lint`, `npm run typecheck`, `npm run test:reports`, and `npm run build`. Dependency validation uses Cargo's locked metadata and `npm ls --all`; it does not install audit tools, contact external audit services, or run `npm audit`.

The frontend `dist/` output is uploaded as a CI artifact for inspection only. There is no release/publish automation, signing, secrets access, or artifact of the native application.

Required platform prerequisites and local build instructions are documented in [BUILD.md](BUILD.md). Tauri packaging and cross-compilation are out of scope for this workflow.

Phase 20's comparison is pairwise over persisted jobs for the same project. A finding absent from a later run is marked resolved only when its engine was planned and completed without error; two snapshots cannot establish reappearance. The comparison key uses engine/rule ID, normalized path (line-independent), and CWE or normalized description, so rule/path changes may produce added/resolved classifications. Historical rule/configuration/database versions, dependency/performance/stability trends, and arbitrary release gates are not yet persisted or implemented.

The workflow does not run the optional external scanners against repository code, does not upload source or audit findings, and does not publish a CLI or native app. The current application has no headless CLI or incremental audit mode. Local Git metadata/diff integration, release policy configuration, and comparison graphs remain pending.
