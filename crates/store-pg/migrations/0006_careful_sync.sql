-- Only what the user deleted here may be deleted at the provider. An event can also be missing for other reasons.
alter table remote add column deleted boolean not null default false;
update remote r set deleted = true
  where event_id is not null and not exists (select 1 from event e where e.workspace_id = r.workspace_id and e.id = r.event_id);
create unique index on remote (workspace_id, calendar_id, event_id) where event_id is not null;

-- How many lists in a row did not have the calendar.
alter table calendar add column missing integer not null default 0;

-- Until when a server works on the account.
alter table sync_job add column busy_until timestamptz;
