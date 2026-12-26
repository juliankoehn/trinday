use std::collections::{BTreeMap, HashMap};

use app::mirror::{Look, Mirror, MirrorStore, Reflection, Sources};
use app::{Access, Error, Versioned};
use domain::Event;
use sqlx::Row;
use uuid::Uuid;

use crate::{PgStore, Tx, booking::lang, delete_event, hide, sync, to_event, write_event};

impl MirrorStore for PgStore {
    async fn mirror(&self, access: Access, target: Uuid, wished: &Sources) -> Result<(), Error> {
        let Sources { sources, titled, colors } = wished;
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let known = sqlx::query("select read_only from calendar where workspace_id = $1 and id = $2").bind(ws).bind(target);
        let read_only: bool = known.fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?.get(0);
        if read_only {
            // Nothing new, but the user can take away what is there.
            let new = sqlx::query("select 1 from unnest($3::uuid[]) s(id) where not exists (select 1 from mirror_source where workspace_id = $1 and target_id = $2 and source_id = s.id)");
            if new.bind(ws).bind(target).bind(sources).fetch_optional(&mut *tx).await.map_err(hide)?.is_some() {
                return Err(Error::Invalid);
            }
        }
        sqlx::query("delete from mirror_source where workspace_id = $1 and target_id = $2").bind(ws).bind(target).execute(&mut *tx).await.map_err(hide)?;
        let add = sqlx::query("insert into mirror_source (workspace_id, target_id, source_id, titled, color) select $1, $2, s.id, s.id = any($4), s.color from unnest($3::uuid[], $5::text[]) s(id, color)").bind(ws).bind(target).bind(sources).bind(titled);
        let add = add.bind(sources.iter().map(|id| colors.get(id).cloned()).collect::<Vec<_>>());
        add.execute(&mut *tx).await.map_err(hide)?;
        let job = sqlx::query("insert into mirror_job (workspace_id, user_id) values ($1, $2) on conflict (workspace_id) do update set user_id = excluded.user_id");
        job.bind(ws).bind(access.user_id()).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn unmirror(&self, access: Access, connection: Uuid) -> Result<(), Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let gone = sqlx::query("delete from mirror_source m using calendar c where m.workspace_id = $1 and c.workspace_id = $1 and c.id = m.target_id and c.connection_id = $2");
        gone.bind(ws).bind(connection).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn reflections(&self, access: Access) -> Result<Vec<Reflection>, Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        // A calendar that takes no changes at the moment keeps what it has.
        let rows = sqlx::query(
            "select c.id from calendar c
             where c.workspace_id = $1 and not c.read_only and (exists (select 1 from mirror_source m where m.workspace_id = $1 and m.target_id = c.id)
               or exists (select 1 from event e where e.workspace_id = $1 and e.calendar_id = c.id and e.locked = 'copy'))",
        );
        let mut targets: HashMap<Uuid, HashMap<Uuid, Look>> = rows.bind(ws).fetch_all(&mut *tx).await.map_err(hide)?.iter().map(|row| (row.get(0), HashMap::new())).collect();
        let rows = sqlx::query(
            "select m.target_id, m.source_id, case when m.titled then s.name end, m.color from mirror_source m join calendar s on s.workspace_id = $1 and s.id = m.source_id where m.workspace_id = $1",
        );
        for row in rows.bind(ws).fetch_all(&mut *tx).await.map_err(hide)? {
            if let Some(looks) = targets.get_mut(&row.get(0)) {
                looks.insert(row.get(1), Look { name: row.get(2), color: row.get(3) });
            }
        }
        let said = sqlx::query("select lang from app_user where id = $1").bind(access.user_id()).fetch_optional(&mut *tx).await.map_err(hide)?;
        let lang = said.and_then(|row| row.get::<Option<String>, _>(0)).map(|tag| lang(&tag));
        let mut out = vec![];
        for (target, looks) in targets {
            let sources: Vec<_> = looks.keys().copied().collect();
            let copies = events(&mut tx, "e.calendar_id = any($2) and e.locked = 'copy'", ws, &[target]).await?;
            let events = events(&mut tx, "e.calendar_id = any($2) and e.locked is distinct from 'copy'", ws, &sources).await?;
            out.push(Reflection { paused: Default::default(), target, ended: sources.is_empty(), lang: lang.clone(), looks, events, copies });
        }
        Ok(out)
    }

