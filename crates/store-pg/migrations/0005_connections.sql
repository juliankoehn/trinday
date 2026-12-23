-- Calendar accounts at providers.

-- One key per user, itself encrypted with a key that is not in the database.
create table user_key (
  user_id uuid primary key references app_user on delete cascade,
  sealed bytea not null
);

create table connection (
  workspace_id uuid not null references workspace on delete cascade,
  id uuid not null,
  -- Whose key the credentials are encrypted with.
  user_id uuid not null references app_user on delete cascade,
  provider text not null,
  account text not null,
  -- The zone for events that name none.
  tz text not null,
  home text,
  state text not null default 'new',
  synced_at timestamptz,
  created_at timestamptz not null default now(),
  primary key (workspace_id, id),
  unique (workspace_id, provider, account)
);
create index on connection (user_id);

create table credential (
  workspace_id uuid not null,
  connection_id uuid not null,
  sealed bytea not null,
  primary key (workspace_id, connection_id),
  foreign key (workspace_id, connection_id) references connection on delete cascade
);

-- Every use of a credential. Kept for 90 days, also after the account is disconnected.
create table credential_access (
  workspace_id uuid not null references workspace on delete cascade,
  id bigint generated always as identity,
  connection_id uuid not null,
  purpose text not null,
  at timestamptz not null default now(),
  primary key (workspace_id, id)
);
create index on credential_access (workspace_id, at);

alter table calendar
  add column connection_id uuid,
  add column path text,
  add column read_only boolean not null default false,
  add column shared boolean not null default false,
  add column marker text,
  add foreign key (workspace_id, connection_id) references connection on delete cascade,
  add unique (workspace_id, connection_id, path);

alter table event add column locked text;

-- What the app and the provider had in common the last time.
create table remote (
  workspace_id uuid not null,
  calendar_id uuid not null,
  path text not null,
  -- Null while it is not known whether the resource was created.
  etag text,
  raw text,
  -- Null for something that is no event for the app.
  event_id uuid,
  -- The version of the event that says the same.
  version bigint not null default 0,
  -- The version the provider refused, or -1 when it refused the deletion.
  refused bigint,
  unreadable boolean not null default false,
  primary key (workspace_id, calendar_id, path),
  foreign key (workspace_id, calendar_id) references calendar on delete cascade
);
create index on remote (workspace_id, event_id);

-- The server looks for due work of all users, so this has no row-level security and holds nothing but ids and times.
create table sync_job (
  workspace_id uuid not null,
  connection_id uuid not null,
  user_id uuid not null,
  due_at timestamptz not null default now(),
  failures integer not null default 0,
  primary key (workspace_id, connection_id),
  foreign key (workspace_id, connection_id) references connection on delete cascade
);
create index on sync_job (due_at);

alter table user_key enable row level security;
alter table user_key force row level security;
create policy own on user_key using (user_id = app_user_id());

alter table connection enable row level security;
alter table connection force row level security;
create policy own on connection using (workspace_id = app_workspace());

alter table credential enable row level security;
alter table credential force row level security;
create policy own on credential using (workspace_id = app_workspace());

alter table credential_access enable row level security;
alter table credential_access force row level security;
create policy own on credential_access using (workspace_id = app_workspace());

alter table remote enable row level security;
alter table remote force row level security;
create policy own on remote using (workspace_id = app_workspace());
