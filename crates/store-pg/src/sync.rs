//! Connected accounts and what they have in common with their provider.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use app::sync::{Choice, Offered, Connection, Credential, Found, Job, Known, Link, Outcome, Outgoing, Remote, Settled, State, SyncStore, Write, nearest_color};
use app::{Access, Error};
use domain::{Event, Owner, Text};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::vault::{Key, new_key, open, seal};
use crate::{PgStore, Tx, delete_event, hide, text, to_event, write_event};

pub(crate) const EVENT: &str = "e.id, e.calendar_id, e.title, e.location, e.notes, e.time, e.rule, e.exceptions, e.reminders, e.color, e.free, e.private, e.task, e.locked, e.guests, e.answer, e.organizer, e.call, e.version";

impl PgStore {
    /// The key of the user, made when it is needed first.
    pub(crate) async fn user_key(&self, tx: &mut Tx, user: Uuid) -> Result<Key, Error> {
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

/// Every account costs a place among those that are read at once.
const MOST_ACCOUNTS: i64 = 20;

impl SyncStore for PgStore {
    async fn connect(&self, access: Access, tz: &str, credential: &Credential, home: &str) -> Result<Uuid, Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let renamed = sqlx::query(
            "update connection set account = $4 where workspace_id = $1 and provider = $2 and home = $3 and server = $5
             and not exists (select 1 from connection where workspace_id = $1 and provider = $2 and account = $4 and server = $5)",
        );
        renamed.bind(ws).bind(&credential.provider).bind(home).bind(credential.account.expose()).bind(&credential.server).execute(&mut *tx).await.map_err(hide)?;
        let row = sqlx::query(
            "insert into connection (workspace_id, id, user_id, provider, account, tz, server) values ($1, $2, $3, $4, $5, $6, $7)
             on conflict (workspace_id, provider, server, account) do update set user_id = excluded.user_id, home = null, state = case when connection.synced_at is null then 'new' else 'ready' end
             returning id",
        );
        let row = row.bind(ws).bind(Uuid::new_v4()).bind(access.user_id()).bind(&credential.provider).bind(credential.account.expose()).bind(tz).bind(&credential.server);
        let id: Uuid = row.fetch_one(&mut *tx).await.map_err(hide)?.get(0);
        let count = sqlx::query("select count(*) from connection where workspace_id = $1").bind(ws);
        if count.fetch_one(&mut *tx).await.map_err(hide)?.get::<i64, _>(0) > MOST_ACCOUNTS {
            return Err(Error::Invalid);
        }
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
        let row = sqlx::query("select c.provider, c.server, c.account, s.sealed from connection c join credential s on s.workspace_id = c.workspace_id and s.connection_id = c.id where c.workspace_id = $1 and c.id = $2");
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
        Ok(Credential { provider: row.get("provider"), server: row.get("server"), account: text(&row, "account").map_err(hide)?, password: password.as_str().into() })
    }

    async fn renew(&self, access: Access, connection: Uuid, old: &Text, new: &Text) -> Result<(), Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let row = sqlx::query("select sealed from credential where workspace_id = $1 and connection_id = $2 for update").bind(ws).bind(connection);
        let Some(row) = row.fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(()) };
        let key = self.user_key(&mut tx, access.user_id()).await?;
        if open(&key, connection.as_bytes(), row.get("sealed")).as_deref() != Some(old.expose().as_bytes()) {
            return Ok(());
        }
        let sealed = seal(&key, connection.as_bytes(), new.expose().as_bytes())?;
        sqlx::query("update credential set sealed = $3 where workspace_id = $1 and connection_id = $2").bind(ws).bind(connection).bind(sealed).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn origin(&self, access: Access, connection: Uuid) -> Result<(Option<String>, Owner), Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let row = sqlx::query("select case when found_at > now() - interval '1 day' then home end, tz, account, addresses, workspace_id, array(select c.id from calendar c where c.workspace_id = $1) as calendars from connection where workspace_id = $1 and id = $2").bind(access.workspace_id()).bind(connection);
        let row = row.fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        Ok((row.get(0), to_owner(&row)))
    }

    async fn link(&self, access: Access, connection: Uuid, found: &Found) -> Result<(Vec<Link>, bool), Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        // Under a new address the user may be someone else in events that are known already.
        if let Some(addresses) = &found.addresses {
            let known = sqlx::query("select 1 from connection where workspace_id = $1 and id = $2 and addresses @> $3 and addresses <@ $3").bind(ws).bind(connection).bind(addresses);
            if known.fetch_optional(&mut *tx).await.map_err(hide)?.is_none() {
                let calendars = sqlx::query("update calendar set marker = null where workspace_id = $1 and connection_id = $2").bind(ws).bind(connection);
                calendars.execute(&mut *tx).await.map_err(hide)?;
                let events = sqlx::query(
                    "update remote r set etag = '' from calendar c where r.workspace_id = $1 and c.workspace_id = $1 and c.id = r.calendar_id and c.connection_id = $2
                     and r.etag is not null and r.raw like '%ATTENDEE%'",
                );
                events.bind(ws).bind(connection).execute(&mut *tx).await.map_err(hide)?;
            }
        }
        let home = sqlx::query(
            "update connection set home = $3, addresses = coalesce($4, addresses), found_at = case when $4 is null then found_at else now() end where workspace_id = $1 and id = $2",
        );
        let home = home.bind(ws).bind(connection).bind(&found.home).bind(&found.addresses);
        if home.execute(&mut *tx).await.map_err(hide)?.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        let paths: Vec<_> = found.calendars.iter().map(|calendar| calendar.path.as_str()).collect();
        let mut changed = false;
        for calendar in &found.calendars {
            let saved = sqlx::query(
                "insert into calendar_choice (workspace_id, id, connection_id, path, name, shared, chosen)
                 values ($1, $2, $3, $4, $5, $6, $7 or exists (select 1 from calendar where workspace_id = $1 and connection_id = $3 and path = $4))
                 on conflict (workspace_id, connection_id, path) do update set name = excluded.name, shared = excluded.shared, missing = 0
                 where (calendar_choice.name, calendar_choice.shared, calendar_choice.missing) is distinct from (excluded.name, excluded.shared, 0)",
            );
            let saved = saved.bind(ws).bind(Uuid::new_v4()).bind(connection).bind(&calendar.path).bind(name_of(calendar)).bind(calendar.shared).bind(calendar.wanted);
            changed |= saved.execute(&mut *tx).await.map_err(hide)?.rows_affected() > 0;
        }
        if found.complete {
            let missing = sqlx::query("update calendar_choice set missing = missing + 1 where workspace_id = $1 and connection_id = $2 and path <> all($3)").bind(ws).bind(connection).bind(&paths);
            missing.execute(&mut *tx).await.map_err(hide)?;
            let gone = sqlx::query("delete from calendar_choice where workspace_id = $1 and connection_id = $2 and missing >= 3").bind(ws).bind(connection);
            changed |= gone.execute(&mut *tx).await.map_err(hide)?.rows_affected() > 0;
            let missing = sqlx::query("update calendar set missing = missing + 1 where workspace_id = $1 and connection_id = $2 and path <> all($3)").bind(ws).bind(connection).bind(&paths);
            missing.execute(&mut *tx).await.map_err(hide)?;
            let gone = sqlx::query("delete from calendar where workspace_id = $1 and connection_id = $2 and missing >= 3").bind(ws).bind(connection);
            changed |= gone.execute(&mut *tx).await.map_err(hide)?.rows_affected() > 0;
        }
        // A sync that began before the user decided could have brought one back.
        let unwanted = sqlx::query("delete from calendar c using calendar_choice o where c.workspace_id = $1 and c.connection_id = $2 and o.workspace_id = $1 and o.connection_id = $2 and o.path = c.path and not o.chosen");
        changed |= unwanted.bind(ws).bind(connection).execute(&mut *tx).await.map_err(hide)?.rows_affected() > 0;
        let chosen = sqlx::query_scalar("select path from calendar_choice where workspace_id = $1 and connection_id = $2 and chosen").bind(ws).bind(connection);
        let chosen: HashSet<String> = chosen.fetch_all(&mut *tx).await.map_err(hide)?.into_iter().collect();
        for calendar in found.calendars.iter().filter(|calendar| chosen.contains(&calendar.path)) {
            // Name and colour are the user's from then on.
            let saved = sqlx::query(
                "insert into calendar (workspace_id, id, name, color, visible, connection_id, path, read_only, shared, calls) values ($1, $2, $3, $4, true, $5, $6, $7, $8, $9)
                 on conflict (workspace_id, connection_id, path) do update set read_only = excluded.read_only, shared = excluded.shared, calls = excluded.calls, missing = 0
                 where (calendar.read_only, calendar.shared, calendar.calls, calendar.missing) is distinct from (excluded.read_only, excluded.shared, excluded.calls, 0)",
            );
            let saved = saved.bind(ws).bind(Uuid::new_v4()).bind(name_of(calendar)).bind(calendar.color.as_deref().map_or("blue", nearest_color)).bind(connection);
            let saved = saved.bind(&calendar.path).bind(!calendar.writable).bind(calendar.shared).bind(calendar.calls);
            changed |= saved.execute(&mut *tx).await.map_err(hide)?.rows_affected() > 0;
        }
        let rows = sqlx::query("select id, path, marker, read_only from calendar where workspace_id = $1 and connection_id = $2 and missing = 0 order by created_at, id");
        let rows = rows.bind(ws).bind(connection).fetch_all(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)?;
        let link = |row: &PgRow| Link { calendar: row.get("id"), path: row.get("path"), marker: row.get("marker"), read_only: row.get("read_only") };
        Ok((rows.iter().map(link).collect(), changed))
    }

    async fn choose(&self, access: Access, connection: Uuid, calendar: Uuid, chosen: bool) -> Result<(), Error> {
        let waiting = if chosen { vec![] } else { self.outgoing(access, connection).await? };
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let path = sqlx::query_scalar("update calendar_choice set chosen = $4 where workspace_id = $1 and connection_id = $2 and id = $3 returning path");
        let path: String = path.bind(ws).bind(connection).bind(calendar).bind(chosen).fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        if !chosen {
            let used = sqlx::query(
                "select exists (select 1 from booking_offer where workspace_id = $1 and calendar_id = c.id) or exists (select 1 from mirror_source where workspace_id = $1 and target_id = c.id)
                   or exists (select 1 from remote where workspace_id = $1 and calendar_id = c.id and copy), c.id
                 from calendar c where c.workspace_id = $1 and c.connection_id = $2 and c.path = $3",
            );
            if let Some(row) = used.bind(ws).bind(connection).bind(&path).fetch_optional(&mut *tx).await.map_err(hide)? {
                if row.get(0) {
                    return Err(Error::Refused);
                }
                let id: Uuid = row.get(1);
                if waiting.iter().any(|item| item.calendar == id) {
                    return Err(Error::Stale);
                }
                sqlx::query("delete from calendar where workspace_id = $1 and id = $2").bind(ws).bind(id).execute(&mut *tx).await.map_err(hide)?;
            }
        }
        // Without working credentials it has to wait.
        let due = sqlx::query("update sync_job set due_at = now() where workspace_id = $1 and connection_id = $2 and due_at <> 'infinity'").bind(ws).bind(connection);
        due.execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn lost(&self, access: Access) -> Result<Vec<(Uuid, Owner, Known)>, Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let copies = sqlx::query("update remote r set deleted = true where workspace_id = $1 and not deleted and copy and not exists (select 1 from event e where e.workspace_id = $1 and e.id = r.event_id)");
        copies.bind(ws).execute(&mut *tx).await.map_err(hide)?;
        let rows = sqlx::query(
            "select c.id, n.tz, n.account, n.addresses, n.workspace_id, array(select o.id from calendar o where o.workspace_id = $1) as calendars, r.path, r.etag, r.raw, r.event_id, r.copy from remote r
             join calendar c on c.workspace_id = $1 and c.id = r.calendar_id join connection n on n.workspace_id = $1 and n.id = c.connection_id
             where r.workspace_id = $1 and r.raw is not null and r.event_id is not null and not r.deleted
               and not exists (select 1 from event e where e.workspace_id = $1 and e.id = r.event_id)",
        );
        let known = |row: &PgRow| (row.get("id"), to_owner(row), Known { remote: to_remote(row, row.get("path")), event: None });
        let lost = rows.bind(ws).fetch_all(&mut *tx).await.map_err(hide)?.iter().map(known).collect();
        tx.commit().await.map_err(hide)?;
        Ok(lost)
    }

    async fn etags(&self, access: Access, calendar: Uuid) -> Result<HashMap<String, Option<String>>, Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let rows = sqlx::query("select path, case when event_id is null then coalesce(etag, '') else etag end from remote where workspace_id = $1 and calendar_id = $2").bind(access.workspace_id()).bind(calendar);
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
            let saved = matches!(write, Write::Save(_));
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
            let Some(Remote { etag, raw, event_id, copy, .. }) = remote else {
                sqlx::query("delete from remote where workspace_id = $1 and calendar_id = $2 and path = $3").bind(ws).bind(calendar).bind(path).execute(&mut *tx).await.map_err(hide)?;
                continue;
            };
            sqlx::query(
                "insert into remote (workspace_id, calendar_id, path, etag, raw, event_id, version, unreadable, copy) values ($1, $2, $3, $4, $5, $6, $7, $8, $10)
                 on conflict (workspace_id, calendar_id, path) do update
                 set etag = excluded.etag, raw = excluded.raw, event_id = excluded.event_id, version = excluded.version, unreadable = excluded.unreadable, copy = excluded.copy, refused = null, deleted = remote.deleted and not $9",
            )
            .bind(ws)
            .bind(calendar)
            .bind(path)
            .bind(etag)
            .bind(raw.as_ref().map(|raw| raw.expose().replace('\0', "")))
            .bind(event_id)
            .bind(version.unwrap_or(0))
            .bind(unreadable)
            .bind(saved)
            .bind(copy)
            .execute(&mut *tx)
            .await
            .map_err(hide)?;
        }
        crate::booking::find_again(&mut tx, ws).await?;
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
            "select {EVENT}, c.id as calendar, c.path as calendar_path, c.read_only, r.path as remote_path, r.etag, r.raw, r.event_id, r.copy,
               (select o.raw from remote o where o.workspace_id = $1 and o.event_id = e.id and o.calendar_id <> c.id and o.raw is not null limit 1) as origin
             from calendar c join event e on e.workspace_id = c.workspace_id and e.calendar_id = c.id
             left join remote r on r.workspace_id = c.workspace_id and r.calendar_id = c.id and r.event_id = e.id
             where c.workspace_id = $1 and c.connection_id = $2 and c.missing = 0
               and (r.path is null or (r.version <> e.version and r.refused is distinct from e.version))
             order by e.locked is not distinct from 'copy', (r.etag is null) desc, e.id"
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
                read_only: row.get("read_only"),
            });
        }
        // Something moved to another account stays until it has arrived there.
        let deleted = "select c.id as calendar, c.path as calendar_path, c.read_only, r.path as remote_path, r.etag, r.raw, r.event_id, r.copy
             from remote r join calendar c on c.workspace_id = r.workspace_id and c.id = r.calendar_id
             left join event e on e.workspace_id = r.workspace_id and e.id = r.event_id
             left join calendar o on o.workspace_id = e.workspace_id and o.id = e.calendar_id
             where c.workspace_id = $1 and c.connection_id = $2 and c.missing = 0 and r.event_id is not null and r.refused is distinct from -1
               and case when e.id is null then r.deleted else o.id <> c.id and (o.connection_id is null
                 or exists (select 1 from remote n where n.workspace_id = $1 and n.calendar_id = o.id and n.event_id = e.id and n.etag is not null)) end";
        for row in sqlx::query(deleted).bind(ws).bind(connection).fetch_all(&mut *tx).await.map_err(hide)? {
            let remote = to_remote(&row, row.get("remote_path"));
            out.push(Outgoing { calendar: row.get("calendar"), calendar_path: row.get("calendar_path"), event: None, remote: Some(remote), origin: None, read_only: row.get("read_only") });
        }
        Ok(out)
    }

    async fn reserve(&self, access: Access, calendar: Uuid, event: Uuid, path: &str) -> Result<bool, Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        // Whoever deletes the event waits for this note, and then finds it.
        let here = sqlx::query("select 1 from event where workspace_id = $1 and id = $2 and calendar_id = $3 for share").bind(access.workspace_id()).bind(event).bind(calendar);
        if here.fetch_optional(&mut *tx).await.map_err(hide)?.is_none() {
            return Ok(false);
        }
        let done = sqlx::query("insert into remote (workspace_id, calendar_id, path, event_id, copy) select $1, $2, $3, id, locked is not distinct from 'copy' from event where workspace_id = $1 and id = $4").bind(access.workspace_id()).bind(calendar).bind(path).bind(event);
        done.execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)?;
        Ok(true)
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
             where r.workspace_id = $1 and c.connection_id = $2 and e.id = $3 and r.refused = e.version and e.locked is distinct from 'copy'",
        );
        let row = row.bind(ws).bind(connection).bind(event).fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        let (calendar, path): (Uuid, String) = (row.get(0), row.get(1));
        let known = find_known(&mut tx, ws, calendar, &[path]).await?.pop().ok_or(Error::NotFound)?;
        Ok((calendar, known))
    }

    async fn found(&self, access: Access, connection: Uuid, event: Uuid) -> Result<(Event, String), Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let row = sqlx::query(
            "select c.id, r.path from remote r join event e on e.workspace_id = r.workspace_id and e.id = r.event_id and e.calendar_id = r.calendar_id
             join calendar c on c.workspace_id = r.workspace_id and c.id = r.calendar_id
             where r.workspace_id = $1 and c.connection_id = $2 and e.id = $3 and r.etag is not null and not r.copy and not r.deleted",
        );
        let row = row.bind(ws).bind(connection).bind(event).fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        let (calendar, path): (Uuid, String) = (row.get(0), row.get(1));
        let known = find_known(&mut tx, ws, calendar, &[path.clone()]).await?.pop().ok_or(Error::NotFound)?;
        Ok((known.event.ok_or(Error::NotFound)?, path))
    }

    async fn take(&self, access: Access, connection: Uuid, lease: Duration) -> Result<Option<Job>, Error> {
        let (workspace, user) = (access.workspace_id(), access.user_id());
        let row = sqlx::query(
            "update sync_job set busy_until = now() + make_interval(secs => $3) where workspace_id = $1 and connection_id = $2 and coalesce(busy_until <= now(), true) returning failures",
        );
        let row = row.bind(workspace).bind(connection).bind(lease.as_secs_f64()).fetch_optional(&self.pool).await.map_err(hide)?;
        Ok(row.map(|row| Job { workspace, user, connection, failures: row.get(0) }))
    }

    async fn due(&self, lease: Duration, most: usize) -> Result<Vec<Job>, Error> {
        let rows = sqlx::query(
            "update sync_job j set busy_until = now() + make_interval(secs => $1)
             from (select workspace_id, connection_id from sync_job where due_at <= now() and coalesce(busy_until <= now(), true) order by due_at limit $2 for update skip locked) d
             where j.workspace_id = d.workspace_id and j.connection_id = d.connection_id returning j.workspace_id, j.user_id, j.connection_id, j.failures",
        );
        let rows = rows.bind(lease.as_secs_f64()).bind(most as i64);
        let job = |row: &PgRow| Job { workspace: row.get(0), user: row.get(1), connection: row.get(2), failures: row.get(3) };
        Ok(rows.fetch_all(&self.pool).await.map_err(hide)?.iter().map(job).collect())
    }

    async fn release(&self, job: &Job) -> Result<(), Error> {
        let done = sqlx::query("update sync_job set busy_until = null where workspace_id = $1 and connection_id = $2").bind(job.workspace).bind(job.connection);
        done.execute(&self.pool).await.map(drop).map_err(hide)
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
            "update sync_job set failures = $3, due_at = case when $4 then 'infinity' when $5::float8 is null then due_at else now() + make_interval(secs => $5) end where workspace_id = $1 and connection_id = $2 and not ($4 and due_at <= now())",
        );
        let due = due.bind(job.workspace).bind(job.connection).bind(failures).bind(state == "signIn").bind(pause.map(|pause| pause.as_secs_f64()));
        // The user may have entered a new password meanwhile: then the refusal was about the old one.
        if due.execute(&mut *tx).await.map_err(hide)?.rows_affected() == 0 {
            return Ok(false);
        }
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
        // Also here, because nobody uses the credentials of a disconnected account any more.
        let old = sqlx::query("delete from credential_access where workspace_id = $1 and at < now() - interval '90 days'").bind(access.workspace_id());
        old.execute(&mut *tx).await.map_err(hide)?;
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

