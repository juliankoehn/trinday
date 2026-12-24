-- Every calendar an account offers, and whether the user wants it here. (0019 belongs to teams.)
create table calendar_choice (
  workspace_id uuid not null,
  id uuid not null,
  connection_id uuid not null,
  path text not null,
  name text not null,
  shared boolean not null,
  chosen boolean not null,
  -- How many lists in a row came without it.
  missing integer not null default 0,
  primary key (workspace_id, id),
  unique (workspace_id, connection_id, path),
  foreign key (workspace_id, connection_id) references connection on delete cascade
);

-- What is here already stays. Nobody sees rows of a workspace without naming it, so this would find nothing otherwise.
alter table calendar no force row level security;
insert into calendar_choice (workspace_id, id, connection_id, path, name, shared, chosen)
  select workspace_id, gen_random_uuid(), connection_id, path, name, shared, true from calendar where connection_id is not null and path is not null;
alter table calendar force row level security;

alter table calendar_choice enable row level security;
alter table calendar_choice force row level security;
create policy own on calendar_choice using (workspace_id = app_workspace());
