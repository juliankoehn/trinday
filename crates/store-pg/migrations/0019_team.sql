-- A team is a workspace that several people belong to. Its members keep their calendars in their own.
-- The version before this one takes every membership for that of a calendar. So it can start again after an update went
-- wrong, those of teams only show to a server that says it knows them.
alter table workspace
  add column kind text not null default 'personal' check (kind in ('personal', 'team')),
  add column name text not null default '',
  -- Raised by every change of a team, so that two at the same time cannot miss each other.
  add column revision bigint not null default 0;

alter table membership
  add column team boolean not null default false,
  add column role text not null default 'admin' check (role in ('admin', 'member')),
  -- How the others see them.
  add column name text not null default '',
  add column joined_at timestamptz not null default now();

-- Everyone finds their own memberships. Those of others only show inside a workspace, and only there can they change.
drop policy own on membership;
create policy own on membership for select
  using (user_id = app_user_id() and (not team or current_setting('app.teams', true) = 'on'));
create policy inside on membership using (workspace_id = app_workspace());
create policy member on workspace for select
  using (exists (select 1 from membership m where m.workspace_id = id and m.user_id = app_user_id()));

create table invitation (
  workspace_id uuid not null references workspace on delete cascade,
  id uuid not null,
  email text not null,
  role text not null check (role in ('admin', 'member')),
  -- Whoever has the secret may join, this is its hash.
  key bytea not null unique,
  -- The secret itself, encrypted with the key of the inviter, until the mail with it is out.
  secret bytea,
  invited_by uuid not null references app_user on delete cascade,
  lang text not null,
  undelivered boolean not null default false,
  expires_at timestamptz not null default now() + interval '7 days',
  primary key (workspace_id, id),
  unique (workspace_id, email)
);

alter table invitation enable row level security;
alter table invitation force row level security;
create policy inside on invitation using (workspace_id = app_workspace());
-- The id is in our mail and nowhere public, so only a mail that came back names it.
create policy returned on invitation for select using (id = nullif(current_setting('app.returned', true), '')::uuid);
create policy held on invitation for select using (key = sha256(convert_to(nullif(current_setting('app.invitation', true), ''), 'UTF8')));

-- Invitations whose mail is not out yet. Only ids and times, as the server looks for them without a user.
create table invitation_job (
  workspace_id uuid not null,
  invitation_id uuid not null,
  user_id uuid not null,
  due_at timestamptz not null default now(),
  failures integer not null default 0,
  primary key (workspace_id, invitation_id),
  foreign key (workspace_id, invitation_id) references invitation on delete cascade
);
create index on invitation_job (due_at);
