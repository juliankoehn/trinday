//! Teams: who belongs to one, who may change it, and that nobody sees a calendar through it.
mod common;

use common::*;
use serde_json::{Value, json};
use sqlx::Executor;
use store_pg::PgStore;
use uuid::Uuid;

impl User<'_> {
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let (status, body) = send(self.api, Some(self.token), method, &format!("/api/workspaces/{}/{path}", self.workspace), body).await;
        (status.as_u16(), body)
    }
    async fn found(&self) -> String {
        let (status, team) = self.call("POST", "teams", Some(json!({ "name": "Praxis Nord", "own": "Ada" }))).await;
        assert_eq!((status, &team["role"]), (200, &json!("admin")));
        team["id"].as_str().unwrap().into()
    }
    async fn team(&self, team: &str) -> (u16, Value) {
        self.call("GET", &format!("teams/{team}"), None).await
    }
    async fn ask(&self, team: &str, command: Value) -> (u16, Value) {
        self.call("POST", &format!("teams/{team}"), Some(command)).await
    }
    async fn invite(&self, team: &str, email: &str, role: &str) -> (u16, Value) {
        self.ask(team, json!({ "action": "invite", "email": email, "role": role, "lang": "de" })).await
    }
    async fn key(&self, team: &str, role: &str) -> String {
        let (status, view) = self.invite(team, &format!("{}@example.com", Uuid::new_v4()), role).await;
        assert_eq!(status, 200);
        view["key"].as_str().unwrap().into()
    }
    async fn join(&self, key: &str) -> (u16, Value) {
        self.call("POST", "invitation", Some(json!({ "key": key, "name": "Ben" }))).await
    }
    async fn me(&self, team: &str) -> String {
        let (_, view) = self.team(team).await;
        view["members"].as_array().unwrap().iter().find(|one| one["you"] == true).unwrap()["id"].as_str().unwrap().into()
    }
}
fn roles(view: &Value) -> Vec<(&str, &str)> {
    view["members"].as_array().unwrap().iter().map(|one| (one["name"].as_str().unwrap(), one["role"].as_str().unwrap())).collect()
}
async fn past(change: &str, team: &str) {
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let mut tx = store.pool().begin().await.unwrap();
    sqlx::query("select set_config('app.workspace_id', $1, true)").bind(team).execute(&mut *tx).await.unwrap();
    tx.execute(sqlx::query(sqlx::AssertSqlSafe(change.to_owned()))).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_team_is_no_calendar() {
    let (api, a, b) = api().await;
    let (ada, ben) = (User::open(&api, &a).await, User::open(&api, &b).await);
    let team = ada.found().await;
    assert_eq!(ben.join(&ada.key(&team, "admin").await).await.0, 200);
    assert_eq!(ada.change(json!({ "events": { "upsert": [ada.event("Arzt")] } })).await.0, 200);

    for (user, others) in [(&ada, &ben.workspace), (&ben, &ada.workspace), (&ada, &team), (&ben, &team)] {
        for (method, path, body) in [
            ("GET", "snapshot", None),
            ("GET", "live", None),
            ("GET", "booking", None),
            ("GET", "teams", None),
            ("DELETE", "account", None),
            ("POST", "changes", Some(json!({ "id": Uuid::new_v4() }))),
        ] {
            assert_eq!(send(&api, Some(user.token), method, &format!("/api/workspaces/{others}/{path}"), body).await.0, 404, "{method} {path}");
        }
    }
    let seen = [ben.team(&team).await.1.to_string(), ben.call("GET", "teams", None).await.1.to_string(), ben.snapshot().await.to_string()].concat();
    assert!(!seen.contains("Arzt") && !seen.contains(&ada.workspace) && !seen.contains(&ada.calendar));
}

#[tokio::test]
async fn strangers_find_nothing() {
    let (api, a, b) = api().await;
    let (ada, eve) = (User::open(&api, &a).await, User::open(&api, &b).await);
    let team = ada.found().await;
    let before = ada.team(&team).await;
    assert_eq!(eve.team(&team).await, eve.team(&Uuid::new_v4().to_string()).await);
    assert_eq!(eve.team(&team).await.0, 404);
    // Also their own calendars are no team.
    assert_eq!(ada.team(&ada.workspace).await.0, 404);
    let me = ada.me(&team).await;
    for command in [json!({ "action": "delete" }), json!({ "action": "leave" }), json!({ "action": "remove", "id": me }), json!({ "action": "callMe", "name": "x" })] {
        assert_eq!(eve.ask(&team, command).await.0, 404);
    }
    assert_eq!(eve.invite(&team, "eve@example.com", "admin").await.0, 404);
    assert_eq!(eve.call("GET", "teams", None).await, (200, json!([])));
    assert_eq!(ada.team(&team).await, before);
}

#[tokio::test]
async fn members_change_nothing() {
    let (api, a, b) = api().await;
    let (ada, ben) = (User::open(&api, &a).await, User::open(&api, &b).await);
    let team = ada.found().await;
    assert_eq!(ben.join(&ada.key(&team, "member").await).await.1["role"], "member");
    ada.key(&team, "member").await;
    let (one, two) = (ada.me(&team).await, ben.me(&team).await);
    for command in [
        json!({ "action": "rename", "name": "x" }),
        json!({ "action": "setRole", "id": two, "role": "admin" }),
        json!({ "action": "remove", "id": one }),
        json!({ "action": "withdraw", "id": one }),
        json!({ "action": "delete" }),
    ] {
        assert_eq!(ben.ask(&team, command).await, (403, json!({ "error": "refused" })));
    }
    assert_eq!(ben.invite(&team, "x@example.com", "admin").await.0, 403);
    let view = ben.team(&team).await.1;
    assert_eq!(roles(&view), [("Ada", "admin"), ("Ben", "member")]);
    assert_eq!(view["invitations"], json!([]), "only for administrators");
    assert_eq!(ada.team(&team).await.1["invitations"].as_array().unwrap().len(), 1);

    assert_eq!(roles(&ben.ask(&team, json!({ "action": "callMe", "name": "Benno" })).await.1)[1].0, "Benno");
    assert_eq!(ben.ask(&team, json!({ "action": "leave" })).await, (200, Value::Null));
    assert_eq!(ben.team(&team).await.0, 404);
    assert_eq!(roles(&ada.team(&team).await.1), [("Ada", "admin")]);
}

#[tokio::test]
async fn there_is_always_an_administrator() {
    let (api, a, b) = api().await;
    let (ada, ben) = (User::open(&api, &a).await, User::open(&api, &b).await);
    let team = ada.found().await;
    let (one, demote) = (ada.me(&team).await, |id: &str| json!({ "action": "setRole", "id": id, "role": "member" }));
    assert_eq!(ada.ask(&team, demote(&one)).await.0, 422);
    assert_eq!(ada.ask(&team, json!({ "action": "leave" })).await.0, 422);
    assert_eq!(ada.ask(&team, json!({ "action": "remove", "id": one })).await.0, 422);

    ben.join(&ada.key(&team, "admin").await).await;
    let two = ben.me(&team).await;
    for _ in 0..10 {
        // Both step down at the same moment.
        let (first, second) = tokio::join!(ada.ask(&team, demote(&one)), ben.ask(&team, demote(&two)));
        assert!([first.0, second.0].contains(&200) && [first.0, second.0].iter().any(|status| [409, 422].contains(status)), "{} {}", first.0, second.0);
        let left = if first.0 == 200 { (&ben, &one) } else { (&ada, &two) };
        assert_eq!(left.0.ask(&team, json!({ "action": "setRole", "id": left.1, "role": "admin" })).await.0, 200);
    }
    assert_eq!(ben.ask(&team, json!({ "action": "remove", "id": one })).await.0, 200);
    assert_eq!(ada.team(&team).await.0, 404);
    assert_eq!(ben.ask(&team, json!({ "action": "delete" })).await, (200, Value::Null));
    assert_eq!(ben.call("GET", "teams", None).await.1, json!([]));
}

#[tokio::test]
async fn signing_in_leads_to_the_own_calendar() {
    let (api, a, _) = api().await;
    let ada = User::open(&api, &a).await;
    // Ids are random, so some of these come before that of the calendar.
    for _ in 0..8 {
        ada.found().await;
    }
    assert_eq!(User::open(&api, &a).await.workspace, ada.workspace);
    assert_eq!(ada.call("GET", "teams", None).await.1.as_array().unwrap().len(), 8);
}

#[tokio::test]
async fn an_invitation_works_once() {
    let (api, a, b) = api().await;
    let (ada, ben) = (User::open(&api, &a).await, User::open(&api, &b).await);
    let team = ada.found().await;
    let key = ada.key(&team, "member").await;
    assert!(ada.team(&team).await.1["key"].is_null(), "nobody can ask for it again");
    // Looking does not use it up.
    for _ in 0..2 {
        assert_eq!(ben.call("POST", "invitation", Some(json!({ "key": key }))).await, (200, json!({ "team": "Praxis Nord" })));
    }
    // Someone who is in stays what they are, and the link is spent.
    assert_eq!(ada.join(&key).await.1["role"], "admin");
    assert_eq!(roles(&ada.team(&team).await.1), [("Ada", "admin")]);
    assert_eq!(ben.join(&key).await.0, 404);

    let key = ada.key(&team, "member").await;
    let (first, second) = tokio::join!(ben.join(&key), ada.join(&key));
    assert_eq!([first.0, second.0].iter().filter(|status| **status == 200).count(), 1);
    for wrong in ["", "x", &team] {
        assert_eq!(ben.join(wrong).await.0, 404);
    }
}

#[tokio::test]
async fn an_invitation_ends() {
    let (api, a, b) = api().await;
    let (ada, ben) = (User::open(&api, &a).await, User::open(&api, &b).await);
    let team = ada.found().await;
    let old = ada.key(&team, "member").await;
    past("update invitation set expires_at = now()", &team).await;
    assert_eq!(ben.join(&old).await.0, 404);
    assert_eq!(ada.team(&team).await.1["invitations"], json!([]));

    let (_, first) = ada.invite(&team, "cem@example.com", "member").await;
    let (_, second) = ada.invite(&team, "cem@example.com", "admin").await;
    assert_eq!(second["invitations"].as_array().unwrap().len(), 1);
    assert_eq!(ben.join(first["key"].as_str().unwrap()).await.0, 404, "a newer one replaced it");
    assert_eq!(ada.ask(&team, json!({ "action": "withdraw", "id": second["invitations"][0]["id"] })).await.0, 200);
    assert_eq!(ben.join(second["key"].as_str().unwrap()).await.0, 404);

    // What someone handed out ends with their role.
    ben.join(&ada.key(&team, "admin").await).await;
    let from_ben = ben.key(&team, "admin").await;
    assert_eq!(ada.ask(&team, json!({ "action": "setRole", "id": ben.me(&team).await, "role": "member" })).await.0, 200);
    assert_eq!(ben.join(&from_ben).await.0, 404);
}

#[tokio::test]
async fn a_team_has_room_for_fifty() {
    let (api, a, _) = api().await;
    let ada = User::open(&api, &a).await;
    let team = ada.found().await;
    past(&format!("insert into invitation (workspace_id, id, email, role, key, invited_by, lang) select '{team}', gen_random_uuid(), n || '@example.com', 'member', sha256(convert_to(gen_random_uuid()::text, 'UTF8')), (select user_id from membership where workspace_id = '{team}'), 'de' from generate_series(1, 49) n"), &team).await;
    assert_eq!(ada.invite(&team, "one@example.com", "member").await, (429, json!({ "error": "tooMany" })));
    // A new one for someone who has one already takes no more room.
    assert_eq!(ada.invite(&team, "7@example.com", "member").await.0, 200);
}

#[tokio::test]
async fn names_and_addresses_have_to_make_sense() {
    let (api, a, _) = api().await;
    let ada = User::open(&api, &a).await;
    let team = ada.found().await;
    for name in ["", " ", "a\nb", &"x".repeat(61)] {
        assert_eq!(ada.call("POST", "teams", Some(json!({ "name": name, "own": "Ada" }))).await.0, 422);
        assert_eq!(ada.ask(&team, json!({ "action": "rename", "name": name })).await.0, 422);
    }
    for name in ["https://x.example", "WWW.example.com", "a\u{202e}b"] {
        assert_eq!(ada.ask(&team, json!({ "action": "callMe", "name": name })).await.0, 422);
    }
    assert_eq!(ada.ask(&team, json!({ "action": "callMe", "name": "Zoë O’Neill 👩‍⚕️" })).await.0, 200);
    for email in ["", "a", "a@b\r\nBcc: c@d", "A@example.com"] {
        assert_eq!(ada.invite(&team, email, "member").await.0, 422);
    }
    assert_eq!(ada.invite(&team, "a@example.com", "owner").await.0, 422);
}

#[tokio::test]
async fn nobody_belongs_to_more_than_twenty() {
    let (api, a, b) = api().await;
    let (ada, ben) = (User::open(&api, &a).await, User::open(&api, &b).await);
    let mut team = String::new();
    for _ in 0..19 {
        team = ada.found().await;
    }
    let one = || ada.call("POST", "teams", Some(json!({ "name": "a", "own": "a" })));
    let all = tokio::join!(one(), one(), one());
    assert!([all.0.0, all.1.0, all.2.0].iter().filter(|status| **status == 200).count() <= 1);
    let _ = one().await;
    assert_eq!(ada.call("GET", "teams", None).await.1.as_array().unwrap().len(), 20);
    assert_eq!(one().await.0, 429);
    let other = ben.found().await;
    assert_eq!(ada.join(&ben.key(&other, "member").await).await.0, 429);
    assert_eq!(ada.join(&ada.key(&team, "member").await).await.0, 200, "they are in that one already");
}

/// After an update went wrong the version before teams runs again, with these queries.
#[tokio::test]
async fn the_version_before_teams_never_sees_one() {
    let (api, a, _) = api().await;
    let ada = User::open(&api, &a).await;
    for _ in 0..8 {
        ada.found().await;
    }
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let mut tx = store.pool().begin().await.unwrap();
    let user: Uuid = sqlx::query_scalar("select id from app_user where subject = $1").bind(&a).fetch_one(&mut *tx).await.unwrap();
    sqlx::query("select set_config('app.user_id', $1, true), set_config('app.workspace_id', $2, true)").bind(user.to_string()).bind(Uuid::nil().to_string()).execute(&mut *tx).await.unwrap();
    let seen: Vec<Uuid> = sqlx::query_scalar("select workspace_id from membership").fetch_all(&mut *tx).await.unwrap();
    assert_eq!(seen, [ada.workspace.parse::<Uuid>().unwrap()]);
}
