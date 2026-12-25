mod billing;
mod booking;
mod mirror;
mod post;
mod sync;
mod team;
mod turns;
mod vault;

use std::collections::HashMap;

use app::{Access, Calendar, ChangeSet, Error, Login, Profile, Session, Snapshot, Store, Subject};
use domain::{Answer, Call, Details, Event, Exception, Guest, Lang, Lock, Person, Plan, Task, Text, When};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgRow};
use sqlx::types::Json;
use sqlx::{ConnectOptions, PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

pub use vault::MasterKey;

type Tx = Transaction<'static, Postgres>;

pub struct PgStore {
    pool: PgPool,
    master: MasterKey,
}

impl PgStore {
    pub async fn connect(url: &str, master: MasterKey) -> Result<Self, Error> {
        let options: PgConnectOptions = url.parse().map_err(|_| Error::Storage("bad database address"))?;
        let pool = PgPoolOptions::new().max_connections(8).connect_with(options.disable_statement_logging()).await.map_err(hide)?;
        // After an update went wrong the previous version has to start again, although it does not know the newest migration.
        sqlx::migrate!().set_ignore_missing(true).run(&pool).await.map_err(|_| Error::Storage("migration failed"))?;
        Ok(Self { pool, master })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    async fn begin(&self, user_id: Uuid, workspace_id: Uuid) -> Result<Tx, Error> {
        // Later reads see the state of the first one, so an event never arrives without its calendar.
        let mut tx = self.pool.begin_with("begin isolation level repeatable read").await.map_err(hide)?;
        sqlx::query("select set_config('app.user_id', $1, true), set_config('app.workspace_id', $2, true), set_config('app.teams', 'on', true)")
            .bind(user_id.to_string())
            .bind(workspace_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(hide)?;
        Ok(tx)
    }
}

/// Database messages can quote whole rows, so only the kind of failure leaves this crate.
fn hide(error: sqlx::Error) -> Error {
    match error {
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => Error::NotFound,
        // 40001: another transaction changed the same row first. 40P01: two waited for each other.
        sqlx::Error::Database(db) if db.is_unique_violation() || matches!(db.code().as_deref(), Some("40001" | "40P01")) => Error::Stale,
        sqlx::Error::Database(_) => Error::Storage("query failed"),
        sqlx::Error::Io(_) | sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed => Error::Storage("database not reachable"),
        _ => Error::Storage("unexpected answer"),
    }
}

impl Store for PgStore {
    async fn ready(&self) -> Result<(), Error> {
        sqlx::query("select 1").execute(&self.pool).await.map_err(hide)?;
        Ok(())
    }

    async fn open_session(&self, Login { subject, issued_at }: &Login, client_knows: Option<Uuid>) -> Result<Session, Error> {
        let (user_id, workspace_id) = (Uuid::new_v4(), Uuid::new_v4());
        let known = "select id from app_user where issuer = $1 and subject = $2";
        let state = sqlx::query(
            "select exists (select 1 from app_user where issuer = $1 and subject = $2), (select pending or erased_at >= to_timestamp($3::float8) from erasure where issuer = $1 and subject = $2)",
        );
        let state = state.bind(&subject.issuer).bind(&subject.subject).bind(*issued_at as f64).fetch_one(&self.pool).await.map_err(hide)?;
        let (exists, erased): (bool, Option<bool>) = (state.get(0), state.get(1));
        if erased == Some(true) || (!exists && erased.is_some() && client_knows.is_some()) {
            return Err(Error::Erased);
        }
        if !exists {
            let mut tx = self.begin(user_id, workspace_id).await?;
            let created = sqlx::query("insert into app_user (id, issuer, subject, email) values ($1, $2, $3, (select email from web_session where issuer = $2 and subject = $3 and email is not null order by issued_at desc limit 1)) on conflict do nothing")
                .bind(user_id)
                .bind(&subject.issuer)
                .bind(&subject.subject)
                .execute(&mut *tx)
                .await
                .map_err(hide);
            // Another request can create the same user at this moment. If that commits after our first read, the insert fails.
            let created = match created {
                Err(Error::Stale) => false,
                other => other?.rows_affected() == 1,
            };
            if created {
                sqlx::query("insert into workspace (id) values ($1)").bind(workspace_id).execute(&mut *tx).await.map_err(hide)?;
                sqlx::query("insert into membership (workspace_id, user_id) values ($1, $2)")
                    .bind(workspace_id)
                    .bind(user_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(hide)?;
                let first = Calendar { id: Uuid::new_v4(), name: "Persönlich".into(), color: "blue".into(), visible: true, reminders: None, all_day_reminders: None, sets: vec![], connection: None, read_only: false, shared: false, version: 0 };
                insert_calendar(&mut tx, workspace_id, &first).await?;
                tx.commit().await.map_err(hide)?;
                return Ok(Session { user_id, workspace_id });
            }
        }
        let row = sqlx::query(known).bind(&subject.issuer).bind(&subject.subject).fetch_one(&self.pool).await.map_err(hide)?;
        let user_id: Uuid = row.get(0);
        let mut tx = self.begin(user_id, Uuid::nil()).await?;
        let row = sqlx::query("select w.id from membership m join workspace w on w.id = m.workspace_id where m.user_id = $1 and w.kind = 'personal' order by w.id limit 1").bind(user_id).fetch_one(&mut *tx).await.map_err(hide)?;
        Ok(Session { user_id, workspace_id: row.get(0) })
    }

    async fn speak(&self, user_id: Uuid, lang: &Lang, chosen: bool) -> Result<bool, Error> {
        let save = sqlx::query("update app_user set lang = $2 where id = $1 and (lang is null or $3) and lang is distinct from $2");
        Ok(save.bind(user_id).bind(lang.as_str()).bind(chosen).execute(&self.pool).await.map_err(hide)?.rows_affected() == 1)
    }

    async fn is_member(&self, user_id: Uuid, workspace_id: Uuid) -> Result<bool, Error> {
        let mut tx = self.begin(user_id, Uuid::nil()).await?;
        let row = sqlx::query("select 1 from membership m join workspace w on w.id = m.workspace_id where m.user_id = $1 and w.id = $2 and w.kind = 'personal'")
            .bind(user_id)
            .bind(workspace_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(hide)?;
        Ok(row.is_some())
    }

    async fn plan(&self, access: Access) -> Result<Plan, Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let own = billing::plan(&mut tx, access.workspace_id()).await?;
        let teams = sqlx::query("select w.id from membership m join workspace w on w.id = m.workspace_id where m.user_id = $1 and w.kind = 'team'").bind(access.user_id());
        let mut best = own;
        for row in teams.fetch_all(&mut *tx).await.map_err(hide)? {
            best = best.max(billing::plan(&mut tx, row.get(0)).await?);
        }
        Ok(best)
    }

    async fn snapshot(&self, access: Access) -> Result<Snapshot, Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let mut snapshot = read(&mut tx, access.workspace_id(), None).await?;
        // The user sees the events they stand for.
        snapshot.events.retain(|event| event.locked != Some(Lock::Copy));
        Ok(Snapshot { requests: booking::requests(&mut tx, access.workspace_id()).await?, mirrors: mirror::mirrors(&mut tx, access.workspace_id()).await?, connections: sync::connections(&mut tx, access.workspace_id()).await?, ..snapshot })
    }

    async fn apply(&self, access: Access, mut changes: ChangeSet) -> Result<Snapshot, Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let ids = changes.calendars.upsert.iter().map(|c| c.id).chain(changes.events.upsert.iter().map(|e| e.id)).collect();
        let first = sqlx::query("insert into operation (workspace_id, id) values ($1, $2) on conflict do nothing")
            .bind(ws)
            .bind(changes.id)
            .execute(&mut *tx)
            .await
            .map_err(hide)?;
        if first.rows_affected() == 0 {
            return read(&mut tx, ws, Some(ids)).await;
        }
        let (events, calendars) = check(&mut tx, ws, &mut changes).await?;
        // Calendars go last, so events can move out of one that is deleted in the same set.
        for event in &changes.events.delete {
            delete_event(&mut tx, ws, event.id, event.version).await?;
        }
        let gone: Vec<_> = changes.events.delete.iter().map(|event| event.id).collect();
        sync::meant(&mut tx, ws, &gone, true).await?;
        for calendar in &changes.calendars.upsert {
            if calendar.version == 0 {
                insert_calendar(&mut tx, ws, calendar).await?;
                continue;
            }
            let done = sqlx::query("update calendar set name = $4, color = $5, visible = $6, reminders = $7, all_day_reminders = $8, sets = $9, version = version + 1 where workspace_id = $1 and id = $2 and version = $3")
                .bind(ws)
                .bind(calendar.id)
                .bind(calendar.version)
                .bind(calendar.name.expose())
                .bind(&calendar.color)
                .bind(calendar.visible)
                .bind(&calendar.reminders)
                .bind(&calendar.all_day_reminders)
                .bind(&calendar.sets)
                .execute(&mut *tx)
                .await
                .map_err(hide)?;
            written(done.rows_affected())?;
        }
        for event in &changes.events.upsert {
            write_event(&mut tx, ws, event).await?;
        }
        let kept: Vec<_> = changes.events.upsert.iter().map(|event| event.id).collect();
        sync::meant(&mut tx, ws, &kept, false).await?;
        for calendar in &changes.calendars.delete {
            // Nobody sees the copies in it.
            let copies = sqlx::query("delete from event where workspace_id = $1 and calendar_id = $2 and locked = 'copy'").bind(ws).bind(calendar.id);
            copies.execute(&mut *tx).await.map_err(hide)?;
            // The user cannot have meant events that the request does not name.
            let unknown = sqlx::query("select 1 from event where workspace_id = $1 and calendar_id = $2 limit 1").bind(ws).bind(calendar.id);
            if unknown.fetch_optional(&mut *tx).await.map_err(hide)?.is_some() {
                return Err(Error::Stale);
            }
        }
        delete(&mut tx, "delete from calendar where workspace_id = $1 and id = $2 and version = $3", "select 1 from calendar where workspace_id = $1 and id = $2", ws, &changes.calendars.delete).await?;
        if !changes.calendars.delete.is_empty() {
            let left = sqlx::query("select 1 from calendar where workspace_id = $1 and connection_id is null limit 1").bind(ws).fetch_optional(&mut *tx).await.map_err(hide)?;
            left.ok_or(Error::Invalid)?;
        }
        sync::touch(&mut tx, ws, &events, &calendars).await?;
        let result = read(&mut tx, ws, Some(ids)).await?;
        tx.commit().await.map_err(hide)?;
        Ok(result)
    }

    async fn erase(&self, access: Access, subject: &Subject, pending: bool) -> Result<(), Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        team::abandon(&mut tx, access.user_id(), access.workspace_id()).await?;
        // Every table with content hangs on the workspace, and nobody else is in this one.
        sqlx::query("delete from workspace where id = $1").bind(access.workspace_id()).execute(&mut *tx).await.map_err(hide)?;
        sqlx::query("delete from app_user where id = $1").bind(access.user_id()).execute(&mut *tx).await.map_err(hide)?;
        // The browsers still have to hear that the account is gone, or they would keep what they show.
        sqlx::query("update web_session set name = null, email = null where issuer = $1 and subject = $2").bind(&subject.issuer).bind(&subject.subject).execute(&mut *tx).await.map_err(hide)?;
        sqlx::query("insert into erasure (issuer, subject, pending) values ($1, $2, $3) on conflict (issuer, subject) do update set erased_at = now(), pending = excluded.pending")
            .bind(&subject.issuer)
            .bind(&subject.subject)
            .bind(pending)
            .execute(&mut *tx)
            .await
            .map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn pending_erasures(&self) -> Result<Vec<Subject>, Error> {
        let rows = sqlx::query("select issuer, subject from erasure where pending order by erased_at").fetch_all(&self.pool).await.map_err(hide)?;
        Ok(rows.iter().map(|row| Subject { issuer: row.get(0), subject: row.get(1) }).collect())
    }

    async fn is_pending(&self, subject: &Subject) -> Result<bool, Error> {
        let found = sqlx::query("select 1 from erasure where issuer = $1 and subject = $2 and pending").bind(&subject.issuer).bind(&subject.subject);
        Ok(found.fetch_optional(&self.pool).await.map_err(hide)?.is_some())
    }

    async fn finish_erasure(&self, subject: &Subject) -> Result<(), Error> {
        // A token issued until now belongs to the sign-in that is gone.
        let done = sqlx::query("update erasure set pending = false, erased_at = now() where issuer = $1 and subject = $2 and pending");
        done.bind(&subject.issuer).bind(&subject.subject).execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn keep_sign_in(&self, key: &str, Login { subject, issued_at }: &Login, profile: &Profile) -> Result<(), Error> {
        let keep = sqlx::query("insert into web_session (key, issuer, subject, name, email, issued_at, expires_at) values (sha256(convert_to($1, 'UTF8')), $2, $3, $4, $5, $6, now() + interval '30 days')");
        let keep = keep.bind(key).bind(&subject.issuer).bind(&subject.subject).bind(&profile.name).bind(&profile.email).bind(issued_at);
        keep.execute(&self.pool).await.map_err(hide)?;
        let reach = sqlx::query("update app_user set email = $3 where issuer = $1 and subject = $2 and $3 is not null and email is distinct from $3");
        reach.bind(&subject.issuer).bind(&subject.subject).bind(&profile.email).execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn kept_sign_in(&self, key: &str) -> Result<Option<(Login, Profile)>, Error> {
        let kept = sqlx::query(
            "select issuer, subject, issued_at, name, email, coalesce(pending or erased_at >= to_timestamp(issued_at::float8), false) from web_session left join erasure using (issuer, subject) where key = sha256(convert_to($1, 'UTF8')) and expires_at > now()",
        );
        let row = kept.bind(key).fetch_optional(&self.pool).await.map_err(hide)?;
        if row.as_ref().is_some_and(|row| row.get(5)) {
            return Err(Error::Erased);
        }
        Ok(row.map(|row| (Login { subject: Subject { issuer: row.get(0), subject: row.get(1) }, issued_at: row.get(2) }, Profile { name: row.get(3), email: row.get(4) })))
    }

    async fn end_sign_in(&self, key: &str) -> Result<(), Error> {
        let end = sqlx::query("delete from web_session where key = sha256(convert_to($1, 'UTF8'))");
        end.bind(key).execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn forget_erasures(&self) -> Result<(), Error> {
        sqlx::query("delete from web_session where expires_at < now()").execute(&self.pool).await.map_err(hide)?;
        let old = sqlx::query("delete from erasure where not pending and erased_at < now() - interval '30 days'");
        old.execute(&self.pool).await.map(drop).map_err(hide)
    }
}

/// Refuses what a connected calendar does not allow. Returns the events and calendars that the changes touch.
async fn check(tx: &mut Tx, ws: Uuid, changes: &mut ChangeSet) -> Result<(Vec<Uuid>, Vec<Uuid>), Error> {
    let (upsert, gone) = (&mut changes.events.upsert, &changes.events.delete);
    let events: Vec<_> = upsert.iter().map(|e| e.id).chain(gone.iter().map(|e| e.id)).collect();
    let before: HashMap<_, _> = read(tx, ws, Some(events.clone())).await?.events.into_iter().map(|event| (event.id, event)).collect();
    let mut calendars: Vec<_> = upsert.iter().map(|e| e.calendar_id).chain(before.values().map(|e| e.calendar_id)).collect();
    calendars.extend(changes.calendars.delete.iter().map(|c| c.id));
    let linked = sqlx::query("select id, read_only from calendar where workspace_id = $1 and id = any($2) and connection_id is not null").bind(ws).bind(&calendars);
    let linked: HashMap<Uuid, bool> = linked.fetch_all(&mut **tx).await.map_err(hide)?.iter().map(|row| (row.get(0), row.get(1))).collect();
    let fixed = |event: &Event| event.locked.is_some() || linked.get(&event.calendar_id) == Some(&true);

    for event in upsert {
        let old = before.get(&event.id);
        event.locked = old.and_then(|old| old.locked);
        if old.is_some_and(|old| old.version != event.version) {
            return Err(Error::Stale);
        }
        // Colours exist only here, so they can always change.
        domain::settle(old, event);
        let same = old.is_some_and(|old| old.calendar_id == event.calendar_id && domain::same_content(old, event));
        let blocked = !same
            && if let Some(old) = old.filter(|old| old.locked == Some(Lock::Invitation)) {
                linked.get(&old.calendar_id) == Some(&true) || !domain::only_answers(old, event)
            } else {
                // Guests hear from the provider of the calendar, so it has to stay the same one.
                let moved = old.is_some_and(|old| old.calendar_id != event.calendar_id && domain::has_guests(old));
                fixed(event) || old.is_some_and(fixed) || moved || (domain::has_guests(event) && !linked.contains_key(&event.calendar_id))
            };
        if blocked || (event.task.is_some() && linked.contains_key(&event.calendar_id)) {
            return Err(Error::Invalid);
        }
    }
    // An account is disconnected as a whole.
    // Without an invitation the organizer learns that the user does not come.
    let kept = |event: &Event| if event.locked == Some(Lock::Invitation) { linked.get(&event.calendar_id) == Some(&true) } else { fixed(event) };
    if gone.iter().any(|gone| before.get(&gone.id).is_some_and(kept)) || changes.calendars.delete.iter().any(|c| linked.contains_key(&c.id)) {
        return Err(Error::Invalid);
    }
    Ok((events, calendars))
}

async fn delete_event(tx: &mut Tx, ws: Uuid, id: Uuid, version: i64) -> Result<(), Error> {
    let item = app::Versioned { id, version };
    delete(tx, "delete from event where workspace_id = $1 and id = $2 and version = $3", "select 1 from event where workspace_id = $1 and id = $2", ws, &[item]).await?;
    // If it comes back, its versions start anew.
    let forget = sqlx::query("update remote set version = 0 where workspace_id = $1 and event_id = $2").bind(ws).bind(id);
    forget.execute(&mut **tx).await.map_err(hide)?;
    booking::gone(tx, ws, id).await
}

fn written(rows: u64) -> Result<(), Error> {
    if rows == 1 { Ok(()) } else { Err(Error::Stale) }
}

/// Something already gone counts as deleted; something changed since does not.
async fn delete(tx: &mut Tx, delete: &'static str, exists: &'static str, ws: Uuid, items: &[app::Versioned]) -> Result<(), Error> {
    for item in items {
        let done = sqlx::query(delete).bind(ws).bind(item.id).bind(item.version).execute(&mut **tx).await.map_err(hide)?;
        if done.rows_affected() == 0 && sqlx::query(exists).bind(ws).bind(item.id).fetch_optional(&mut **tx).await.map_err(hide)?.is_some() {
            return Err(Error::Stale);
        }
    }
    Ok(())
}

async fn insert_calendar(tx: &mut Tx, ws: Uuid, calendar: &Calendar) -> Result<(), Error> {
    sqlx::query("insert into calendar (workspace_id, id, name, color, visible, reminders, all_day_reminders, sets) values ($1, $2, $3, $4, $5, $6, $7, $8)")
        .bind(ws)
        .bind(calendar.id)
        .bind(calendar.name.expose())
        .bind(&calendar.color)
        .bind(calendar.visible)
        .bind(&calendar.reminders)
        .bind(&calendar.all_day_reminders)
        .bind(&calendar.sets)
        .execute(&mut **tx)
        .await
        .map(drop)
        .map_err(hide)
}

async fn write_event(tx: &mut Tx, ws: Uuid, event: &Event) -> Result<(), Error> {
    let insert = "insert into event (workspace_id, id, version, calendar_id, title, location, notes, time, rule, exceptions, reminders, color, free, private, task, locked, guests, answer, organizer, call) values ($1, $2, $3 + 1, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20) returning false";
    let update = "update event set version = version + 1, calendar_id = $4, title = $5, location = $6, notes = $7, time = $8, rule = $9, exceptions = $10, reminders = $11, color = $12, free = $13, private = $14, task = $15, locked = $16, guests = $17, answer = $18, organizer = $19, call = $20 where workspace_id = $1 and id = $2 and version = $3 returning old.call is not null and new.call is null and new.location <> ''";
    // No other provider could ever make the call.
    let made = sqlx::query("select 1 from calendar c join connection n on n.workspace_id = c.workspace_id and n.id = c.connection_id where c.workspace_id = $1 and c.id = $2 and n.provider = $3");
    let call = match event.call {
        Some(call) => made.bind(ws).bind(event.calendar_id).bind(app::sync::maker_of(call)).fetch_optional(&mut **tx).await.map_err(hide)?.map(|_| call.name()),
        None => None,
    };
    let row = sqlx::query(if event.version == 0 { insert } else { update })
        .bind(ws)
        .bind(event.id)
        .bind(event.version)
        .bind(event.calendar_id)
        .bind(event.details.title.expose())
        .bind(event.details.location.expose())
        .bind(event.details.notes.expose())
        .bind(Json(&event.details.when))
        .bind(&event.rule)
        .bind(Json(&event.exceptions))
        .bind(&event.details.reminders)
        .bind(&event.details.color)
        .bind(event.details.free)
        .bind(event.details.private)
        .bind(event.task.as_ref().map(Json))
        .bind(event.locked.map(|lock| match lock {
            Lock::Invitation => "invitation",
            Lock::Guests => "guests",
            Lock::Format => "format",
            Lock::Copy => "copy",
            Lock::Foreign => "foreign",
        }))
        .bind(Json(&event.details.guests))
        .bind(event.details.answer.map(|answer| match answer {
            Answer::Open => "open",
            Answer::Accepted => "accepted",
            Answer::Tentative => "tentative",
            Answer::Declined => "declined",
        }))
        .bind(event.organizer.as_ref().map(Json))
        .bind(call)
        .fetch_optional(&mut **tx)
        .await
        .map_err(hide)?;
    // Whoever booked waits for the link, and only for that.
    let linked = row.ok_or(Error::Stale)?.get(0);
    booking::follow(tx, ws, event.id, &event.details.when, linked).await
}

/// Everything in the workspace, or only the rows with the given ids.
async fn read(tx: &mut Tx, ws: Uuid, ids: Option<Vec<Uuid>>) -> Result<Snapshot, Error> {
    let events = sqlx::query("select id, calendar_id, title, location, notes, time, rule, exceptions, reminders, color, free, private, task, locked, guests, answer, organizer, call, version from event where workspace_id = $1 and ($2::uuid[] is null or id = any($2)) order by id")
        .bind(ws)
        .bind(&ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(hide)?;
    let calendars = sqlx::query("select id, name, color, visible, reminders, all_day_reminders, sets, connection_id, read_only, shared, version from calendar where workspace_id = $1 and ($2::uuid[] is null or id = any($2)) order by created_at, id")
        .bind(ws)
        .bind(&ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(hide)?;
    Ok(Snapshot {
        calendars: calendars.iter().map(to_calendar).collect::<Result<_, _>>().map_err(hide)?,
        events: events.iter().map(to_event).collect::<Result<_, _>>().map_err(hide)?,
        connections: vec![],
        mirrors: vec![],
        requests: 0,
    })
}

fn text(row: &PgRow, column: &str) -> Result<Text, sqlx::Error> {
    Ok(row.try_get::<&str, _>(column)?.into())
}

fn to_calendar(row: &PgRow) -> Result<Calendar, sqlx::Error> {
    Ok(Calendar {
        id: row.try_get("id")?,
        name: text(row, "name")?,
        color: row.try_get("color")?,
        visible: row.try_get("visible")?,
        reminders: row.try_get("reminders")?,
        all_day_reminders: row.try_get("all_day_reminders")?,
        sets: row.try_get("sets")?,
        connection: row.try_get("connection_id")?,
        read_only: row.try_get("read_only")?,
        shared: row.try_get("shared")?,
        version: row.try_get("version")?,
    })
}

fn to_event(row: &PgRow) -> Result<Event, sqlx::Error> {
    Ok(Event {
        id: row.try_get("id")?,
        calendar_id: row.try_get("calendar_id")?,
        details: Details {
            title: text(row, "title")?,
            location: text(row, "location")?,
            notes: text(row, "notes")?,
            reminders: row.try_get("reminders")?,
            color: row.try_get("color")?,
            free: row.try_get("free")?,
            private: row.try_get("private")?,
            guests: row.try_get::<Json<Vec<Guest>>, _>("guests")?.0,
            answer: row.try_get::<Option<&str>, _>("answer")?.map(|answer| match answer {
                "accepted" => Answer::Accepted,
                "tentative" => Answer::Tentative,
                "declined" => Answer::Declined,
                _ => Answer::Open,
            }),
            when: row.try_get::<Json<When>, _>("time")?.0,
        },
        rule: row.try_get("rule")?,
        exceptions: row.try_get::<Json<Vec<Exception>>, _>("exceptions")?.0,
        task: row.try_get::<Option<Json<Task>>, _>("task")?.map(|task| task.0),
        locked: row.try_get::<Option<&str>, _>("locked")?.map(|lock| match lock {
            "invitation" => Lock::Invitation,
            "guests" => Lock::Guests,
            "copy" => Lock::Copy,
            "foreign" => Lock::Foreign,
            _ => Lock::Format,
        }),
        organizer: row.try_get::<Option<Json<Person>>, _>("organizer")?.map(|person| person.0),
        call: row.try_get::<Option<&str>, _>("call")?.and_then(Call::named),
        version: row.try_get("version")?,
    })
}
