# Security controls

What we do to protect data, sorted by the technological controls of ISO/IEC 27001:2022, Annex A.8, each with a link to the place where you can check it. The descriptions are ours, not the text of the standard.

This is not a certificate, and nobody outside has audited it. The list holds what this repository can show. It says nothing about the other controls, because much of the standard is about organisation and not about code.

`scripts/check-controls` runs with every pull request and fails when a file named here is gone.

| Control | What we do | Evidence |
| --- | --- | --- |
| 8.3 Access to information | The database itself keeps workspaces apart with row-level security, also for the role of our server. Teams have two roles. Programs with an AI get only the rights a person gave them, and lose them at once when disconnected. | [policies](../crates/store-pg/migrations/0001_init.sql), [roles](../crates/app/src/team.rs), [test: access](../crates/server/tests/api.rs), [test: teams](../crates/server/tests/team.rs), [test: assistants](../crates/server/tests/assistant.rs) |
| 8.4 Access to source code | Everyone may read the code. Changes reach `main` only through a pull request whose tests pass. | [checks](../.github/workflows/check.yml) |
| 8.5 Secure authentication | There are no passwords. People sign in with Google or with a link that works once, for ten minutes and only in the browser that asked for it. Attempts are limited. | [sign-in](../deploy/README.md#signing-in), [limits](../crates/app/src/attempts.rs), [test: links](../crates/server/tests/link.rs) |
| 8.8 Vulnerabilities | Trivy looks at the packages and the server image with every change and once a week. Dependabot proposes updates. Reports come in privately and have deadlines. | [policy](../SECURITY.md), [scan](../.github/workflows/scan.yml), [updates](../.github/dependabot.yml) |
| 8.9 Configuration | The whole server is described here and built as one image. Nothing changes while it runs, a change is a new image. The images we build on are fixed by their hash. | [system](../deploy/image/trinday.yml), [containers](../deploy/image/Dockerfile), [firewall](../deploy/firewall.json) |
| 8.10 Deletion | People delete their account themselves, here and at the sign-in service. Backups are gone after 28 days, and restoring one does not bring deleted accounts back. | [test: deletion](../crates/server/tests/erasure.rs), [backup](../deploy/image/ops/backup), [restore](../deploy/image/ops/restore) |
| 8.11 Masking | Logs hold the kind of request, its result and its duration, but no titles, addresses, contents or tokens. | [test: logs](../crates/server/tests/logs.rs) |
| 8.13 Backup | Every night the server writes copies that only a key outside the server opens. Each new image has to make and restore one before it is released. | [backup](../deploy/image/ops/backup), [rehearsal](../scripts/rehearse) |
| 8.17 Clocks | The server keeps its time with NTP. | [system](../deploy/image/trinday.yml) |
| 8.18 Powerful tools | The server has no shell to log in to. Over SSH it knows a short list of commands. | [commands](../deploy/image/ops/command), [SSH](../deploy/image/ops/sshd_config) |
| 8.19 Software on the server | The server installs only images that are signed and newer. If one does not work, the version before comes back. | [update](../deploy/image/ops/update), [rehearsal](../scripts/rehearse) |
| 8.20 Networks | Only the web server and SSH can be reached from outside. | [firewall](../deploy/firewall.json), [web server](../deploy/image/Caddyfile) |
| 8.22 Separate networks | The database and the backups have no network at all. What manages the sign-in service cannot be reached from outside. | [system](../deploy/image/trinday.yml), [web server](../deploy/image/Caddyfile) |
| 8.24 Cryptography | Credentials of calendars are encrypted with AES-256-GCM and a key for each person. Connections use TLS, backups are encrypted with age, releases are signed. | [credentials](../crates/store-pg/src/vault.rs), [web server](../deploy/image/Caddyfile), [backup](../deploy/image/ops/backup), [release](../.github/workflows/main.yml) |
| 8.25 Development | Every change runs the tests. Every release carries a bill of materials and a proof of where it was built. | [checks](../.github/workflows/check.yml), [release](../.github/workflows/main.yml), [bill of materials](../scripts/scan) |
| 8.27 Architecture | Each service runs read-only in a container of its own, as a user of its own and with few privileges. The app in the browser runs only its own scripts. | [system](../deploy/image/trinday.yml), [web server](../deploy/image/Caddyfile) |
| 8.29 Security tests | Tests try to read the data of others, leak into the logs, and install images that are broken or wrongly signed. | [test: access](../crates/server/tests/api.rs), [test: logs](../crates/server/tests/logs.rs), [rehearsal](../scripts/rehearse) |
| 8.31 Separate environments | Development has a database and keys of its own. A server built for release does not start with the sign-in for development. | [setup](../scripts/dev-setup), [start](../crates/server/src/main.rs) |
| 8.32 Changes | Changes are collected in a changelog and released together. The image starts in a virtual machine first, and a person approves each release. | [changelog](../CHANGELOG.md), [release](../.github/workflows/main.yml), [rehearsal](../scripts/rehearse) |
| 8.33 Test data | Tests use invented data and stand-ins for the other services, never data of real people. | [stand-ins](../crates/server/tests/common/fake.rs), [sign-in](../scripts/test-signin) |
| 8.34 Tests and audits | Tests run against an installation of one's own, never against the service. | [policy](../SECURITY.md#what-to-test), [rehearsal](../scripts/rehearse) |
