create temp table move as
  select old.id as old_id, new.id as new_id, link.subject
  from app_user old
  join link on old.subject = 'google-oauth2|' || link.google
  left join app_user new on new.issuer = :'issuer' and new.subject = link.subject
  where old.issuer like 'https://%.auth0.com/'
    -- Never throw anything away that was entered or connected after the change.
    and not exists (select from connection c where c.user_id = new.id)
    and not exists (select from event e join membership m using (workspace_id) where m.user_id = new.id);
delete from workspace where id in (select workspace_id from membership where user_id in (select new_id from move));
delete from app_user where id in (select new_id from move);
-- Browsers that are signed in stay so, instead of opening a new empty account under the old name.
update web_session w set issuer = :'issuer', subject = move.subject from move join app_user u on u.id = move.old_id where w.issuer = u.issuer and w.subject = u.subject;
update app_user set issuer = :'issuer', subject = move.subject from move where id = move.old_id;
select count(*) || ' moved, ' || (select count(*) from app_user where issuer <> :'issuer') || ' left' from move;
