//! Connected accounts and what they have in common with their provider.

use std::collections::HashMap;
use std::time::Duration;

use app::sync::{Connection, Credential, Found, Job, Known, Link, Outcome, Outgoing, Remote, Settled, State, SyncStore, Write, nearest_color};
use app::{Access, Error};
use domain::{Event, Text};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::vault::{Key, new_key, open, seal};
use crate::{PgStore, Tx, delete_event, hide, text, to_event, write_event};

const EVENT: &str = "e.id, e.calendar_id, e.title, e.location, e.notes, e.time, e.rule, e.exceptions, e.reminders, e.color, e.free, e.private, e.task, e.locked, e.version";

impl PgStore {
    /// The key of the user, made when it is needed first.
    async fn user_key(&self, tx: &mut Tx, user: Uuid) -> Result<Key, Error> {
        let find = "select sealed from user_key where user_id = $1";
        if let Some(row) = sqlx::query(find).bind(user).fetch_optional(&mut **tx).await.map_err(hide)? {
            let key = open(self.master.key(), user.as_bytes(), row.get(0)).and_then(|key| key.try_into().ok());
            return key.ok_or(Error::Storage("a user key cannot be opened with this master key"));
        }
        let key = new_key()?;
        let sealed = seal(self.master.key(), user.as_bytes(), &key)?;
        sqlx::query("insert into user_key (user_id, sealed) values ($1, $2)").bind(user).bind(sealed).execute(&mut **tx).await.map_err(hide)?;
        Ok(key)
    }
}

