alter table event
  add column color text,
  add column free boolean not null default false,
  add column private boolean not null default false,
  add column task jsonb;

-- Null means that the reminder of the app's settings applies.
alter table calendar
  add column reminders integer[],
  add column all_day_reminders integer[],
  add column sets smallint[] not null default '{}';
