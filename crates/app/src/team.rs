//! Teams: people who take bookings together. A team never sees what is in the calendars of its members.

use std::future::Future;
use std::time::Duration;

use chrono::{DateTime, Utc};
use domain::{Lang, Text};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::attempts::Attempts;
use crate::post::{Letter, Post, Unsent, write};
use crate::turns::Settle;
use crate::words::{fill, words};
use crate::{Access, Error, Identity, Service, Store, sync::Provider};

pub const MOST_PEOPLE: i64 = 50;
pub const MOST_TEAMS: i64 = 20;
const DAY: Duration = Duration::from_secs(24 * 3600);
const LEASE: Duration = Duration::from_secs(300);
/// About a day with growing pauses.
const MOST_FAILURES: i32 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Admin,
    Member,
}

#[derive(Debug, Serialize)]
pub struct Team {
    pub id: Uuid,
    pub name: Text,
    /// Of whoever asks.
    pub role: Role,
}

#[derive(Debug, Serialize)]
pub struct Member {
    pub id: Uuid,
    pub name: Text,
    pub email: Option<Text>,
    pub role: Role,
    /// Whether it is whoever asks.
    pub you: bool,
}

#[derive(Debug, Serialize)]
pub struct Invited {
    pub id: Uuid,
    pub email: Text,
    pub role: Role,
    pub expires: DateTime<Utc>,
    pub undelivered: bool,
}

