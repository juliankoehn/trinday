alter table event add column guests jsonb not null default '[]';
-- What the user answered to an invitation.
alter table event add column answer text;
-- Who invited the user.
alter table event add column organizer jsonb;

-- Under which addresses others invite the owner of the account.
alter table connection add column addresses text[] not null default '{}';

-- Events with guests were only looked at so far. Reading them again brings the guests, and looking for the account anew its addresses.
update connection set home = null;
update calendar set marker = null where connection_id is not null;
update remote set etag = '' where etag is not null and raw like '%ATTENDEE%';