/// Notes whether the user deleted the events, so that they have to go at the provider too.
pub(crate) async fn meant(tx: &mut Tx, ws: Uuid, events: &[Uuid], deleted: bool) -> Result<(), Error> {
    let note = sqlx::query("update remote set deleted = $3 where workspace_id = $1 and event_id = any($2) and deleted <> $3").bind(ws).bind(events).bind(deleted);
    note.execute(&mut **tx).await.map(drop).map_err(hide)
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

fn name_of(calendar: &Offered) -> String {
    let name: String = calendar.name.expose().chars().filter(|c| !c.is_control()).take(100).collect();
    if name.trim().is_empty() { "Kalender".into() } else { name.trim().into() }
}

pub(crate) async fn connections(tx: &mut Tx, ws: Uuid) -> Result<Vec<Connection>, Error> {
    let choices = sqlx::query("select connection_id, id, name, shared, chosen from calendar_choice where workspace_id = $1 order by shared, lower(name), id");
    let mut calendars: HashMap<Uuid, Vec<Choice>> = HashMap::new();
    for row in choices.bind(ws).fetch_all(&mut **tx).await.map_err(hide)? {
        let choice = Choice { id: row.get("id"), name: text(&row, "name").map_err(hide)?, shared: row.get("shared"), chosen: row.get("chosen") };
        calendars.entry(row.get("connection_id")).or_default().push(choice);
    }
    let rows = sqlx::query(
        "select n.id, n.provider, n.server, n.account, n.state, extract(epoch from n.synced_at)::bigint as synced_at,
           array(select e.id from calendar c join remote r on r.workspace_id = $1 and r.calendar_id = c.id join event e on e.workspace_id = $1 and e.id = r.event_id and e.calendar_id = c.id
                 where c.workspace_id = $1 and c.connection_id = n.id and r.refused = e.version and e.locked is distinct from 'copy' order by e.id) as refused,
           (select count(*) from calendar c join remote r on r.workspace_id = $1 and r.calendar_id = c.id where c.workspace_id = $1 and c.connection_id = n.id and r.unreadable) as unreadable
         from connection n where n.workspace_id = $1 order by n.created_at, n.id",
    );
    let mut connection = |row: &PgRow| {
        let id = row.try_get("id")?;
        Ok(Connection {
            id,
            calendars: calendars.remove(&id).unwrap_or_default(),
            provider: row.try_get("provider")?,
            server: row.try_get("server")?,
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
    rows.bind(ws).fetch_all(&mut **tx).await.map_err(hide)?.iter().map(&mut connection).collect::<Result<_, _>>().map_err(hide)
}

/// The name of the account is an address too, and serves until the provider names others.
fn to_owner(row: &PgRow) -> Owner {
    let mut addresses: Vec<String> = row.get("addresses");
    let account = row.get::<&str, _>("account").to_lowercase();
    if account.contains('@') && !addresses.contains(&account) {
        addresses.push(account);
    }
    Owner { tz: row.get("tz"), addresses, mark: row.get::<Uuid, _>("workspace_id").to_string(), calendars: row.get("calendars") }
}

fn to_remote(row: &PgRow, path: String) -> Remote {
    Remote { path, etag: row.get("etag"), raw: row.get::<Option<&str>, _>("raw").map(Text::from), event_id: row.get("event_id"), copy: row.get("copy") }
}

async fn find_known(tx: &mut Tx, ws: Uuid, calendar: Uuid, paths: &[String]) -> Result<Vec<Known>, Error> {
    let query = format!(
        "select r.path as remote_path, r.etag, r.raw, r.event_id, r.copy, (e.id is not null) as here, {EVENT}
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
