-- Whether copies carry the title of their event. Without it they only say "Belegt".
alter table mirror_source add column titled boolean not null default false;