impl SyncStore for PgStore {
    async fn connect(&self, access: Access, provider: &str, tz: &str, credential: &Credential) -> Result<Uuid, Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let row = sqlx::query(
            "insert into connection (workspace_id, id, user_id, provider, account, tz) values ($1, $2, $3, $4, $5, $6)
             on conflict (workspace_id, provider, account) do update set user_id = excluded.user_id, home = null, state = case when connection.synced_at is null then 'new' else 'ready' end
             returning id",
        );
        let row = row.bind(ws).bind(Uuid::new_v4()).bind(access.user_id()).bind(provider).bind(credential.account.expose()).bind(tz);
        let id: Uuid = row.fetch_one(&mut *tx).await.map_err(hide)?.get(0);
        let key = self.user_key(&mut tx, access.user_id()).await?;
        let sealed = seal(&key, id.as_bytes(), credential.password.expose().as_bytes())?;
        sqlx::query("insert into credential (workspace_id, connection_id, sealed) values ($1, $2, $3) on conflict (workspace_id, connection_id) do update set sealed = excluded.sealed")
            .bind(ws)
            .bind(id)
            .bind(sealed)
            .execute(&mut *tx)
            .await
            .map_err(hide)?;
        sqlx::query("insert into sync_job (workspace_id, connection_id, user_id) values ($1, $2, $3) on conflict (workspace_id, connection_id) do update set user_id = excluded.user_id, due_at = now(), failures = 0")
            .bind(ws)
            .bind(id)
            .bind(access.user_id())
            .execute(&mut *tx)
            .await
            .map_err(hide)?;
        tx.commit().await.map_err(hide)?;
        Ok(id)
    }

    async fn disconnect(&self, access: Access, connection: Uuid) -> Result<(), Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let done = sqlx::query("delete from connection where workspace_id = $1 and id = $2").bind(access.workspace_id()).bind(connection);
        if done.execute(&mut *tx).await.map_err(hide)?.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        tx.commit().await.map_err(hide)
    }

    async fn credential(&self, access: Access, connection: Uuid, purpose: &'static str) -> Result<Credential, Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let row = sqlx::query("select c.account, s.sealed from connection c join credential s on s.workspace_id = c.workspace_id and s.connection_id = c.id where c.workspace_id = $1 and c.id = $2");
        let row = row.bind(ws).bind(connection).fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        sqlx::query("insert into credential_access (workspace_id, connection_id, purpose) values ($1, $2, $3)")
            .bind(ws)
            .bind(connection)
            .bind(purpose)
            .execute(&mut *tx)
            .await
            .map_err(hide)?;
        sqlx::query("delete from credential_access where workspace_id = $1 and at < now() - interval '90 days'").bind(ws).execute(&mut *tx).await.map_err(hide)?;
        let key = self.user_key(&mut tx, access.user_id()).await?;
        // Without the note there is no password.
        tx.commit().await.map_err(hide)?;
        let password = open(&key, connection.as_bytes(), row.get("sealed")).and_then(|password| String::from_utf8(password).ok());
        let password = password.ok_or(Error::Storage("a credential cannot be opened"))?;
        Ok(Credential { account: text(&row, "account").map_err(hide)?, password: password.as_str().into() })
    }

    async fn origin(&self, access: Access, connection: Uuid) -> Result<(Option<String>, String), Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let row = sqlx::query("select home, tz from connection where workspace_id = $1 and id = $2").bind(access.workspace_id()).bind(connection);
        let row = row.fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        Ok((row.get(0), row.get(1)))
    }

    async fn link(&self, access: Access, connection: Uuid, found: &Found) -> Result<(Vec<Link>, bool), Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let home = sqlx::query("update connection set home = $3 where workspace_id = $1 and id = $2").bind(ws).bind(connection).bind(&found.home);
        if home.execute(&mut *tx).await.map_err(hide)?.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        let paths: Vec<_> = found.calendars.iter().map(|calendar| calendar.path.as_str()).collect();
        let gone = sqlx::query("delete from calendar where workspace_id = $1 and connection_id = $2 and path <> all($3)").bind(ws).bind(connection).bind(&paths);
        let mut changed = gone.execute(&mut *tx).await.map_err(hide)?.rows_affected() > 0;
        for calendar in &found.calendars {
            let name: String = calendar.name.expose().chars().filter(|c| !c.is_control()).take(100).collect();
            let name = if name.trim().is_empty() { "Kalender" } else { name.trim() };
            // Name and colour are the user's from then on.
            let saved = sqlx::query(
                "insert into calendar (workspace_id, id, name, color, visible, connection_id, path, read_only, shared) values ($1, $2, $3, $4, true, $5, $6, $7, $8)
                 on conflict (workspace_id, connection_id, path) do update set read_only = excluded.read_only, shared = excluded.shared
                 where (calendar.read_only, calendar.shared) is distinct from (excluded.read_only, excluded.shared)",
            );
            let saved = saved.bind(ws).bind(Uuid::new_v4()).bind(name).bind(calendar.color.as_deref().map_or("blue", nearest_color)).bind(connection);
            let saved = saved.bind(&calendar.path).bind(!calendar.writable).bind(calendar.shared);
            changed |= saved.execute(&mut *tx).await.map_err(hide)?.rows_affected() > 0;
        }
        let rows = sqlx::query("select id, path, marker, read_only from calendar where workspace_id = $1 and connection_id = $2 order by created_at, id");
        let rows = rows.bind(ws).bind(connection).fetch_all(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)?;
        let link = |row: &PgRow| Link { calendar: row.get("id"), path: row.get("path"), marker: row.get("marker"), read_only: row.get("read_only") };
        Ok((rows.iter().map(link).collect(), changed))
    }

    async fn etags(&self, access: Access, calendar: Uuid) -> Result<HashMap<String, Option<String>>, Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let rows = sqlx::query("select path, etag from remote where workspace_id = $1 and calendar_id = $2").bind(access.workspace_id()).bind(calendar);
        Ok(rows.fetch_all(&mut *tx).await.map_err(hide)?.iter().map(|row| (row.get(0), row.get(1))).collect())
    }

    async fn known(&self, access: Access, calendar: Uuid, paths: &[String]) -> Result<Vec<Known>, Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        find_known(&mut tx, access.workspace_id(), calendar, paths).await
    }

    async fn settle(&self, access: Access, calendar: Uuid, settled: Vec<Settled>) -> Result<bool, Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        // Disconnected or no longer shared meanwhile.
        let found = sqlx::query("select 1 from calendar where workspace_id = $1 and id = $2").bind(ws).bind(calendar);
        found.fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        let mut changed = false;
        for Settled { path, write, remote, synced, unreadable } in settled {
            let mut version = synced;
            match write {
                Write::Nothing => {}
                Write::Save(event) => {
                    write_event(&mut tx, ws, &event).await?;
                    version = synced.map(|_| event.version + 1);
                    changed = true;
                }
                Write::Delete { id, version } => {
                    delete_event(&mut tx, ws, id, version).await?;
                    changed = true;
                }
            }
            let Some(Remote { etag, raw, event_id, .. }) = remote else {
                sqlx::query("delete from remote where workspace_id = $1 and calendar_id = $2 and path = $3").bind(ws).bind(calendar).bind(path).execute(&mut *tx).await.map_err(hide)?;
                continue;
            };
            sqlx::query(
                "insert into remote (workspace_id, calendar_id, path, etag, raw, event_id, version, unreadable) values ($1, $2, $3, $4, $5, $6, $7, $8)
                 on conflict (workspace_id, calendar_id, path) do update
                 set etag = excluded.etag, raw = excluded.raw, event_id = excluded.event_id, version = excluded.version, unreadable = excluded.unreadable, refused = null",
            )
            .bind(ws)
            .bind(calendar)
            .bind(path)
            .bind(etag)
            .bind(raw.as_ref().map(|raw| raw.expose().replace('\0', "")))
            .bind(event_id)
            .bind(version.unwrap_or(0))
            .bind(unreadable)
            .execute(&mut *tx)
            .await
            .map_err(hide)?;
        }
        tx.commit().await.map_err(hide)?;
        Ok(changed)
    }

    async fn mark(&self, access: Access, calendar: Uuid, marker: Option<&str>) -> Result<(), Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let done = sqlx::query("update calendar set marker = $3 where workspace_id = $1 and id = $2").bind(access.workspace_id()).bind(calendar).bind(marker);
        done.execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn outgoing(&self, access: Access, connection: Uuid) -> Result<Vec<Outgoing>, Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let changed = format!(
            "select {EVENT}, c.id as calendar, c.path as calendar_path, r.path as remote_path, r.etag, r.raw, r.event_id,
               (select o.raw from remote o where o.workspace_id = $1 and o.event_id = e.id and o.calendar_id <> c.id and o.raw is not null limit 1) as origin
             from calendar c join event e on e.workspace_id = c.workspace_id and e.calendar_id = c.id
             left join remote r on r.workspace_id = c.workspace_id and r.calendar_id = c.id and r.event_id = e.id
             where c.workspace_id = $1 and c.connection_id = $2 and not c.read_only
               and (r.path is null or (r.version <> e.version and r.refused is distinct from e.version))
             order by (r.etag is null) desc, e.id"
        );
        let mut out = vec![];
        for row in sqlx::query(sqlx::AssertSqlSafe(changed)).bind(ws).bind(connection).fetch_all(&mut *tx).await.map_err(hide)? {
            let remote = row.get::<Option<String>, _>("remote_path").map(|path| to_remote(&row, path));
            out.push(Outgoing {
                calendar: row.get("calendar"),
                calendar_path: row.get("calendar_path"),
                event: Some(to_event(&row).map_err(hide)?),
                remote,
                origin: row.get::<Option<&str>, _>("origin").map(Text::from),
            });
        }
        // Something moved to another account stays until it has arrived there.
        let deleted = "select c.id as calendar, c.path as calendar_path, r.path as remote_path, r.etag, r.raw, r.event_id
             from remote r join calendar c on c.workspace_id = r.workspace_id and c.id = r.calendar_id
             where c.workspace_id = $1 and c.connection_id = $2 and not c.read_only and r.event_id is not null and r.refused is distinct from -1
               and not exists (select 1 from event e where e.workspace_id = $1 and e.id = r.event_id and e.calendar_id = c.id)
               and not exists (
                 select 1 from event e join calendar o on o.workspace_id = e.workspace_id and o.id = e.calendar_id and o.connection_id is not null
                 where e.workspace_id = $1 and e.id = r.event_id
                   and not exists (select 1 from remote n where n.workspace_id = $1 and n.calendar_id = o.id and n.event_id = e.id and n.etag is not null))";
        for row in sqlx::query(deleted).bind(ws).bind(connection).fetch_all(&mut *tx).await.map_err(hide)? {
            let remote = to_remote(&row, row.get("remote_path"));
            out.push(Outgoing { calendar: row.get("calendar"), calendar_path: row.get("calendar_path"), event: None, remote: Some(remote), origin: None });
        }
        Ok(out)
    }

    async fn reserve(&self, access: Access, calendar: Uuid, event: Uuid, path: &str) -> Result<(), Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let done = sqlx::query("insert into remote (workspace_id, calendar_id, path, event_id) values ($1, $2, $3, $4)").bind(access.workspace_id()).bind(calendar).bind(path).bind(event);
        done.execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn refuse(&self, access: Access, calendar: Uuid, path: &str, version: Option<i64>) -> Result<(), Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let done = sqlx::query("update remote set refused = $4 where workspace_id = $1 and calendar_id = $2 and path = $3").bind(access.workspace_id()).bind(calendar).bind(path).bind(version.unwrap_or(-1));
        done.execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn synced(&self, access: Access, calendar: Uuid, path: &str, version: i64) -> Result<(), Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let done = sqlx::query("update remote set version = $4, refused = null where workspace_id = $1 and calendar_id = $2 and path = $3").bind(access.workspace_id()).bind(calendar).bind(path).bind(version);
        done.execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn refused(&self, access: Access, connection: Uuid, event: Uuid) -> Result<(Uuid, Known), Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let row = sqlx::query(
            "select c.id, r.path from remote r join event e on e.workspace_id = r.workspace_id and e.id = r.event_id and e.calendar_id = r.calendar_id
             join calendar c on c.workspace_id = r.workspace_id and c.id = r.calendar_id
             where r.workspace_id = $1 and c.connection_id = $2 and e.id = $3 and r.refused = e.version",
        );
        let row = row.bind(ws).bind(connection).bind(event).fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        let (calendar, path): (Uuid, String) = (row.get(0), row.get(1));
        let known = find_known(&mut tx, ws, calendar, &[path]).await?.pop().ok_or(Error::NotFound)?;
        Ok((calendar, known))
    }

    async fn due(&self) -> Result<Vec<Job>, Error> {
        let rows = sqlx::query("select workspace_id, user_id, connection_id, failures from sync_job where due_at <= now() order by due_at limit 20");
        let job = |row: &PgRow| Job { workspace: row.get(0), user: row.get(1), connection: row.get(2), failures: row.get(3) };
        Ok(rows.fetch_all(&self.pool).await.map_err(hide)?.iter().map(job).collect())
    }

    async fn start(&self, job: &Job, next: Duration) -> Result<(), Error> {
        let done = sqlx::query("update sync_job set due_at = now() + make_interval(secs => $3) where workspace_id = $1 and connection_id = $2").bind(job.workspace).bind(job.connection).bind(next.as_secs_f64());
        done.execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn finish(&self, job: &Job, outcome: Outcome) -> Result<bool, Error> {
        let mut tx = self.begin(job.user, job.workspace).await?;
        let (state, failures, pause) = match outcome {
            Outcome::Done => ("ready", 0, None),
            Outcome::SignIn => ("signIn", 0, None),
            Outcome::Failed { pause } => ("unavailable", job.failures + 1, Some(pause)),
        };
        let due = sqlx::query(
            "update sync_job set failures = $3, due_at = case when $4 then 'infinity' when $5::float8 is null then due_at else now() + make_interval(secs => $5) end where workspace_id = $1 and connection_id = $2",
        );
        let due = due.bind(job.workspace).bind(job.connection).bind(failures).bind(state == "signIn").bind(pause.map(|pause| pause.as_secs_f64()));
        due.execute(&mut *tx).await.map_err(hide)?;
        let old = sqlx::query("select state from connection where workspace_id = $1 and id = $2 for update").bind(job.workspace).bind(job.connection);
        let Some(old) = old.fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(false) };
        // A short outage is nobody's business.
        let state = if state == "unavailable" && failures < 3 { old.get(0) } else { state };
        sqlx::query("update connection set state = $3, synced_at = case when $4 then now() else synced_at end where workspace_id = $1 and id = $2")
            .bind(job.workspace)
            .bind(job.connection)
            .bind(state)
            .bind(failures == 0 && state == "ready")
            .execute(&mut *tx)
            .await
            .map_err(hide)?;
        let changed = old.get::<&str, _>(0) != state;
        tx.commit().await.map_err(hide)?;
        Ok(changed)
    }

    async fn hurry(&self, access: Access, idle: Duration) -> Result<(), Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let done = sqlx::query(
            "update sync_job j set due_at = now() from connection c where j.workspace_id = $1 and c.workspace_id = $1 and c.id = j.connection_id
             and j.failures = 0 and j.due_at > now() and j.due_at <> 'infinity' and c.synced_at < now() - make_interval(secs => $2)",
        );
        done.bind(access.workspace_id()).bind(idle.as_secs_f64()).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn retry(&self, access: Access, connection: Uuid) -> Result<(), Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let known = sqlx::query("select 1 from connection where workspace_id = $1 and id = $2").bind(ws).bind(connection);
        known.fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        let forget = sqlx::query("update remote r set refused = null from calendar c where r.workspace_id = $1 and c.workspace_id = $1 and c.id = r.calendar_id and c.connection_id = $2 and r.refused is not null");
        forget.bind(ws).bind(connection).execute(&mut *tx).await.map_err(hide)?;
        // Without working credentials there is nothing to try.
        let due = sqlx::query("update sync_job set due_at = now() where workspace_id = $1 and connection_id = $2 and due_at <> 'infinity'").bind(ws).bind(connection);
        due.execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }
}

