-- Row-level security is the second layer behind app::Service::authorize.
-- It is forced, so it also binds the table owner the server connects as.

create table app_user (
  id uuid primary key,
  issuer text not null,
  subject text not null,
  created_at timestamptz not null default now(),
  unique (issuer, subject)
);

create table workspace (
  id uuid primary key,
  created_at timestamptz not null default now()
);

create table membership (
  workspace_id uuid not null references workspace on delete cascade,
  user_id uuid not null references app_user on delete cascade,
  primary key (workspace_id, user_id)
);
create index on membership (user_id);

create table calendar (
  workspace_id uuid not null references workspace on delete cascade,
  id uuid not null,
  name text not null,
  color text not null,
  visible boolean not null,
  version bigint not null default 1,
  created_at timestamptz not null default now(),
  primary key (workspace_id, id)
);

create table event (
  workspace_id uuid not null,
  id uuid not null,
  calendar_id uuid not null,
  title text not null,
  location text not null,
  notes text not null,
  time jsonb not null,
  rule text,
  exceptions jsonb not null,
  version bigint not null default 1,
  primary key (workspace_id, id),
  foreign key (workspace_id, calendar_id) references calendar on delete cascade
);
create index on event (workspace_id, calendar_id);

-- Change sets already applied, so a repeated request does nothing twice.
create table operation (
  workspace_id uuid not null references workspace on delete cascade,
  id uuid not null,
  applied_at timestamptz not null default now(),
  primary key (workspace_id, id)
);

create function app_workspace() returns uuid language sql stable
  as $$ select nullif(current_setting('app.workspace_id', true), '')::uuid $$;
create function app_user_id() returns uuid language sql stable
  as $$ select nullif(current_setting('app.user_id', true), '')::uuid $$;

alter table workspace enable row level security;
alter table workspace force row level security;
create policy own on workspace using (id = app_workspace());

alter table membership enable row level security;
alter table membership force row level security;
create policy own on membership using (user_id = app_user_id());

alter table calendar enable row level security;
alter table calendar force row level security;
create policy own on calendar using (workspace_id = app_workspace());

alter table event enable row level security;
alter table event force row level security;
create policy own on event using (workspace_id = app_workspace());

alter table operation enable row level security;
alter table operation force row level security;
create policy own on operation using (workspace_id = app_workspace());
