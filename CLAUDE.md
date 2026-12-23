# Kalender-App

Mit dem Nutzer auf Deutsch sprechen. Code, Kommentare und Commits sind Englisch.

Entwurf und Entscheidungen: `docs/superpowers/specs/2026-12-23-calendar-design.md`.

## Harte Regeln für Ressourcen (gelten immer, auch für Subagenten)

Der Rechner hat 59 GB RAM und 915 GB Platte, und es laufen viele Claude-Sitzungen parallel. Ist der RAM voll, beendet Linux zuerst die Claude-App und nicht den Compiler, und alle Sitzungen brechen mitten in der Arbeit ab. Diese Regeln gehen deshalb vor Geschwindigkeit.

### Vor jedem schweren Lauf (Build, Tests, Lint über das ganze Projekt)
1. Prüfe `df -h /` und `free -g`.
2. Unter 60 GB freier Platte oder unter 12 GB verfügbarem RAM startest du nichts Schweres. Sag dem Nutzer stattdessen, was belegt ist.

### Immer nur ein schwerer Prozess
3. Nie zwei Cargo-Läufe gleichzeitig: entweder der Watcher läuft oder ein manueller Lauf, nicht beides.
4. Subagenten starten keine Builds und keine Tests. Sie lesen, schreiben und melden zurück; gebaut wird einmal, in der Hauptsitzung.
5. Höchstens zwei Subagenten gleichzeitig.

### Rust
6. Ein einziger target-Ordner für das ganze Projekt, keine Git-Worktrees, kein zweites Checkout.
7. Ab dem ersten Commit in `.cargo/config.toml` und `Cargo.toml`: begrenzte Parallelität (`jobs = 6`), im dev-Profil `debug = "line-tables-only"` und für Abhängigkeiten `debug = false`.
8. Jeder Cargo-Aufruf läuft mit einer RAM-Obergrenze von 16 GB über systemd (`systemd-run --user --scope -p MemoryMax=16G -p MemorySwapMax=2G …`), am besten über ein kleines Wrapper-Skript im Repo. Dass die Grenze greift, wurde am 23.12.2026 geprüft.
9. Builds im Watch-Modus (bacon oder cargo-watch), nicht bei jeder Änderung von Hand neu bauen.
10. Gezielt testen: nur das geänderte Crate oder der betroffene Test, nicht bei jeder Änderung der ganze Workspace.
11. Keine Release-Builds und kein `tauri build`, außer der Nutzer bittet darum.
12. Der target-Ordner darf höchstens 25 GB groß werden. Liegt er darüber, räumst du ihn auf (`cargo clean` oder cargo-sweep), ohne zu fragen. Das gilt nur für den target-Ordner dieses Projekts.

### Frontend
13. Genau ein Dev-Server. Starte keinen zweiten, wenn schon einer läuft.
14. pnpm als Paketmanager, ein `node_modules` im Repo.

### Prozesse und Aufräumen
15. Alles, was du startest (Watcher, Dev-Server, Backend, Tauri-Fenster, Container), beendest du am Ende deines Turns wieder, außer der Nutzer will es weiter benutzen. Keine verwaisten Prozesse.
16. Du beendest nur Prozesse, die du selbst gestartet hast, und löschst nichts außerhalb dieses Projekts.
17. Docker nur, wenn es nötig ist (zum Beispiel für die Datenbank), und dann mit Speichergrenze pro Container.

### Wenn etwas schiefgeht
18. Bricht ein Lauf mit „killed“ oder „no space left on device“ ab, startest du ihn nicht einfach neu. Miss zuerst Platte und RAM, sag dem Nutzer die Ursache und behebe sie.
19. Wird eine dieser Regeln zum Hindernis, hältst du an und fragst. Du lockerst sie nicht selbst.

## Arbeitsweise
- Keine Git-Worktrees, ein PR pro Repo. Solange es kein Origin gibt, wird direkt auf `main` gearbeitet.
- Passwörter und Tokens trägt der Nutzer selbst ein, auch das app-spezifische Apple-Passwort und die OAuth-Anmeldungen.
- Jeder neue externe Dienst wird vor dem Einbau mit dem Nutzer abgestimmt.
- Keine Termininhalte, Zugangsdaten oder Tokens in Logs, Fehlermeldungen oder Telemetrie.
- UI mit ui-sdk: den Skill `ui-sdk` nutzen und die installierte Doku lesen, nicht aus dem Gedächtnis arbeiten.
