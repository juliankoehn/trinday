-- Series from Microsoft with a changed date could not be read. Read what was left out once more.
alter table remote no force row level security;
alter table calendar no force row level security;
alter table connection no force row level security;
update remote r set etag = ''
from calendar c join connection o on o.workspace_id = c.workspace_id and o.id = c.connection_id
where c.workspace_id = r.workspace_id and c.id = r.calendar_id and o.provider = 'microsoft365' and r.unreadable and r.etag is not null;
alter table remote force row level security;
alter table calendar force row level security;
alter table connection force row level security;