    async fn write_copies(&self, access: Access, upsert: Vec<Event>, delete: Vec<Versioned>) -> Result<(), Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        for copy in &upsert {
            write_event(&mut tx, ws, copy).await?;
        }
        for copy in &delete {
            delete_event(&mut tx, ws, copy.id, copy.version).await?;
        }
        let gone: Vec<_> = delete.iter().map(|copy| copy.id).collect();
        sync::meant(&mut tx, ws, &gone, true).await?;
        let events: Vec<_> = upsert.iter().map(|copy| copy.id).chain(gone).collect();
        let targets: Vec<_> = upsert.iter().map(|copy| copy.calendar_id).collect();
        sync::touch(&mut tx, ws, &events, &targets).await?;
        tx.commit().await.map_err(hide)
    }

    async fn leaving(&self, access: Access, connection: Uuid) -> Result<i64, Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let count = sqlx::query("select count(*) from remote r join calendar c on c.workspace_id = $1 and c.id = r.calendar_id where r.workspace_id = $1 and c.connection_id = $2 and r.copy");
        Ok(count.bind(ws).bind(connection).fetch_one(&mut *tx).await.map_err(hide)?.get(0))
    }

    async fn insist(&self, access: Access) -> Result<(), Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let forget = sqlx::query("update remote set refused = null where workspace_id = $1 and refused = -1 and copy returning calendar_id").bind(ws);
        let calendars: Vec<Uuid> = forget.fetch_all(&mut *tx).await.map_err(hide)?.iter().map(|row| row.get(0)).collect();
        sync::touch(&mut tx, ws, &[], &calendars).await?;
        tx.commit().await.map_err(hide)
    }

    async fn postpone(&self, access: Access) -> Result<(), Error> {
        let again = sqlx::query("update mirror_job set done_on = current_date - 1 where workspace_id = $1").bind(access.workspace_id());
        again.execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn unreflected(&self) -> Result<Vec<(Uuid, Uuid)>, Error> {
        let rows = sqlx::query("update mirror_job set done_on = current_date where done_on < current_date returning user_id, workspace_id");
        Ok(rows.fetch_all(&self.pool).await.map_err(hide)?.iter().map(|row| (row.get(0), row.get(1))).collect())
    }
}

async fn events(tx: &mut Tx, which: &'static str, ws: Uuid, calendars: &[Uuid]) -> Result<Vec<Event>, Error> {
    let query = format!("select {} from event e where e.workspace_id = $1 and {which} order by e.id", sync::EVENT);
    let rows = sqlx::query(sqlx::AssertSqlSafe(query)).bind(ws).bind(calendars).fetch_all(&mut **tx).await.map_err(hide)?;
    rows.iter().map(to_event).collect::<Result<_, _>>().map_err(hide)
}

pub(crate) async fn mirrors(tx: &mut Tx, ws: Uuid) -> Result<Vec<Mirror>, Error> {
    let rows = sqlx::query("select target_id, source_id, titled, color from mirror_source where workspace_id = $1 order by target_id, source_id").bind(ws).fetch_all(&mut **tx).await.map_err(hide)?;
    let refused = sqlx::query(
        "select r.calendar_id, count(*) from remote r join calendar c on c.workspace_id = $1 and c.id = r.calendar_id left join event e on e.workspace_id = $1 and e.id = r.event_id and e.calendar_id = r.calendar_id
         where r.workspace_id = $1 and ((e.locked = 'copy' and r.refused = e.version) or (r.copy and (r.refused = -1 or (c.read_only and not exists (select 1 from mirror_source m where m.workspace_id = $1 and m.target_id = c.id))))) group by r.calendar_id",
    );
    let mut refused: HashMap<Uuid, i64> = refused.bind(ws).fetch_all(&mut **tx).await.map_err(hide)?.iter().map(|row| (row.get(0), row.get(1))).collect();
    let mut out: Vec<Mirror> = vec![];
    for row in &rows {
        let (target, source) = (row.get(0), row.get(1));
        if out.last().is_none_or(|last| last.target != target) {
            out.push(Mirror { target, sources: vec![], titled: vec![], colors: BTreeMap::new(), refused: refused.remove(&target).unwrap_or(0) });
        }
        if let Some(last) = out.last_mut() {
            last.sources.push(source);
            last.titled.extend(row.get::<bool, _>(2).then_some(source));
            last.colors.extend(row.get::<Option<String>, _>(3).map(|color| (source, color)));
        }
    }
    // Nothing is copied there any more, but not everything could be removed.
    let mut left: Vec<_> = refused.into_iter().map(|(target, refused)| Mirror { target, sources: vec![], titled: vec![], colors: BTreeMap::new(), refused }).collect();
    left.sort_by_key(|mirror| mirror.target);
    out.append(&mut left);
    Ok(out)
}
