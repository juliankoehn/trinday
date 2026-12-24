-- Nobody sees rows of a workspace without naming it, so the updates below would change nothing.
alter table booking_offer no force row level security;
alter table booking no force row level security;

-- An offer has places to choose from instead of one location.
update booking_offer set offer = (offer - 'location') || case
  when trim(coalesce(offer ->> 'location', '')) = '' then '{}'::jsonb
  else jsonb_build_object('places', jsonb_build_array(jsonb_build_object(
    'id', gen_random_uuid(),
    'kind', case when offer ->> 'location' ~ '://|(^|\s)[^\s/]+\.[A-Za-z]{2,}/' then 'online' else 'address' end,
    'text', trim(regexp_replace(offer ->> 'location', '[[:cntrl:]]+', ' ', 'g')))))
  end;

alter table booking
  -- What was agreed on, whatever becomes of the offer.
  add column place text not null default '',
  -- The visitor wrote the place, so it stays out of our mail to them.
  add column place_by_guest boolean not null default false,
  add column answers jsonb not null default '[]';
update booking b set place = coalesce(o.offer #>> '{places,0,text}', '') from booking_offer o
where o.workspace_id = b.workspace_id and o.id = b.offer_id and b.status = 'pending';

alter table booking_offer force row level security;
alter table booking force row level security;
