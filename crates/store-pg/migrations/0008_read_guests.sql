-- When the addresses of the account were looked up last.
alter table connection add column found_at timestamptz;

-- The updates in 0007 changed nothing, because nobody sees rows of a workspace without naming it.
alter table calendar no force row level security;
alter table remote no force row level security;
update calendar set marker = null where connection_id is not null;
update remote set etag = '' where etag is not null and raw like '%ATTENDEE%';
alter table calendar force row level security;
alter table remote force row level security;
