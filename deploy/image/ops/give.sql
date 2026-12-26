-- Two accounts can have the same address, one for each way to sign in. Then nobody gets anything.
with person as (select min(id::text)::uuid as id from app_user where lower(email) = lower(:'mail') having count(*) = 1),
given as (
  update workspace w
  set plan = case when :'what' = 'off' then 'personal' when w.kind = 'team' then 'team' else 'pro' end
  from membership m join person p on p.id = m.user_id
  where m.workspace_id = w.id and m.role = 'admin'
  returning w.id)
select case when exists (select from person) then 'done for ' || (select count(*) from given) || ' of their own and their teams' else 'no account, or more than one, has this address' end;