#[derive(Debug, Serialize)]
pub struct View {
    #[serde(flatten)]
    pub team: Team,
    pub members: Vec<Member>,
    /// Only for administrators.
    pub invitations: Vec<Invited>,
    /// The secret of the invitation that was just made. Nobody can ask for it again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<Text>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Founding {
    pub name: Text,
    /// How the others see the founder.
    pub own: Text,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Command {
    Rename { name: Text },
    /// Replaces an earlier invitation to the same address.
    Invite { email: Text, role: Role, lang: Lang },
    Withdraw { id: Uuid },
    SetRole { id: Uuid, role: Role },
    /// How the others see whoever asks.
    CallMe { name: Text },
    /// Nobody goes while bookings of the team are left with them. `open` says what happens to those.
    Remove { id: Uuid, #[serde(default)] open: Vec<Settle> },
    Leave { #[serde(default)] open: Vec<Settle> },
    Delete {},
}
impl Command {
    fn is_for_everyone(&self) -> bool {
        matches!(self, Self::CallMe { .. } | Self::Leave { .. })
    }
}

/// Proof that a user belongs to a team, and as what. Only `Service::seat` makes one, after the one permission check.
/// It opens nothing that asks for an `Access`, so a team has no way to a calendar.
#[derive(Debug, Clone, Copy)]
pub struct Seat {
    user_id: Uuid,
    team_id: Uuid,
    role: Role,
}
impl Seat {
    pub fn user_id(&self) -> Uuid {
        self.user_id
    }
    pub fn team_id(&self) -> Uuid {
        self.team_id
    }
    pub fn role(&self) -> Role {
        self.role
    }
}

/// An invitation to write to someone.
pub struct Job {
    pub team: Uuid,
    pub invitation: Uuid,
    pub user: Uuid,
    pub until: DateTime<Utc>,
    pub failures: i32,
}
pub struct Draft {
    pub email: Text,
    pub team: Text,
    pub inviter: Text,
    pub lang: Lang,
    pub key: Text,
}

pub trait TeamStore: Send + Sync + 'static {
    fn teams(&self, access: Access) -> impl Future<Output = Result<Vec<Team>, Error>> + Send;
    fn found_team(&self, access: Access, founding: &Founding) -> impl Future<Output = Result<Uuid, Error>> + Send;
    fn role(&self, access: Access, team: Uuid) -> impl Future<Output = Result<Option<Role>, Error>> + Send;
    fn team(&self, seat: Seat) -> impl Future<Output = Result<View, Error>> + Send;
    /// Fails with `Stale` when the role in `seat` is no longer true or someone else changes the team right now, and with
    /// `Invalid` when nobody would be left to administer it. Nobody goes with bookings of the team ahead: that is `Stale` too. `key` is the secret of a new invitation; `mail`: someone has to send it.
    fn change_team(&self, seat: Seat, command: &Command, key: &str, mail: bool) -> impl Future<Output = Result<(), Error>> + Send;
    /// The team an invitation leads to.
    fn invitation(&self, access: Access, key: &str) -> impl Future<Output = Result<Text, Error>> + Send;
    /// Uses the invitation up. Someone who is in already stays what they are.
    fn join_team(&self, access: Access, key: &str, name: &Text) -> impl Future<Output = Result<Uuid, Error>> + Send;
    /// Those to write now. They come again after `lease`, unless they are done.
    fn invitations_due(&self, lease: Duration, most: i64) -> impl Future<Output = Result<Vec<Job>, Error>> + Send;
    /// Nothing when it is gone or no longer valid.
    fn invitation_draft(&self, job: &Job) -> impl Future<Output = Result<Option<Draft>, Error>> + Send;
    fn invitation_done(&self, job: &Job, arrived: bool) -> impl Future<Output = Result<(), Error>> + Send;
    /// The mail with it came back. Says whether there is such an invitation.
    fn invitation_returned(&self, id: Uuid) -> impl Future<Output = Result<bool, Error>> + Send;
    fn invitation_later(&self, job: &Job, pause: Duration) -> impl Future<Output = Result<(), Error>> + Send;
}

/// Per day. The address is up to whoever invites, and a mailbox that sends too much gets closed.
pub(crate) struct Limits {
    users: Attempts<Uuid>,
    addresses: Attempts<String>,
    /// Every change of a team makes others in it wait, so this one is for ten minutes.
    commands: Attempts<Uuid>,
}
impl Default for Limits {
    fn default() -> Self {
        Self { users: Attempts::within(DAY, 50), addresses: Attempts::within(DAY, 5), commands: Attempts::new(200) }
    }
}

fn valid_name(name: &Text) -> bool {
    let name = name.expose();
    // It goes out in our mail to people who may not know the sender, so it must not lead anywhere or hide anything.
    let hidden = |c: char| c.is_control() || matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let link = name.contains("://") || name.to_lowercase().contains("www.");
    name.trim() == name && (1..=60).contains(&name.chars().count()) && !link && !name.chars().any(hidden)
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    pub async fn teams(&self, token: &str, workspace_id: Uuid) -> Result<Vec<Team>, Error> {
        let access = self.authorize(token, workspace_id).await?;
        self.store.teams(access).await
    }

    pub async fn found_team(&self, token: &str, workspace_id: Uuid, founding: Founding) -> Result<View, Error> {
        let access = self.authorize(token, workspace_id).await?;
        if !self.teams {
            return Err(Error::NotFound);
        }
        if !valid_name(&founding.name) || !valid_name(&founding.own) {
            return Err(Error::Invalid);
        }
        let team = self.store.found_team(access, &founding).await?;
        self.store.team(self.seat(access, team).await?).await
    }

    pub async fn team(&self, token: &str, workspace_id: Uuid, team: Uuid) -> Result<View, Error> {
        let access = self.authorize(token, workspace_id).await?;
        self.store.team(self.seat(access, team).await?).await
    }

    /// Nothing when the user no longer belongs to it.
    pub async fn manage_team(&self, token: &str, workspace_id: Uuid, team: Uuid, command: Command) -> Result<Option<View>, Error> {
        let access = self.authorize(token, workspace_id).await?;
        self.inviting.commands.take(access.user_id)?;
        let seat = self.seat(access, team).await?;
        if seat.role != Role::Admin && !command.is_for_everyone() {
            return Err(Error::Refused);
        }
        let valid = match &command {
            Command::Rename { name } | Command::CallMe { name } => valid_name(name),
            Command::Invite { email, .. } => domain::valid_email(email.expose()),
            _ => true,
        };
        if !valid {
            return Err(Error::Invalid);
        }
        // Two random ids are 244 random bits.
        let key = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let invites = matches!(command, Command::Invite { .. });
        if let Command::Invite { email, .. } = &command {
            self.inviting.users.take(seat.user_id)?;
            self.inviting.addresses.take(email.expose().to_owned())?;
        }
        let going = match &command {
            Command::Remove { id, open } => Some((*id, open)),
            Command::Leave { open } => Some((seat.user_id, open)),
            _ => None,
        };
        if let Some((person, open)) = going.as_ref().filter(|(_, open)| !open.is_empty()) {
            // Known to fail, so nothing may be given away before.
            let members = self.store.team(seat).await?.members;
            if !members.iter().any(|one| one.id == *person) {
                return Err(Error::NotFound);
            }
            if !members.iter().any(|one| one.id != *person && one.role == Role::Admin) {
                return Err(Error::Invalid);
            }
            self.settle_open(seat, *person, open).await?;
        }
        // Nobody gets another booking of the team while they go.
        let turns = if going.is_some() { self.counter.all_turns([team].into_iter()).await } else { vec![] };
        self.store.change_team(seat, &command, &key, self.mails).await?;
        drop(turns);
        self.settling.notify_one();
        if invites && self.mails {
            self.posting.notify_one();
        }
        let role = self.store.role(access, team).await?;
        let Some(role) = role else { return Ok(None) };
        let view = self.store.team(Seat { role, ..seat }).await?;
        Ok(Some(View { key: invites.then(|| key.as_str().into()), ..view }))
    }

    pub async fn invitation(&self, token: &str, workspace_id: Uuid, key: &str) -> Result<Text, Error> {
        let access = self.authorize(token, workspace_id).await?;
        self.store.invitation(access, key).await
    }

    pub async fn join_team(&self, token: &str, workspace_id: Uuid, key: &str, name: Text) -> Result<View, Error> {
        let access = self.authorize(token, workspace_id).await?;
        if !valid_name(&name) {
            return Err(Error::Invalid);
        }
        let mut joined = self.store.join_team(access, key, &name).await;
        for _ in 0..3 {
            // Someone else changed the team at the same moment.
            if !matches!(joined, Err(Error::Stale)) {
                break;
            }
            joined = self.store.join_team(access, key, &name).await;
        }
        let joined = joined?;
        self.settling.notify_one();
        self.store.team(self.seat(access, joined).await?).await
    }

    pub(crate) async fn seat(&self, access: Access, team_id: Uuid) -> Result<Seat, Error> {
        let role = self.store.role(access, team_id).await?.ok_or(Error::NotFound)?;
        Ok(Seat { user_id: access.user_id, team_id, role })
    }

    /// Sends some of what is due, the rest comes with the next call. So mail about bookings never waits long.
    pub async fn invite_due(&self, post: &impl Post, site: &str) -> Result<(), Error> {
        for job in self.store.invitations_due(LEASE, 10).await? {
            let sent = match self.store.invitation_draft(&job).await {
                Ok(Some(_)) if !self.letters.all.has_room(&()) => Err(Unsent::Later),
                Ok(Some(draft)) => post.send(letter(&draft, job.invitation, site)).await.inspect(|()| _ = self.letters.all.take(())),
                Ok(None) => Ok(()),
                Err(_) => Err(Unsent::Later),
            };
            match sent {
                Err(Unsent::Later) if job.failures < MOST_FAILURES => self.store.invitation_later(&job, Duration::from_secs(60 << job.failures.clamp(0, 8))).await?,
                sent => self.store.invitation_done(&job, sent.is_ok()).await?,
            }
        }
        Ok(())
    }
}

fn letter(draft: &Draft, id: Uuid, site: &str) -> Letter {
    let (w, team, inviter) = (words(&draft.lang), draft.team.expose(), draft.inviter.expose());
    let values = [("name", inviter), ("team", team)];
    let [subject, lead] = &w.invited;
    // Behind the `#`, so that it does not end up in the logs of any server.
    let button = (w.see_invitation.as_str(), format!("{site}/join#{}", draft.key.expose()));
    let (text, html) = write(&draft.lang, &fill(lead, &values), &[], None, Some(&button), &w.invited_foot);
    Letter { to: draft.email.expose().to_owned(), from: "Trinday".into(), reply_to: None, id: format!("{id}.0"), subject: fill(subject, &values), text, html, invite: None }
}
