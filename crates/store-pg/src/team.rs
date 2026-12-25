use std::time::Duration;

use app::team::{Command, Draft, Founding, Invited, Job, MOST_PEOPLE, MOST_TEAMS, Member, Role, Seat, Team, TeamStore, View};
use app::{Access, Error};
use domain::Text;
use sqlx::Row;
use uuid::Uuid;

use crate::booking::lang;
use crate::turns::step_into;
use crate::vault::{open, seal};
use crate::{PgStore, Tx, hide, text};

fn role(name: &str) -> Role {
    if name == "admin" { Role::Admin } else { Role::Member }
}
fn word(role: Role) -> &'static str {
    match role {
        Role::Admin => "admin",
        Role::Member => "member",
    }
}

/// Everything after this happens in the team, and nobody else changes it before the end of the transaction.
pub(crate) async fn enter(tx: &mut Tx, team: Uuid) -> Result<(), Error> {
    sqlx::query("select set_config('app.workspace_id', $1, true)").bind(team.to_string()).execute(&mut **tx).await.map_err(hide)?;
    let turn = sqlx::query("update workspace set revision = revision + 1 where id = $1 and kind = 'team'").bind(team).execute(&mut **tx).await.map_err(hide)?;
    if turn.rows_affected() == 1 { Ok(()) } else { Err(Error::NotFound) }
}

/// Fails when nobody could administer the team any more.
async fn administered(tx: &mut Tx, team: Uuid) -> Result<(), Error> {
    let left = sqlx::query("select 1 from membership where workspace_id = $1 and role = 'admin' limit 1").bind(team);
    left.fetch_optional(&mut **tx).await.map_err(hide)?.map(drop).ok_or(Error::Invalid)
}

async fn withdraw_all_of(tx: &mut Tx, team: Uuid, user: Uuid) -> Result<(), Error> {
    let withdraw = sqlx::query("delete from invitation where workspace_id = $1 and invited_by = $2").bind(team).bind(user);
    withdraw.execute(&mut **tx).await.map(drop).map_err(hide)
}

async fn remove(tx: &mut Tx, team: Uuid, user: Uuid) -> Result<(), Error> {
    let gone = sqlx::query("delete from membership where workspace_id = $1 and user_id = $2").bind(team).bind(user).execute(&mut **tx).await.map_err(hide)?;
    if gone.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    withdraw_all_of(tx, team, user).await?;
    administered(tx, team).await
}

/// Fails while someone still has bookings of the team ahead. An event they changed by hand stays theirs. Ends in the team.
async fn nothing_open(tx: &mut Tx, team: Uuid, user: Uuid) -> Result<(), Error> {
    // Nobody gives them another one from here on, see `still_in`.
    sqlx::query("select 1 from membership where workspace_id = $1 and user_id = $2 for update").bind(team).bind(user).execute(&mut **tx).await.map_err(hide)?;
    for (own, event) in open_of(tx, team, user).await?.into_iter().map(|(_, own, event)| (own, event)) {
        step_into(tx, own).await?;
        let kept = sqlx::query("select 1 from event where workspace_id = $1 and id = $2 and (locked is not null or rule is not null)").bind(own).bind(event);
        let kept = kept.fetch_optional(&mut **tx).await.map_err(hide)?;
        step_into(tx, team).await?;
        kept.ok_or(Error::Stale)?;
    }
    Ok(())
}

/// The bookings of a team that someone still has ahead, with their workspace and the event. Call it in the team.
pub(crate) async fn open_of(tx: &mut Tx, team: Uuid, user: Uuid) -> Result<Vec<(Uuid, Uuid, Option<Uuid>)>, Error> {
    let open = sqlx::query("select id, workspace_id, event_id from booking where team_id = $1 and user_id = $2 and starts_at > now() and (status = 'pending' or status = 'accepted' and gone_at is null) order by starts_at, id");
    let rows = open.bind(team).bind(user).fetch_all(&mut **tx).await.map_err(hide)?;
    Ok(rows.iter().map(|row| (row.get(0), row.get(1), row.get(2))).collect())
}

/// Before an account goes. Its teams go on with whoever is left, or go too. Ends outside of any team.
pub(crate) async fn abandon(tx: &mut Tx, user: Uuid, own: Uuid) -> Result<(), Error> {
    let teams = sqlx::query("select w.id from membership m join workspace w on w.id = m.workspace_id where m.user_id = $1 and w.kind = 'team' order by w.id").bind(user);
    for row in teams.fetch_all(&mut **tx).await.map_err(hide)? {
        let team: Uuid = row.get(0);
        enter(tx, team).await?;
        let others = sqlx::query("select user_id, role from membership where workspace_id = $1 and user_id <> $2 order by role = 'admin' desc, joined_at, user_id").bind(team).bind(user);
        match others.fetch_optional(&mut **tx).await.map_err(hide)? {
            None => {
                sqlx::query("delete from workspace where id = $1").bind(team).execute(&mut **tx).await.map_err(hide)?;
            }
            Some(next) => {
                sqlx::query("update membership set role = 'admin' where workspace_id = $1 and user_id = $2").bind(team).bind(next.get::<Uuid, _>(0)).execute(&mut **tx).await.map_err(hide)?;
                remove(tx, team, user).await?;
            }
        }
    }
    sqlx::query("select set_config('app.workspace_id', $1, true)").bind(own.to_string()).execute(&mut **tx).await.map(drop).map_err(hide)
}

