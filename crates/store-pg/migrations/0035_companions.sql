-- What was last said to everyone the guest brings, so each of them hears about changes and nobody hears anything twice.
-- Who they are stands with the visitor.
alter table booking add column companions jsonb not null default '[]';