/// Makes the accounts due whose events or calendars a change set touched.
pub(crate) async fn touch(tx: &mut Tx, ws: Uuid, events: &[Uuid], calendars: &[Uuid]) -> Result<(), Error> {
    sqlx::query(
        "update sync_job j set due_at = now() where j.workspace_id = $1 and j.failures = 0 and j.due_at <> 'infinity' and exists (
           select 1 from calendar c where c.workspace_id = $1 and c.connection_id = j.connection_id and (c.id = any($3)
             or exists (select 1 from remote r where r.workspace_id = $1 and r.calendar_id = c.id and r.event_id = any($2))))",
    )
    .bind(ws)
    .bind(events)
    .bind(calendars)
    .execute(&mut **tx)
    .await
    .map(drop)
    .map_err(hide)
}

pub(crate) async fn connections(tx: &mut Tx, ws: Uuid) -> Result<Vec<Connection>, Error> {
    let rows = sqlx::query(
        "select n.id, n.provider, n.account, n.state, extract(epoch from n.synced_at)::bigint as synced_at,
           array(select e.id from calendar c join remote r on r.workspace_id = $1 and r.calendar_id = c.id join event e on e.workspace_id = $1 and e.id = r.event_id and e.calendar_id = c.id
                 where c.workspace_id = $1 and c.connection_id = n.id and r.refused = e.version order by e.id) as refused,
           (select count(*) from calendar c join remote r on r.workspace_id = $1 and r.calendar_id = c.id where c.workspace_id = $1 and c.connection_id = n.id and r.unreadable) as unreadable
         from connection n where n.workspace_id = $1 order by n.created_at, n.id",
    );
    let connection = |row: &PgRow| {
        Ok(Connection {
            id: row.try_get("id")?,
            provider: row.try_get("provider")?,
            account: text(row, "account")?,
            state: match row.try_get("state")? {
                "new" => State::New,
                "signIn" => State::SignIn,
                "unavailable" => State::Unavailable,
                _ => State::Ready,
            },
            synced_at: row.try_get("synced_at")?,
            refused: row.try_get("refused")?,
            unreadable: row.try_get("unreadable")?,
        })
    };
    rows.bind(ws).fetch_all(&mut **tx).await.map_err(hide)?.iter().map(connection).collect::<Result<_, _>>().map_err(hide)
}

fn to_remote(row: &PgRow, path: String) -> Remote {
    Remote { path, etag: row.get("etag"), raw: row.get::<Option<&str>, _>("raw").map(Text::from), event_id: row.get("event_id") }
}

async fn find_known(tx: &mut Tx, ws: Uuid, calendar: Uuid, paths: &[String]) -> Result<Vec<Known>, Error> {
    let query = format!(
        "select r.path as remote_path, r.etag, r.raw, r.event_id, (e.id is not null) as here, {EVENT}
         from remote r left join event e on e.workspace_id = r.workspace_id and e.id = r.event_id
         where r.workspace_id = $1 and r.calendar_id = $2 and r.path = any($3)"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(query)).bind(ws).bind(calendar).bind(paths).fetch_all(&mut **tx).await.map_err(hide)?;
    let known = |row: &PgRow| {
        let event: Option<Event> = if row.get("here") { Some(to_event(row)?) } else { None };
        Ok(Known { remote: to_remote(row, row.get("remote_path")), event })
    };
    rows.iter().map(known).collect::<Result<_, _>>().map_err(hide)
}