/// Leads from the secret to the team, whoever asks.
async fn find(tx: &mut Tx, key: &str) -> Result<(Uuid, Uuid), Error> {
    sqlx::query("select set_config('app.invitation', $1, true)").bind(key).execute(&mut **tx).await.map_err(hide)?;
    let find = sqlx::query("select workspace_id, id from invitation where key = sha256(convert_to($1, 'UTF8')) and expires_at > now()").bind(key);
    let row = find.fetch_optional(&mut **tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
    Ok((row.get(0), row.get(1)))
}

/// Whether the user may belong to one team more. Their own workspace keeps two requests at once apart.
async fn has_room(tx: &mut Tx, access: Access) -> Result<(), Error> {
    sqlx::query("update workspace set revision = revision + 1 where id = $1").bind(access.workspace_id()).execute(&mut **tx).await.map_err(hide)?;
    let teams = sqlx::query("select count(*) from membership m join workspace w on w.id = m.workspace_id where m.user_id = $1 and w.kind = 'team'").bind(access.user_id());
    if teams.fetch_one(&mut **tx).await.map_err(hide)?.get::<i64, _>(0) < MOST_TEAMS { Ok(()) } else { Err(Error::TooMany) }
}

impl TeamStore for PgStore {
    async fn teams(&self, access: Access) -> Result<Vec<Team>, Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let all = sqlx::query("select w.id, w.name, m.role from membership m join workspace w on w.id = m.workspace_id where m.user_id = $1 and w.kind = 'team' order by lower(w.name), w.id");
        let rows = all.bind(access.user_id()).fetch_all(&mut *tx).await.map_err(hide)?;
        rows.iter().map(|row| Ok(Team { id: row.get("id"), name: text(row, "name").map_err(hide)?, role: role(row.get("role")) })).collect()
    }

    async fn found_team(&self, access: Access, founding: &Founding) -> Result<Uuid, Error> {
        let team = Uuid::new_v4();
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        has_room(&mut tx, access).await?;
        sqlx::query("select set_config('app.workspace_id', $1, true)").bind(team.to_string()).execute(&mut *tx).await.map_err(hide)?;
        sqlx::query("insert into workspace (id, kind, name) values ($1, 'team', $2)").bind(team).bind(founding.name.expose()).execute(&mut *tx).await.map_err(hide)?;
        let join = sqlx::query("insert into membership (workspace_id, user_id, team, role, name) values ($1, $2, true, 'admin', $3)");
        join.bind(team).bind(access.user_id()).bind(founding.own.expose()).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)?;
        Ok(team)
    }

    async fn role(&self, access: Access, team: Uuid) -> Result<Option<Role>, Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let find = sqlx::query("select m.role from membership m join workspace w on w.id = m.workspace_id where m.user_id = $1 and w.id = $2 and w.kind = 'team'");
        let row = find.bind(access.user_id()).bind(team).fetch_optional(&mut *tx).await.map_err(hide)?;
        Ok(row.map(|row| role(row.get(0))))
    }

    async fn team(&self, seat: Seat) -> Result<View, Error> {
        let team = seat.team_id();
        let mut tx = self.begin(seat.user_id(), team).await?;
        let row = sqlx::query("select name from workspace where id = $1").bind(team).fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        let name = text(&row, "name").map_err(hide)?;
        let members = sqlx::query("select m.user_id, m.name, m.role, u.email from membership m join app_user u on u.id = m.user_id where m.workspace_id = $1 order by m.joined_at, m.user_id").bind(team);
        let members = members.fetch_all(&mut *tx).await.map_err(hide)?;
        let members = members.iter().map(|row| {
            let id = row.get("user_id");
            Ok(Member { id, name: text(row, "name").map_err(hide)?, email: row.get::<Option<&str>, _>("email").map(Into::into), role: role(row.get("role")), you: id == seat.user_id() })
        });
        let members = members.collect::<Result<Vec<_>, Error>>()?;
        let mut invitations = vec![];
        if seat.role() == Role::Admin {
            let open = sqlx::query("select id, email, role, expires_at, undelivered from invitation where workspace_id = $1 and expires_at > now() order by expires_at, id").bind(team);
            for row in open.fetch_all(&mut *tx).await.map_err(hide)? {
                invitations.push(Invited { id: row.get("id"), email: text(&row, "email").map_err(hide)?, role: role(row.get("role")), expires: row.get("expires_at"), undelivered: row.get("undelivered") });
            }
        }
        Ok(View { team: Team { id: team, name, role: seat.role() }, members, invitations, key: None })
    }

    async fn change_team(&self, seat: Seat, command: &Command, key: &str, mail: bool) -> Result<(), Error> {
        let (team, user) = (seat.team_id(), seat.user_id());
        let mut tx = self.begin(user, team).await?;
        enter(&mut tx, team).await?;
        // The check was a moment ago.
        let now = sqlx::query("select role from membership where workspace_id = $1 and user_id = $2").bind(team).bind(user).fetch_optional(&mut *tx).await.map_err(hide)?;
        if now.map(|row| role(row.get(0))) != Some(seat.role()) {
            return Err(Error::Stale);
        }
        match command {
            Command::Rename { name } => {
                sqlx::query("update workspace set name = $2 where id = $1").bind(team).bind(name.expose()).execute(&mut *tx).await.map_err(hide)?;
            }
            Command::CallMe { name } => {
                sqlx::query("update membership set name = $3 where workspace_id = $1 and user_id = $2").bind(team).bind(user).bind(name.expose()).execute(&mut *tx).await.map_err(hide)?;
            }
            Command::Invite { email, role, lang } => {
                sqlx::query("delete from invitation where workspace_id = $1 and (email = $2 or expires_at <= now())").bind(team).bind(email.expose()).execute(&mut *tx).await.map_err(hide)?;
                let people = sqlx::query("select (select count(*) from membership where workspace_id = $1) + (select count(*) from invitation where workspace_id = $1)").bind(team);
                if people.fetch_one(&mut *tx).await.map_err(hide)?.get::<i64, _>(0) >= MOST_PEOPLE {
                    return Err(Error::TooMany);
                }
                let known = sqlx::query("select 1 from membership m join app_user u on u.id = m.user_id where m.workspace_id = $1 and lower(u.email) = $2").bind(team).bind(email.expose());
                if known.fetch_optional(&mut *tx).await.map_err(hide)?.is_some() {
                    return Err(Error::Invalid);
                }
                let id = Uuid::new_v4();
                let secret = if mail { Some(seal(&self.user_key(&mut tx, user).await?, id.as_bytes(), key.as_bytes())?) } else { None };
                let invite = sqlx::query("insert into invitation (workspace_id, id, email, role, key, secret, invited_by, lang) values ($1, $2, $3, $4, sha256(convert_to($5, 'UTF8')), $6, $7, $8)");
                invite.bind(team).bind(id).bind(email.expose()).bind(word(*role)).bind(key).bind(secret).bind(user).bind(lang.as_str()).execute(&mut *tx).await.map_err(hide)?;
                if mail {
                    sqlx::query("insert into invitation_job (workspace_id, invitation_id, user_id) values ($1, $2, $3)").bind(team).bind(id).bind(user).execute(&mut *tx).await.map_err(hide)?;
                }
            }
            Command::Withdraw { id } => {
                sqlx::query("delete from invitation where workspace_id = $1 and id = $2").bind(team).bind(id).execute(&mut *tx).await.map_err(hide)?;
            }
            Command::SetRole { id, role } => {
                let set = sqlx::query("update membership set role = $3 where workspace_id = $1 and user_id = $2").bind(team).bind(id).bind(word(*role));
                if set.execute(&mut *tx).await.map_err(hide)?.rows_affected() == 0 {
                    return Err(Error::NotFound);
                }
                if *role != Role::Admin {
                    withdraw_all_of(&mut tx, team, *id).await?;
                }
                administered(&mut tx, team).await?;
            }
            Command::Remove { id, .. } => {
                nothing_open(&mut tx, team, *id).await?;
                remove(&mut tx, team, *id).await?;
            }
            Command::Leave { .. } => {
                nothing_open(&mut tx, team, user).await?;
                remove(&mut tx, team, user).await?;
            }
            Command::Delete {} => {
                sqlx::query("delete from workspace where id = $1").bind(team).execute(&mut *tx).await.map_err(hide)?;
            }
        }
        tx.commit().await.map_err(hide)
    }

    async fn invitation(&self, access: Access, key: &str) -> Result<Text, Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let (team, _) = find(&mut tx, key).await?;
        sqlx::query("select set_config('app.workspace_id', $1, true)").bind(team.to_string()).execute(&mut *tx).await.map_err(hide)?;
        let row = sqlx::query("select name from workspace where id = $1").bind(team).fetch_one(&mut *tx).await.map_err(hide)?;
        text(&row, "name").map_err(hide)
    }

    async fn join_team(&self, access: Access, key: &str, name: &Text) -> Result<Uuid, Error> {
        let user = access.user_id();
        let mut tx = self.begin(user, access.workspace_id()).await?;
        let (team, invitation) = find(&mut tx, key).await?;
        let inside = sqlx::query("select 1 from membership where workspace_id = $1 and user_id = $2").bind(team).bind(user);
        if inside.fetch_optional(&mut *tx).await.map_err(hide)?.is_none() {
            has_room(&mut tx, access).await?;
        }
        enter(&mut tx, team).await?;
        let used = sqlx::query("delete from invitation where workspace_id = $1 and id = $2 returning role").bind(team).bind(invitation);
        let used = used.fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        let join = sqlx::query("insert into membership (workspace_id, user_id, team, role, name) values ($1, $2, true, $3, $4) on conflict do nothing");
        join.bind(team).bind(user).bind(used.get::<&str, _>(0)).bind(name.expose()).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)?;
        Ok(team)
    }

    async fn invitations_due(&self, lease: Duration, most: i64) -> Result<Vec<Job>, Error> {
        let take = sqlx::query(
            "update invitation_job j set due_at = now() + $1 * interval '1 second' from (
               select workspace_id, invitation_id from invitation_job where due_at <= now() order by due_at limit $2 for update skip locked
             ) d where j.workspace_id = d.workspace_id and j.invitation_id = d.invitation_id returning j.workspace_id, j.invitation_id, j.user_id, j.due_at, j.failures",
        );
        let rows = take.bind(lease.as_secs() as i32).bind(most).fetch_all(&self.pool).await.map_err(hide)?;
        Ok(rows.iter().map(|row| Job { team: row.get(0), invitation: row.get(1), user: row.get(2), until: row.get(3), failures: row.get(4) }).collect())
    }

    async fn invitation_draft(&self, job: &Job) -> Result<Option<Draft>, Error> {
        let mut tx = self.begin(job.user, job.team).await?;
        let find = sqlx::query(
            "select i.email, i.secret, i.lang, w.name as team, m.name as inviter from invitation i join workspace w on w.id = i.workspace_id
               join membership m on m.workspace_id = i.workspace_id and m.user_id = i.invited_by
             where i.workspace_id = $1 and i.id = $2 and i.secret is not null and i.expires_at > now()",
        );
        let Some(row) = find.bind(job.team).bind(job.invitation).fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(None) };
        let key = open(&self.user_key(&mut tx, job.user).await?, job.invitation.as_bytes(), row.get("secret")).and_then(|key| String::from_utf8(key).ok());
        let key = key.ok_or(Error::Storage("the secret of an invitation cannot be opened"))?;
        let of = |name| text(&row, name).map_err(hide);
        Ok(Some(Draft { email: of("email")?, team: of("team")?, inviter: of("inviter")?, lang: lang(row.get("lang")), key: key.as_str().into() }))
    }

    async fn invitation_done(&self, job: &Job, arrived: bool) -> Result<(), Error> {
        let mut tx = self.begin(job.user, job.team).await?;
        let note = sqlx::query("update invitation set secret = null, undelivered = not $3 where workspace_id = $1 and id = $2");
        note.bind(job.team).bind(job.invitation).bind(arrived).execute(&mut *tx).await.map_err(hide)?;
        sqlx::query("delete from invitation_job where workspace_id = $1 and invitation_id = $2").bind(job.team).bind(job.invitation).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn invitation_returned(&self, id: Uuid) -> Result<bool, Error> {
        let mut tx = self.begin(Uuid::nil(), Uuid::nil()).await?;
        sqlx::query("select set_config('app.returned', $1, true)").bind(id.to_string()).execute(&mut *tx).await.map_err(hide)?;
        let Some(row) = sqlx::query("select workspace_id from invitation where id = $1").bind(id).fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(false) };
        let team: Uuid = row.get(0);
        sqlx::query("select set_config('app.workspace_id', $1, true)").bind(team.to_string()).execute(&mut *tx).await.map_err(hide)?;
        sqlx::query("update invitation set undelivered = true where workspace_id = $1 and id = $2").bind(team).bind(id).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)?;
        Ok(true)
    }

    async fn invitation_later(&self, job: &Job, pause: Duration) -> Result<(), Error> {
        let later = sqlx::query("update invitation_job set due_at = now() + $4 * interval '1 second', failures = failures + 1 where workspace_id = $1 and invitation_id = $2 and due_at = $3");
        later.bind(job.team).bind(job.invitation).bind(job.until).bind(pause.as_secs() as i32).execute(&self.pool).await.map(drop).map_err(hide)
    }
}
