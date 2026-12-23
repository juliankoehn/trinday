-- Whether a resource is one of the copies this app looks after. Its text alone cannot say so for sure.
alter table remote add column copy boolean not null default false;
