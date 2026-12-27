-- Whether the provider makes video calls in this calendar. Private accounts at Microsoft have no Teams, for example.
alter table calendar add column calls boolean not null default true;
