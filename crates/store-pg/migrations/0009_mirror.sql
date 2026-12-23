-- Which calendars show up as "Belegt" in which other one.
create table mirror_source (
  workspace_id uuid not null,
  target_id uuid not null,
  source_id uuid not null,
  primary key (workspace_id, target_id, source_id),
  check (target_id <> source_id),
  foreign key (workspace_id, target_id) references calendar on delete cascade,
  foreign key (workspace_id, source_id) references calendar on delete cascade
);

-- The server looks for work of all users, so this has no row-level security and holds nothing but ids and days.
create table mirror_job (
  workspace_id uuid primary key references workspace on delete cascade,
  user_id uuid not null,
  done_on date not null default current_date
);

alter table mirror_source enable row level security;
alter table mirror_source force row level security;
create policy own on mirror_source using (workspace_id = app_workspace());
